//! 六线谱上的编辑动作（经 `edit/` 的 `EditCmd` 调用）：输品位、换弦、开关演奏技巧。
//!
//! - **输品**：弦不变，品位换成输入的数，音高跟着变（实际音高 = 空弦 + 变调夹 + 品，减去声部移调得记谱音高，按调号拼写）。
//! - **换弦**：音高不变，挪到相邻的弦上重算品位；那根弦上够不着、或和弦里别的音占着就不挪。
//! - 两样改完弦品都记成显式（`TabNote.explicit`），自动指法不再动它；写 123 时与自动指法不同才写 `!string=n!`。
//! - **技巧**：开关 `TabNote.techniques` 里的一种。击勾弦、滑音是两音之间的记号：起点记在选中的音上，
//!   终点补在同声部下一个和弦上同一根弦的音（没有同弦的取同位置的音，同 123 读入时 `guitar.rs::close_spans` 的配法）；关掉时两头一起去。
//!
//! 和弦里哪个音：调用方给 `index`（Alt+点选的那个，从低到高第几个）就只改它；没给时单音改它，
//! 输品要求和弦先点选一个音，换弦与技巧对和弦里每个音都做。
//! 音上还没有弦品（新输入、只有音高）的先按自动指法补上再改。

use crate::base::js;
use crate::doc::*;
use crate::edit::{chords_of, ctx_of, err, ids_of, midi_of_pitch, note_midi_or0, spell_midi, touched, ChordLoc, EditHooks, ModelEdit};
use crate::fingering::{assign_part, fret_of, midi_at, part_transpose, DEFAULT_FRETS};

/// 能用菜单开关的技巧（名字同 `TechKind`；推弦按一个全音）
pub const MENU_TECHNIQUES: [&str; 11] =
    ["hammer-on", "pull-off", "slide", "bend", "vibrato", "palm-mute", "let-ring", "harmonic", "dead", "ghost", "tap"];

/// 两音之间的技巧（起点在本音、终点在下一音）
fn spans_two(kind: &TechKind) -> bool {
    matches!(kind, TechKind::HammerOn | TechKind::PullOff | TechKind::Slide)
}

/// 和弦里要改的音的下标（模型次序）：`index` 按从低到高数
fn targets(ch: &Chord, index: Option<usize>, whole_chord: bool) -> Option<Vec<usize>> {
    if let Some(k) = index {
        let mut by_pitch: Vec<usize> = (0..ch.notes.len()).collect();
        js::sort_by(&mut by_pitch, |a, b| note_midi_or0(&ch.notes[*a]) - note_midi_or0(&ch.notes[*b]));
        return by_pitch.get(k).map(|&i| vec![i]);
    }
    match ch.notes.len() {
        0 => None,
        1 => Some(vec![0]),
        n if whole_chord => Some((0..n).collect()),
        _ => None,
    }
}

/// 弦乐器声部里的和弦（休止、不是弦乐器声部的回错）
fn stringed(doc: &ScoreDoc, l: &ChordLoc) -> Result<StringedInstrument, ModelEdit> {
    let Some(inst) = l.part(doc).strings.clone() else { return Err(err("tab.notStringed")) };
    let c = l.chord(doc);
    if c.rest.is_some() || c.notes.is_empty() {
        return Err(err("me.selectNoteNoRest"));
    }
    Ok(inst)
}

/// 这个和弦的音补齐弦品：在声部副本上跑一遍自动指法，把这个和弦算出来的弦品抄给还没有的音
fn ensure_tabs(doc: &mut ScoreDoc, l: &ChordLoc) {
    if l.chord(doc).notes.iter().all(|n| n.pitch.is_none() || n.tab.as_ref().is_some_and(|t| t.fret.is_finite() && t.string >= 1.0)) {
        return;
    }
    let mut part = l.part(doc).clone();
    assign_part(&mut part);
    let Element::Chord(src) = &part.measures[l.mi].elements[l.index] else { return };
    let got: Vec<Option<TabNote>> = src.notes.iter().map(|n| n.tab.clone()).collect();
    for (n, t) in l.chord_mut(doc).notes.iter_mut().zip(got) {
        let has = n.tab.as_ref().is_some_and(|t| t.fret.is_finite() && t.string >= 1.0);
        if !has {
            if let Some(t) = t.filter(|t| t.fret.is_finite()) {
                n.tab = Some(t);
            }
        }
    }
}

/// 输品位：弦不变，音高照新品位改
pub fn set_fret(doc: &mut ScoreDoc, ids: &[ElementId], fret: f64, index: Option<usize>, hooks: &mut dyn EditHooks) -> ModelEdit {
    let locs = chords_of(doc, ids);
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    if !(fret >= 0.0 && fret.fract() == 0.0) {
        return err("tab.badFret");
    }
    for l in &locs {
        let inst = match stringed(doc, l) {
            Ok(i) => i,
            Err(e) => return e,
        };
        if fret > inst.frets.unwrap_or(DEFAULT_FRETS) {
            return err("tab.badFret");
        }
        ensure_tabs(doc, l);
        let Some(which) = targets(l.chord(doc), index, false) else { return err("tab.pickNote") };
        let tr = part_transpose(l.part(doc));
        let fifths = ctx_of(doc, l).key.fifths;
        for i in which {
            let n = &mut l.chord_mut(doc).notes[i];
            let Some(t) = n.tab.as_mut().filter(|t| t.string >= 1.0) else { return err("tab.unreachable") };
            let Some(midi) = midi_at(&inst, t.string, fret) else { return err("tab.unreachable") };
            t.fret = fret;
            t.explicit = Some(true);
            n.pitch = Some(spell_midi(midi - tr, fifths, 1.0));
        }
    }
    touched(doc, &locs, hooks);
    ModelEdit::Select(ids_of(doc, &locs))
}

/// 换弦：`delta` = −1 往高音弦（弦号小）、+1 往低音弦；音高不变
pub fn shift_string(doc: &mut ScoreDoc, ids: &[ElementId], delta: f64, index: Option<usize>) -> ModelEdit {
    let locs = chords_of(doc, ids);
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    for l in &locs {
        let inst = match stringed(doc, l) {
            Ok(i) => i,
            Err(e) => return e,
        };
        ensure_tabs(doc, l);
        let tr = part_transpose(l.part(doc));
        let Some(mut which) = targets(l.chord(doc), index, true) else { return err("tab.pickNote") };
        // 整个和弦一起挪时，先挪走在前头的那个音，免得挪到还没让开的邻弦上
        {
            let notes = &l.chord(doc).notes;
            let s = |i: &usize| notes[*i].tab.as_ref().map_or(0.0, |t| t.string);
            js::sort_by(&mut which, |a, b| (s(a) - s(b)) * -delta);
        }
        for i in which {
            let ch = l.chord(doc);
            let n = &ch.notes[i];
            let (Some(p), Some(t)) = (&n.pitch, n.tab.as_ref().filter(|t| t.string >= 1.0)) else { return err("tab.unreachable") };
            let to = t.string + delta;
            let Some(f) = fret_of(&inst, to, midi_of_pitch(p) + tr) else { return err("tab.noString") };
            let taken = ch.notes.iter().enumerate().any(|(k, o)| k != i && o.tab.as_ref().is_some_and(|x| x.string == to));
            if taken {
                return err("tab.stringTaken");
            }
            let t = l.chord_mut(doc).notes[i].tab.as_mut().expect("上面查过");
            t.string = to;
            t.fret = f;
            t.explicit = Some(true);
        }
    }
    ModelEdit::Select(ids_of(doc, &locs))
}

/// 同声部下一个和弦（跨小节），休止也算（遇到休止就不配终点）
fn next_in_voice(doc: &ScoreDoc, l: &ChordLoc) -> Option<ChordLoc> {
    let voice = l.chord(doc).voice;
    let part = l.part(doc);
    for (mi, m) in part.measures.iter().enumerate().skip(l.mi) {
        let from = if mi == l.mi { l.index + 1 } else { 0 };
        for (index, e) in m.elements.iter().enumerate().skip(from) {
            if let Element::Chord(c) = e {
                if c.voice == voice && c.grace.is_none() {
                    return (c.rest.is_none() && !c.notes.is_empty()).then_some(ChordLoc { si: l.si, pi: l.pi, mi, index });
                }
            }
        }
    }
    None
}

fn has_tech(n: &Note, kind: &TechKind, span: Option<SpanType>) -> bool {
    n.tab.as_ref().is_some_and(|t| t.techniques.iter().flatten().any(|x| &x.kind == kind && (span.is_none() || x.span == span)))
}

/// 去掉音上的这种技巧（`span` 给了只去那一头）
fn drop_tech(n: &mut Note, kind: &TechKind, span: Option<SpanType>) {
    let Some(t) = n.tab.as_mut() else { return };
    if let Some(list) = t.techniques.as_mut() {
        list.retain(|x| !(&x.kind == kind && (span.is_none() || x.span == span)));
        if list.is_empty() {
            t.techniques = None;
        }
    }
}

fn add_tech(n: &mut Note, x: Technique) {
    if let Some(t) = n.tab.as_mut() {
        t.techniques.get_or_insert_with(Vec::new).push(x);
    }
}

/// 一种技巧的新记号（两音之间的记起点）
fn new_tech(kind: &TechKind) -> Technique {
    let mut x = Technique::of(kind.clone());
    match kind {
        TechKind::Slide => {
            x.span = Some(SpanType::Start);
            x.slide = Some(SlideKind::Shift);
        }
        TechKind::HammerOn | TechKind::PullOff => x.span = Some(SpanType::Start),
        TechKind::Bend => x.value = Some(2.0),
        _ => {}
    }
    x
}

/// 终点落在下一和弦的哪个音：同弦的，没有取同位置（超出取最后一个）
fn stop_note(next: &Chord, string: f64, i: usize) -> usize {
    next.notes.iter().position(|n| n.tab.as_ref().is_some_and(|t| t.string == string)).unwrap_or(i.min(next.notes.len() - 1))
}

/// 开关一种技巧（选中的音全有才算有）
pub fn toggle_technique(doc: &mut ScoreDoc, ids: &[ElementId], kind: &str, index: Option<usize>) -> ModelEdit {
    let Some(kind) = TechKind::known(kind).filter(|k| MENU_TECHNIQUES.contains(&k.as_str())) else { return err("tab.badTechnique") };
    let locs = chords_of(doc, ids);
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    let two = spans_two(&kind);
    let start = two.then_some(SpanType::Start);
    // 两音之间的技巧选了几个音：连的是选中的这几个，最后一个不往外连（同 `toggleLegato`）
    let work = if two && locs.len() > 1 { &locs[..locs.len() - 1] } else { &locs[..] };
    let mut picks: Vec<(ChordLoc, Vec<usize>)> = vec![];
    for l in work {
        if let Err(e) = stringed(doc, l) {
            return e;
        }
        ensure_tabs(doc, l);
        let Some(which) = targets(l.chord(doc), index, true) else { return err("tab.pickNote") };
        let which: Vec<usize> = which.into_iter().filter(|&i| l.chord(doc).notes[i].tab.is_some()).collect();
        if which.is_empty() {
            return err("tab.unreachable");
        }
        picks.push((*l, which));
    }
    let on = picks.iter().all(|(l, which)| which.iter().all(|&i| has_tech(&l.chord(doc).notes[i], &kind, start.clone())));
    for (l, which) in &picks {
        let next = if two { next_in_voice(doc, l) } else { None };
        if let Some(nl) = next {
            ensure_tabs(doc, &nl);
        }
        for &i in which {
            let string = l.chord(doc).notes[i].tab.as_ref().map_or(0.0, |t| t.string);
            if on {
                let n = &mut l.chord_mut(doc).notes[i];
                drop_tech(n, &kind, start.clone());
                // 闷音在 ABC / 123 里就是 x 符头（读回时补上技巧），不一起去掉的话写出来还是它
                if kind == TechKind::Dead && n.notehead.as_deref() == Some("x") {
                    n.notehead = None;
                }
            } else if !has_tech(&l.chord(doc).notes[i], &kind, start.clone()) {
                add_tech(&mut l.chord_mut(doc).notes[i], new_tech(&kind));
            }
            let Some(nl) = next else { continue };
            let k = stop_note(nl.chord(doc), string, i);
            let stop = &mut nl.chord_mut(doc).notes[k];
            drop_tech(stop, &kind, Some(SpanType::Stop));
            if !on {
                let mut x = new_tech(&kind);
                x.span = Some(SpanType::Stop);
                add_tech(stop, x);
            }
        }
    }
    ModelEdit::Select(ids_of(doc, &locs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::locate;

    struct NoHooks;
    impl EditHooks for NoHooks {}

    /// 吉他声部一小节：E4（1 弦空弦）、G3、A3、一个两音和弦 E4 C4；回文档与四个和弦的 id
    fn doc() -> (ScoreDoc, Vec<ElementId>) {
        let d = crate::formats::abc::parse::parse_abc("X:1\nM:4/4\nL:1/4\nK:C\nV:1 clef=treble-8 tab=guitar\nE G, A, [EC] |]\n");
        let ids = d.songs[0].parts[0].measures[0].elements.iter().filter_map(|e| e.as_chord()).map(|c| c.id).collect();
        (d, ids)
    }

    fn note(d: &ScoreDoc, id: ElementId, i: usize) -> Note {
        let l = locate(d, id).unwrap();
        l.chord(d).notes[i].clone()
    }

    #[test]
    fn fret_changes_pitch_on_same_string() {
        let (mut d, id) = doc();
        assert!(matches!(set_fret(&mut d, &[id[0]], 3.0, None, &mut NoHooks), ModelEdit::Select(_)));
        let n = note(&d, id[0], 0);
        let t = n.tab.unwrap();
        assert_eq!((t.string, t.fret, t.explicit), (1.0, 3.0, Some(true)));
        assert_eq!(midi_of_pitch(n.pitch.as_ref().unwrap()), 67.0);
        // 和弦没点选音：要先点一个
        assert!(matches!(set_fret(&mut d, &[id[3]], 1.0, None, &mut NoHooks), ModelEdit::Error(_)));
        assert!(matches!(set_fret(&mut d, &[id[3]], 3.0, Some(0), &mut NoHooks), ModelEdit::Select(_)));
        let low = (0..2).map(|i| note(&d, id[3], i)).find(|n| n.tab.as_ref().unwrap().explicit == Some(true)).unwrap();
        // C4 自动指法在 2 弦 1 品，改成 3 品 = D4
        assert_eq!(midi_of_pitch(low.pitch.as_ref().unwrap()), 62.0);
    }

    #[test]
    fn string_shift_keeps_pitch() {
        let (mut d, id) = doc();
        // E4 在 1 弦空弦 → 2 弦 5 品 → 3 弦 9 品
        assert!(matches!(shift_string(&mut d, &[id[0]], 1.0, None), ModelEdit::Select(_)));
        let t = note(&d, id[0], 0).tab.unwrap();
        assert_eq!((t.string, t.fret), (2.0, 5.0));
        shift_string(&mut d, &[id[0]], 1.0, None);
        assert_eq!(note(&d, id[0], 0).tab.unwrap().fret, 9.0);
        // 1 弦往上没有弦了
        let (mut d, id) = doc();
        assert!(matches!(shift_string(&mut d, &[id[0]], -1.0, None), ModelEdit::Error(_)));
        assert_eq!(midi_of_pitch(note(&d, id[0], 0).pitch.as_ref().unwrap()), 64.0);
    }

    #[test]
    fn hammer_on_pairs_next_note() {
        let (mut d, id) = doc();
        toggle_technique(&mut d, &[id[1]], "hammer-on", None);
        assert!(has_tech(&note(&d, id[1], 0), &TechKind::HammerOn, Some(SpanType::Start)));
        assert!(has_tech(&note(&d, id[2], 0), &TechKind::HammerOn, Some(SpanType::Stop)));
        toggle_technique(&mut d, &[id[1]], "hammer-on", None);
        assert!(!has_tech(&note(&d, id[1], 0), &TechKind::HammerOn, None));
        assert!(!has_tech(&note(&d, id[2], 0), &TechKind::HammerOn, None));
        toggle_technique(&mut d, &[id[3]], "palm-mute", None);
        assert!(has_tech(&note(&d, id[3], 0), &TechKind::PalmMute, None) && has_tech(&note(&d, id[3], 1), &TechKind::PalmMute, None));
    }

    /// 闷音写成 x 符头，读回来再点一次要去得掉
    #[test]
    fn dead_note_toggles_off_after_round_trip() {
        let (mut d, id) = doc();
        toggle_technique(&mut d, &[id[1]], "dead", None);
        let text = crate::formats::abc::emit::emit_abc(&d);
        assert!(text.contains("!head-x!"), "{text}");
        let mut d = crate::formats::abc::parse::parse_abc(&text);
        let id = d.songs[0].parts[0].measures[0].elements.iter().filter_map(|e| e.as_chord()).nth(1).unwrap().id;
        toggle_technique(&mut d, &[id], "dead", None);
        let text = crate::formats::abc::emit::emit_abc(&d);
        assert!(!text.contains("head-x"), "{text}");
    }

    #[test]
    fn panel_presets_refinger() {
        use crate::parts::{set_part_props, tab_preset_of, PartProps};
        let (mut d, id) = doc();
        assert_eq!(tab_preset_of(&d.songs[0].parts[0]), "guitar");
        set_part_props(&mut d.songs[0], 0, &PartProps { tab_preset: Some("dropD".into()), capo: Some(2.0), ..Default::default() });
        let part = &d.songs[0].parts[0];
        assert_eq!(tab_preset_of(part), "dropD");
        assert_eq!(part.strings.as_ref().unwrap().capo, Some(2.0));
        // 夹 2 品后 1 弦空弦是 F#4，E4 只能换到 2 弦（B3 + 2 = C#4，第 3 品）
        let t = note(&d, id[0], 0).tab.unwrap();
        assert_eq!((t.string, t.fret), (2.0, 3.0));
        set_part_props(&mut d.songs[0], 0, &PartProps { tab_preset: Some("none".into()), ..Default::default() });
        assert!(d.songs[0].parts[0].strings.is_none() && note(&d, id[0], 0).tab.is_none());
    }
}
