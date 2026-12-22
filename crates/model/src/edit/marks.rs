//! 记号：圆滑线、延音线、奏法装饰、歌词、和弦名、文字指示、松叶、八度记号的增删与挪动。
use super::*;

/// 圆滑线：首尾两个音之间加一条；已有同样起止的就去掉。
pub fn toggle_slur(doc: &mut ScoreDoc, first_id: ElementId, last_id: ElementId) -> ModelEdit {
    if first_id == last_id {
        return err("ve.slurTwo");
    }
    let (Some(a), Some(b)) = (locate(doc, first_id), locate(doc, last_id)) else { return err("me.selectToSlur") };
    if a.pi != b.pi {
        return err("me.slurCrossPart");
    }
    let song = &mut doc.songs[a.si];
    match song.marks.iter().position(|m| m.kind == MarkType::Slur && m.start == first_id && m.end == last_id) {
        Some(i) => {
            song.marks.remove(i);
        }
        None => {
            // number 取与它重叠的弧都没用的最小号
            let used: Vec<f64> = song.marks.iter().filter(|m| m.kind == MarkType::Slur).map(|m| m.number.unwrap_or(1.0)).collect();
            let mut number = 1.0;
            while used.contains(&number) {
                number += 1.0;
            }
            let mut mk = Mark::new(MarkType::Slur, first_id, last_id);
            mk.number = Some(number);
            song.marks.push(mk);
        }
    }
    ModelEdit::Select(vec![a.chord(doc).id, b.chord(doc).id])
}

/// 同一声线里 `loc` 之后的下一个和弦（可跨小节）。
pub(super) fn next_in_voice(doc: &ScoreDoc, loc: &ChordLoc) -> Option<ChordLoc> {
    let part = loc.part(doc);
    let voice = loc.chord(doc).voice;
    for (mi, m) in part.measures.iter().enumerate().skip(loc.mi) {
        let els = &m.elements;
        let from = if mi == loc.mi { loc.index + 1 } else { 0 };
        for (i, e) in els.iter().enumerate().skip(from) {
            if let Element::Chord(c) = e {
                if c.voice == voice && c.grace.is_none() {
                    return Some(ChordLoc { si: loc.si, pi: loc.pi, mi, index: i });
                }
            }
        }
    }
    None
}

/// 延音线：连到同一声线的下一个音（音高要相同）；已连着就去掉。
pub fn toggle_tie(doc: &mut ScoreDoc, id: ElementId) -> ModelEdit {
    let Some(l) = locate(doc, id) else { return err("ve.selectNote") };
    let c = l.chord(doc);
    if c.rest.is_some() || c.notes.is_empty() {
        return err("ve.selectNote");
    }
    let nxt = next_in_voice(doc, &l);
    let same = |x: &Chord| {
        x.notes.len() == c.notes.len()
            && x.notes.iter().enumerate().all(|(i, n)| match (&n.pitch, c.notes.get(i).and_then(|m| m.pitch.as_ref())) {
                (Some(p), Some(q)) => midi_of_pitch(p) == midi_of_pitch(q),
                _ => false,
            })
    };
    let Some(nl) = nxt.filter(|n| same(n.chord(doc))) else { return err("me.tieSamePitch") };
    let on = c.notes.iter().all(|n| n.tie.as_ref().is_some_and(|t| t.start == Some(true)));
    let (cid, nid) = (c.id, nl.chord(doc).id);
    let count = c.notes.len();
    doc.songs[l.si].marks.retain(|m| !(m.kind == MarkType::Tied && m.start == cid && m.end == nid));
    for i in 0..count {
        if on {
            if let Some(t) = &mut l.chord_mut(doc).notes[i].tie {
                t.start = None;
            }
            if let Some(t) = &mut nl.chord_mut(doc).notes[i].tie {
                t.stop = None;
            }
        } else {
            l.chord_mut(doc).notes[i].tie.get_or_insert_with(Tie::default).start = Some(true);
            nl.chord_mut(doc).notes[i].tie.get_or_insert_with(Tie::default).stop = Some(true);
            let mut mk = Mark::new(MarkType::Tied, cid, nid);
            mk.number = Some(1.0);
            if i != 0 {
                mk.start_note = Some(i as f64);
                mk.end_note = Some(i as f64);
            }
            doc.songs[l.si].marks.push(mk);
        }
    }
    ModelEdit::Select(vec![cid])
}

pub const ARTICULATIONS: [&str; 7] = ["accent", "staccato", "tenuto", "strong-accent", "staccatissimo", "detached-legato", "breath-mark"];
pub const ORNAMENTS: [&str; 5] = ["trill-mark", "mordent", "inverted-mordent", "turn", "inverted-turn"];

pub(super) fn has_deco(c: &Chord, kind: &str) -> bool {
    let n = c.notations.as_ref();
    let fermata = n.and_then(|n| n.fermata) == Some(true);
    let inverted = n.and_then(|n| n.fermata_inverted) == Some(true);
    match kind {
        "fermata" => fermata && !inverted,
        "fermata-inverted" => fermata && inverted,
        _ if ARTICULATIONS.contains(&kind) => n.and_then(|n| n.articulations.as_ref()).is_some_and(|a| a.iter().any(|x| x == kind)),
        _ => n.and_then(|n| n.ornaments.as_ref()).is_some_and(|a| a.iter().any(|x| x == kind)),
    }
}

pub(super) fn notations_empty(n: &Notations) -> bool {
    n.articulations.is_none()
        && n.artic_placement.is_none()
        && n.ornaments.is_none()
        && n.tremolo.is_none()
        && n.tremolo_pos.is_none()
        && n.tremolo_start.is_none()
        && n.tremolo_stop.is_none()
        && n.technical.is_none()
        && n.fermata.is_none()
        && n.fermata_inverted.is_none()
        && n.arpeggiate.is_none()
        && n.glissando.is_none()
}

/// 音符记号：有就去掉，没有就加上（选中几个音时，全都有才算有）。
pub fn toggle_deco(doc: &mut ScoreDoc, ids: &[ElementId], kind: &str) -> ModelEdit {
    let locs = chords_of(doc, ids);
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    let on = locs.iter().all(|l| has_deco(l.chord(doc), kind));
    for l in &locs {
        let c = l.chord_mut(doc);
        let mut n = c.notations.clone().unwrap_or_default();
        if kind == "fermata" || kind == "fermata-inverted" {
            n.fermata = None;
            n.fermata_inverted = None;
            if !on {
                n.fermata = Some(true);
                if kind == "fermata-inverted" {
                    n.fermata_inverted = Some(true);
                }
            }
        } else {
            let field = if ARTICULATIONS.contains(&kind) { &mut n.articulations } else { &mut n.ornaments };
            let mut list: Vec<String> = field.take().unwrap_or_default().into_iter().filter(|a| a != kind).collect();
            if !on {
                list.push(kind.to_owned());
            }
            *field = if list.is_empty() { None } else { Some(list) };
        }
        c.notations = if notations_empty(&n) { None } else { Some(n) };
    }
    ModelEdit::Select(ids_of(doc, &locs))
}

// ───────────────────────── 歌词 ─────────────────────────

/// 同声部同声线、`l` 之前最近的一个和弦（找连字符的前一半）。
pub(super) fn prev_in_voice(doc: &ScoreDoc, l: &ChordLoc) -> Option<ChordLoc> {
    let part = l.part(doc);
    let voice = l.chord(doc).voice;
    for mi in (0..=l.mi).rev() {
        let els = &part.measures[mi].elements;
        let to = if mi == l.mi { l.index } else { els.len() };
        for i in (0..to).rev() {
            if let Element::Chord(c) = &els[i] {
                if c.voice == voice && c.grace.is_none() {
                    return Some(ChordLoc { si: l.si, pi: l.pi, mi, index: i });
                }
            }
        }
    }
    None
}

pub(super) fn hyphen_after(ly: Option<&Lyric>) -> bool {
    matches!(ly.and_then(|x| x.syllabic.as_ref()), Some(Syllabic::Begin) | Some(Syllabic::Middle))
}

/// 前面那个字接不接连字符变了：这个字的 syllabic 跟着改（自己后面接不接不变）
pub(super) fn relink_syllabic(ly: Option<&mut Lyric>, joined_before: bool) {
    let Some(ly) = ly else { return };
    let hy = hyphen_after(Some(ly));
    ly.syllabic = Some(match (joined_before, hy) {
        (true, true) => Syllabic::Middle,
        (true, false) => Syllabic::End,
        (false, true) => Syllabic::Begin,
        (false, false) => Syllabic::Single,
    });
}

pub(super) fn verse_lyric(doc: &mut ScoreDoc, l: Option<ChordLoc>, verse: f64) -> Option<&mut Lyric> {
    l?.chord_mut(doc).lyrics.as_mut()?.iter_mut().find(|x| x.number == verse)
}

/// 歌词录入：和弦 `id` 第 `verse` 段的字写成 `text`（空串 = 去掉这一段的字）。`hyphen` = 后面接连字符；`extend` = 一字多音的续线。
pub fn set_lyric(doc: &mut ScoreDoc, id: ElementId, verse: f64, text: &str, hyphen: bool, extend: bool) -> ModelEdit {
    let Some(l) = locate(doc, id) else { return err("me.noNote") };
    let rest: Vec<Lyric> = l.chord(doc).lyrics.iter().flatten().filter(|x| x.number != verse).cloned().collect();
    let prev = prev_in_voice(doc, &l);
    let next = next_in_voice(doc, &l);
    let cid = l.chord(doc).id;
    if text.is_empty() {
        l.chord_mut(doc).lyrics = if rest.is_empty() { None } else { Some(rest) };
        // 字去掉了：前一个字不再连到这儿、后一个字也不再接着这个字
        if let Some(p) = verse_lyric(doc, prev, verse) {
            if hyphen_after(Some(p)) {
                p.syllabic = Some(if p.syllabic == Some(Syllabic::Middle) { Syllabic::End } else { Syllabic::Single });
            }
        }
        relink_syllabic(verse_lyric(doc, next, verse), false);
        return ModelEdit::Select(vec![cid]);
    }
    let joined = hyphen_after(verse_lyric(doc, prev, verse).map(|x| &*x));
    relink_syllabic(verse_lyric(doc, next, verse), hyphen);
    let old = l.chord(doc).lyrics.iter().flatten().find(|x| x.number == verse).cloned();
    // `{ ...old, number, text, syllabic }`：新对象
    let mut ly = old.unwrap_or_default();
    ly.oid = Oid::NONE;
    ly.number = verse;
    ly.text = text.to_owned();
    ly.syllabic = Some(match (joined, hyphen) {
        (true, true) => Syllabic::Middle,
        (true, false) => Syllabic::End,
        (false, true) => Syllabic::Begin,
        (false, false) => Syllabic::Single,
    });
    ly.extend = if extend { Some(true) } else { None };
    ly.extend_type = None;
    let mut all = rest;
    all.push(ly);
    js::sort_by(&mut all, |a, b| a.number - b.number);
    l.chord_mut(doc).lyrics = Some(all);
    ModelEdit::Select(vec![cid])
}

/// 和弦名录入：和弦 `id` 的和弦名写成 `text`（空串 = 去掉）。只记原文，结构由写出端按文字解析。
pub fn set_harmony(doc: &mut ScoreDoc, id: ElementId, text: &str) -> ModelEdit {
    let Some(l) = locate(doc, id) else { return err("me.noNote") };
    let c = l.chord_mut(doc);
    // 改的是贴着音符的主和弦：双排的上排留着（`G(Em)` 这种同排括号照新原文重拆）；清空主和弦时只有上排的留成空串
    let upper = c.harmony.as_ref().and_then(|h| crate::harmony::upper_row(h)).cloned();
    c.harmony = match (text.is_empty(), upper) {
        (true, None) => None,
        (true, Some(u)) => Some(Harmony { alt: Some(Box::new(u)), ..crate::harmony::text_harmony("") }),
        (false, Some(u)) => Some(Harmony { alt: Some(Box::new(u)), ..crate::harmony::text_harmony(text) }),
        (false, None) => Some(crate::harmony::text_harmony(text)),
    };
    ModelEdit::Select(vec![c.id])
}

/// 文字 / 力度录入：和弦 `id` 前面挂一条 `<direction>`（文字在上方、力度在下方）；`text` 空串 = 去掉。
pub fn set_direction_text(doc: &mut ScoreDoc, id: ElementId, kind: &str, text: &str) -> ModelEdit {
    let Some(l) = locate(doc, id) else { return err("me.noNote") };
    let (voice, staff, cid) = {
        let c = l.chord(doc);
        (c.voice, c.staff, c.id)
    };
    let idx = l.index as f64;
    let m = l.measure_mut(doc);
    let mut rest: Vec<Direction> = m
        .directions
        .take()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| !(d.kind == kind && d.after_elements.unwrap_or(0.0) == idx && d.voice.is_none_or(|v| v == voice)))
        .collect();
    if !text.is_empty() {
        let mut d = Direction::of(kind);
        d.text = Some(text.into());
        d.after_elements = Some(idx);
        d.placement = Some(if kind == "dynamics" { Placement::Below } else { Placement::Above });
        d.voice = Some(voice);
        d.staff = Some(staff);
        rest.push(d);
    }
    m.directions = if rest.is_empty() { None } else { Some(rest) };
    ModelEdit::Select(vec![cid])
}

/// 和弦 `id` 前面那条文字 / 力度现在的值。
pub fn direction_text_of(doc: &ScoreDoc, id: ElementId, kind: &str) -> String {
    let Some(l) = locate(doc, id) else { return String::new() };
    let idx = l.index as f64;
    l.measure(doc)
        .directions
        .iter()
        .flatten()
        .find(|x| x.kind == kind && x.after_elements.unwrap_or(0.0) == idx)
        .and_then(|d| d.text.clone())
        .unwrap_or_default()
}

/// 同一声部同一声线里 `l` 前 / 后第 |`delta`| 个和弦（可跨小节；`skip` 放过的不算，如休止、倚音）。
pub(super) fn step_in_voice(doc: &ScoreDoc, l: &ChordLoc, delta: f64, skip: impl Fn(&Chord) -> bool) -> Option<ChordLoc> {
    let part = l.part(doc);
    let voice = l.chord(doc).voice;
    let dir: isize = if delta > 0.0 { 1 } else { -1 };
    let mut cur = *l;
    let mut n = delta.abs();
    while n > 0.0 {
        let mut mi = cur.mi as isize;
        let mut i = cur.index as isize + dir;
        let found;
        loop {
            let m = &part.measures[mi as usize];
            if i < 0 || i >= m.elements.len() as isize {
                mi += dir;
                if mi < 0 || mi as usize >= part.measures.len() {
                    return None;
                }
                i = if dir > 0 { 0 } else { part.measures[mi as usize].elements.len() as isize - 1 };
                continue;
            }
            if let Element::Chord(e) = &m.elements[i as usize] {
                if e.voice == voice && !skip(e) {
                    found = ChordLoc { si: l.si, pi: l.pi, mi: mi as usize, index: i as usize };
                    break;
                }
            }
            i += dir;
        }
        cur = found;
        n -= 1.0;
    }
    Some(cur)
}

/// 先后：同一声部里谁在前（小节、小节内下标）。
pub(super) fn loc_before(a: &ChordLoc, b: &ChordLoc) -> bool {
    a.mi < b.mi || (a.mi == b.mi && a.index < b.index)
}

/// 选中的记号挪了之后要选回它：挂在哪个和弦上、是什么。
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum MovedMark {
    Mark {
        mark_on: ElementId,
        kind: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        dir_type: Option<String>,
    },
    Lyric {
        lyric_of: ElementId,
        verse: f64,
    },
}

/// 连线一端挪一个音：`which` 哪一端（start / end / both）、`delta` 往后 +1 / 往前 −1。挪到的音不能越过另一端；延音线不挪。
pub fn move_mark_end(doc: &mut ScoreDoc, kind: &MarkType, start_id: ElementId, end_id: ElementId, which: &str, delta: f64) -> ModelEdit {
    let (Some(a), Some(b)) = (locate(doc, start_id), locate(doc, end_id)) else { return err("me.noNote") };
    let Some(mk) = doc.songs[a.si].marks.iter().position(|m| m.kind == *kind && m.start == start_id && m.end == end_id) else { return err("me.noMark") };
    if *kind == MarkType::Tied {
        return err("me.tieNoMove");
    }
    let skip = |c: &Chord| c.grace.is_some() || c.rest.is_some();
    let (mut na, mut nb) = (a, b);
    if which != "end" {
        let Some(x) = step_in_voice(doc, &a, delta, skip) else { return err("me.noNeighbour") };
        na = x;
    }
    if which != "start" {
        let Some(x) = step_in_voice(doc, &b, delta, skip) else { return err("me.noNeighbour") };
        nb = x;
    }
    if !loc_before(&na, &nb) {
        return err("me.markCollapse");
    }
    let (ia, ib) = (na.chord(doc).id, nb.chord(doc).id);
    let m = &mut doc.songs[a.si].marks[mk];
    m.start = ia;
    m.end = ib;
    m.start_note = None;
    m.end_note = None;
    ModelEdit::Moved { select: vec![ia, ib], moved: MovedMark::Mark { mark_on: ia, kind: "slur".into(), dir_type: None } }
}

/// 小节里第 `i` 个元素之前、按写出端的游标（文档序）缺省落在哪一刻。
pub(super) fn default_onset_before(m: &Measure, i: f64) -> f64 {
    let mut cursor = 0.0;
    for (k, el) in m.elements.iter().enumerate() {
        if (k as f64) >= i {
            break;
        }
        let start = el.onset().unwrap_or(cursor);
        cursor = start
            + match el {
                Element::Chord(c) => {
                    if c.grace.is_some() {
                        0.0
                    } else {
                        c.duration.divisions
                    }
                }
                Element::Space(s) => s.duration.as_ref().map_or(0.0, |d| d.divisions),
            };
    }
    cursor
}

/// 一条 `<direction>` 的位置：第几首、第几声部、第几小节、`directions` 里第几条。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DirRef {
    pub si: usize,
    pub pi: usize,
    pub mi: usize,
    pub index: usize,
}

impl DirRef {
    fn dir<'a>(&self, doc: &'a ScoreDoc) -> Option<&'a Direction> {
        doc.songs.get(self.si)?.parts.get(self.pi)?.measures.get(self.mi)?.directions.as_ref()?.get(self.index)
    }
}

pub(super) struct DirAnchor {
    loc: ChordLoc,
    at_end: bool,
}

/// 这条记号挂在哪个音前；`at_end`：挂在小节里最后一个（同声线）和弦**之后**，`loc` 借那最后一个和弦。
pub(super) fn dir_anchor(doc: &ScoreDoc, r: &DirRef) -> Option<DirAnchor> {
    let dir = r.dir(doc)?;
    let m = &doc.songs[r.si].parts[r.pi].measures[r.mi];
    let len = m.elements.len() as f64;
    let ae = dir.after_elements.unwrap_or(0.0);
    let k = js::min(ae, len - 1.0);
    let loc = |i: usize| ChordLoc { si: r.si, pi: r.pi, mi: r.mi, index: i };
    let fits = |e: &Element| matches!(e, Element::Chord(c) if dir.voice.is_none_or(|v| c.voice == v));
    // 带显式时刻的（`<backup>` / `<forward>` 后插进来的，元素下标与时刻对不上）：挂在这个时刻上或其后的第一个音
    if let Some(on) = dir.onset {
        let os = onsets(m);
        for (i, e) in m.elements.iter().enumerate() {
            if fits(e) && os.get(&i).copied().unwrap_or(0.0) >= on - 1e-9 {
                return Some(DirAnchor { loc: loc(i), at_end: false });
            }
        }
    }
    let start = if k > 0.0 { k.ceil() as usize } else { 0 };
    for (i, e) in m.elements.iter().enumerate().skip(start) {
        if (i as f64) < k {
            continue;
        }
        if fits(e) {
            return Some(DirAnchor { loc: loc(i), at_end: ae > i as f64 });
        }
    }
    for i in (0..m.elements.len()).rev() {
        if fits(&m.elements[i]) {
            return Some(DirAnchor { loc: loc(i), at_end: true });
        }
    }
    for i in (0..m.elements.len()).rev() {
        if matches!(m.elements[i], Element::Chord(_)) {
            return Some(DirAnchor { loc: loc(i), at_end: true });
        }
    }
    None
}

/// 挂点在声部里的先后：挂在第 `index` 个元素前为 `index`，挂在它之后（小节末）再加半格。
pub(super) fn dir_pos(loc: &ChordLoc, at_end: bool) -> f64 {
    loc.mi as f64 * 1e6 + loc.index as f64 + if at_end { 0.5 } else { 0.0 }
}

/// 把 `from` 那条 `<direction>` 挂到 `to` 那个和弦前（可换小节）。返回它挪到的位置。
pub(super) fn place_direction(doc: &mut ScoreDoc, from: DirRef, to: &ChordLoc) -> DirRef {
    let fm = &mut doc.songs[from.si].parts[from.pi].measures[from.mi];
    let mut dirs = fm.directions.take().unwrap_or_default();
    let mut dir = dirs.remove(from.index);
    fm.directions = if dirs.is_empty() { None } else { Some(dirs) };
    dir.after_elements = Some(to.index as f64);
    dir.offset = None;
    let tm = to.measure(doc);
    let want = onsets(tm).get(&to.index).copied().unwrap_or(0.0);
    dir.onset = if want == default_onset_before(tm, to.index as f64) { None } else { Some(want) };
    let list = to.measure_mut(doc).directions.get_or_insert_with(Vec::new);
    list.push(dir);
    DirRef { si: to.si, pi: to.pi, mi: to.mi, index: list.len() - 1 }
}

/// 力度、表情文字、速度、渐强渐弱的一端挪一个音：`delta` +1 往后、−1 往前，`by_measure` 时挪到前 / 后一小节的同一拍。
/// `pair` 给了就两条一起挪（整条挪）；只挪一端时与另一端（`guard`）比，不能越过。
pub fn move_direction(doc: &mut ScoreDoc, r: DirRef, delta: f64, by_measure: bool, pair: Option<DirRef>, guard: Option<DirRef>) -> ModelEdit {
    let refs: Vec<DirRef> = std::iter::once(r).chain(pair).collect();
    let anchors: Vec<Option<DirAnchor>> = refs.iter().map(|x| dir_anchor(doc, x)).collect();
    if anchors.iter().any(|x| x.is_none()) {
        return err("me.noMark");
    }
    let anchors: Vec<DirAnchor> = anchors.into_iter().flatten().collect();
    let mut targets: Vec<ChordLoc> = vec![];
    for an in &anchors {
        let to = if by_measure {
            let mi = an.loc.mi as f64 + delta;
            let part = an.loc.part(doc);
            let Some(m) = js::index(mi).and_then(|i| part.measures.get(i)) else { return err("me.noNeighbour") };
            let mi = mi as usize;
            let want = onsets(an.loc.measure(doc)).get(&an.loc.index).copied().unwrap_or(0.0);
            let voice = an.loc.chord(doc).voice;
            let os = onsets(m);
            let mut best = None;
            let mut bd = f64::INFINITY;
            for (i, e) in m.elements.iter().enumerate() {
                let Element::Chord(c) = e else { continue };
                if c.grace.is_some() || c.voice != voice {
                    continue;
                }
                let d = (os.get(&i).copied().unwrap_or(0.0) - want).abs();
                if d < bd {
                    bd = d;
                    best = Some(ChordLoc { mi, index: i, ..an.loc });
                }
            }
            best
        } else {
            // 挂在最后一个音之后的（小节末）：往后挪是挂到后面第 delta 个音前，往前挪一格是挂到最后那个音前
            let steps = if an.at_end && delta <= 0.0 { delta + 1.0 } else { delta };
            if steps == 0.0 {
                Some(an.loc)
            } else {
                step_in_voice(doc, &an.loc, steps, |c| c.grace.is_some())
            }
        };
        let Some(to) = to else { return err("me.noNeighbour") };
        targets.push(to);
    }
    if pair.is_some() && !loc_before(&targets[0], &targets[1]) && targets[0] != targets[1] {
        return err("me.markCollapse");
    }
    if let Some(g) = guard {
        let is_start = r.dir(doc).and_then(|d| d.span_type.as_ref()) == Some(&SpanType::Start);
        if let Some(other) = dir_anchor(doc, &g) {
            let mine = dir_pos(&targets[0], false);
            let theirs = dir_pos(&other.loc, other.at_end);
            if if is_start { mine >= theirs } else { mine <= theirs } {
                return err("me.markCollapse");
            }
        }
    }
    let dir_type = r.dir(doc).map(|d| d.kind.clone()).unwrap_or_default();
    // 依次挪；前一条从同一小节摘走时，后一条的下标跟着前移
    let mut pending = refs.clone();
    for k in 0..pending.len() {
        let from = pending[k];
        place_direction(doc, from, &targets[k]);
        for p in pending.iter_mut().skip(k + 1) {
            if (p.si, p.pi, p.mi) == (from.si, from.pi, from.mi) && p.index > from.index {
                p.index -= 1;
            }
        }
    }
    let id = targets[0].chord(doc).id;
    ModelEdit::Moved { select: vec![id], moved: MovedMark::Mark { mark_on: id, kind: "dir".into(), dir_type: Some(dir_type) } }
}

/// 和弦名挪一个音（同声线，休止也能挂）；那个音已有和弦名就拒绝。
pub fn move_harmony(doc: &mut ScoreDoc, id: ElementId, delta: f64) -> ModelEdit {
    let Some(l) = locate(doc, id).filter(|l| l.chord(doc).harmony.is_some()) else { return err("me.noMark") };
    let Some(to) = step_in_voice(doc, &l, delta, |c| c.grace.is_some()) else { return err("me.noNeighbour") };
    if to.chord(doc).harmony.is_some() {
        return err("me.harmonyTaken");
    }
    let mut h = l.chord_mut(doc).harmony.take();
    if let Some(h) = &mut h {
        h.onset = None;
        h.offset = None;
    }
    let t = to.chord_mut(doc);
    t.harmony = h;
    let tid = t.id;
    ModelEdit::Moved { select: vec![tid], moved: MovedMark::Mark { mark_on: tid, kind: "harmony".into(), dir_type: None } }
}

/// 歌词挪格：`delta` +1 = 在这个字前空出一格，这个字连同后面紧接着的字各往后挪一个音，挪到本段第一个空着的音为止；
/// −1 = 前一个音空着时，这个字连同后面紧接着的字各往前挪一格。`count`：只挪从这个字起的几个字。
pub fn shift_lyrics(doc: &mut ScoreDoc, id: ElementId, verse: f64, delta: f64, count: Option<f64>) -> ModelEdit {
    let mut at = id;
    let mut last = err("me.noLyric");
    let mut n = delta.abs();
    while n > 0.0 {
        last = shift_lyrics_once(doc, at, verse, if delta > 0.0 { 1.0 } else { -1.0 }, count);
        match &last {
            ModelEdit::Error(_) => return last,
            ModelEdit::Moved { moved: MovedMark::Lyric { lyric_of, .. }, .. } => at = *lyric_of,
            _ => {}
        }
        n -= 1.0;
    }
    last
}

pub(super) fn shift_lyrics_once(doc: &mut ScoreDoc, id: ElementId, verse: f64, delta: f64, count: Option<f64>) -> ModelEdit {
    let Some(l) = locate(doc, id) else { return err("me.noNote") };
    let voice = l.chord(doc).voice;
    let mut seq: Vec<ChordLoc> = vec![];
    for (mi, m) in l.part(doc).measures.iter().enumerate() {
        for (i, e) in m.elements.iter().enumerate() {
            let Element::Chord(c) = e else { continue };
            if c.voice != voice || c.grace.is_some() {
                continue;
            }
            let anchor = c.lyric_anchor.unwrap_or(c.rest.is_none() || c.lyrics.as_ref().is_some_and(|x| !x.is_empty()));
            if anchor {
                seq.push(ChordLoc { si: l.si, pi: l.pi, mi, index: i });
            }
        }
    }
    let has = |doc: &ScoreDoc, c: Option<&ChordLoc>| c.is_some_and(|c| c.chord(doc).lyrics.iter().flatten().any(|x| x.number == verse));
    let Some(k) = seq.iter().position(|x| *x == l) else { return err("me.noLyric") };
    if !has(doc, Some(&l)) {
        return err("me.noLyric");
    }
    let take = |doc: &mut ScoreDoc, c: &ChordLoc| -> Lyric {
        let ch = c.chord_mut(doc);
        let mut list = ch.lyrics.take().unwrap_or_default();
        let i = list.iter().position(|x| x.number == verse).expect("有这一段的字");
        let ly = list.remove(i);
        ch.lyrics = if list.is_empty() { None } else { Some(list) };
        ly
    };
    let put = |doc: &mut ScoreDoc, c: &ChordLoc, ly: Lyric| {
        let ch = c.chord_mut(doc);
        let mut list = ch.lyrics.take().unwrap_or_default();
        list.push(ly);
        js::sort_by(&mut list, |a, b| a.number - b.number);
        ch.lyrics = Some(list);
    };
    let mut j = k;
    let lim = match count {
        Some(c) if c > 0.0 => k as f64 + c - 1.0,
        _ => f64::INFINITY,
    };
    while j + 1 < seq.len() && has(doc, seq.get(j + 1)) && ((j as f64) < lim || delta > 0.0) {
        j += 1;
    }
    if delta > 0.0 {
        if j + 1 >= seq.len() {
            return err("me.lyricNoRoom");
        }
        for i in (k..=j).rev() {
            let ly = take(doc, &seq[i]);
            put(doc, &seq[i + 1], ly);
        }
        let id = seq[k + 1].chord(doc).id;
        return ModelEdit::Moved { select: vec![id], moved: MovedMark::Lyric { lyric_of: id, verse } };
    }
    if k == 0 || has(doc, seq.get(k - 1)) {
        return err("me.lyricNoRoom");
    }
    for i in k..=j {
        let ly = take(doc, &seq[i]);
        put(doc, &seq[i - 1], ly);
    }
    let id = seq[k - 1].chord(doc).id;
    ModelEdit::Moved { select: vec![id], moved: MovedMark::Lyric { lyric_of: id, verse } }
}

/// 删掉某声部里的几条 direction（按位置；删空的小节去掉 `directions`）。
pub(super) fn remove_dirs(part: &mut Part, gone: &[(usize, usize)]) {
    for (mi, m) in part.measures.iter_mut().enumerate() {
        if !gone.iter().any(|g| g.0 == mi) {
            continue;
        }
        let Some(list) = m.directions.take() else { continue };
        let keep: Vec<Direction> = list.into_iter().enumerate().filter(|(i, _)| !gone.contains(&(mi, *i))).map(|(_, d)| d).collect();
        m.directions = if keep.is_empty() { None } else { Some(keep) };
    }
}

/// 渐强 / 渐弱：选中的头尾两个音之间加一条（起点挂头一个音前、终点挂尾一个音后）。已有同起点的就去掉。
pub fn toggle_wedge(doc: &mut ScoreDoc, first_id: ElementId, last_id: ElementId, kind: &WedgeType) -> ModelEdit {
    let (Some(a), Some(b)) = (locate(doc, first_id), locate(doc, last_id)) else { return err("me.noNote") };
    if a.pi != b.pi || !loc_before(&a, &b) {
        return err("ve.slurTwo");
    }
    let (ia, ib) = (a.chord(doc).id, b.chord(doc).id);
    let ai = a.index as f64;
    // 按时刻认：从 ABC / 123 读来的只写了离小节头多远（`offset`），没有 `after_elements`
    let at = |m: &Measure, d: &Direction| dir_onset(m, d) + d.offset.unwrap_or(0.0);
    let same_staff = |d: &Direction, st: f64| d.staff.is_none_or(|s| s == st);
    let from = onsets(a.measure(doc)).get(&a.index).copied().unwrap_or(0.0);
    let staff = a.chord(doc).staff;
    let cur = {
        let m = a.measure(doc);
        m.directions.iter().flatten().position(|d| d.kind == "wedge" && d.span_type != Some(SpanType::Stop) && same_staff(d, staff) && at(m, d) == from)
    };
    if let Some(ci) = cur {
        let m = a.measure_mut(doc);
        let cur = m.directions.as_mut().unwrap().remove(ci);
        // 配对的终点：同声部往后第一条 wedge stop
        let part = &mut doc.songs[a.si].parts[a.pi];
        for mi in a.mi..part.measures.len() {
            let m = &mut part.measures[mi];
            let stop = m.directions.iter().flatten().position(|d| {
                d.kind == "wedge" && d.span_type == Some(SpanType::Stop) && same_staff(d, staff) && (mi > a.mi || at(m, d) > from)
            });
            if let Some(si) = stop {
                let list = m.directions.as_mut().unwrap();
                list.remove(si);
                if list.is_empty() {
                    m.directions = None;
                }
                break;
            }
        }
        let m = a.measure_mut(doc);
        if m.directions.as_ref().is_some_and(|d| d.is_empty()) {
            m.directions = None;
        }
        if cur.wedge_type.as_ref() == Some(kind) {
            return ModelEdit::Select(vec![ia, ib]);
        }
    }
    let (av, ast) = (a.chord(doc).voice, a.chord(doc).staff);
    let mut start = Direction::of("wedge");
    start.span_type = Some(SpanType::Start);
    start.wedge_type = Some(kind.clone());
    start.after_elements = Some(ai);
    start.placement = Some(Placement::Below);
    start.voice = Some(av);
    start.staff = Some(ast);
    a.measure_mut(doc).directions.get_or_insert_with(Vec::new).push(start);
    let (bv, bst, bdiv) = {
        let c = b.chord(doc);
        (c.voice, c.staff, c.duration.divisions)
    };
    let mut stop = Direction::of("wedge");
    stop.span_type = Some(SpanType::Stop);
    stop.after_elements = Some(b.index as f64 + 1.0);
    stop.placement = Some(Placement::Below);
    stop.voice = Some(bv);
    stop.staff = Some(bst);
    let bm = b.measure(doc);
    let end_at = onsets(bm).get(&b.index).copied().unwrap_or(0.0) + bdiv;
    if end_at != default_onset_before(bm, b.index as f64 + 1.0) {
        stop.onset = Some(end_at);
    }
    b.measure_mut(doc).directions.get_or_insert_with(Vec::new).push(stop);
    ModelEdit::Select(vec![ia, ib])
}

/// 八度线挪的八度数：8va / 15ma 实际比记谱高（down），8vb / 15mb 低（up）。
pub(super) fn octave_of(d: &Direction) -> f64 {
    let n = if d.shift.as_ref().map_or(8.0, |s| s.size) >= 15.0 { 2.0 } else { 1.0 };
    if d.shift.as_ref().is_some_and(|s| s.dir == ShiftDir::Up) {
        -n
    } else {
        n
    }
}

/// 方向记号在小节里的游标（divisions）。
pub(super) fn dir_onset(m: &Measure, d: &Direction) -> f64 {
    d.onset.unwrap_or_else(|| default_onset_before(m, d.after_elements.unwrap_or(0.0)))
}

/// 谱表 `staff` 上 `[from, to)`（小节下标 + 小节内游标）里的音实际音高挪 `oct` 个八度（符头不动）。
pub(super) fn shift_octave_span(part: &mut Part, staff: f64, from: (usize, f64), to: (usize, f64), oct: f64) {
    let mut mi = from.0;
    while mi <= to.0 && mi < part.measures.len() {
        let m = &mut part.measures[mi];
        let on = onsets(m);
        for (i, e) in m.elements.iter_mut().enumerate() {
            let Element::Chord(c) = e else { continue };
            if c.staff != staff {
                continue;
            }
            let t = on.get(&i).copied().unwrap_or(0.0);
            if (mi == from.0 && t < from.1) || (mi == to.0 && t >= to.1) {
                continue;
            }
            for n in &mut c.notes {
                if let Some(p) = &mut n.pitch {
                    p.octave += oct;
                }
            }
        }
        mi += 1;
    }
}

/// 一对八度线起止去掉前，范围里的音挪回记谱那个八度。
pub(super) fn undo_octave_shift(part: &mut Part, start: &DirRef, stop: &DirRef) {
    let ms = &part.measures[start.mi];
    let d = &ms.directions.as_ref().unwrap()[start.index];
    let me = &part.measures[stop.mi];
    let from = (start.mi, dir_onset(ms, d));
    let to = (stop.mi, dir_onset(me, &me.directions.as_ref().unwrap()[stop.index]));
    let (staff, oct) = (d.staff.unwrap_or(1.0), -octave_of(d));
    shift_octave_span(part, staff, from, to, oct);
}

/// 选中的头尾两个音之间加 / 去一条八度线（`8va` 印在上方、`8vb` 在下方）。**符头留在谱面原位**，范围里本谱表的音音高跟着挪；去掉时挪回。
pub fn toggle_octave_shift(doc: &mut ScoreDoc, first_id: ElementId, last_id: ElementId, kind: &str) -> ModelEdit {
    let (Some(a), Some(b)) = (locate(doc, first_id), locate(doc, last_id)) else { return err("me.noNote") };
    if a.pi != b.pi || !loc_before(&a, &b) {
        return err("ve.slurTwo");
    }
    let (ia, ib) = (a.chord(doc).id, b.chord(doc).id);
    let staff = a.chord(doc).staff;
    let am = a.measure(doc);
    // 第二声线等写了 onset 的和弦：起点照它的游标
    let at = onsets(am).get(&a.index).copied().unwrap_or_else(|| default_onset_before(am, a.index as f64));
    let ci = am
        .directions
        .iter()
        .flatten()
        .position(|d| d.kind == "octave-shift" && d.span_type != Some(SpanType::Stop) && d.staff.unwrap_or(1.0) == staff && dir_onset(am, d) == at);
    if let Some(ci) = ci {
        let r = DirRef { si: a.si, pi: a.pi, mi: a.mi, index: ci };
        let cur_up = r.dir(doc).and_then(|d| d.shift.as_ref()).is_some_and(|s| s.dir == ShiftDir::Up);
        let pair = dir_partner(doc, &r);
        let part = &mut doc.songs[a.si].parts[a.pi];
        if let Some(p) = &pair {
            undo_octave_shift(part, &r, p);
        }
        let mut gone = vec![(r.mi, r.index)];
        if let Some(p) = pair {
            gone.push((p.mi, p.index));
        }
        remove_dirs(part, &gone);
        if cur_up == (kind == "8vb") {
            return ModelEdit::Select(vec![ia, ib]);
        }
    }
    let placement = if kind == "8va" { Placement::Above } else { Placement::Below };
    let mut start = Direction::of("octave-shift");
    start.span_type = Some(SpanType::Start);
    start.shift = Some(OctaveShift { dir: if kind == "8va" { ShiftDir::Down } else { ShiftDir::Up }, size: 8.0 });
    start.after_elements = Some(a.index as f64);
    start.placement = Some(placement.clone());
    start.staff = Some(staff);
    let mut stop = Direction::of("octave-shift");
    stop.span_type = Some(SpanType::Stop);
    stop.after_elements = Some(b.index as f64 + 1.0);
    stop.placement = Some(placement);
    stop.staff = Some(staff);
    if at != default_onset_before(a.measure(doc), a.index as f64) {
        start.onset = Some(at);
    }
    let bm = b.measure(doc);
    let end_at = onsets(bm).get(&b.index).copied().unwrap_or(0.0) + b.chord(doc).duration.divisions;
    if end_at != default_onset_before(bm, b.index as f64 + 1.0) {
        stop.onset = Some(end_at);
    }
    let oct = octave_of(&start);
    a.measure_mut(doc).directions.get_or_insert_with(Vec::new).push(start);
    b.measure_mut(doc).directions.get_or_insert_with(Vec::new).push(stop);
    shift_octave_span(&mut doc.songs[a.si].parts[a.pi], staff, (a.mi, at), (b.mi, end_at), oct);
    ModelEdit::Select(vec![ia, ib])
}

/// 渐强渐弱、踏板、八度线的起点 / 终点各是一条 `<direction>`：给一条，找配对的另一条（同声部、同类、按先后最近的那条）。
pub fn dir_partner(doc: &ScoreDoc, r: &DirRef) -> Option<DirRef> {
    let d = r.dir(doc)?;
    let part = &doc.songs[r.si].parts[r.pi];
    let st = d.span_type.as_ref()?;
    if *st == SpanType::Continue {
        return None;
    }
    // 同谱表、同声线（都写了才比）、同类；按先后排好，从它往后（终点往前）数，套着的同类一对对跳过
    let same = |x: &Direction| {
        x.kind == d.kind
            && x.staff.unwrap_or(1.0) == d.staff.unwrap_or(1.0)
            && (x.voice.is_none() || d.voice.is_none() || x.voice == d.voice)
            && matches!(x.span_type, Some(SpanType::Start) | Some(SpanType::Stop))
    };
    let mut list: Vec<(DirRef, f64, bool)> = vec![];
    for (mi, m) in part.measures.iter().enumerate() {
        for (index, x) in m.directions.iter().flatten().enumerate() {
            if same(x) {
                let is_stop = x.span_type == Some(SpanType::Stop);
                let pos = mi as f64 * 1e6 + x.after_elements.unwrap_or(0.0) * 2.0 + if is_stop { 0.0 } else { 1.0 };
                list.push((DirRef { si: r.si, pi: r.pi, mi, index }, pos, is_stop));
            }
        }
    }
    js::sort_by(&mut list, |a, b| a.1 - b.1);
    let k = list.iter().position(|x| x.0 == *r)? as isize;
    let fwd = *st == SpanType::Start;
    let me_stop = *st == SpanType::Stop;
    let mut depth = 0;
    let mut i = k + if fwd { 1 } else { -1 };
    while i >= 0 && (i as usize) < list.len() {
        let x = &list[i as usize];
        if x.2 == me_stop {
            depth += 1;
        } else if depth == 0 {
            return Some(x.0);
        } else {
            depth -= 1;
        }
        i += if fwd { 1 } else { -1 };
    }
    None
}

/// 删音符上的一个记号（`<notations>` 里按名字：奏法、装饰、延长号都行）。
pub fn remove_notation(doc: &mut ScoreDoc, id: ElementId, name: &str) -> ModelEdit {
    let Some(l) = locate(doc, id) else { return err("me.noNote") };
    let c = l.chord_mut(doc);
    let mut n = c.notations.clone().unwrap_or_default();
    if name == "fermata" || name == "fermata-inverted" {
        n.fermata = None;
        n.fermata_inverted = None;
    } else {
        for field in [&mut n.articulations, &mut n.ornaments, &mut n.technical] {
            let list: Vec<String> = field.take().unwrap_or_default().into_iter().filter(|a| a != name).collect();
            *field = if list.is_empty() { None } else { Some(list) };
        }
    }
    c.notations = if notations_empty(&n) { None } else { Some(n) };
    ModelEdit::Select(vec![c.id])
}

/// 删一条 `<direction>`（渐强渐弱这类成对的连配对那条一起删）。
pub fn delete_direction(doc: &mut ScoreDoc, r: DirRef) -> ModelEdit {
    let Some(an) = dir_anchor(doc, &r) else { return err("me.noMark") };
    let pair = dir_partner(doc, &r);
    let d = r.dir(doc).unwrap();
    let is_oct = d.kind == "octave-shift";
    let is_stop = d.span_type == Some(SpanType::Stop);
    let id = an.loc.chord(doc).id;
    let part = &mut doc.songs[an.loc.si].parts[an.loc.pi];
    // 删八度线：符头不动，范围里的音挪回记谱那个八度
    if let (true, Some(p)) = (is_oct, &pair) {
        let (s, e) = if is_stop { (p, &r) } else { (&r, p) };
        undo_octave_shift(part, s, e);
    }
    let mut gone = vec![(r.mi, r.index)];
    if let Some(p) = pair {
        gone.push((p.mi, p.index));
    }
    remove_dirs(part, &gone);
    ModelEdit::Select(vec![id])
}
