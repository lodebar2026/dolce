//! 吉他谱回归（`dolce regress guitar`）：列曲与判分都在这里，不走判分脚本。
//!
//! 语料在开发目录 `testdata/吉他/<曲>/`：一份源谱（PDF 或图片，五线谱 + 六线谱）配 `gt.123`（只留与源谱对应的那一个声部，
//! 带 `tab=` 与必要的 `!string=n!`）。判分比带弦品的那个声部：两边各展开成一串音（小节序、声部序、时间序，和弦内按音高），
//! 按实际音高（写的音高 + 移调）对齐（编辑距离），步数分四档——
//! - 音符：对不上的音（漏、多、错音高）各一步；
//! - 时值：对上的音里符号时值（音符类型与附点，按实际时长折算，见 [`part_tokens`]）不同的；
//! - 弦品：对上的音里弦号或品位不同的（两边都按 `fingering::assign_song` 补齐自动指法后比）；
//! - 休止：按小节比休止盖住的时段（见 [`rest_steps`]）。
//!
//! 「从零」步数是 GT 的音数 × 3 加 GT 的休止段数（各档都从零做起）。
use std::path::Path;

use std::collections::HashSet;

use dolce_model::doc::{Element, ElementId, MarkType, Part, ScoreDoc};
use dolce_model::edit::midi_of_pitch;
use dolce_model::fingering::{assign_song, part_transpose};

/// 一个音：实际音高、（类型, 附点）、（弦, 品），`m` 是所在小节号（只用来报差异，不参与比对）
#[derive(Clone, PartialEq, Debug)]
struct Tok {
    midi: i32,
    dur: (String, i32),
    tab: Option<(i32, i32)>,
    m: String,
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

/// 带弦品的声部（没有就取第一个）展开成音串与每小节休止时段。
fn tokens(doc: &mut ScoreDoc) -> (Vec<Tok>, Vec<Vec<(f64, f64)>>) {
    let Some(song) = doc.songs.first_mut() else { return (vec![], vec![]) };
    // 123 的音只记唱名：先按调号补出音高
    dolce_model::transcribe::fill_pitches(song);
    // 123 的同音弧读进来还是圆滑线，写出时才按「相邻同音」定成延音线：照同一口径先落成延音线，后半才不算新音（识别产物的 `<tied>` 已是延音线）
    if let std::borrow::Cow::Owned(s) = dolce_model::xmlproject::slurs_as_ties(song) {
        *song = s;
    }
    assign_song(song);
    let tied: HashSet<(ElementId, usize)> = song.marks.iter().filter(|m| m.kind == MarkType::Tied).map(|m| (m.end, m.end_note.unwrap_or(0.0) as usize)).collect();
    let Some(part) = song.parts.iter().find(|p| p.strings.is_some()).or(song.parts.first()) else { return (vec![], vec![]) };
    (part_tokens(part, &tied), rest_spans(part))
}

/// 每小节的每四分音符 divisions（小节属性里没写的沿用前一小节；简谱来源缺省 [`SIMPLE_DIVISIONS`](dolce_model::doc::SIMPLE_DIVISIONS)）。
fn measure_dpq(part: &Part) -> Vec<f64> {
    let mut dpq = dolce_model::doc::SIMPLE_DIVISIONS;
    part.measures
        .iter()
        .map(|m| {
            if let Some(d) = m.attrs.as_ref().and_then(|a| a.divisions).filter(|&d| d > 0.0) {
                dpq = d;
            }
            dpq
        })
        .collect()
}

/// 每小节休止盖住的时段（拍，相对小节起点；各声部合在一起、相接的并成一段）。
fn rest_spans(part: &Part) -> Vec<Vec<(f64, f64)>> {
    part.measures
        .iter()
        .zip(measure_dpq(part))
        .map(|(m, dpq)| {
            let mut spans: Vec<(f64, f64)> = Vec::new();
            let mut end = 0.0;
            for e in &m.elements {
                let Element::Chord(c) = e else { continue };
                let on = c.onset.unwrap_or(end);
                let len = if c.grace.is_some() { 0.0 } else { c.duration.divisions };
                end = on + len;
                if c.rest.is_some() && len > 0.0 {
                    spans.push((on / dpq, end / dpq));
                }
            }
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut merged: Vec<(f64, f64)> = Vec::new();
            for s in spans {
                match merged.last_mut() {
                    Some(l) if s.0 <= l.1 + EPS => l.1 = l.1.max(s.1),
                    _ => merged.push(s),
                }
            }
            merged
        })
        .collect()
}

const EPS: f64 = 1e-6;

/// 休止步数：逐小节先比休止总拍数，相同的算对；不同的，GT 的每段休止识别在那整段时间里也是休止的算对、不是的一步，
/// 识别的休止段与 GT 休止全不重叠的（多认）一步，至少记一步。
/// 不逐个比个数与类型：123 的休止不用增时线（两拍写 `0 0`），印谱又会把同拍的几个合印成一个（两个四分休止印一个二分休止）。
/// 先比总拍数不先比时段：识别漏了休止之间的音（读不出的死音 X），后面的休止整体前移、几段并成一段，时段对不上而总拍数对得上，
/// 漏音已在音符档记过，不再算休止错；休止落错位置时它前面的音时值也错，由时值档记。小节按序号对（识别多、少小节时后面整体错开）。
fn rest_steps(rec: &[Vec<(f64, f64)>], gt: &[Vec<(f64, f64)>]) -> usize {
    let none = Vec::new();
    let covered = |spans: &[(f64, f64)], s: &(f64, f64)| spans.iter().any(|r| r.0 <= s.0 + EPS && r.1 + EPS >= s.1);
    let overlaps = |spans: &[(f64, f64)], s: &(f64, f64)| spans.iter().any(|r| r.0 < s.1 - EPS && s.0 < r.1 - EPS);
    (0..rec.len().max(gt.len()))
        .map(|i| {
            let (r, g) = (rec.get(i).unwrap_or(&none), gt.get(i).unwrap_or(&none));
            let total = |v: &[(f64, f64)]| v.iter().map(|s| s.1 - s.0).sum::<f64>();
            if (total(r) - total(g)).abs() < EPS {
                return 0;
            }
            (g.iter().filter(|s| !covered(r, s)).count() + r.iter().filter(|s| !overlaps(g, s)).count()).max(1)
        })
        .sum()
}

/// 一个声部展开成音串（`tied`：延音线止端的（和弦, 第几个音），连同音上 `<tied>` 只有止端的，都不算新音）。符号时值按实际时长（divisions ÷ 每四分音符 divisions）折算：123 的增时线不改 `kind`（`5-` 记四分、
/// 时长两拍），直接比 `kind` 会把每个二分、全音符都判成时值错；连音（`time_mod`）的时长不是整类型，照记的 `kind` / 附点。
fn part_tokens(part: &Part, tied: &HashSet<(ElementId, usize)>) -> Vec<Tok> {
    let tr = part_transpose(part);
    let mut out = Vec::new();
    for (m, dpq) in part.measures.iter().zip(measure_dpq(part)) {
        let mut voices: Vec<f64> = m.elements.iter().filter_map(|e| if let Element::Chord(c) = e { Some(c.voice) } else { None }).collect();
        voices.sort_by(f64::total_cmp);
        voices.dedup();
        for v in voices {
            for e in &m.elements {
                let Element::Chord(c) = e else { continue };
                if c.voice != v || c.rest.is_some() || c.grace.is_some() {
                    continue;
                }
                let dur = match (&c.duration.time_mod, dolce_model::edit::type_of_divisions(c.duration.divisions, dpq)) {
                    (None, Some((k, dots))) => (format!("{k:?}"), dots as i32),
                    _ => (c.duration.kind.as_ref().map(|k| format!("{k:?}")).unwrap_or_default(), c.duration.dots as i32),
                };
                let mut ns: Vec<Tok> = c
                    .notes
                    .iter()
                    .enumerate()
                    .filter_map(|(k, n)| {
                        let p = n.pitch.as_ref()?;
                        // 延音线的后半不算新音
                        if tied.contains(&(c.id, k)) || n.tie.as_ref().is_some_and(|t| t.stop == Some(true) && t.start != Some(true)) {
                            return None;
                        }
                        Some(Tok { midi: (midi_of_pitch(p) + tr).round() as i32, dur: dur.clone(), tab: n.tab.as_ref().map(|t| (t.string as i32, t.fret as i32)), m: m.number.clone() })
                    })
                    .collect();
                ns.sort_by_key(|t| t.midi);
                out.extend(ns);
            }
        }
    }
    out
}

/// 按音高对齐（编辑距离），回（不对的音数，对上的音对）。音数相同的走法里取对上的音时值不同最少的：
/// 一长串同音高的音（反复弹同一个音的八分、十六分）只按音高对齐时怎么错开代价都一样，前面多一个、少一个音
/// （或延音线后半两边记法不同）就让整串错开一位，时值档凭空多出一串错。
fn align(rec: &[Tok], gt: &[Tok]) -> (usize, Vec<(usize, usize)>) {
    let (n, m) = (rec.len(), gt.len());
    let add = |a: (usize, usize), b: (usize, usize)| (a.0 + b.0, a.1 + b.1);
    let sub = |i: usize, j: usize| if rec[i].midi != gt[j].midi { (1, 0) } else { (0, usize::from(rec[i].dur != gt[j].dur)) };
    let mut d = vec![vec![(0usize, 0usize); m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = (i, 0);
    }
    for (j, c) in d[0].iter_mut().enumerate() {
        *c = (j, 0);
    }
    for i in 1..=n {
        for j in 1..=m {
            d[i][j] = add(d[i - 1][j - 1], sub(i - 1, j - 1)).min(add(d[i - 1][j], (1, 0))).min(add(d[i][j - 1], (1, 0)));
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        if d[i][j] == add(d[i - 1][j - 1], sub(i - 1, j - 1)) {
            if rec[i - 1].midi == gt[j - 1].midi {
                pairs.push((i - 1, j - 1));
            }
            i -= 1;
            j -= 1;
        } else if d[i][j] == add(d[i - 1][j], (1, 0)) {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    pairs.reverse();
    (d[n][m].0, pairs)
}

/// 判一首：读识别产物 `<rec>.rec.musicxml` 与 `gt.123`，回报告行（形状同判分脚本的独唱谱行：`total` / `scratch` / `areas`）。
pub fn judge(song: &str, rec_xml: &Path, gt: &Path) -> Result<serde_json::Value, String> {
    let mut g = crate::convert::load_doc(gt)?;
    let (gt_toks, gt_rests) = tokens(&mut g);
    let (rec_toks, rec_rests) = match crate::convert::load_doc(rec_xml) {
        Ok(mut r) => tokens(&mut r),
        Err(_) => (vec![], vec![]),
    };
    let (notes, pairs) = align(&rec_toks, &gt_toks);
    let dur = pairs.iter().filter(|&&(i, j)| rec_toks[i].dur != gt_toks[j].dur).count();
    let tab = pairs.iter().filter(|&&(i, j)| rec_toks[i].tab != gt_toks[j].tab).count();
    let rests = rest_steps(&rec_rests, &gt_rests);
    let s = gt_toks.len();
    let r: usize = gt_rests.iter().map(|m| m.len()).sum();
    // 逐条差异（定位用）：没对上的音按小节列出漏 / 多，对上的列出时值、弦品不同的
    let (ri, gi): (HashSet<usize>, HashSet<usize>) = (pairs.iter().map(|p| p.0).collect(), pairs.iter().map(|p| p.1).collect());
    let mut ops: Vec<serde_json::Value> = Vec::new();
    ops.extend(gt_toks.iter().enumerate().filter(|(j, _)| !gi.contains(j)).map(|(_, t)| serde_json::json!({ "m": t.m, "kind": "补音", "gt": t.midi, "dur": t.dur })));
    ops.extend(rec_toks.iter().enumerate().filter(|(i, _)| !ri.contains(i)).map(|(_, t)| serde_json::json!({ "m": t.m, "kind": "删音", "got": t.midi, "dur": t.dur })));
    for &(i, j) in &pairs {
        let (a, b) = (&rec_toks[i], &gt_toks[j]);
        if a.dur != b.dur {
            ops.push(serde_json::json!({ "m": b.m, "kind": "改时值", "midi": b.midi, "got": a.dur, "gt": b.dur }));
        }
        if a.tab != b.tab {
            ops.push(serde_json::json!({ "m": b.m, "kind": "改弦品", "midi": b.midi, "got": a.tab, "gt": b.tab }));
        }
    }
    Ok(serde_json::json!({
        "song": song,
        "total": notes + dur + tab + rests,
        "scratch": s * 3 + r,
        "areas": { "音符": notes, "时值": dur, "弦品": tab, "休止": rests },
        "scratchAreas": { "音符": s, "时值": s, "弦品": s, "休止": r },
        "ops": ops,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(midi: i32) -> Tok {
        Tok { midi, dur: ("Quarter".into(), 0), tab: None, m: String::new() }
    }

    #[test]
    fn align_counts_missing_and_extra() {
        let gt = [t(60), t(62), t(64), t(65)];
        let rec = [t(60), t(64), t(65), t(67)];
        let (n, pairs) = align(&rec, &gt);
        assert_eq!(n, 2);
        assert_eq!(pairs, vec![(0, 0), (1, 2), (2, 3)]);
    }

    #[test]
    fn align_prefers_same_duration() {
        let q = |d: &str| Tok { midi: 67, dur: (d.into(), 0), tab: None, m: String::new() };
        // GT 八 十六 十六 八；识别漏了开头的八分：只按音高对齐会把后三个对到前三个上（时值全错），应对到后三个
        let gt = [q("Eighth"), q("N16th"), q("N16th"), q("Eighth")];
        let rec = [q("N16th"), q("N16th"), q("Eighth")];
        let (n, pairs) = align(&rec, &gt);
        assert_eq!(n, 1);
        assert_eq!(pairs, vec![(0, 1), (1, 2), (2, 3)]);
    }

    #[test]
    fn rests_by_covered_time() {
        // GT 两个四分休止（并成一段两拍）对印出来的一个二分休止：对
        assert_eq!(rest_steps(&[vec![(2.0, 4.0)]], &[vec![(2.0, 4.0)]]), 0);
        // 漏了休止之间的音、后面的休止前移并成一段（总拍数相同）：不算休止错
        assert_eq!(rest_steps(&[vec![(0.0, 1.5)]], &[vec![(0.0, 0.5), (1.0, 1.5), (2.0, 2.5)]]), 0);
        // 总拍数不同、时段又都盖住了（多盖的那段压在音上）：至少一步
        assert_eq!(rest_steps(&[vec![(0.0, 3.0)]], &[vec![(0.0, 0.5), (1.0, 1.5)]]), 1);
        // 漏一段、多一段（总拍数也不同）
        assert_eq!(rest_steps(&[vec![(3.0, 3.5)]], &[vec![(0.0, 1.0)]]), 2);
        // 只盖住一半：漏
        assert_eq!(rest_steps(&[vec![(0.0, 1.0)]], &[vec![(0.0, 2.0)]]), 1);
    }
}
