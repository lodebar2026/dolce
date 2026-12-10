//! 弦乐器的**自动指法**：给没有显式弦品的音（123 不写 `!string=n!` 的、改过音高的、新输入的）算出弦与品。
//!
//! 口径：
//! - 品位相对**变调夹**数（谱面惯例：夹 2 品时空弦记 0），发音 = 空弦音 + 变调夹 + 品。
//! - 发音按**实际音高**算：`pitch` 是记谱音高，声部带 `<transpose>`（吉他常见的「高八度记谱」写法）时加回去；
//!   treble-8 谱号那种写法 `pitch` 本就是实际音高，不用改。
//! - 显式弦品（`TabNote.explicit`）一律不动：文件里写的品与音高对不上时（各家对变调夹、移调记谱的口径不一）照文件。
//!   改音高的编辑路径自己调 [`refret`] 跟上。
//! - 和弦里的音各占一根弦；挑法是在所有可行的弦分配里取代价最小的。代价按下面的顺序轻重：
//!   1. 按弦的手指跨度（和弦里最高与最低的按弦品之差）——手跨不过 4 品的分配几乎总是错的；
//!   2. 与前一个和弦把位（按弦品的平均）的距离——一句旋律留在同一把位上；
//!   3. 品位本身（同样合适时取低把位）。
//!
//!   空弦不计入跨度与把位。这些是排六线谱的通行做法（低把位优先、减少换把），不是按某首曲子调出来的数。
//! - 击勾弦、滑音（带 `span: Start` 的）的下一个音（同声部、单音）够得着就放在同一根弦上：
//!   这两种技巧只在同弦上成立，Guitar Pro 等也按同弦配对，换了弦读回就丢。只管单音，和弦里各音照代价挑。
//! - 够不着（比最低空弦还低、超过品数）的音不给弦品，排版时六线谱上不画它。

use crate::doc::*;
use crate::edit::midi_of_pitch;

/// 缺省品数
pub const DEFAULT_FRETS: f64 = 24.0;

/// 手指跨度的权重：跨 1 品的代价比换把 1 品重
const W_SPAN: f64 = 4.0;
/// 与前一把位距离的权重
const W_MOVE: f64 = 1.0;
/// 品位高低的权重（只在前两项打平时起作用）
const W_HEIGHT: f64 = 0.1;

/// 第 `string` 根弦（1 = 高音弦）空弦的实际音高（MIDI 号，含变调夹）
pub fn open_midi(inst: &StringedInstrument, string: f64) -> Option<f64> {
    let i = string as isize - 1;
    if i < 0 || string.fract() != 0.0 {
        return None;
    }
    inst.tuning.get(i as usize).map(|p| midi_of_pitch(p) + inst.capo.unwrap_or(0.0))
}

/// 实际音高 `midi` 在第 `string` 根弦上是第几品（够不着回 None）
pub fn fret_of(inst: &StringedInstrument, string: f64, midi: f64) -> Option<f64> {
    let open = open_midi(inst, string)?;
    let f = midi - open;
    (f >= 0.0 && f <= inst.frets.unwrap_or(DEFAULT_FRETS)).then_some(f)
}

/// 第 `string` 根弦第 `fret` 品的实际音高
pub fn midi_at(inst: &StringedInstrument, string: f64, fret: f64) -> Option<f64> {
    open_midi(inst, string).map(|o| o + fret)
}

/// 声部的移调（半音）：`<transpose>` 的 chromatic + 12 × octave-change，取第一个写了的
pub fn part_transpose(part: &Part) -> f64 {
    part.measures
        .iter()
        .find_map(|m| m.attrs.as_ref().and_then(|a| a.transpose.as_ref()))
        .map_or(0.0, |t| t.chromatic + 12.0 * t.octave_change.unwrap_or(0.0))
}

/// 回溯里最好的分配：(代价, 各音的 (弦, 品)，够不着的 None)
type Best = Option<(f64, Vec<Option<(f64, f64)>>)>;

/// 一个和弦的弦分配。`fixed`：已定的（显式）弦；`want`：要挑的音（下标、实际音高）。回 (下标, 弦, 品)
pub fn assign_chord(inst: &StringedInstrument, fixed: &[(f64, f64)], want: &[(usize, f64)], prev_pos: Option<f64>) -> Vec<(usize, f64, f64)> {
    let n_strings = inst.tuning.len();
    // 每个音可用的 (弦, 品)
    let cands: Vec<Vec<(f64, f64)>> = want
        .iter()
        .map(|&(_, midi)| (1..=n_strings).filter_map(|s| fret_of(inst, s as f64, midi).map(|f| (s as f64, f))).collect())
        .collect();
    let mut best: Best = None;
    let mut cur: Vec<Option<(f64, f64)>> = vec![None; want.len()];
    let mut used: Vec<f64> = fixed.iter().map(|(s, _)| *s).collect();
    fn cost(chosen: &[Option<(f64, f64)>], fixed: &[(f64, f64)], prev_pos: Option<f64>) -> f64 {
        let fretted: Vec<f64> = chosen.iter().flatten().map(|(_, f)| *f).chain(fixed.iter().map(|(_, f)| *f)).filter(|f| *f > 0.0).collect();
        if fretted.is_empty() {
            return 0.0;
        }
        let lo = fretted.iter().cloned().fold(f64::INFINITY, f64::min);
        let hi = fretted.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let avg = fretted.iter().sum::<f64>() / fretted.len() as f64;
        let mv = prev_pos.map_or(0.0, |p| (avg - p).abs());
        W_SPAN * (hi - lo) + W_MOVE * mv + W_HEIGHT * avg
    }
    // 回溯：音少弦少，穷举可行
    fn walk(
        k: usize,
        cands: &[Vec<(f64, f64)>],
        cur: &mut Vec<Option<(f64, f64)>>,
        used: &mut Vec<f64>,
        fixed: &[(f64, f64)],
        prev_pos: Option<f64>,
        best: &mut Best,
    ) {
        if k == cands.len() {
            // 够不着的音（None）罚重，使能放下的分配优先
            let missing = cur.iter().filter(|c| c.is_none()).count() as f64;
            let c = cost(cur, fixed, prev_pos) + missing * 1000.0;
            if best.as_ref().is_none_or(|(b, _)| c < *b) {
                *best = Some((c, cur.clone()));
            }
            return;
        }
        let mut any = false;
        for &(s, f) in &cands[k] {
            if used.contains(&s) {
                continue;
            }
            any = true;
            used.push(s);
            cur[k] = Some((s, f));
            walk(k + 1, cands, cur, used, fixed, prev_pos, best);
            cur[k] = None;
            used.pop();
        }
        if !any {
            walk(k + 1, cands, cur, used, fixed, prev_pos, best);
        }
    }
    walk(0, &cands, &mut cur, &mut used, fixed, prev_pos, &mut best);
    let Some((_, pick)) = best else { return vec![] };
    want.iter().zip(pick).filter_map(|(&(i, _), p)| p.map(|(s, f)| (i, s, f))).collect()
}

/// 给声部里的音补齐 / 校正弦品（声部没有 `strings` 时什么也不做）。
///
/// 显式弦号而品位未定（`fret` 不是有限数，123 的 `!string=n!` 读进来就是这样）的按音高推出品位；
/// 这根弦上够不着的去掉显式标记、交给自动指法，回这些音的（和弦 id，音下标）供调用方报诊断。
/// 只有唱名没有音高的音（123）在这里跳过，整首走 [`assign_song`]
pub fn assign_part(part: &mut Part) -> Vec<(ElementId, usize)> {
    let mut unreachable = vec![];
    let Some(inst) = part.strings.clone() else { return unreachable };
    if inst.tuning.is_empty() {
        return unreachable;
    }
    let tr = part_transpose(part);
    let mut prev_pos: Option<f64> = None;
    // 声部 → 前一个音的连奏起音弦
    let mut legato: std::collections::HashMap<u32, f64> = Default::default();
    for m in &mut part.measures {
        for el in &mut m.elements {
            let Element::Chord(ch) = el else { continue };
            let pin = legato.remove(&(ch.voice as u32));
            if ch.rest.is_some() || ch.rhythm == Some(true) {
                continue;
            }
            let mut fixed: Vec<(f64, f64)> = vec![];
            let mut want: Vec<(usize, f64)> = vec![];
            for (i, n) in ch.notes.iter_mut().enumerate() {
                let Some(p) = &n.pitch else { continue };
                let midi = midi_of_pitch(p) + tr;
                match &mut n.tab {
                    Some(t) if t.explicit == Some(true) && t.fret.is_finite() => fixed.push((t.string, t.fret)),
                    Some(t) if t.explicit == Some(true) => match fret_of(&inst, t.string, midi) {
                        Some(f) if !fixed.iter().any(|(s, _)| *s == t.string) => {
                            t.fret = f;
                            fixed.push((t.string, f));
                        }
                        _ => {
                            unreachable.push((ch.id, i));
                            t.explicit = None;
                            want.push((i, midi));
                        }
                    },
                    _ => want.push((i, midi)),
                }
            }
            if let (Some(s), [(i, midi)], true) = (pin, want.as_slice(), ch.notes.len() == 1) {
                if let Some(f) = fret_of(&inst, s, *midi) {
                    let n = &mut ch.notes[*i];
                    let techniques = n.tab.take().and_then(|t| t.techniques);
                    n.tab = Some(TabNote { string: s, fret: f, explicit: None, techniques });
                    want.clear();
                }
            }
            if !want.is_empty() {
                let got = assign_chord(&inst, &fixed, &want, prev_pos);
                for &(i, _) in &want {
                    let hit = got.iter().find(|(k, _, _)| *k == i);
                    let n = &mut ch.notes[i];
                    match hit {
                        Some(&(_, s, f)) => {
                            let techniques = n.tab.take().and_then(|t| t.techniques);
                            n.tab = Some(TabNote { string: s, fret: f, explicit: None, techniques });
                        }
                        None => {
                            // 够不着：留着技巧，不给弦品（品位未定的占位直接去掉）
                            if n.tab.as_ref().is_some_and(|t| t.techniques.is_none() || !t.fret.is_finite() || t.string < 1.0) {
                                n.tab = None;
                            }
                        }
                    }
                }
            }
            prev_pos = chord_position(ch);
            if let Some(s) = legato_string(ch) {
                legato.insert(ch.voice as u32, s);
            }
        }
    }
    unreachable
}

/// 和弦里带连奏起音（击勾弦、滑音的 `span: Start`）的音所在的弦：同声部下一个单音要留在这根弦上
fn legato_string(ch: &Chord) -> Option<f64> {
    ch.notes.iter().filter_map(|n| n.tab.as_ref()).find_map(|t| {
        let starts = t.techniques.iter().flatten().any(|x| x.span == Some(SpanType::Start) && matches!(x.kind, TechKind::HammerOn | TechKind::PullOff | TechKind::Slide));
        (starts && t.string >= 1.0).then_some(t.string)
    })
}

/// 和弦里按弦的平均品位（空弦不算）；全是空弦或没有弦品时 None。下一和弦的自动指法据此留在同一把位
fn chord_position(ch: &Chord) -> Option<f64> {
    let fretted: Vec<f64> = ch.notes.iter().filter_map(|n| n.tab.as_ref()).map(|t| t.fret).filter(|f| *f > 0.0).collect();
    (!fretted.is_empty()).then(|| fretted.iter().sum::<f64>() / fretted.len() as f64)
}

/// 有弦乐器声部里有只记唱名、没记音高的音（123 来源）
fn needs_pitches(song: &Song) -> bool {
    song.parts.iter().filter(|p| p.strings.is_some()).any(|p| {
        p.measures.iter().any(|m| m.elements.iter().any(|el| el.as_chord().is_some_and(|c| c.notes.iter().any(|n| n.pitch.is_none() && n.degree.is_some()))))
    })
}

/// 各弦乐器声部的音都带上音高的一份（123 按调号、临时记号与谱号八度补；本来就有的不动）
fn pitched(song: &Song) -> std::borrow::Cow<'_, Song> {
    if !needs_pitches(song) {
        return std::borrow::Cow::Borrowed(song);
    }
    let mut s = song.clone();
    crate::transcribe::fill_pitches(&mut s);
    std::borrow::Cow::Owned(s)
}

/// 整首的 [`assign_part`]：只记唱名的音（123）先按调号补出音高再算，弦品写回原来的音上（原音的 `pitch` 不动）
pub fn assign_song(song: &mut Song) -> Vec<(ElementId, usize)> {
    if !needs_pitches(song) {
        return song.parts.iter_mut().flat_map(assign_part).collect();
    }
    let mut filled = song.clone();
    crate::transcribe::fill_pitches(&mut filled);
    let mut bad = vec![];
    for (part, fp) in song.parts.iter_mut().zip(filled.parts.iter_mut()) {
        if part.strings.is_none() {
            continue;
        }
        bad.extend(assign_part(fp));
        for (m, fm) in part.measures.iter_mut().zip(&fp.measures) {
            for (el, fel) in m.elements.iter_mut().zip(&fm.elements) {
                let (Element::Chord(c), Element::Chord(fc)) = (el, fel) else { continue };
                for (n, fnote) in c.notes.iter_mut().zip(&fc.notes) {
                    n.tab = fnote.tab.clone();
                }
            }
        }
    }
    bad
}

/// 写出端要显式写弦号的音（和弦 id，音下标）：读回时按 [`assign_part`] 自动算出的弦与现有的不同的那些。
/// 逐和弦先全交给自动指法比，不同的从前往后一个个改成显式（固定后其余的会跟着变），直到全对上；
/// 前一和弦的把位取它现有的弦品，与读回时一致，所以读回能还原每一根弦
pub fn strings_to_write(song: &Song) -> std::collections::HashSet<(ElementId, usize)> {
    let mut out = std::collections::HashSet::new();
    let song = pitched(song);
    for part in &song.parts {
        let Some(inst) = part.strings.as_ref().filter(|i| !i.tuning.is_empty()) else { continue };
        let tr = part_transpose(part);
        let mut prev_pos: Option<f64> = None;
        let mut legato: std::collections::HashMap<u32, f64> = Default::default();
        for m in &part.measures {
            for el in &m.elements {
                let Element::Chord(ch) = el else { continue };
                let pin = legato.remove(&(ch.voice as u32));
                if ch.rest.is_some() || ch.rhythm == Some(true) {
                    continue;
                }
                let notes: Vec<(usize, f64, f64, f64)> = ch
                    .notes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, n)| {
                        let t = n.tab.as_ref().filter(|t| t.string >= 1.0)?;
                        let midi = midi_of_pitch(n.pitch.as_ref()?) + tr;
                        Some((i, midi, t.string, t.fret))
                    })
                    .collect();
                let mut fixed_idx: Vec<usize> = vec![];
                // 连奏的下一个单音：读回时够得着就放在起音那根弦上（见 assign_part），与之不同才写
                if let (Some(s), [x], true) = (pin, notes.as_slice(), ch.notes.len() == 1) {
                    if fret_of(inst, s, x.1).is_some() {
                        if x.2 != s {
                            out.insert((ch.id, x.0));
                        }
                        prev_pos = chord_position(ch);
                        if let Some(s) = legato_string(ch) {
                            legato.insert(ch.voice as u32, s);
                        }
                        continue;
                    }
                }
                loop {
                    let fixed: Vec<(f64, f64)> = notes.iter().filter(|x| fixed_idx.contains(&x.0)).map(|x| (x.2, x.3)).collect();
                    let want: Vec<(usize, f64)> = notes.iter().filter(|x| !fixed_idx.contains(&x.0)).map(|x| (x.0, x.1)).collect();
                    let got = if want.is_empty() { vec![] } else { assign_chord(inst, &fixed, &want, prev_pos) };
                    let miss = notes.iter().find(|x| !fixed_idx.contains(&x.0) && got.iter().find(|g| g.0 == x.0).is_none_or(|g| g.1 != x.2));
                    match miss {
                        Some(x) => fixed_idx.push(x.0),
                        None => break,
                    }
                }
                out.extend(fixed_idx.into_iter().map(|i| (ch.id, i)));
                prev_pos = chord_position(ch);
                if let Some(s) = legato_string(ch) {
                    legato.insert(ch.voice as u32, s);
                }
            }
        }
    }
    out
}

/// 改了音高之后让弦品跟上：显式弦品先在同一根弦上改品，够不着就去掉显式标记交给 [`assign_part`] 重挑；
/// 非显式的直接去掉（下次 `assign_part` 重算）。`transpose` 见 [`part_transpose`]
pub fn refret(inst: &StringedInstrument, note: &mut Note, transpose: f64) {
    let Some(p) = &note.pitch else { return };
    let midi = midi_of_pitch(p) + transpose;
    let Some(t) = &mut note.tab else { return };
    match fret_of(inst, t.string, midi) {
        Some(f) if t.explicit == Some(true) => t.fret = f,
        // 非显式的本来每次都重算；显式的够不着这根弦了，交给自动指法
        _ => t.explicit = None,
    }
}

/// 常用乐器的标准调弦（从高音弦排起，实际音高）。123 的 `tab=` 与声部面板的预设都从这里取
pub fn standard_tuning(instrument: &str) -> Option<Vec<Pitch>> {
    let p = |step: Step, octave: f64| Pitch { step, alter: 0.0, octave };
    use Step::*;
    Some(match instrument {
        "guitar" => vec![p(E, 4.0), p(B, 3.0), p(G, 3.0), p(D, 3.0), p(A, 2.0), p(E, 2.0)],
        "bass" => vec![p(G, 2.0), p(D, 2.0), p(A, 1.0), p(E, 1.0)],
        "bass5" => vec![p(G, 2.0), p(D, 2.0), p(A, 1.0), p(E, 1.0), p(B, 0.0)],
        "ukulele" => vec![p(A, 4.0), p(E, 4.0), p(C, 4.0), p(G, 4.0)],
        "mandolin" | "violin" | "fiddle" => vec![p(E, 5.0), p(A, 4.0), p(D, 4.0), p(G, 3.0)],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guitar() -> StringedInstrument {
        StringedInstrument {
            tuning: standard_tuning("guitar").unwrap(),
            capo: None,
            frets: None,
            display: TabDisplay::Both,
            instrument: Some("guitar".into()),
            label: None,
            tab_rhythm: None,
            hide_tab_clef: None,
        }
    }

    #[test]
    fn open_strings_and_frets() {
        let g = guitar();
        assert_eq!(open_midi(&g, 1.0), Some(64.0));
        assert_eq!(open_midi(&g, 6.0), Some(40.0));
        assert_eq!(fret_of(&g, 3.0, 57.0), Some(2.0));
        assert_eq!(fret_of(&g, 1.0, 40.0), None);
        let mut c = g.clone();
        c.capo = Some(2.0);
        assert_eq!(fret_of(&c, 1.0, 66.0), Some(0.0));
    }

    #[test]
    fn chord_uses_distinct_strings_low_position() {
        // C 大三和弦 C3 E3 G3 C4 E4：开放把位 x32010
        let g = guitar();
        let want: Vec<(usize, f64)> = [48.0, 52.0, 55.0, 60.0, 64.0].iter().enumerate().map(|(i, m)| (i, *m)).collect();
        let got = assign_chord(&g, &[], &want, None);
        let mut strings: Vec<(f64, f64)> = got.iter().map(|(_, s, f)| (*s, *f)).collect();
        strings.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(strings, vec![(1.0, 0.0), (2.0, 1.0), (3.0, 0.0), (4.0, 2.0), (5.0, 3.0)]);
    }

    /// 击弦的下一个音放在同一根弦上（C 之后的 D 跟着放同弦高 2 品，不换到上一根弦的空弦）；写 123 时不必写弦号
    #[test]
    fn legato_keeps_string() {
        let doc = crate::formats::abc::parse::parse_123("X:1\nK:C\nM:2/4\nV:1 tab=guitar\n!hammer-on!1 2 |]\n");
        let frets: Vec<(f64, f64)> = doc.songs[0].parts[0].measures[0]
            .elements
            .iter()
            .filter_map(|e| e.as_chord())
            .flat_map(|c| c.notes.iter().filter_map(|n| n.tab.as_ref()).map(|t| (t.string, t.fret)))
            .collect();
        assert_eq!(frets.len(), 2);
        assert_eq!(frets[0].0, frets[1].0, "{frets:?}");
        assert_eq!(frets[1].1 - frets[0].1, 2.0);
        assert!(strings_to_write(&doc.songs[0]).is_empty());
    }
}
