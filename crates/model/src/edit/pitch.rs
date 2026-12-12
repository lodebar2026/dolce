//! 音高：唱名与音高换算、调号拼写、改唱名 / 八度 / 临时记号、移调，以及识别修正里按新谱号 / 调号重读音高。
use super::*;

// ───────────────────────── 音高 ─────────────────────────

pub(super) const STEPS: [Step; 7] = [Step::C, Step::D, Step::E, Step::F, Step::G, Step::A, Step::B];
pub(super) const SHARP_ORDER: [&str; 7] = ["F", "C", "G", "D", "A", "E", "B"];

pub(super) fn step_semi(s: &Step) -> f64 {
    match s.as_str() {
        "C" => 0.0,
        "D" => 2.0,
        "E" => 4.0,
        "F" => 5.0,
        "G" => 7.0,
        "A" => 9.0,
        "B" => 11.0,
        _ => f64::NAN,
    }
}

/// 调号里这个音名本来带的升降（`K:F` 的 B 为 -1）。
pub fn key_alter(step: &str, fifths: f64) -> f64 {
    let fwd = SHARP_ORDER.iter().position(|s| *s == step).map_or(-1.0, |i| i as f64);
    let rev = SHARP_ORDER.iter().rev().position(|s| *s == step).map_or(-1.0, |i| i as f64);
    if fifths > 0.0 {
        return if fwd < fifths { 1.0 } else { 0.0 };
    }
    if fifths < 0.0 {
        return if rev < -fifths { -1.0 } else { 0.0 };
    }
    0.0
}

pub fn midi_of_pitch(p: &Pitch) -> f64 {
    (p.octave + 1.0) * 12.0 + step_semi(&p.step) + p.alter
}

pub(super) const C0: Pitch = Pitch { step: Step::C, alter: 0.0, octave: 0.0 };

/// 把音高挪到离 `near` 最近的那个八度。
pub(super) fn nearest_octave(p: &Pitch, near: f64) -> Pitch {
    let mut best = p.clone();
    let mut bd = f64::INFINITY;
    for o in 0..=8 {
        let q = Pitch { octave: o as f64, ..p.clone() };
        let d = (midi_of_pitch(&q) - near).abs();
        if d < bd {
            bd = d;
            best = q;
        }
    }
    best
}

/// 同一声部里插入点之前最近的一个有音高的音（没有就往后找），给新音定八度。
pub(super) fn neighbour_midi(part: &Part, mi: usize, index: usize, voice: f64) -> f64 {
    let mut flat: Vec<&Chord> = vec![];
    let mut at = 0;
    for (i, m) in part.measures.iter().enumerate() {
        for (j, e) in m.elements.iter().enumerate() {
            let Element::Chord(c) = e else { continue };
            if c.voice != voice {
                continue;
            }
            if i < mi || (i == mi && j < index) {
                at = flat.len() + 1;
            }
            flat.push(c);
        }
    }
    let hit = |c: &Chord| c.notes.first().and_then(|n| n.pitch.as_ref()).map(midi_of_pitch);
    for k in (0..at).rev() {
        if let Some(v) = hit(flat[k]) {
            return v;
        }
    }
    for c in flat.iter().skip(at) {
        if let Some(v) = hit(c) {
            return v;
        }
    }
    67.0 // G4：高音谱号中间
}

pub(super) fn accidental_for(alter: f64) -> Accidental {
    if alter == -2.0 {
        Accidental::DoubleFlat
    } else if alter == -1.0 {
        Accidental::Flat
    } else if alter == 0.0 {
        Accidental::Natural
    } else if alter == 1.0 {
        Accidental::Sharp
    } else {
        Accidental::DoubleSharp
    }
}

/// 重算一小节里临时记号的**印法**：同一谱表、同一音名同一八度，按时间先后，与当前生效的升降一致就不印、不一致就印。
pub fn respell_measure(measure: &mut Measure, key: &Key) {
    let mut items: Vec<(f64, usize, usize, f64)> = vec![]; // (起点, 元素下标, 音下标, 谱表)
    let mut voice_at: Vec<(f64, f64)> = vec![];
    for (order, el) in measure.elements.iter().enumerate() {
        let Element::Chord(c) = el else { continue };
        let start = c.onset.or_else(|| voice_at.iter().find(|(v, _)| *v == c.voice).map(|(_, p)| *p)).unwrap_or(0.0);
        let end = start + if c.grace.is_some() { 0.0 } else { c.duration.divisions };
        match voice_at.iter_mut().find(|(v, _)| *v == c.voice) {
            Some(e) => e.1 = end,
            None => voice_at.push((c.voice, end)),
        }
        for (ni, n) in c.notes.iter().enumerate() {
            if n.pitch.is_some() {
                items.push((start, order, ni, c.staff));
            }
        }
    }
    js::sort_by(&mut items, |a, b| {
        let d = a.0 - b.0;
        if d != 0.0 && !d.is_nan() {
            d
        } else {
            a.1 as f64 - b.1 as f64
        }
    });
    let mut state: HashMap<String, f64> = HashMap::new();
    for (_, ei, ni, staff) in items {
        let Element::Chord(c) = &mut measure.elements[ei] else { continue };
        let n = &mut c.notes[ni];
        let p = n.pitch.as_ref().unwrap();
        let k = format!("{}:{}:{}", js::num_to_string(staff), p.step.as_str(), js::num_to_string(p.octave));
        let cur = *state.get(&k).unwrap_or(&key_alter(p.step.as_str(), key.fifths));
        let alter = p.alter;
        n.accidental = if alter == cur { None } else { Some(accidental_for(alter)) };
        state.insert(k, alter);
    }
}

/// 唱名 → 音高：八度点照 `octave_shift`，升降照 `acc`（相对调号）。
pub(super) fn pitch_of_degree(number: f64, octave_shift: f64, key: &Key, acc: Option<Accidental>) -> Option<Pitch> {
    pitch_from_degree(&Degree { number, octave_shift, accidental: acc }, key)
}

/// 改唱名（`0` = 改成休止）：八度点不变；休止改成音时八度取离前一个音最近的。
pub fn set_degree(doc: &mut ScoreDoc, ids: &[ElementId], degree: f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    let locs: Vec<ChordLoc> = chords_of(doc, ids).into_iter().filter(|l| l.chord(doc).grace.is_none()).collect();
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    for l in &locs {
        let key = ctx_of(doc, l).key;
        if degree == 0.0 {
            let ch = l.chord_mut(doc);
            ch.notes = vec![];
            ch.rest = Some(RestInfo::default());
            continue;
        }
        let old = l.chord(doc).notes.first().and_then(|n| n.pitch.clone());
        let shift = old.as_ref().map_or(0.0, |o| degree_from_pitch(o, &key, None).octave_shift);
        let Some(mut p) = pitch_of_degree(degree, shift, &key, None) else { continue };
        if old.is_none() {
            let near = neighbour_midi(l.part(doc), l.mi, l.index, l.chord(doc).voice);
            p = nearest_octave(&p, near);
        }
        let ch = l.chord_mut(doc);
        ch.rest = None;
        // 和弦只改最上面那个音；单音就是它
        if ch.notes.is_empty() {
            ch.notes = vec![Note { pitch: Some(p), ..Default::default() }];
        } else {
            let m = |n: &Note| midi_of_pitch(n.pitch.as_ref().unwrap_or(&C0));
            let mut top = 0;
            for k in 1..ch.notes.len() {
                if m(&ch.notes[k]) > m(&ch.notes[top]) {
                    top = k;
                }
            }
            ch.notes[top].pitch = Some(p);
        }
    }
    touched(doc, &locs, hooks);
    ModelEdit::Select(ids_of(doc, &locs))
}

/// 升降八度：和弦里每个音一起挪。
pub fn shift_octave(doc: &mut ScoreDoc, ids: &[ElementId], delta: f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    let locs = chords_of(doc, ids);
    let pitched: Vec<ChordLoc> = locs.iter().copied().filter(|l| l.chord(doc).notes.iter().any(|n| n.pitch.is_some())).collect();
    if pitched.is_empty() {
        return err("me.restOctave");
    }
    for l in &pitched {
        for n in &mut l.chord_mut(doc).notes {
            if let Some(p) = &mut n.pitch {
                p.octave += delta;
            }
        }
    }
    touched(doc, &pitched, hooks);
    ModelEdit::Select(ids_of(doc, &locs))
}

/// 升号 / 降号 / 还原号（相对调号）：已经是这样就取消。
pub fn toggle_accidental(doc: &mut ScoreDoc, ids: &[ElementId], acc: &str, hooks: &mut dyn EditHooks) -> ModelEdit {
    let locs: Vec<ChordLoc> = chords_of(doc, ids).into_iter().filter(|l| l.chord(doc).notes.iter().any(|n| n.pitch.is_some())).collect();
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    for l in &locs {
        let key = ctx_of(doc, l).key;
        for n in &mut l.chord_mut(doc).notes {
            let Some(p) = &mut n.pitch else { continue };
            let base = key_alter(p.step.as_str(), key.fifths);
            let want = match acc {
                "sharp" => base + 1.0,
                "flat" => base - 1.0,
                _ => 0.0,
            };
            let on = if acc == "natural" { p.alter == 0.0 && base != 0.0 } else { p.alter == want };
            p.alter = if on { base } else { want };
        }
    }
    touched(doc, &locs, hooks);
    ModelEdit::Select(ids_of(doc, &locs))
}

/// 和弦的起点（给声部输入算插入时刻）。
pub fn chord_onset(doc: &ScoreDoc, id: ElementId) -> Option<f64> {
    let l = locate(doc, id)?;
    onsets(l.measure(doc)).get(&l.index).copied()
}

/// 选中音的 MIDI 音高（按键发声用）。
pub fn midi_of(doc: &ScoreDoc, id: ElementId) -> Option<f64> {
    let l = locate(doc, id)?;
    l.chord(doc).notes.first()?.pitch.as_ref().map(midi_of_pitch)
}

/// 调内音阶走一级（7 往上到高音 1）。
pub fn step_degree(doc: &mut ScoreDoc, ids: &[ElementId], delta: f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    let locs: Vec<ChordLoc> = chords_of(doc, ids).into_iter().filter(|l| l.chord(doc).notes.iter().any(|n| n.pitch.is_some())).collect();
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    for l in &locs {
        let key = ctx_of(doc, l).key;
        for n in &mut l.chord_mut(doc).notes {
            let Some(p) = &n.pitch else { continue };
            let d = degree_from_pitch(p, &key, None);
            let mut num = d.number + delta;
            let mut shift = d.octave_shift;
            if num > 7.0 {
                num = 1.0;
                shift += 1.0;
            }
            if num < 1.0 {
                num = 7.0;
                shift -= 1.0;
            }
            if let Some(p) = pitch_of_degree(num, shift, &key, None) {
                n.pitch = Some(p);
            }
        }
    }
    touched(doc, &locs, hooks);
    ModelEdit::Select(ids_of(doc, &locs))
}

/// 选中的音移 `n` 个半音：落在调内音上写本音，否则升号调写升号、降号调写降号，C 调按走的方向。
pub fn shift_semitones(doc: &mut ScoreDoc, ids: &[ElementId], n: f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    let locs: Vec<ChordLoc> = chords_of(doc, ids).into_iter().filter(|l| l.chord(doc).notes.iter().any(|x| x.pitch.is_some())).collect();
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    for l in &locs {
        let key = ctx_of(doc, l).key;
        let sign = if key.fifths > 0.0 {
            1.0
        } else if key.fifths < 0.0 {
            -1.0
        } else {
            let s = js_sign(n);
            if s == 0.0 || s.is_nan() {
                1.0
            } else {
                s
            }
        };
        for x in &mut l.chord_mut(doc).notes {
            if let Some(p) = &x.pitch {
                x.pitch = Some(spell_midi(midi_of_pitch(p) + n, key.fifths, sign));
            }
        }
    }
    touched(doc, &locs, hooks);
    ModelEdit::Select(ids_of(doc, &locs))
}

pub(super) fn js_sign(x: f64) -> f64 {
    if x.is_nan() {
        f64::NAN
    } else if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

/// 调号移 `n` 个半音后的调号（升 / 降不超过 6 个，F♯ 与 G♭ 取 F♯）。
pub fn transpose_fifths(fifths: f64, n: f64) -> f64 {
    let pc = (((fifths * 7.0 + n) % 12.0) + 12.0) % 12.0;
    const T: [f64; 12] = [0.0, -5.0, 2.0, -3.0, 4.0, -1.0, 6.0, 1.0, -4.0, 3.0, -2.0, 5.0];
    js::index(pc).and_then(|i| T.get(i).copied()).unwrap_or(f64::NAN)
}

/// 全曲移 `n` 个半音：每个音移过去、每处调号跟着换，按新调号拼写；和弦记号不动。
pub fn transpose_score(doc: &mut ScoreDoc, n: f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    if n == 0.0 {
        return err("me.nothingToMove");
    }
    let mut all: Vec<ElementId> = vec![];
    for si in 0..doc.songs.len() {
        let song = &mut doc.songs[si];
        if let Some(k) = &mut song.key {
            k.fifths = transpose_fifths(k.fifths, n);
        }
        let song_key = song.key.as_ref().map(|k| k.fifths);
        for part in &mut song.parts {
            // 一处调号都没写（C 调）：在第一小节补上新调号
            if let Some(first) = part.measures.first_mut() {
                if song_key.is_none() && first.attrs.as_ref().and_then(|a| a.key.as_ref()).is_none() {
                    // `{ ...first.attrs, key }`：新对象，表层绑定丢了
                    let a = first.attrs.get_or_insert_with(MeasureAttrs::default);
                    a.oid = Oid::NONE;
                    a.key = Some(fifths_key(0.0));
                }
            }
            let mut fifths = song_key.unwrap_or(0.0);
            for m in &mut part.measures {
                if let Some(k) = m.attrs.as_mut().and_then(|a| a.key.as_mut()) {
                    k.fifths = transpose_fifths(k.fifths, n);
                    fifths = k.fifths;
                }
                let sign = if fifths > 0.0 {
                    1.0
                } else if fifths < 0.0 {
                    -1.0
                } else {
                    js_sign(n)
                };
                for el in &mut m.elements {
                    let Element::Chord(c) = el else { continue };
                    for x in &mut c.notes {
                        if let Some(p) = &x.pitch {
                            x.pitch = Some(spell_midi(midi_of_pitch(p) + n, fifths, sign));
                        }
                    }
                    if c.notes.iter().any(|x| x.pitch.is_some()) {
                        all.push(c.id);
                    }
                }
            }
        }
        hooks.forget_layout(&doc.songs[si]);
    }
    for id in all {
        if let Some(l) = locate(doc, id) {
            touched(doc, &[l], hooks);
        }
    }
    ModelEdit::Select(vec![])
}

/// MIDI 音高拼成音名：调内音优先，其次本位，再按 `sign` 取升或降。
pub(crate) fn spell_midi(midi: f64, fifths: f64, sign: f64) -> Pitch {
    let mut best: Option<Pitch> = None;
    let mut rank = f64::INFINITY;
    let pcm = ((midi % 12.0) + 12.0) % 12.0;
    for step in STEPS.iter() {
        for alter in [-1.0, 0.0, 1.0] {
            let pc = (step_semi(step) + alter + 12.0) % 12.0;
            if pc != pcm {
                continue;
            }
            let r = if alter == key_alter(step.as_str(), fifths) {
                0.0
            } else if alter == 0.0 {
                1.0
            } else if js_sign(alter) == sign {
                2.0
            } else {
                3.0
            };
            if r >= rank {
                continue;
            }
            rank = r;
            let octave = ((midi - step_semi(step) - alter) / 12.0).floor() - 1.0;
            best = Some(Pitch { step: step.clone(), alter, octave });
        }
    }
    best.expect("每个音级都有拼法")
}

pub(super) fn top_note(ch: &Chord) -> Option<usize> {
    let mut top: Option<usize> = None;
    for (i, n) in ch.notes.iter().enumerate() {
        let Some(p) = &n.pitch else { continue };
        let better = match top {
            None => true,
            Some(t) => match &ch.notes[t].pitch {
                None => true,
                Some(tp) => midi_of_pitch(p) > midi_of_pitch(tp),
            },
        };
        if better {
            top = Some(i);
        }
    }
    top
}

/// 按音名改（`A`–`G`）：升降照调号，八度取离原来那个音最近的；和弦只改最上面那个音。
pub fn set_step(doc: &mut ScoreDoc, ids: &[ElementId], letter: &str, hooks: &mut dyn EditHooks) -> ModelEdit {
    let up = letter.to_uppercase();
    let Some(step) = STEPS.iter().find(|s| s.as_str() == up).cloned() else { return err("me.stepAG") };
    let locs: Vec<ChordLoc> = chords_of(doc, ids).into_iter().filter(|l| l.chord(doc).grace.is_none()).collect();
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    for l in &locs {
        let key = ctx_of(doc, l).key;
        let ch = l.chord(doc);
        let top = top_note(ch);
        let r = match top.and_then(|t| ch.notes[t].pitch.as_ref()) {
            Some(p) => midi_of_pitch(p),
            None => neighbour_midi(l.part(doc), l.mi, l.index, ch.voice),
        };
        let p = nearest_octave(&Pitch { step: step.clone(), alter: key_alter(step.as_str(), key.fifths), octave: 4.0 }, r);
        let ch = l.chord_mut(doc);
        ch.rest = None;
        match top {
            Some(t) => ch.notes[t].pitch = Some(p),
            None => ch.notes = vec![Note { pitch: Some(p), ..Default::default() }],
        }
    }
    touched(doc, &locs, hooks);
    ModelEdit::Select(ids_of(doc, &locs))
}

/// 音名在这个调里是几（`1=` 那个音名算 1）。
pub fn degree_of_step(letter: &str, fifths: f64) -> f64 {
    let up = letter.to_uppercase();
    let idx = STEPS.iter().position(|s| s.as_str() == up).map_or(-1.0, |i| i as f64);
    let tonic = (((fifths * 4.0) % 7.0) + 7.0) % 7.0;
    ((idx - tonic + 7.0) % 7.0) + 1.0
}

/// 插入位置所在小节的调号（升号个数）。
pub fn anchor_fifths(doc: &ScoreDoc, anchor: &InsertAnchor) -> f64 {
    match anchor {
        InsertAnchor::After(id) => locate(doc, *id).map_or(0.0, |l| ctx_of(doc, &l).key.fifths),
        InsertAnchor::MeasureStart { si, pi, mi, .. } => match doc.songs.get(*si).and_then(|s| s.parts.get(*pi).map(|p| (s, p))) {
            Some((s, p)) => measure_ctx(s, p, *mi).key.fifths,
            None => 0.0,
        },
    }
}

// ───────────────────────── 识别修正：重读与挪动 ─────────────────────────
//
// 识谱软件里改谱号、改调号是**纠正认错**（默认符头不动、按新谱号 / 调号重读音高），与打谱软件的「保音高、挪符头」相反，
// 两种都给（`reread`）。挪动类（连线端点、力度文字、和弦名、歌词）一次挪一个音。

pub(super) fn diatonic(s: &Step) -> f64 {
    STEPS.iter().position(|x| x == s).map_or(f64::NAN, |i| i as f64)
}

/// 印出的临时记号的升降量。认不得的（MusicXML 的四分音、`sharp-sharp` 等别的写法）返回 None：
/// 调用方保留音高原有的 alter（读入时与记号一起记下的），不改成猜的值。
pub(super) fn acc_alter(a: &Accidental) -> Option<f64> {
    Some(match a {
        Accidental::DoubleFlat => -2.0,
        Accidental::Flat => -1.0,
        Accidental::Natural => 0.0,
        Accidental::Sharp => 1.0,
        Accidental::DoubleSharp => 2.0,
        Accidental::Other(_) => return None,
    })
}

/// 谱号最下面那条线是第几个自然音级（八度 × 7 + 音级）：G 谱号第二线 G4、F 谱号第四线 F3、C 谱号第三线 C4。
pub(super) fn clef_bottom(c: &Clef) -> f64 {
    let (r, l) = match c.sign {
        ClefSign::F => (3.0 * 7.0 + 3.0, 4.0),
        ClefSign::C => (4.0 * 7.0, 3.0),
        _ => (4.0 * 7.0 + 4.0, 2.0),
    };
    let line = c.line.unwrap_or(l);
    r + 7.0 * c.octave_change.unwrap_or(0.0) - 2.0 * (line - 1.0)
}

pub(super) fn staff_of_clef(c: &Clef) -> f64 {
    c.staff.unwrap_or(1.0)
}

/// 第 `mi` 小节开头第 `staff` 谱表生效的谱号（含本小节 `attrs`、不含小节中间的）。
pub(super) fn clef_at(part: &Part, mi: usize, staff: f64) -> Clef {
    let mut cur = Clef { sign: ClefSign::G, line: Some(2.0), octave_change: None, staff: None };
    for i in 0..=mi.min(part.measures.len().saturating_sub(1)) {
        if i >= part.measures.len() {
            break;
        }
        if i > 0 {
            for la in part.measures[i - 1].later_attrs.iter().flatten() {
                for c in la.attrs.clefs.iter().flatten() {
                    if staff_of_clef(c) == staff {
                        cur = c.clone();
                    }
                }
            }
        }
        for c in part.measures[i].attrs.iter().flat_map(|a| a.clefs.iter().flatten()) {
            if staff_of_clef(c) == staff {
                cur = c.clone();
            }
        }
    }
    cur
}

/// 重读一小节里（某谱表上、`keep` 放行的）音的升降：印了临时记号的照记号（认不得的记号保留原 alter），没印的按本小节前面同音级同八度印过的、
/// 再按延音线接过来的（`carry`），最后按调号。返回本小节末仍连着的音，给下一小节当 `carry`。
pub(super) fn reread_alters(m: &mut Measure, key: &Key, staff: Option<f64>, keep: impl Fn(f64) -> bool, carry: &HashMap<String, f64>) -> HashMap<String, f64> {
    let at = onsets(m);
    // (起点, 元素序, 元素下标, 音下标, 谱表)
    let mut items: Vec<(f64, usize, usize, usize, f64)> = vec![];
    for (order, el) in m.elements.iter().enumerate() {
        let Element::Chord(c) = el else { continue };
        if staff.is_some_and(|s| c.staff != s) {
            continue;
        }
        for (ni, n) in c.notes.iter().enumerate() {
            if n.pitch.is_some() {
                items.push((at.get(&order).copied().unwrap_or(0.0), order, order, ni, c.staff));
            }
        }
    }
    js::sort_by(&mut items, |a, b| {
        let d = a.0 - b.0;
        if d != 0.0 && !d.is_nan() {
            d
        } else {
            a.1 as f64 - b.1 as f64
        }
    });
    let mut state: HashMap<String, f64> = HashMap::new();
    let mut out: HashMap<String, f64> = HashMap::new();
    for &(t, _, ei, ni, st) in &items {
        let Element::Chord(c) = &mut m.elements[ei] else { continue };
        let n = &mut c.notes[ni];
        let p = n.pitch.as_ref().unwrap();
        let k = format!("{}:{}:{}", js::num_to_string(st), p.step.as_str(), js::num_to_string(p.octave));
        if keep(t) {
            let alter = match &n.accidental {
                // 认不得的记号：保留原 alter
                Some(a) => acc_alter(a).unwrap_or(p.alter),
                None => {
                    let stop = n.tie.as_ref().is_some_and(|x| x.stop == Some(true));
                    match carry.get(&k) {
                        Some(&v) if stop => v,
                        _ => state.get(&k).copied().unwrap_or_else(|| key_alter(p.step.as_str(), key.fifths)),
                    }
                }
            };
            n.pitch.as_mut().unwrap().alter = alter;
        }
        let alter = n.pitch.as_ref().unwrap().alter;
        state.insert(k.clone(), alter);
        if n.tie.as_ref().is_some_and(|x| x.start == Some(true)) {
            out.insert(k, alter);
        }
    }
    out
}

/// 换谱号：第 `pi` 声部第 `staff` 谱表自第 `mi` 小节起改成 `clef`，到这一谱表下一次换谱号为止。
/// `reread`：符头在谱表上的位置不动、按新谱号重读音高（识别认错谱号的纠正）；否则音高不动。
#[allow(clippy::too_many_arguments)]
pub fn set_clef_at(doc: &mut ScoreDoc, si: usize, pi: usize, mi: usize, staff: f64, clef: &Clef, reread: bool, hooks: &mut dyn EditHooks) -> ModelEdit {
    let Some(part) = doc.songs.get(si).and_then(|s| s.parts.get(pi)) else { return err("me.noMeasure") };
    if part.measures.get(mi).is_none() {
        return err("me.noMeasure");
    }
    let old = clef_at(part, mi, staff);
    let mut nc = clef.clone();
    if staff > 1.0 || part.staff_count.unwrap_or(1.0) > 1.0 {
        nc.staff = Some(staff);
    }
    let m0 = &mut doc.songs[si].parts[pi].measures[mi];
    let mut a = m0.attrs.clone().unwrap_or_default();
    a.oid = Oid::NONE;
    let mut clefs: Vec<Clef> = a.clefs.take().unwrap_or_default().into_iter().filter(|c| staff_of_clef(c) != staff).collect();
    clefs.push(nc.clone());
    a.clefs = Some(clefs);
    m0.attrs = Some(a);
    if reread {
        let shift = clef_bottom(&nc) - clef_bottom(&old);
        let mut carry: HashMap<String, f64> = HashMap::new();
        let n = doc.songs[si].parts[pi].measures.len();
        for i in mi..n {
            let song = &doc.songs[si];
            let m = &song.parts[pi].measures[i];
            if i > mi && m.attrs.as_ref().and_then(|a| a.clefs.as_ref()).is_some_and(|cs| cs.iter().any(|c| staff_of_clef(c) == staff)) {
                break;
            }
            // 小节中间换了这一谱表的谱号：那之后的音不归这一段
            let cut: Vec<f64> = m
                .later_attrs
                .iter()
                .flatten()
                .filter(|la| la.attrs.clefs.as_ref().is_some_and(|cs| cs.iter().any(|c| staff_of_clef(c) == staff)))
                .map(|la| la.onset.unwrap_or_else(|| default_onset_before(m, la.after_elements)))
                .collect();
            let stop = if cut.is_empty() { f64::INFINITY } else { cut.iter().copied().fold(f64::INFINITY, js::min) };
            let key = measure_ctx(song, &song.parts[pi], i).key;
            let at = onsets(m);
            let m = &mut doc.songs[si].parts[pi].measures[i];
            for (ei, el) in m.elements.iter_mut().enumerate() {
                let Element::Chord(c) = el else { continue };
                if c.staff != staff || at.get(&ei).copied().unwrap_or(0.0) >= stop {
                    continue;
                }
                for nt in &mut c.notes {
                    let Some(p) = &nt.pitch else { continue };
                    let d = p.octave * 7.0 + diatonic(&p.step) + shift;
                    let idx = ((d % 7.0) + 7.0) % 7.0;
                    let step = js::index(idx).and_then(|i| STEPS.get(i)).cloned().unwrap_or(Step::C);
                    nt.pitch = Some(Pitch { step, alter: p.alter, octave: (d / 7.0).floor() });
                }
                hooks.forget_stem(c);
            }
            // 印出来的临时记号就是谱面上的，重读不改它的印法（不跑 `respell_measure`）
            carry = reread_alters(m, &key, Some(staff), |t| t < stop, &carry);
            if stop != f64::INFINITY {
                break;
            }
        }
    }
    hooks.forget_layout(&doc.songs[si]);
    ModelEdit::Select(vec![])
}

/// 换调号并**重读**：自第 `mi` 小节起各声部改成 `fifths`，到下一次换调号为止，没印临时记号的音按新调号重读升降。
pub fn reread_key_at(doc: &mut ScoreDoc, si: usize, mi: usize, fifths: f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    let Some(song) = doc.songs.get_mut(si) else { return err("me.noMeasure") };
    for pi in 0..song.parts.len() {
        let Some(m0) = song.parts[pi].measures.get_mut(mi) else { continue };
        let mut a = m0.attrs.clone().unwrap_or_default();
        a.oid = Oid::NONE;
        let mut k = a.key.clone().unwrap_or_else(|| fifths_key(fifths));
        k.fifths = fifths;
        a.key = Some(k);
        m0.attrs = Some(a);
        if mi == 0 {
            let mut k = song.key.clone().unwrap_or_else(|| fifths_key(fifths));
            k.fifths = fifths;
            song.key = Some(k);
        }
        let mut carry: HashMap<String, f64> = HashMap::new();
        for i in mi..song.parts[pi].measures.len() {
            if i > mi && song.parts[pi].measures[i].attrs.as_ref().is_some_and(|a| a.key.is_some()) {
                break;
            }
            let key = measure_ctx(song, &song.parts[pi], i).key;
            let m = &mut song.parts[pi].measures[i];
            carry = reread_alters(m, &key, None, |_| true, &carry);
            for el in &m.elements {
                if let Element::Chord(c) = el {
                    hooks.forget_stem(c);
                }
            }
        }
    }
    hooks.forget_layout(&doc.songs[si]);
    ModelEdit::Select(vec![])
}
