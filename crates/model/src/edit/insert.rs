//! 插入与删除：插音、删音、和弦里加减音、按声部输入、剪贴板、按音名插音。
use super::*;

/// 插入位置：某个和弦之后，或某小节开头（声部、声线照给的）。
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InsertAnchor {
    After(ElementId),
    MeasureStart { si: usize, pi: usize, mi: usize, voice: f64 },
}

/// 某声线落在哪条谱表（取它第一个音的；整个声部都没有它为 1）。
pub fn staff_of_voice(part: &Part, voice: f64) -> f64 {
    for m in &part.measures {
        for e in &m.elements {
            if let Element::Chord(c) = e {
                if c.voice == voice {
                    return c.staff;
                }
            }
        }
    }
    1.0
}

/// 谱表内的「第 k 声线」在这个声部里的 voice 号。
pub fn staff_voice(part: &Part, staff: f64, k: usize) -> f64 {
    let mut mine: Vec<f64> = vec![];
    let mut others: Vec<f64> = vec![];
    for m in &part.measures {
        for e in &m.elements {
            if let Element::Chord(c) = e {
                let set = if c.staff == staff { &mut mine } else { &mut others };
                if !set.contains(&c.voice) {
                    set.push(c.voice);
                }
            }
        }
    }
    let mut used = mine.clone();
    js::sort_num(&mut used);
    if k >= 1 && k <= used.len() {
        return used[k - 1];
    }
    let mut v = used.first().copied().unwrap_or((staff - 1.0) * 4.0 + 1.0) + k as f64 - 1.0;
    while mine.contains(&v) || others.contains(&v) {
        v += 1.0;
    }
    v
}

/// 新音符的时值：相对四分音符的减半次数与附点。
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NewDuration {
    pub halvings: f64,
    pub dots: f64,
}

pub(super) fn next_id(doc: &ScoreDoc) -> ElementId {
    let mut max = 0;
    for s in &doc.songs {
        max = max.max(crate::helpers::max_top_element_id(s));
    }
    max + 1
}

/// 元素增删之后，按「排在第几个元素之后」记位置的东西跟着挪。
pub(super) fn remap_after(m: &mut Measure, map: impl Fn(f64) -> f64) {
    for d in m.directions.iter_mut().flatten() {
        if let Some(a) = &mut d.after_elements {
            *a = map(*a);
        }
    }
    for a in m.later_attrs.iter_mut().flatten() {
        a.after_elements = map(a.after_elements);
    }
    for b in m.barlines.iter_mut().flatten() {
        if let Some(a) = &mut b.after_elements {
            *a = map(*a);
        }
    }
}

/// 在第 `index` 个元素前插了一个：挂在它及以后的往后挪（小节开头的不动）
pub(super) fn shift_for_insert(m: &mut Measure, index: usize) {
    let index = index as f64;
    remap_after(m, |a| if a > index || (a == index && index > 0.0) { a + 1.0 } else { a });
}

pub(super) fn new_chord(id: ElementId, voice: f64, staff: f64) -> Chord {
    Chord { id, duration: Duration { divisions: 0.0, dots: 0.0, ..Default::default() }, voice, staff, ..Default::default() }
}

/// 在锚点处插入一个音（`degree` 0 = 休止）。
pub fn insert_chord(doc: &mut ScoreDoc, anchor: &InsertAnchor, degree: f64, dur: NewDuration, hooks: &mut dyn EditHooks) -> ModelEdit {
    let (si, pi, mi, index, voice, staff) = match anchor {
        InsertAnchor::After(id) => {
            let Some(l) = locate(doc, *id) else { return err("me.noInsertPos") };
            let c = l.chord(doc);
            (l.si, l.pi, l.mi, l.index + 1, c.voice, c.staff)
        }
        InsertAnchor::MeasureStart { si, pi, mi, voice } => {
            let Some(p) = doc.songs.get(*si).and_then(|s| s.parts.get(*pi)) else { return err("me.noInsertPos") };
            let Some(m) = p.measures.get(*mi) else { return err("me.noInsertPos") };
            let first = m.elements.iter().position(|e| e.voice() == *voice);
            let index = first.unwrap_or(m.elements.len());
            // 这一小节里本声线还没有音：谱表照它在别的小节落的那条
            let staff = match first {
                Some(f) => m.elements[f].staff(),
                None => staff_of_voice(p, *voice),
            };
            (*si, *pi, *mi, index, *voice, staff)
        }
    };
    let dpq0 = measure_ctx(&doc.songs[si], &doc.songs[si].parts[pi], mi).dpq;
    let div = fit_divisions(&mut doc.songs[si].parts[pi], (dpq0 / 2f64.powf(dur.halvings)) * dot_factor(dur.dots));
    let MeasureCtx { key, time, dpq } = measure_ctx(&doc.songs[si], &doc.songs[si].parts[pi], mi);
    let mut ch = new_chord(next_id(doc), voice, staff);
    if let Some(e) = set_divisions(&mut ch, div, dpq) {
        return ModelEdit::Error(e);
    }
    if degree == 0.0 {
        ch.rest = Some(RestInfo::default());
    } else {
        let Some(p) = pitch_of_degree(degree, 0.0, &key, None) else { return err("me.degree07") };
        let near = neighbour_midi(&doc.songs[si].parts[pi], mi, index, voice);
        ch.notes = vec![Note { pitch: Some(nearest_octave(&p, near)), ..Default::default() }];
    }
    let measure = &mut doc.songs[si].parts[pi].measures[mi];
    // 插在别的声线开头（带 onset）的前面时，新音接的是本声线前一个音的终点；首个元素要给它显式的起点
    if let Some(Element::Chord(f)) = measure.elements.get_mut(index) {
        if f.voice == voice && f.onset.is_some() {
            ch.onset = f.onset.take();
        }
    }
    let id = ch.id;
    measure.elements.insert(index, Element::Chord(ch));
    shift_for_insert(measure, index);
    measure.duration = None;
    rebeam(measure, voice, time.as_ref(), dpq);
    respell_measure(measure, &key);
    hooks.forget_layout(&doc.songs[si]);
    ModelEdit::CaretAfter(id)
}

/// 删掉一些和弦：连带删掉以它们为端点的弧、连音线与延音线（对面那个音的 `tie` 也清掉）。
pub fn delete_chords(doc: &mut ScoreDoc, ids: &[ElementId], hooks: &mut dyn EditHooks) -> ModelEdit {
    let locs = chords_of(doc, ids);
    if locs.is_empty() {
        return err("me.nothingToDelete");
    }
    let gone: HashSet<ElementId> = locs.iter().map(|l| l.chord(doc).id).collect();
    for si in songs_of(&locs) {
        let marks = std::mem::take(&mut doc.songs[si].marks);
        let mut keep: Vec<Mark> = vec![];
        for mk in marks {
            if !gone.contains(&mk.start) && !gone.contains(&mk.end) {
                keep.push(mk);
                continue;
            }
            if mk.kind == MarkType::Tied {
                let start_gone = gone.contains(&mk.start);
                if let Some(o) = locate(doc, if start_gone { mk.end } else { mk.start }) {
                    for n in &mut o.chord_mut(doc).notes {
                        if let Some(t) = &mut n.tie {
                            if start_gone {
                                t.stop = None;
                            } else {
                                t.start = None;
                            }
                        }
                    }
                }
            }
        }
        doc.songs[si].marks = keep;
    }
    // 删之前记下光标该落在谁后面：第一个被删的前面那个同声线的音
    let first = locs[0];
    let first_voice = first.chord(doc).voice;
    let before = first.measure(doc).elements[..first.index]
        .iter()
        .rev()
        .find_map(|e| e.as_chord().filter(|c| c.voice == first_voice && !gone.contains(&c.id)))
        .map(|c| c.id);
    // 各小节（按首次出现）与它最后一个 loc
    let mut touched_m: Vec<((usize, usize, usize), ChordLoc)> = vec![];
    for l in &locs {
        match touched_m.iter_mut().find(|(k, _)| *k == l.mkey()) {
            Some(e) => e.1 = *l,
            None => touched_m.push((l.mkey(), *l)),
        }
    }
    for (mk, l) in &touched_m {
        let voices: Vec<f64> = {
            let mut v: Vec<f64> = vec![];
            for x in locs.iter().filter(|x| x.mkey() == *mk) {
                let vv = x.chord(doc).voice;
                if !v.contains(&vv) {
                    v.push(vv);
                }
            }
            v
        };
        let MeasureCtx { key, time, dpq } = ctx_of(doc, l);
        let m = l.measure_mut(doc);
        // 被删的音若带着显式起点，交给同声线的下一个
        for i in 0..m.elements.len() {
            let Element::Chord(e) = &m.elements[i] else { continue };
            if !gone.contains(&e.id) || e.onset.is_none() {
                continue;
            }
            let (onset, voice) = (e.onset, e.voice);
            let nxt = (i + 1..m.elements.len()).find(|&j| m.elements[j].voice() == voice && !gone.contains(&m.elements[j].id()));
            if let Some(j) = nxt {
                if let Element::Chord(n) = &mut m.elements[j] {
                    if n.onset.is_none() {
                        n.onset = onset;
                    }
                }
            }
        }
        let removed: Vec<f64> = m.elements.iter().enumerate().filter(|(_, e)| gone.contains(&e.id())).map(|(i, _)| i as f64).collect();
        m.elements.retain(|e| !gone.contains(&e.id()));
        remap_after(m, |a| a - removed.iter().filter(|&&i| i < a).count() as f64);
        m.duration = None;
        for v in voices {
            rebeam(m, v, time.as_ref(), dpq);
        }
        respell_measure(m, &key);
    }
    for si in songs_of(&locs) {
        hooks.forget_layout(&doc.songs[si]);
    }
    if let Some(b) = before {
        return ModelEdit::CaretAfter(b);
    }
    let after = first.measure(doc).elements.iter().find_map(|e| e.as_chord().filter(|c| c.voice == first_voice)).map(|c| c.id);
    match after {
        Some(a) => ModelEdit::CaretBefore(a),
        None => ModelEdit::Select(vec![]),
    }
}

/// 小节里各和弦的起点（divisions，按元素下标）。
pub(super) fn onsets(m: &Measure) -> HashMap<usize, f64> {
    let on = crate::helpers::voice_onsets(m);
    m.elements.iter().enumerate().filter(|(_, el)| matches!(el, Element::Chord(_))).map(|(i, _)| (i, on[i])).collect()
}

/// 音的位置次序变了之后（和弦里加、删、排序）：挂在「第几个音」上的弧与延音线跟着那个音走。
/// `new_from_old[k]` = 新的第 k 个音原来是第几个（新加的音为 None）。
pub(super) fn renote_marks(song: &mut Song, chord_id: ElementId, new_from_old: &[Option<usize>]) {
    let at = |i: Option<f64>| -> Option<usize> {
        let i = i.unwrap_or(0.0);
        let i = js::index(i)?;
        new_from_old.iter().position(|o| *o == Some(i))
    };
    song.marks.retain_mut(|mk| {
        if mk.start == chord_id {
            match at(mk.start_note) {
                None => return false,
                Some(j) => mk.start_note = if j != 0 { Some(j as f64) } else { None },
            }
        }
        if mk.end == chord_id {
            match at(mk.end_note) {
                None => return false,
                Some(j) => mk.end_note = if j != 0 { Some(j as f64) } else { None },
            }
        }
        true
    });
}

pub(crate) fn note_midi_or0(n: &Note) -> f64 {
    n.pitch.as_ref().map_or(0.0, midi_of_pitch)
}

/// 和弦里加一个音（落在最上面那个音之上）。
pub fn add_chord_note(doc: &mut ScoreDoc, id: ElementId, degree: f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    let Some(l) = locate(doc, id) else { return err("me.selectNoteNoRest") };
    let c = l.chord(doc);
    if c.rest.is_some() || c.notes.is_empty() {
        return err("me.selectNoteNoRest");
    }
    let key = ctx_of(doc, &l).key;
    let top = c.notes.iter().fold(f64::NEG_INFINITY, |a, n| js::max(a, note_midi_or0(n)));
    let Some(p0) = pitch_of_degree(degree, 0.0, &key, None) else { return err("me.degree17") };
    let mut p = nearest_octave(&p0, top + 6.0);
    while midi_of_pitch(&p) <= top {
        p.octave += 1.0;
    }
    let ch = l.chord_mut(doc);
    let n_old = ch.notes.len();
    let mut tagged: Vec<(Option<usize>, Note)> = std::mem::take(&mut ch.notes).into_iter().enumerate().map(|(i, n)| (Some(i), n)).collect();
    tagged.push((None, Note { pitch: Some(p), ..Default::default() }));
    js::sort_by(&mut tagged, |a, b| note_midi_or0(&a.1) - note_midi_or0(&b.1));
    let order: Vec<Option<usize>> = tagged.iter().map(|(o, _)| *o).collect();
    ch.notes = tagged.into_iter().map(|(_, n)| n).collect();
    let _ = n_old;
    renote_marks(&mut doc.songs[l.si], id, &order);
    touched(doc, &[l], hooks);
    ModelEdit::Select(vec![id])
}

/// 选中和弦里的第 `index` 个音（从低到高）单独删掉；只剩一个音时不删。
pub fn remove_chord_note(doc: &mut ScoreDoc, id: ElementId, index: usize, hooks: &mut dyn EditHooks) -> ModelEdit {
    let Some(l) = locate(doc, id) else { return err("me.lastChordNote") };
    if l.chord(doc).notes.len() < 2 {
        return err("me.lastChordNote");
    }
    // `index` 按谱面从低到高数；模型里的次序是原文的
    let mut by_pitch: Vec<usize> = (0..l.chord(doc).notes.len()).collect();
    {
        let notes = &l.chord(doc).notes;
        js::sort_by(&mut by_pitch, |a, b| note_midi_or0(&notes[*a]) - note_midi_or0(&notes[*b]));
    }
    let Some(&gone) = by_pitch.get(index) else { return err("me.noNote") };
    let ch = l.chord_mut(doc);
    let n = ch.notes.len();
    ch.notes.remove(gone);
    let order: Vec<Option<usize>> = (0..n).filter(|&i| i != gone).map(Some).collect();
    renote_marks(&mut doc.songs[l.si], id, &order);
    touched(doc, &[l], hooks);
    ModelEdit::Select(vec![id])
}

/// 声部输入的插入时刻
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
pub struct VoiceAt {
    pub si: usize,
    pub pi: usize,
    pub mi: usize,
    pub onset: f64,
    pub staff: f64,
}

/// 在指定声线的某一时刻插一个音（声部输入）。`shown` 是报错里说的声线号。
pub fn insert_in_voice(
    doc: &mut ScoreDoc,
    at: &VoiceAt,
    voice: f64,
    degree: f64,
    dur: NewDuration,
    hooks: &mut dyn EditHooks,
    shown: f64,
) -> ModelEdit {
    let ok = doc.songs.get(at.si).and_then(|s| s.parts.get(at.pi)).and_then(|p| p.measures.get(at.mi)).is_some();
    if !ok {
        return err("me.noInsertPos");
    }
    let dpq0 = measure_ctx(&doc.songs[at.si], &doc.songs[at.si].parts[at.pi], at.mi).dpq;
    let div = fit_divisions(&mut doc.songs[at.si].parts[at.pi], (dpq0 / 2f64.powf(dur.halvings)) * dot_factor(dur.dots));
    let MeasureCtx { key, time, dpq: scale } = measure_ctx(&doc.songs[at.si], &doc.songs[at.si].parts[at.pi], at.mi);
    let onset = (at.onset * scale) / dpq0;
    let mut ch = new_chord(next_id(doc), voice, at.staff);
    if let Some(e) = set_divisions(&mut ch, div, scale) {
        return ModelEdit::Error(e);
    }
    if degree == 0.0 {
        ch.rest = Some(RestInfo::default());
    } else {
        let Some(p) = pitch_of_degree(degree, 0.0, &key, None) else { return err("me.degree07") };
        let part = &doc.songs[at.si].parts[at.pi];
        let near = neighbour_midi(part, at.mi, part.measures[at.mi].elements.len(), voice);
        ch.notes = vec![Note { pitch: Some(nearest_octave(&p, near)), ..Default::default() }];
    }
    let measure = &mut doc.songs[at.si].parts[at.pi].measures[at.mi];
    let on = onsets(measure);
    let mine: Vec<usize> = (0..measure.elements.len()).filter(|&i| matches!(&measure.elements[i], Element::Chord(c) if c.voice == voice)).collect();
    let on_of = |i: usize| *on.get(&i).unwrap_or(&0.0);
    if mine.iter().any(|&i| measure.elements[i].as_chord().unwrap().grace.is_none() && on_of(i) == onset) {
        return ModelEdit::Error(Msg::new("me.voiceBusy").arg("n", shown));
    }
    let before = mine.iter().copied().rfind(|&i| on_of(i) <= onset);
    // 比本声线第一个音还早：插在它前面
    let index = match before {
        Some(b) => b + 1,
        None => mine.first().copied().unwrap_or(measure.elements.len()),
    };
    let prev_end = before.map_or(-1.0, |b| on_of(b) + measure.elements[b].as_chord().unwrap().duration.divisions);
    if prev_end != onset {
        ch.onset = Some(onset);
    }
    // 后面同声线的那个音若原本接着前一个音，给它显式起点保住原位
    if let Some(&f) = mine.iter().find(|&&i| i >= index) {
        let o = on_of(f);
        if let Element::Chord(fc) = &mut measure.elements[f] {
            if fc.onset.is_none() {
                fc.onset = Some(o);
            }
        }
    }
    let id = ch.id;
    measure.elements.insert(index, Element::Chord(ch));
    shift_for_insert(measure, index);
    measure.duration = None;
    rebeam(measure, voice, time.as_ref(), scale);
    respell_measure(measure, &key);
    hooks.forget_layout(&doc.songs[at.si]);
    ModelEdit::CaretAfter(id)
}

// ───────────────────────── 剪贴板 ─────────────────────────

/// 剪贴板里的一样东西：与格式无关。音按唱名记（相对调号），时值按简谱口径（减时线条数 + 附点，四分以上拆成增时线）。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ClipItem {
    Note { degree: f64, octave: f64, acc: Option<Accidental>, halvings: f64, dots: f64 },
    Sustain,
    Bar,
}

pub(super) fn halvings_of(t: &NoteType) -> Option<f64> {
    match t {
        NoteType::Quarter => Some(0.0),
        NoteType::Eighth => Some(1.0),
        NoteType::N16th => Some(2.0),
        NoteType::N32nd => Some(3.0),
        NoteType::N64th => Some(4.0),
        _ => None,
    }
}

/// 选中的和弦 → 剪贴板（和弦取最上面那个音；连音、写不出的时值按最近的四分拍数拆）。
pub fn clip_of_chords(doc: &ScoreDoc, ids: &[ElementId]) -> Vec<ClipItem> {
    let mut out = vec![];
    for l in chords_of(doc, ids) {
        let MeasureCtx { key, dpq, .. } = ctx_of(doc, &l);
        let ch = l.chord(doc);
        let top = top_note(ch).map(|i| &ch.notes[i]);
        let d = top.and_then(|n| n.pitch.as_ref().map(|p| degree_from_pitch(p, &key, n.accidental.clone())));
        let t = type_of_divisions(ch.duration.divisions, dpq);
        let h = t.as_ref().and_then(|(ty, _)| halvings_of(ty));
        let (mut halvings, mut dots, mut sustains) = (0.0, 0.0, 0.0);
        match (t, h) {
            (Some((_, d)), Some(h)) => {
                halvings = h;
                dots = d;
            }
            _ => sustains = js::max(0.0, js::round(ch.duration.divisions / dpq) - 1.0),
        }
        out.push(ClipItem::Note {
            degree: d.as_ref().map_or(0.0, |d| d.number),
            octave: d.as_ref().map_or(0.0, |d| d.octave_shift),
            acc: d.and_then(|d| d.accidental),
            halvings,
            dots,
        });
        let mut k = 0.0;
        while k < sustains {
            out.push(ClipItem::Sustain);
            k += 1.0;
        }
    }
    out
}

/// 剪贴板贴到锚点处（同一声线、接着往后插）；增时线并进前一个音（多一拍），小节线不贴。返回贴进来的那些音。
pub fn paste_clip(doc: &mut ScoreDoc, anchor: &InsertAnchor, items: &[ClipItem], hooks: &mut dyn EditHooks) -> ModelEdit {
    let mut at = anchor.clone();
    let mut last: Option<ElementId> = None;
    let mut added: Vec<ElementId> = vec![];
    for it in items {
        match it {
            ClipItem::Bar => continue,
            ClipItem::Sustain => {
                if let Some(id) = last {
                    let r = add_beat(doc, id, hooks);
                    if matches!(r, ModelEdit::Error(_)) {
                        return r;
                    }
                }
            }
            ClipItem::Note { degree, octave, acc, halvings, dots } => {
                let r = insert_chord(doc, &at, *degree, NewDuration { halvings: *halvings, dots: *dots }, hooks);
                let ModelEdit::CaretAfter(id) = r else { return r };
                last = Some(id);
                added.push(id);
                if *degree > 0.0 {
                    let l = locate(doc, id).expect("刚插的音");
                    let key = ctx_of(doc, &l).key;
                    if let Some(p) = pitch_of_degree(*degree, *octave, &key, acc.clone()) {
                        l.chord_mut(doc).notes = vec![Note { pitch: Some(p), ..Default::default() }];
                    }
                    touched(doc, &[l], hooks);
                }
                at = InsertAnchor::After(id);
            }
        }
    }
    if added.is_empty() {
        err("me.clipNoNotes")
    } else {
        ModelEdit::Select(added)
    }
}

/// 同一声部同一声线里前 / 后一个音（可跨小节，倚音不算；`skip_rests` 时休止也跳过）。
pub fn neighbour_chord(doc: &ScoreDoc, id: ElementId, delta: f64, skip_rests: bool) -> Option<ElementId> {
    let l = locate(doc, id)?;
    step_in_voice(doc, &l, delta, |c| c.grace.is_some() || (skip_rests && c.rest.is_some())).map(|x| x.chord(doc).id)
}

/// 给定音高（音名 + 八度）。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StepOctave {
    pub step: Step,
    pub octave: f64,
}

/// 在锚点处插一个**给定音高**的音（升降按那里的调号，印法重算）：Alt+点原图补漏识的音用。
pub fn insert_pitch(doc: &mut ScoreDoc, anchor: &InsertAnchor, pitch: &StepOctave, dur: NewDuration, hooks: &mut dyn EditHooks) -> ModelEdit {
    let r = insert_chord(doc, anchor, 1.0, dur, hooks);
    let ch = match &r {
        ModelEdit::Error(_) => return r,
        ModelEdit::CaretAfter(id) | ModelEdit::CaretBefore(id) => Some(*id),
        ModelEdit::Select(v) | ModelEdit::Moved { select: v, .. } => v.first().copied(),
        ModelEdit::Number(_) => None,
    };
    let Some(l) = ch.and_then(|id| locate(doc, id)) else { return r };
    let key = ctx_of(doc, &l).key;
    let c = l.chord_mut(doc);
    c.notes = vec![Note { pitch: Some(Pitch { step: pitch.step.clone(), octave: pitch.octave, alter: key_alter(pitch.step.as_str(), key.fifths) }), ..Default::default() }];
    c.rest = None;
    respell_measure(l.measure_mut(doc), &key);
    hooks.forget_stem(l.chord(doc));
    ModelEdit::Select(vec![l.chord(doc).id])
}

/// 和弦现在的时值换成「新音」的写法（减半次数 + 附点）。
pub fn new_duration_of(ch: &Chord) -> NewDuration {
    let h = match ch.duration.kind.as_ref().unwrap_or(&NoteType::Quarter) {
        NoteType::Whole => -2.0,
        NoteType::Half => -1.0,
        NoteType::Quarter => 0.0,
        NoteType::Eighth => 1.0,
        NoteType::N16th => 2.0,
        NoteType::N32nd => 3.0,
        NoteType::N64th => 4.0,
        _ => 0.0,
    };
    NewDuration { halvings: h, dots: ch.duration.dots }
}
