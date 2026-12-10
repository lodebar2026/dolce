//! Guitar Pro 读入：GP3 / GP4 / GP5（二进制，`gp345`）、GPX（GP6，`bcfz` 解包后是 `score.gpif`）、
//! .gp（GP7/8，zip 里的 `Content/score.gpif`）。各版本先读成中间结构 [`song::GpScore`]，再由 [`import`] 一处转成 `ScoreDoc`。
//!
//! 只参照公开的格式结构说明自写；报错只给 `Msg` 键（`gp.invalid` 读不出、`gp.limit` 太大、`gp.empty` 没有能转的音轨）。

pub mod bcfz;
pub mod gp345;
pub mod gpif;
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
}
