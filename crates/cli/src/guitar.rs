//! 吉他谱回归（`dolce regress guitar`）：列曲与判分都在这里，不走判分脚本。
//!
//! 语料在开发目录 `testdata/吉他/<曲>/`：一份源谱（PDF 或图片，五线谱 + 六线谱）配 `gt.123`（只留与源谱对应的那一个声部，
//! 带 `tab=` 与必要的 `!string=n!`）。判分比带弦品的那个声部：两边各展开成一串音（小节序、声部序、时间序，和弦内按音高），
//! 按实际音高（写的音高 + 移调）对齐（编辑距离），步数分三档——
//! - 音符：对不上的音（漏、多、错音高）各一步；
//! - 时值：对上的音里符号时值（音符类型与附点）不同的；
//! - 弦品：对上的音里弦号或品位不同的（两边都按 `fingering::assign_song` 补齐自动指法后比）。
//!
//! 「从零」步数是 GT 的音数 × 3（三档都从零做起）。
use std::path::Path;

use dolce_model::doc::{Element, Part, ScoreDoc};
use dolce_model::edit::midi_of_pitch;
use dolce_model::fingering::{assign_song, part_transpose};

/// 一个音：实际音高、（类型, 附点）、（弦, 品）
#[derive(Clone, PartialEq, Debug)]
struct Tok {
    midi: i32,
    dur: (String, i32),
    tab: Option<(i32, i32)>,
}

/// 列曲：`testdata/吉他/` 下每个有 `gt.123` 的目录一首，输入取目录里的 PDF / 图片（`gt.*` 之外）。
pub fn songs(web: &Path) -> Result<Vec<(String, Vec<String>)>, String> {
    let root = web.join("testdata/吉他");
    let mut out = Vec::new();
    let rd = std::fs::read_dir(&root).map_err(|e| format!("读 {}：{e}", root.display()))?;
    let mut dirs: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir() && p.join("gt.123").is_file()).collect();
    dirs.sort();
    for d in dirs {
        let mut inputs: Vec<String> = std::fs::read_dir(&d)
            .map_err(|e| e.to_string())?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                !name.starts_with("gt.") && ["pdf", "png", "jpg", "jpeg"].contains(&ext.as_str())
            })
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        inputs.sort();
        if !inputs.is_empty() {
            out.push((d.file_name().unwrap().to_string_lossy().into_owned(), inputs));
        }
    }
    Ok(out)
}

/// 带弦品的声部（没有就取第一个）展开成音串。
fn tokens(doc: &mut ScoreDoc) -> Vec<Tok> {
    let Some(song) = doc.songs.first_mut() else { return vec![] };
    // 123 的音只记唱名：先按调号补出音高
    dolce_model::transcribe::fill_pitches(song);
    assign_song(song);
    let Some(part) = song.parts.iter().find(|p| p.strings.is_some()).or(song.parts.first()) else { return vec![] };
    part_tokens(part)
}

fn part_tokens(part: &Part) -> Vec<Tok> {
    let tr = part_transpose(part);
    let mut out = Vec::new();
    for m in &part.measures {
        let mut voices: Vec<f64> = m.elements.iter().filter_map(|e| if let Element::Chord(c) = e { Some(c.voice) } else { None }).collect();
        voices.sort_by(f64::total_cmp);
        voices.dedup();
        for v in voices {
            for e in &m.elements {
                let Element::Chord(c) = e else { continue };
                if c.voice != v || c.rest.is_some() || c.grace.is_some() {
                    continue;
                }
                let dur = (c.duration.kind.as_ref().map(|k| format!("{k:?}")).unwrap_or_default(), c.duration.dots as i32);
                let mut ns: Vec<Tok> = c
                    .notes
                    .iter()
                    .filter_map(|n| {
                        let p = n.pitch.as_ref()?;
                        // 延音线的后半不算新音
                        if n.tie.as_ref().is_some_and(|t| t.stop == Some(true) && t.start != Some(true)) {
                            return None;
                        }
                        Some(Tok { midi: (midi_of_pitch(p) + tr).round() as i32, dur: dur.clone(), tab: n.tab.as_ref().map(|t| (t.string as i32, t.fret as i32)) })
                    })
                    .collect();
                ns.sort_by_key(|t| t.midi);
                out.extend(ns);
            }
        }
    }
    out
}

/// 按音高对齐（编辑距离），回（不对的音数，对上的音对）。
fn align(rec: &[Tok], gt: &[Tok]) -> (usize, Vec<(usize, usize)>) {
    let (n, m) = (rec.len(), gt.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, c) in d[0].iter_mut().enumerate() {
        *c = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let sub = d[i - 1][j - 1] + usize::from(rec[i - 1].midi != gt[j - 1].midi);
            d[i][j] = sub.min(d[i - 1][j] + 1).min(d[i][j - 1] + 1);
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        if rec[i - 1].midi == gt[j - 1].midi && d[i][j] == d[i - 1][j - 1] {
            pairs.push((i - 1, j - 1));
            i -= 1;
            j -= 1;
        } else if d[i][j] == d[i - 1][j - 1] + 1 {
            i -= 1;
            j -= 1;
        } else if d[i][j] == d[i - 1][j] + 1 {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    pairs.reverse();
    (d[n][m], pairs)
}

/// 判一首：读识别产物 `<rec>.rec.musicxml` 与 `gt.123`，回报告行（形状同判分脚本的独唱谱行：`total` / `scratch` / `areas`）。
pub fn judge(song: &str, rec_xml: &Path, gt: &Path) -> Result<serde_json::Value, String> {
    let mut g = crate::convert::load_doc(gt)?;
    let gt_toks = tokens(&mut g);
    let rec_toks = match crate::convert::load_doc(rec_xml) {
        Ok(mut r) => tokens(&mut r),
        Err(_) => vec![],
    };
    let (notes, pairs) = align(&rec_toks, &gt_toks);
    let dur = pairs.iter().filter(|&&(i, j)| rec_toks[i].dur != gt_toks[j].dur).count();
    let tab = pairs.iter().filter(|&&(i, j)| rec_toks[i].tab != gt_toks[j].tab).count();
    let s = gt_toks.len();
    Ok(serde_json::json!({
        "song": song,
        "total": notes + dur + tab,
        "scratch": s * 3,
        "areas": { "音符": notes, "时值": dur, "弦品": tab },
        "scratchAreas": { "音符": s, "时值": s, "弦品": s },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(midi: i32) -> Tok {
        Tok { midi, dur: ("Quarter".into(), 0), tab: None }
    }

    #[test]
    fn align_counts_missing_and_extra() {
        let gt = [t(60), t(62), t(64), t(65)];
        let rec = [t(60), t(64), t(65), t(67)];
        let (n, pairs) = align(&rec, &gt);
        assert_eq!(n, 2);
        assert_eq!(pairs, vec![(0, 0), (1, 2), (2, 3)]);
    }
}
