//! Guitar Pro 读写。
//!
//! 读：GP3 / GP4 / GP5（二进制，`gp345`）、GPX（GP6，`bcfz` 解包后是 `score.gpif`）、
//! .gp（GP7/8，zip 里的 `Content/score.gpif`）。各版本先读成中间结构 [`song::GpScore`]，再由 [`import`] 一处转成 `ScoreDoc`。
//!
//! 写：`ScoreDoc` 由 [`export`] 转成同一份中间结构，再写成 GP5 二进制（[`gp5write`]）或 GP7 的 .gp（[`gpifwrite`]）。
//! 两个写出端与对应的读法逐字段对称：读回来的中间结构与写出前的相等（测试 `round_trip_*`）。
//!
//! 只参照公开的格式结构说明自写；报错只给 `Msg` 键（`gp.invalid` 读不出、`gp.limit` 太大、`gp.empty` 没有能转的音轨）。

pub mod bcfz;
pub mod export;
pub mod gp345;
pub mod gp5write;
pub mod gpif;
pub mod gpifwrite;
pub mod import;
pub mod io;
pub mod song;
pub mod zip;

use crate::base::Msg;
pub use import::GpImportResult;

/// 文件上限：GP 文件很少过 1 MB，压缩包解开后的 XML 另有上限
const MAX_BYTES: usize = 20 * 1024 * 1024;

/// 认得出的 Guitar Pro 文件种类
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpKind {
    /// GP3/4/5 二进制
    Binary,
    /// GP6 的 GPX（BCFZ 压缩或未压缩的 BCFS 扇区文件系统）
    Gpx,
    /// GP7/8 的 .gp（zip）
    Zip,
}

/// 按文件头认种类（不看扩展名）
pub fn sniff(bytes: &[u8]) -> Option<GpKind> {
    if gp345::version_of(bytes).is_some() {
        return Some(GpKind::Binary);
    }
    if bytes.starts_with(b"BCFZ") || bytes.starts_with(b"BCFS") {
        return Some(GpKind::Gpx);
    }
    if zip::is_zip(bytes) {
        return Some(GpKind::Zip);
    }
    None
}

/// Guitar Pro 文件 → `ScoreDoc`。`title`：曲名缺省时用（文件名）
pub fn gp_to_score_doc(bytes: &[u8], title: &str) -> Result<GpImportResult, Msg> {
    if bytes.len() > MAX_BYTES {
        return Err(Msg::new("gp.limit"));
    }
    let score = match sniff(bytes) {
        Some(GpKind::Binary) => gp345::read_gp345(bytes).map_err(|_| Msg::new("gp.invalid"))?,
        Some(GpKind::Gpx) => gpif_score(&bcfz::gpx_score(bytes).ok_or_else(|| Msg::new("gp.invalid"))?)?,
        Some(GpKind::Zip) => {
            let entries = zip::read_zip_entries(bytes).map_err(|_| Msg::new("gp.invalid"))?;
            let (_, xml) = entries.into_iter().find(|(n, _)| n.ends_with("score.gpif")).ok_or_else(|| Msg::new("gp.invalid"))?;
            gpif_score(&xml)?
        }
        None => return Err(Msg::new("gp.invalid")),
    };
    import::gp_to_score_doc(&score, title)
}

/// 写哪一种
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpOut {
    /// GP5 二进制（`.gp5`）
    Gp5,
    /// GP7 的 `.gp`
    Gp,
}

/// `ScoreDoc` → Guitar Pro 文件字节 + 给状态栏的提示键（只写第一首，见 [`export`] 模块头）
pub fn score_doc_to_gp(doc: &crate::ScoreDoc, out: GpOut) -> Result<(Vec<u8>, Vec<Msg>), Msg> {
    let export::GpExport { score, mut warnings } = export::score_doc_to_gp(doc)?;
    Ok(match out {
        GpOut::Gp5 => {
            let mut warn = |k: &str| {
                let m = Msg::new(k);
                if !warnings.contains(&m) {
                    warnings.push(m);
                }
            };
            // GP5 每小节只有两个声部、连音只有几种
            let bars = || score.tracks.iter().flat_map(|t| &t.bars);
            if bars().any(|b| b.voices.iter().skip(2).any(|v| v.iter().any(|x| !x.empty))) {
                warn("gp.voicesDropped");
            }
            if bars().flat_map(|b| &b.voices).flatten().any(|x| x.tuplet.is_some() && gp5write::tuplet_n(x.tuplet).is_none()) {
                warn("gp.tupletDropped");
            }
            (gp5write::write_gp5(&score), warnings)
        }
        GpOut::Gp => (gpifwrite::write_gp(&score), warnings),
    })
}

fn gpif_score(xml: &[u8]) -> Result<song::GpScore, Msg> {
    let text = std::str::from_utf8(xml).map_err(|_| Msg::new("gp.invalid"))?;
    gpif::read_gpif(text.trim_start_matches('\u{feff}')).ok_or_else(|| Msg::new("gp.invalid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 合成 GPX 与 .gp 两种包装都走到同一份 GPIF，再整条转成 `ScoreDoc`
    #[test]
    fn gpx_and_zip_end_to_end() {
        let xml = gpif::tests::SAMPLE.as_bytes();
        let gpx = bcfz::tests::literal_bcfz(&bcfz::tests::bcfs_with("score.gpif", xml));
        let gp7 = zip::tests::stored_zip("Content/score.gpif", xml);
        for (bytes, kind) in [(gpx, GpKind::Gpx), (gp7, GpKind::Zip)] {
            assert_eq!(sniff(&bytes), Some(kind));
            let r = gp_to_score_doc(&bytes, "fallback").unwrap();
            let song = &r.doc.songs[0];
            assert_eq!(song.parts.len(), 1);
            let notes: Vec<_> = song.parts[0].measures[0].elements.iter().filter_map(|e| match e { crate::doc::Element::Chord(c) => Some(c), _ => None }).flat_map(|c| c.notes.iter()).filter_map(|n| n.tab.as_ref()).map(|t| (t.string, t.fret)).collect();
            assert_eq!(notes, vec![(3.0, 2.0), (3.0, 4.0)]);
        }
        assert_eq!(sniff(b"nonsense"), None);
    }

    /// 带吉他谱与人声的 123：吉他声部有技巧、和弦图、连音、反复房号、速度变化；人声声部有歌词
    const SRC_123: &str = "X:1\nT:Round Trip\nC:Someone\nQ:1/4=96\nK:G\nM:4/4\n\
V:1 tab=guitar name=\"Guitar\"\n%%chordframe G 3 2 0 0 0 3\n\
|: \"G\"!mf!!hammer-on!1 2 3 (3:4_ 5_ 6_) |1 !bend=full!!release!5 !slide-to!6 !palm-mute![135]- :|2 [Q:1/4=120]!harmonic!1' 3' !stroke-down![1'3'5'] 0 |]\n\
V:2 name=\"Voice\"\n\
|: 1 2 3 4 |1 5- 5 0 :|2 1'2 0 0 |]\nw: do re mi fa sol la ti\n";

    /// 写 → 读 → 写 → 读：第二轮与第一轮的模型（按 123 写出比）逐字相同，中间结构经各自的写出端读回也逐项相等
    #[test]
    fn round_trip_from_123() {
        let doc0 = crate::formats::abc::parse::parse_123(SRC_123);
        assert!(doc0.diagnostics.is_empty(), "{:?}", doc0.diagnostics);
        for out in [GpOut::Gp5, GpOut::Gp] {
            let (b1, warnings) = score_doc_to_gp(&doc0, out).unwrap();
            assert!(warnings.is_empty(), "{out:?} {warnings:?}");
            let d1 = gp_to_score_doc(&b1, "x").unwrap().doc;
            let t1 = crate::formats::abc::emit::emit_123(&d1);
            for want in ["T:Round Trip", "!hammer-on!", "!bend=full!!release!", "!slide-to!", "!palm-mute!", "!harmonic!", "!stroke-down!", "(3:", "|:", "[1 ", ":| [2", "Q:1/4=120", "!mf!", "do re mi"] {
                assert!(t1.contains(want), "{out:?} 缺 {want}\n{t1}");
            }
            let (b2, _) = score_doc_to_gp(&d1, out).unwrap();
            let d2 = gp_to_score_doc(&b2, "x").unwrap().doc;
            assert_eq!(crate::formats::abc::emit::emit_123(&d2), t1, "{out:?}");
            // 中间结构：读 → 写 → 读
            let s1 = match out {
                GpOut::Gp5 => gp345::read_gp345(&b1).unwrap(),
                GpOut::Gp => gpif_score(&zip::read_zip_entries(&b1).unwrap().into_iter().find(|e| e.0 == "Content/score.gpif").unwrap().1).unwrap(),
            };
            let s2 = match out {
                GpOut::Gp5 => gp345::read_gp345(&gp5write::write_gp5(&s1)).unwrap(),
                GpOut::Gp => gpif::read_gpif(&gpifwrite::write_gpif(&s1)).unwrap(),
            };
            assert_eq!(s1, s2, "{out:?}");
            assert_eq!(s1.tracks.len(), 2);
            assert!(s1.tracks[0].show_tab && !s1.tracks[1].show_tab);
            assert_eq!(s1.lyrics.as_ref().map(|l| l.track), Some(1));
        }
    }
}
