//! 时值：时值类型与 divisions 换算、符杠重排、改时值 / 附点 / 增时线、连音、倚音与杠组。
use super::*;

// ───────────────────────── 时值 ─────────────────────────

pub(super) const TYPES: [(NoteType, f64); 7] = [
    (NoteType::Whole, 4.0),
    (NoteType::Half, 2.0),
    (NoteType::Quarter, 1.0),
    (NoteType::Eighth, 0.5),
    (NoteType::N16th, 0.25),
    (NoteType::N32nd, 0.125),
    (NoteType::N64th, 0.0625),
];

/// divisions → 符号时值（带至多两个附点）；写不出为 None。
pub fn type_of_divisions(div: f64, dpq: f64) -> Option<(NoteType, f64)> {
    let q = div / dpq;
    for (t, base) in TYPES.iter() {
        for dots in 0..=2 {
            let len = base * (2.0 - 0.5f64.powi(dots));
            if (len - q).abs() < 1e-9 {
                return Some((t.clone(), dots as f64));
            }
        }
    }
    None
}

pub(super) fn scale_hx(offset: &mut Option<f64>, onset: &mut Option<f64>, k: f64) {
    if let Some(o) = offset {
        *o *= k;
    }
    if let Some(o) = onset {
        *o *= k;
    }
}

/// 整个声部的时值单位放大 `k` 倍。
pub fn scale_part_divisions(part: &mut Part, k: f64) {
    let truthy = |x: Option<f64>| x.is_some_and(|d| d != 0.0 && !d.is_nan());
    for m in &mut part.measures {
        if let Some(a) = &mut m.attrs {
            if truthy(a.divisions) {
                a.divisions = a.divisions.map(|d| d * k);
            }
        }
        for la in m.later_attrs.iter_mut().flatten() {
            if let Some(o) = &mut la.onset {
                *o *= k;
            }
            if truthy(la.attrs.divisions) {
                la.attrs.divisions = la.attrs.divisions.map(|d| d * k);
            }
        }
        if let Some(d) = &mut m.duration {
            *d *= k;
        }
        for d in m.directions.iter_mut().flatten() {
            scale_hx(&mut d.offset, &mut d.onset, k);
        }
        for el in &mut m.elements {
            match el {
                Element::Chord(c) => {
                    c.duration.divisions *= k;
                    if let Some(o) = &mut c.onset {
                        *o *= k;
                    }
                    if let Some(h) = &mut c.harmony {
                        scale_hx(&mut h.offset, &mut h.onset, k);
                    }
                    for h in c.later_harmonies.iter_mut().flatten() {
                        scale_hx(&mut h.offset, &mut h.onset, k);
                    }
                }
                Element::Space(s) => {
                    if let Some(d) = &mut s.duration {
                        d.divisions *= k;
                    }
                    if let Some(o) = &mut s.onset {
                        *o *= k;
                    }
                    if let Some(h) = &mut s.harmony {
                        scale_hx(&mut h.offset, &mut h.onset, k);
                    }
                }
            }
        }
    }
}

pub(super) fn is_integer(x: f64) -> bool {
    x.is_finite() && x.trunc() == x
}

/// `want` 不是整数时，把声部单位放大到够用的最小倍数，返回放大后的值。
pub(super) fn fit_divisions(part: &mut Part, want: f64) -> f64 {
    if is_integer(want) {
        return want;
    }
    for k in [2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0] {
        if is_integer(js::round(want * k * 1e6) / 1e6) {
            scale_part_divisions(part, k);
            return js::round(want * k);
        }
    }
    want
}

/// 按新的 divisions 改时值（连音不改）。
pub(super) fn set_divisions(ch: &mut Chord, div: f64, dpq: f64) -> Option<Msg> {
    if ch.duration.time_mod.is_some() {
        return Some(Msg::new("me.tupletDur"));
    }
    if !is_integer(div) || div <= 0.0 {
        return Some(Msg::new("me.divCoarse"));
    }
    let Some((t, dots)) = type_of_divisions(div, dpq) else { return Some(Msg::new("me.durInvalid")) };
    ch.duration.divisions = div;
    ch.duration.kind = Some(t);
    ch.duration.dots = dots;
    None
}

pub(super) fn beam_level(t: Option<&NoteType>) -> f64 {
    match t.map_or("quarter", |t| t.as_str()) {
        "eighth" => 1.0,
        "16th" => 2.0,
        "32nd" => 3.0,
        "64th" => 4.0,
        "128th" => 5.0,
        _ => 0.0,
    }
}

/// 重排一小节一个声线的符杠：同一拍里连着的八分及更短的音连成一组（复拍子三个八分一组），休止断开。
pub fn rebeam(measure: &mut Measure, voice: f64, time: Option<&Time>, dpq: f64) {
    let group = if time.is_some_and(|t| t.beat_type == 8.0 && t.beats % 3.0 == 0.0) { dpq * 1.5 } else { dpq };
    // (元素下标, 起点, 层数)
    let mut chords: Vec<(usize, f64, f64)> = vec![];
    let mut at = 0.0;
    for (i, el) in measure.elements.iter().enumerate() {
        let Element::Chord(c) = el else { continue };
        if c.voice != voice {
            continue;
        }
        if let Some(o) = c.onset {
            at = o;
        }
        if c.grace.is_some() {
            continue;
        }
        let lv = if c.rest.is_some() || c.duration.time_mod.is_some() { 0.0 } else { beam_level(c.duration.kind.as_ref()) };
        chords.push((i, at, lv));
        at += c.duration.divisions;
    }
    fn ch(m: &mut Measure, i: usize) -> &mut Chord {
        match &mut m.elements[i] {
            Element::Chord(c) => c,
            _ => unreachable!(),
        }
    }
    let mut i = 0;
    while i < chords.len() {
        let g = (chords[i].1 / group).floor();
        let mut j = i;
        while j < chords.len() && chords[j].2 > 0.0 && (chords[j].1 / group).floor() == g {
            j += 1;
        }
        if j == i {
            let c = ch(measure, chords[i].0);
            if c.duration.time_mod.is_none() {
                c.beams = None;
            }
            i += 1;
            continue;
        }
        let run = &chords[i..j];
        if run.len() < 2 {
            ch(measure, run[0].0).beams = None;
        } else {
            for (k, c) in run.iter().enumerate() {
                let mut beams = vec![];
                let mut level = 1.0;
                while level <= c.2 {
                    let prev = k > 0 && run[k - 1].2 >= level;
                    let next = k + 1 < run.len() && run[k + 1].2 >= level;
                    beams.push(if prev && next {
                        BeamVal::Continue
                    } else if prev {
                        BeamVal::End
                    } else if next {
                        BeamVal::Begin
                    } else if k == 0 {
                        BeamVal::ForwardHook
                    } else {
                        BeamVal::BackwardHook
                    });
                    level += 1.0;
                }
                ch(measure, c.0).beams = Some(beams);
            }
        }
        i = j;
    }
}

/// 改时值的公用一步：改完这一小节这个声线的符杠重排、整曲版面坐标作废。
pub(super) fn retime(doc: &mut ScoreDoc, ids: &[ElementId], f: impl Fn(&Chord, f64) -> f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    let locs: Vec<ChordLoc> = chords_of(doc, ids).into_iter().filter(|l| l.chord(doc).grace.is_none()).collect();
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    for l in &locs {
        let want = f(l.chord(doc), ctx_of(doc, l).dpq);
        let div = fit_divisions(&mut doc.songs[l.si].parts[l.pi], want);
        let dpq = ctx_of(doc, l).dpq;
        if let Some(e) = set_divisions(l.chord_mut(doc), div, dpq) {
            return ModelEdit::Error(e);
        }
    }
    let mut seen: HashSet<(usize, usize, usize, js::NumKey)> = HashSet::new();
    for l in &locs {
        let voice = l.chord(doc).voice;
        if !seen.insert((l.si, l.pi, l.mi, js::NumKey::new(voice))) {
            continue;
        }
        let MeasureCtx { time, dpq, .. } = ctx_of(doc, l);
        let m = l.measure_mut(doc);
        rebeam(m, voice, time.as_ref(), dpq);
        m.duration = None;
    }
    for si in songs_of(&locs) {
        hooks.forget_layout(&doc.songs[si]);
    }
    ModelEdit::Select(ids_of(doc, &locs))
}

pub(super) fn dot_factor(dots: f64) -> f64 {
    2.0 - 0.5f64.powf(dots)
}

/// 附点：加一个或去掉（去掉时全部去掉）。
pub fn toggle_dot(doc: &mut ScoreDoc, ids: &[ElementId], hooks: &mut dyn EditHooks) -> ModelEdit {
    retime(
        doc,
        ids,
        |ch, _| {
            let base = ch.duration.divisions / dot_factor(ch.duration.dots);
            if ch.duration.dots != 0.0 && !ch.duration.dots.is_nan() {
                base
            } else {
                base * 1.5
            }
        },
        hooks,
    )
}

/// 时值减半 / 加倍（附点照留）。
pub fn scale_duration(doc: &mut ScoreDoc, ids: &[ElementId], factor: f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    retime(doc, ids, |ch, _| ch.duration.divisions * factor, hooks)
}

/// 增时线：多一拍（一个四分音符）。
pub fn add_beat(doc: &mut ScoreDoc, id: ElementId, hooks: &mut dyn EditHooks) -> ModelEdit {
    retime(doc, &[id], |ch, dpq| ch.duration.divisions + dpq, hooks)
}

// ───────────────────────── 连音 ─────────────────────────

/// 连音的默认比例：二连、四连占 3，其余占小于 n 的最大 2 的幂（3→2、5→4、6→4、7→4），同 123 的表。
pub fn tuplet_normal(n: f64) -> f64 {
    if n == 2.0 || n == 4.0 {
        return 3.0;
    }
    let mut p = 1.0;
    while p * 2.0 < n {
        p *= 2.0;
    }
    p
}

/// 选中的几个音（同一小节、同一声线）做成连音，已经是同一组连音就拆回去。
pub fn toggle_tuplet(doc: &mut ScoreDoc, ids: &[ElementId], hooks: &mut dyn EditHooks) -> ModelEdit {
    let mut locs: Vec<ChordLoc> = chords_of(doc, ids).into_iter().filter(|l| l.chord(doc).grace.is_none()).collect();
    locs.sort_by_key(|l| l.index);
    if locs.len() < 2 {
        return err("ve.tupletTwo");
    }
    let f = locs[0];
    let fv = f.chord(doc).voice;
    if locs.iter().any(|l| l.mkey() != f.mkey() || l.chord(doc).voice != fv) {
        return err("me.tupletSame");
    }
    let (first, last) = (f.chord(doc).id, locs[locs.len() - 1].chord(doc).id);
    let mark = doc.songs[f.si].marks.iter().position(|m| m.kind == MarkType::Tuplet && m.start == first && m.end == last);
    if let Some(mk) = mark {
        // 拆回去：时值还原、去掉比例与括号
        for l in &locs {
            let Some(tm) = l.chord(doc).duration.time_mod.clone() else { continue };
            let want = (l.chord(doc).duration.divisions * tm.actual) / tm.normal;
            let v = fit_divisions(&mut doc.songs[l.si].parts[l.pi], want);
            let d = &mut l.chord_mut(doc).duration;
            d.divisions = v;
            d.time_mod = None;
        }
        doc.songs[f.si].marks.remove(mk);
    } else {
        if locs.iter().any(|l| l.chord(doc).duration.time_mod.is_some()) {
            return err("me.tupletAlready");
        }
        let n = locs.len() as f64;
        let normal = tuplet_normal(n);
        for l in &locs {
            // 放大单位（`fit_divisions` 可能整声部乘一倍）后再按当前值算，前面改过的也一起放大了，比例不变
            let want = (l.chord(doc).duration.divisions * normal) / n;
            let v = fit_divisions(&mut doc.songs[l.si].parts[l.pi], want);
            let d = &mut l.chord_mut(doc).duration;
            d.divisions = v;
            d.time_mod = Some(TimeMod { actual: n, normal, normal_type: None });
        }
        let mut mk = Mark::new(MarkType::Tuplet, first, last);
        mk.tuplet_actual = Some(n);
        mk.tuplet_normal = Some(normal);
        doc.songs[f.si].marks.push(mk);
    }
    let song = &doc.songs[f.si];
    let MeasureCtx { time, dpq, .. } = measure_ctx(song, &song.parts[f.pi], f.mi);
    let m = f.measure_mut(doc);
    rebeam(m, fv, time.as_ref(), dpq);
    m.duration = None;
    hooks.forget_layout(&doc.songs[f.si]);
    ModelEdit::Select(ids_of(doc, &locs))
}

/// 倚音 ↔ 正音：倚音改成正音按它印的时值占拍；正音改成倚音不占拍（照印的时值，八分的带斜线）。
pub fn toggle_grace(doc: &mut ScoreDoc, ids: &[ElementId], hooks: &mut dyn EditHooks) -> ModelEdit {
    let locs: Vec<ChordLoc> = chords_of(doc, ids).into_iter().filter(|l| l.chord(doc).rest.is_none()).collect();
    if locs.is_empty() {
        return err("ve.selectNote");
    }
    let on = locs.iter().all(|l| l.chord(doc).grace.is_some());
    for l in &locs {
        let dpq = ctx_of(doc, l).dpq;
        if on {
            let (kind, dots) = {
                let c = l.chord_mut(doc);
                c.grace = None;
                (c.duration.kind.clone().unwrap_or(NoteType::Eighth), c.duration.dots)
            };
            let base = TYPES.iter().find(|(t, _)| *t == kind).map_or(0.5, |x| x.1);
            let div = fit_divisions(&mut doc.songs[l.si].parts[l.pi], base * dpq * dot_factor(dots));
            l.chord_mut(doc).duration.divisions = div;
        } else {
            let c = l.chord_mut(doc);
            c.grace = Some(if c.duration.kind == Some(NoteType::Eighth) { GraceInfo { slash: Some(true), ..Default::default() } } else { GraceInfo::default() });
            if c.duration.kind.is_none() {
                c.duration.kind = Some(NoteType::Eighth);
            }
        }
        let MeasureCtx { time, dpq, .. } = ctx_of(doc, l);
        let voice = l.chord(doc).voice;
        let m = l.measure_mut(doc);
        rebeam(m, voice, time.as_ref(), dpq);
        m.duration = None;
    }
    for si in songs_of(&locs) {
        hooks.forget_layout(&doc.songs[si]);
    }
    ModelEdit::Select(ids_of(doc, &locs))
}

/// 符杠组：选中音所在的那一组连杠的音（同小节同声线、`beams` 连着的一串）。原文没写 `<beam>` 时按 `rebeam` 同一口径划。
pub fn beam_group_of(doc: &ScoreDoc, id: ElementId) -> Vec<ElementId> {
    let Some(l) = locate(doc, id) else { return vec![] };
    let me = l.chord(doc);
    let m = l.measure(doc);
    let run: Vec<(usize, &Chord)> =
        m.elements.iter().enumerate().filter_map(|(i, e)| e.as_chord().filter(|c| c.voice == me.voice && c.grace.is_none()).map(|c| (i, c))).collect();
    let Some(k) = run.iter().position(|(i, _)| *i == l.index) else { return vec![me.id] };
    let has_beams = |c: &Chord| c.beams.as_ref().is_some_and(|b| !b.is_empty());
    let ids = |a: usize, b: usize| run[a..=b].iter().map(|(_, c)| c.id).collect::<Vec<_>>();
    if run.iter().any(|(_, c)| has_beams(c)) {
        if !has_beams(me) {
            return vec![me.id];
        }
        let first = |c: &Chord| c.beams.as_ref().and_then(|b| b.first()).cloned();
        let mut a = k;
        while a > 0 && first(run[a].1) != Some(BeamVal::Begin) && has_beams(run[a - 1].1) {
            a -= 1;
        }
        let mut b = k;
        while b + 1 < run.len() && first(run[b].1) != Some(BeamVal::End) && has_beams(run[b + 1].1) {
            b += 1;
        }
        return ids(a, b);
    }
    let MeasureCtx { time, dpq, .. } = ctx_of(doc, &l);
    let group = match &time {
        Some(t) if t.beat_type == 8.0 && t.beats % 3.0 == 0.0 => dpq * 1.5,
        _ => dpq,
    };
    let os = onsets(m);
    let flagged = |c: &Chord| c.rest.is_none() && c.duration.time_mod.is_none() && c.duration.divisions < dpq;
    if !flagged(me) {
        return vec![me.id];
    }
    let beat = |i: usize| (os.get(&i).copied().unwrap_or(0.0) / group).floor();
    let mine = beat(l.index);
    let mut a = k;
    while a > 0 && flagged(run[a - 1].1) && beat(run[a - 1].0) == mine {
        a -= 1;
    }
    let mut b = k;
    while b + 1 < run.len() && flagged(run[b + 1].1) && beat(run[b + 1].0) == mine {
        b += 1;
    }
    ids(a, b)
}
