//! 小节结构：劈开 / 合并小节、换行换页、插删小节、改调号拍号速度、小节线、房子与跳转记号。
use super::*;

// ───────────────────────── 小节结构 ─────────────────────────


pub(super) fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// 小节号从 `from` 起顺着往后重排（原文是整数的才动；implicit 小节不计号）。
pub(super) fn renumber(part: &mut Part, from: usize) {
    let mut n = if from > 0 { js::parse_int(&part.measures[from - 1].number, 10.0 as i32) } else { 0.0 };
    if !n.is_finite() {
        return;
    }
    for m in part.measures.iter_mut().skip(from) {
        if !all_digits(&m.number) {
            return;
        }
        if m.implicit == Some(true) {
            continue;
        }
        n += 1.0;
        m.number = js::num_to_string(n);
    }
}

pub(super) fn voices_in(els: &[Element]) -> Vec<f64> {
    let mut v: Vec<f64> = vec![];
    for e in els {
        if !v.iter().any(|x| js::NumKey::new(*x) == js::NumKey::new(e.voice())) {
            v.push(e.voice());
        }
    }
    v
}

pub(super) fn set_onset(e: &mut Element, o: Option<f64>) {
    match e {
        Element::Chord(c) => c.onset = o,
        Element::Space(s) => s.onset = o,
    }
}

/// 插小节线：把锚点所在小节在锚点之后劈成两节。**所有声部一起劈**，要求每个声部每个声线在那一刻都有音符边界。
pub fn split_measure(doc: &mut ScoreDoc, after_id: ElementId, hooks: &mut dyn EditHooks) -> ModelEdit {
    let Some(l) = locate(doc, after_id) else { return err("me.noInsertPos") };
    let cut0 = onsets(l.measure(doc)).get(&l.index).copied().unwrap_or(0.0) + l.chord(doc).duration.divisions;
    if cut0 >= voice_length(l.measure(doc)) {
        return err("me.atMeasureEnd");
    }
    let song = l.song(doc);
    let cut_q = cut0 / measure_ctx(song, l.part(doc), l.mi).dpq;
    let cut_of = |part: &Part| cut_q * measure_ctx(song, part, l.mi).dpq;
    for part in &song.parts {
        let Some(m) = part.measures.get(l.mi) else { continue };
        let cut = cut_of(part);
        let on = onsets(m);
        for (i, el) in m.elements.iter().enumerate() {
            let Element::Chord(ch) = el else { continue };
            let at = on[&i];
            if at < cut && at + if ch.grace.is_some() { 0.0 } else { ch.duration.divisions } > cut {
                let name = part.name.as_deref().filter(|n| !n.is_empty());
                let arg: crate::base::msg::MsgArg = match name {
                    Some(n) => n.into(),
                    None => Msg::new("me.otherPart").into(),
                };
                return ModelEdit::Error(Msg::new("me.crossBar").arg("part", arg));
            }
        }
    }
    let cuts: Vec<f64> = song.parts.iter().map(cut_of).collect();
    let si = l.si;
    for (pi, cut) in cuts.into_iter().enumerate() {
        let song = &mut doc.songs[si];
        let MeasureCtx { time, dpq, .. } = measure_ctx(song, &song.parts[pi], l.mi);
        let part = &mut song.parts[pi];
        let Some(m) = part.measures.get_mut(l.mi) else { continue };
        let on = onsets(m);
        let old: Vec<Element> = std::mem::take(&mut m.elements);
        let is_kept = |i: usize, e: &Element| !matches!(e, Element::Chord(_)) || on.get(&i).copied().unwrap_or(0.0) < cut;
        let keep_idx: Vec<usize> = (0..old.len()).filter(|&i| is_kept(i, &old[i])).collect();
        let moved_idx: Vec<usize> = (0..old.len()).filter(|&i| !is_kept(i, &old[i])).collect();
        let mut moved: Vec<Element> = moved_idx.iter().map(|&i| old[i].clone()).collect();
        // 挪过去的每个声线的第一个音给显式起点（新小节里各声线从头排）
        let mut first_of: Vec<f64> = vec![];
        for k in 0..moved.len() {
            let Element::Chord(e) = &moved[k] else { continue };
            let voice = e.voice;
            let mut onset = e.onset;
            if onset.is_some() || !first_of.contains(&voice) {
                onset = Some(on.get(&moved_idx[k]).copied().unwrap_or(cut) - cut);
            }
            first_of.push(voice);
            let first_same_voice = moved.iter().position(|x| x.voice() == voice) == Some(k);
            if onset == Some(0.0) && first_same_voice && k == 0 {
                onset = None;
            }
            set_onset(&mut moved[k], onset);
        }
        let keep: Vec<Element> = keep_idx.iter().map(|&i| old[i].clone()).collect();
        let mut nm = Measure { number: m.number.clone(), elements: vec![], ..Default::default() };
        let right: Vec<Barline> = m.barlines.iter().flatten().filter(|b| b.location == BarLocation::Right).cloned().collect();
        if !right.is_empty() {
            nm.barlines = Some(right);
            m.barlines = Some(m.barlines.take().unwrap_or_default().into_iter().filter(|b| b.location != BarLocation::Right).collect());
        }
        // 文字记号、小节中间的属性按「排在第几个元素之后」挂：跟着它前面挨着的那个元素走
        let place = |a: f64| -> (bool, f64) {
            if a <= 0.0 {
                return (false, 0.0);
            }
            if a >= old.len() as f64 {
                return (!moved_idx.is_empty(), if !moved_idx.is_empty() { moved_idx.len() as f64 } else { keep_idx.len() as f64 });
            }
            let e = js::index(a).unwrap_or(0);
            match moved_idx.iter().position(|&i| i == e) {
                Some(k) => (true, k as f64),
                None => (false, keep_idx.iter().position(|&i| i == e).map_or(-1.0, |k| k as f64)),
            }
        };
        let (mut moved_dirs, mut stay) = (vec![], vec![]);
        for d in m.directions.take().unwrap_or_default() {
            let (mv, at) = place(d.after_elements.unwrap_or(0.0));
            // `{ ...d, afterElements }`：新对象
            let nd = Direction { oid: Oid::NONE, after_elements: Some(at), ..d };
            if mv {
                moved_dirs.push(nd);
            } else {
                stay.push(nd);
            }
        }
        if !moved_dirs.is_empty() {
            nm.directions = Some(moved_dirs);
        }
        m.directions = if stay.is_empty() { None } else { Some(stay) };
        let later = m.later_attrs.take();
        let (mut moved_later, mut stay_later) = (vec![], vec![]);
        for x in later.clone().unwrap_or_default() {
            let (mv, at) = place(x.after_elements);
            let nx = LaterAttrs { after_elements: at, ..x };
            if mv {
                moved_later.push(nx);
            } else {
                stay_later.push(nx);
            }
        }
        if !moved_later.is_empty() {
            nm.later_attrs = Some(moved_later);
        }
        m.later_attrs = if stay_later.is_empty() { None } else { Some(stay_later) };
        let voices = voices_in(&keep.iter().chain(moved.iter()).cloned().collect::<Vec<_>>());
        m.elements = keep;
        m.duration = None;
        nm.elements = moved;
        part.measures.insert(l.mi + 1, nm);
        renumber(part, l.mi + 1);
        for v in voices {
            rebeam(&mut part.measures[l.mi], v, time.as_ref(), dpq);
            rebeam(&mut part.measures[l.mi + 1], v, time.as_ref(), dpq);
        }
    }
    hooks.forget_layout(&doc.songs[si]);
    ModelEdit::CaretAfter(after_id)
}

pub(super) fn attrs_without_divisions(a: &MeasureAttrs) -> MeasureAttrs {
    MeasureAttrs { oid: Oid::NONE, divisions: None, ..a.clone() }
}


/// 删小节线：第 `mi` 小节与下一小节并成一节（所有声部一起并）。下一小节换了调号 / 拍号的不并。
pub fn merge_measures(doc: &mut ScoreDoc, si: usize, mi: usize, hooks: &mut dyn EditHooks) -> ModelEdit {
    let Some(song) = doc.songs.get(si) else { return err("me.noMeasure") };
    for part in &song.parts {
        let (Some(_), Some(b)) = (part.measures.get(mi), part.measures.get(mi + 1)) else { return err("me.lastBar") };
        if b.attrs.as_ref().is_some_and(|a| a.key.is_some() || a.time.is_some()) {
            return err("me.mergeKeyTime");
        }
        if let Some(d) = b.attrs.as_ref().and_then(|a| a.divisions) {
            if d != measure_ctx(song, part, mi).dpq {
                return err("me.mergeDiv");
            }
        }
    }
    let mut anchor: Option<ElementId> = None;
    let song = &mut doc.songs[si];
    for pi in 0..song.parts.len() {
        let part = &mut song.parts[pi];
        let mut b = part.measures.remove(mi + 1);
        let a = &mut part.measures[mi];
        let len = voice_length(a);
        let on_b = onsets(&b);
        let mut seen: Vec<f64> = vec![];
        for (i, e) in b.elements.iter_mut().enumerate() {
            let Element::Chord(c) = e else { continue };
            if c.onset.is_some() || !seen.contains(&c.voice) {
                c.onset = Some(on_b.get(&i).copied().unwrap_or(0.0) + len);
            }
            seen.push(c.voice);
        }
        // 接在 a 后面的第一个声线本来就从 a 的终点起，去掉多余的显式起点
        let last_a = a.elements.iter().rev().find_map(|e| e.as_chord()).map(|c| (c.id, c.voice));
        if pi == 0 {
            anchor = last_a.map(|x| x.0);
        }
        if let Some(Element::Chord(first)) = b.elements.iter_mut().find(|e| matches!(e, Element::Chord(_))) {
            if let Some((_, lv)) = last_a {
                if first.voice == lv && first.onset == Some(len) {
                    first.onset = None;
                }
            }
        }
        let a_n = a.elements.len() as f64;
        let mut dirs = a.directions.take().unwrap_or_default();
        dirs.extend(b.directions.take().unwrap_or_default().into_iter().map(|d| Direction {
            oid: Oid::NONE,
            after_elements: Some(d.after_elements.unwrap_or(0.0) + a_n),
            ..d
        }));
        a.directions = if dirs.is_empty() { None } else { Some(dirs) };
        // 下一小节开头换的谱号（等）成了这一小节中间的属性；它中间的属性、小节线照挪
        let battrs = b.attrs.as_ref().map(attrs_without_divisions).filter(|x| !x.is_empty());
        let mut later: Vec<LaterAttrs> = a.later_attrs.clone().unwrap_or_default();
        if let Some(ba) = battrs {
            later.push(LaterAttrs { after_elements: a_n, onset: Some(len), attrs: ba });
        }
        for x in b.later_attrs.take().unwrap_or_default() {
            later.push(LaterAttrs { after_elements: x.after_elements + a_n, onset: x.onset.map(|o| o + len), attrs: x.attrs });
        }
        if !later.is_empty() {
            a.later_attrs = Some(later);
        }
        for x in b.barlines.iter_mut().flatten() {
            if x.location == BarLocation::Middle {
                if let Some(ae) = &mut x.after_elements {
                    *ae += a_n;
                }
            }
        }
        a.elements.append(&mut b.elements);
        let mut bars: Vec<Barline> = a.barlines.take().unwrap_or_default().into_iter().filter(|x| x.location != BarLocation::Right).collect();
        bars.extend(b.barlines.take().unwrap_or_default().into_iter().filter(|x| x.location != BarLocation::Left));
        a.barlines = if bars.is_empty() { None } else { Some(bars) };
        a.duration = None;
        renumber(part, mi + 1);
        let MeasureCtx { key, time, dpq } = measure_ctx(song, &song.parts[pi], mi);
        let a = &mut song.parts[pi].measures[mi];
        for v in voices_in(&a.elements) {
            rebeam(a, v, time.as_ref(), dpq);
        }
        respell_measure(a, &key);
    }
    hooks.forget_layout(&doc.songs[si]);
    match anchor {
        Some(a) => ModelEdit::CaretAfter(a),
        None => ModelEdit::Select(vec![]),
    }
}

pub(super) fn print_empty(p: &Print) -> bool {
    p.new_system.is_none()
        && p.new_page.is_none()
        && p.system.is_none()
        && p.texts.is_none()
        && p.caption.is_none()
        && p.variant.is_none()
        && p.lyric_lines.is_none()
        && p.source.is_none()
        && p.text_sources.is_none()
}

pub(super) fn last_chord(m: Option<&Measure>) -> Option<ElementId> {
    m?.elements.iter().rev().find_map(|e| e.as_chord()).map(|c| c.id)
}

/// 在第 `mi` 小节之前换行 / 换页（None = 去掉）。
pub fn set_break_before(doc: &mut ScoreDoc, si: usize, mi: usize, kind: Option<BreakKind>) -> ModelEdit {
    let Some(song) = doc.songs.get_mut(si) else { return err("me.breakFirst") };
    if mi == 0 {
        return err("me.breakFirst");
    }
    let mut anchor = None;
    for (pi, part) in song.parts.iter_mut().enumerate() {
        if part.measures.get(mi).is_none() {
            continue;
        }
        if pi == 0 {
            anchor = last_chord(part.measures.get(mi - 1));
        }
        let m = &mut part.measures[mi];
        let mut p = m.print.clone().unwrap_or_default();
        p.oid = Oid::NONE;
        p.new_system = None;
        p.new_page = None;
        match kind {
            Some(BreakKind::System) => p.new_system = Some(true),
            Some(BreakKind::Page) => p.new_page = Some(true),
            _ => {}
        }
        m.print = if print_empty(&p) { None } else { Some(p) };
    }
    match anchor {
        Some(a) => ModelEdit::CaretAfter(a),
        None => ModelEdit::Select(vec![]),
    }
}

/// 本小节该有多长（按拍号；没有拍号按实际最长声线）。
pub(super) fn nominal_length(song: &Song, part: &Part, mi: usize) -> f64 {
    let MeasureCtx { time, dpq, .. } = measure_ctx(song, part, mi);
    match time {
        Some(t) => (dpq * 4.0 * t.beats) / t.beat_type,
        None => part.measures.get(mi).map_or(dpq * 4.0, voice_length),
    }
}

/// 整小节休止（声线 1，谱表 1）。
pub(super) fn whole_rest(doc: &ScoreDoc, len: f64, dpq: f64) -> Chord {
    let (t, dots) = type_of_divisions(len, dpq).unwrap_or((NoteType::Whole, 0.0));
    Chord {
        id: next_id(doc),
        rest: Some(RestInfo { measure: Some(true), ..Default::default() }),
        duration: Duration { divisions: len, kind: Some(t), dots, time_mod: None },
        voice: 1.0,
        staff: 1.0,
        ..Default::default()
    }
}

/// 在第 `mi` 小节之前插入一个空小节（`mi` = 小节数时追加在最后）：所有声部一起插，各放一个整小节休止。
pub fn insert_measure(doc: &mut ScoreDoc, si: usize, mi: usize, hooks: &mut dyn EditHooks) -> ModelEdit {
    if doc.songs.get(si).is_none() {
        return err("me.noMeasure");
    }
    let mut pick: Option<ElementId> = None;
    for pi in 0..doc.songs[si].parts.len() {
        let song = &doc.songs[si];
        let part = &song.parts[pi];
        let n = part.measures.len();
        let at = mi.min(n);
        // 拍号取插入处前面那一小节的
        let r = (if at > 0 { at - 1 } else { 0 }).min(n.saturating_sub(1));
        let len = nominal_length(song, part, r);
        let dpq_ref = measure_ctx(song, part, r).dpq;
        let rest = whole_rest(doc, len, dpq_ref);
        let rest_id = rest.id;
        let mut nm = Measure { number: String::new(), elements: vec![Element::Chord(rest)], ..Default::default() };
        // 大谱表：每行谱表各一个整小节休止
        let mut staves = 1.0;
        for k in 0..=r {
            if let Some(s) = part.measures.get(k).and_then(|m| m.attrs.as_ref()).and_then(|a| a.staves) {
                staves = s;
            }
        }
        let mut st = 2.0;
        while st <= staves {
            let mut x = whole_rest(doc, len, dpq_ref);
            x.staff = st;
            x.voice = part.measures.get(r).and_then(|m| m.elements.iter().find(|e| e.staff() == st)).map_or((st - 1.0) * 4.0 + 1.0, |e| e.voice());
            x.onset = Some(0.0);
            nm.elements.push(Element::Chord(x));
            st += 1.0;
        }
        let part = &mut doc.songs[si].parts[pi];
        // 插在第一小节前面：原来第一小节的属性挪到新的第一小节
        if at == 0 {
            if let Some(a) = part.measures.first_mut().and_then(|m| m.attrs.take()) {
                nm.attrs = Some(a);
            }
        }
        // 追加在最后：终止线挪到新的最后一小节（带反复、房号的尾线留在原处）
        if at == n && at > 0 {
            let last = &mut part.measures[at - 1];
            let is_final = |b: &Barline| b.location == BarLocation::Right && b.style == Some(BarStyle::LightHeavy) && b.repeat.is_none() && b.ending.is_none();
            let right: Vec<Barline> = last.barlines.iter().flatten().filter(|b| is_final(b)).cloned().collect();
            if !right.is_empty() {
                nm.barlines = Some(right);
                let rest: Vec<Barline> = last.barlines.take().unwrap_or_default().into_iter().filter(|b| !is_final(b)).collect();
                last.barlines = if rest.is_empty() { None } else { Some(rest) };
            }
        }
        part.measures.insert(at, nm);
        part.measures[at].number = if at > 0 {
            let p = js::parse_int(&part.measures[at - 1].number, 10);
            let base = if p == 0.0 || p.is_nan() { at as f64 } else { p };
            js::num_to_string(base + 1.0)
        } else {
            "1".to_owned()
        };
        renumber(part, at);
        if pi == 0 {
            pick = Some(rest_id);
        }
    }
    hooks.forget_layout(&doc.songs[si]);
    ModelEdit::Select(pick.into_iter().collect())
}

pub(super) fn merge_attrs_over(base: &MeasureAttrs, over: &MeasureAttrs) -> MeasureAttrs {
    MeasureAttrs {
        oid: Oid::NONE,
        divisions: over.divisions.or(base.divisions),
        key: over.key.clone().or_else(|| base.key.clone()),
        time: over.time.clone().or_else(|| base.time.clone()),
        clefs: over.clefs.clone().or_else(|| base.clefs.clone()),
        staves: over.staves.or(base.staves),
        transpose: over.transpose.clone().or_else(|| base.transpose.clone()),
        multi_rest: over.multi_rest.or(base.multi_rest),
    }
}

/// 删掉第 `from`..`to` 小节（含）：所有声部一起删；删掉的第一小节带的属性挪给后面那一小节，以它们为端点的弧与连音线一起去掉。
pub fn delete_measures(doc: &mut ScoreDoc, si: usize, from: usize, to: usize, hooks: &mut dyn EditHooks) -> ModelEdit {
    let Some(song) = doc.songs.get_mut(si) else { return err("me.noMeasure") };
    let n = song.parts.first().map_or(0, |p| p.measures.len()) as isize;
    if to as isize - from as isize + 1 >= n {
        return err("me.keepOneMeasure");
    }
    let mut gone: HashSet<ElementId> = HashSet::new();
    for part in &mut song.parts {
        let len = part.measures.len();
        let (a, b) = (from.min(len), (to + 1).min(len).max(from.min(len)));
        let removed: Vec<Measure> = part.measures[a..b].to_vec();
        for m in &removed {
            for e in &m.elements {
                gone.insert(e.id());
            }
        }
        // 删掉的小节里最早生效的属性合并给紧跟着的那一小节
        let carried = removed.iter().fold(None::<MeasureAttrs>, |acc, m| match (&acc, &m.attrs) {
            (_, None) => acc,
            (None, Some(x)) => Some(MeasureAttrs { oid: Oid::NONE, ..x.clone() }),
            (Some(a), Some(x)) => Some(merge_attrs_over(a, x)),
        });
        let has_next = to + 1 < len;
        if has_next {
            if let Some(c) = &carried {
                let next = &mut part.measures[to + 1];
                next.attrs = Some(match &next.attrs {
                    Some(x) => merge_attrs_over(c, x),
                    None => MeasureAttrs { oid: Oid::NONE, ..c.clone() },
                });
            }
        }
        // 删的是最后几小节：终止线挪给新的最后一小节
        let last_right: Vec<Barline> =
            removed.last().and_then(|m| m.barlines.as_ref()).map(|b| b.iter().filter(|x| x.location == BarLocation::Right).cloned().collect()).unwrap_or_default();
        part.measures.drain(a..b);
        if !has_next && !last_right.is_empty() {
            if let Some(last) = part.measures.last_mut() {
                let mut bars: Vec<Barline> = last.barlines.take().unwrap_or_default().into_iter().filter(|x| x.location != BarLocation::Right).collect();
                bars.extend(last_right);
                last.barlines = Some(bars);
            }
        }
        renumber(part, from.min(part.measures.len()));
    }
    // 一头删掉的延音线：留下那头的音上的 tie 标记也清掉
    let ties: Vec<(ElementId, bool)> = doc.songs[si]
        .marks
        .iter()
        .filter(|mk| mk.kind == MarkType::Tied && gone.contains(&mk.start) != gone.contains(&mk.end))
        .map(|mk| if gone.contains(&mk.start) { (mk.end, true) } else { (mk.start, false) })
        .collect();
    for (other, start_gone) in ties {
        if let Some(o) = locate(doc, other) {
            for nt in &mut o.chord_mut(doc).notes {
                if let Some(t) = &mut nt.tie {
                    if start_gone {
                        t.stop = None;
                    } else {
                        t.start = None;
                    }
                }
            }
        }
    }
    doc.songs[si].marks.retain(|m| !gone.contains(&m.start) && !gone.contains(&m.end));
    hooks.forget_layout(&doc.songs[si]);
    let p0 = doc.songs[si].parts.first();
    let after = p0.and_then(|p| p.measures.get(from.min(p.measures.len().max(1) - 1))).and_then(|m| m.elements.iter().find_map(|e| e.as_chord())).map(|c| c.id);
    ModelEdit::Select(after.into_iter().collect())
}

/// 从第 `mi` 小节起换调号（音高不动，临时记号的印法到下一次换调号为止重算）。
pub fn set_key_at(doc: &mut ScoreDoc, si: usize, mi: usize, fifths: f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    let Some(song) = doc.songs.get_mut(si) else { return err("me.noMeasure") };
    for pi in 0..song.parts.len() {
        let Some(m) = song.parts[pi].measures.get_mut(mi) else { continue };
        let mut a = m.attrs.clone().unwrap_or_default();
        a.oid = Oid::NONE;
        let mut k = a.key.clone().unwrap_or_else(|| fifths_key(fifths));
        k.fifths = fifths;
        a.key = Some(k);
        m.attrs = Some(a);
        if mi == 0 {
            let mut k = song.key.clone().unwrap_or_else(|| fifths_key(fifths));
            k.fifths = fifths;
            song.key = Some(k);
        }
        for i in mi..song.parts[pi].measures.len() {
            if i > mi && song.parts[pi].measures[i].attrs.as_ref().is_some_and(|a| a.key.is_some()) {
                break;
            }
            let key = measure_ctx(song, &song.parts[pi], i).key;
            respell_measure(&mut song.parts[pi].measures[i], &key);
        }
    }
    hooks.forget_layout(&doc.songs[si]);
    ModelEdit::Select(vec![])
}

/// 从第 `mi` 小节起换拍号（小节里的音不动）。
pub fn set_time_at(doc: &mut ScoreDoc, si: usize, mi: usize, beats: f64, beat_type: f64, hooks: &mut dyn EditHooks) -> ModelEdit {
    let Some(song) = doc.songs.get_mut(si) else { return err("me.noMeasure") };
    if !(beats > 0.0 && [1.0, 2.0, 4.0, 8.0, 16.0, 32.0].contains(&beat_type)) {
        return err("me.timeFormat");
    }
    let t = Time { beats, beat_type, symbol: None, parenthesized: None };
    for pi in 0..song.parts.len() {
        let Some(m) = song.parts[pi].measures.get_mut(mi) else { continue };
        let mut a = m.attrs.clone().unwrap_or_default();
        a.oid = Oid::NONE;
        a.time = Some(t.clone());
        m.attrs = Some(a);
        if mi == 0 {
            song.time = Some(t.clone());
        }
        let MeasureCtx { time, dpq, .. } = measure_ctx(song, &song.parts[pi], mi);
        for i in mi..song.parts[pi].measures.len() {
            let x = &mut song.parts[pi].measures[i];
            if i > mi && x.attrs.as_ref().is_some_and(|a| a.time.is_some()) {
                break;
            }
            for v in voices_in(&x.elements) {
                rebeam(x, v, time.as_ref(), dpq);
            }
        }
    }
    hooks.forget_layout(&doc.songs[si]);
    ModelEdit::Select(vec![])
}

/// 第 `mi` 小节开头的速度记号（♩ = bpm）；bpm 为 0 = 去掉。只挂在第一声部上。
pub fn set_tempo_at(doc: &mut ScoreDoc, si: usize, mi: usize, bpm: f64) -> ModelEdit {
    let Some(m) = doc.songs.get_mut(si).and_then(|s| s.parts.first_mut()).and_then(|p| p.measures.get_mut(mi)) else { return err("me.noMeasure") };
    let mut rest: Vec<Direction> = m
        .directions
        .take()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| !(d.kind == "metronome" && d.after_elements.is_none_or(|a| a == 0.0 || a.is_nan())))
        .collect();
    if bpm > 0.0 {
        let mut d = Direction::of("metronome");
        d.tempo = Some(Metronome { beat_unit: Some(NoteType::Quarter), per_minute: Some(bpm), ..Default::default() });
        d.sound = Some(Sound { tempo: Some(bpm), ..Default::default() });
        rest.insert(0, d);
    }
    m.directions = if rest.is_empty() { None } else { Some(rest) };
    ModelEdit::Select(vec![])
}

/// 第 `mi` 小节的小节线样式：反复开始在小节头（左线），其余在小节尾（右线）。所有声部一起改。
pub fn set_bar_kind(doc: &mut ScoreDoc, si: usize, mi: usize, kind: &str) -> ModelEdit {
    let Some(song) = doc.songs.get_mut(si) else { return err("me.noMeasure") };
    // 已经是这种线：再来一次就去掉，换回普通小节线（第一声部说了算，各声部一致）
    let on = song.parts.first().and_then(|p| p.measures.get(mi)).and_then(|m| m.barlines.as_ref()).is_some_and(|bars| {
        bars.iter().any(|b| match kind {
            "repeatStart" => b.location == BarLocation::Left && b.repeat == Some(RepeatDir::Forward),
            "repeatEnd" => b.location == BarLocation::Right && b.repeat == Some(RepeatDir::Backward),
            "double" => b.location == BarLocation::Right && b.repeat.is_none() && b.style == Some(BarStyle::LightLight),
            "final" => b.location == BarLocation::Right && b.repeat.is_none() && b.style == Some(BarStyle::LightHeavy),
            _ => false,
        })
    });
    let drop = on || kind == "single";
    for part in &mut song.parts {
        let Some(m) = part.measures.get_mut(mi) else { continue };
        let loc = if kind == "repeatStart" { BarLocation::Left } else { BarLocation::Right };
        let mut bars = m.barlines.take().unwrap_or_default();
        let old = bars.iter().position(|b| b.location == loc).map(|i| bars.remove(i));
        let mut b = old.unwrap_or_else(|| Barline::at(loc.clone()));
        b.oid = Oid::NONE;
        b.location = loc;
        b.style = None;
        b.repeat = None;
        match kind {
            _ if drop => {}
            "double" => b.style = Some(BarStyle::LightLight),
            "final" => b.style = Some(BarStyle::LightHeavy),
            "repeatEnd" => {
                b.style = Some(BarStyle::LightHeavy);
                b.repeat = Some(RepeatDir::Backward);
            }
            "repeatStart" => {
                b.style = Some(BarStyle::HeavyLight);
                b.repeat = Some(RepeatDir::Forward);
            }
            _ => {}
        }
        let keep = !drop || b.ending.is_some() || b.jump.as_deref().is_some_and(|j| !j.is_empty());
        if keep {
            bars.push(b);
        }
        m.barlines = if bars.is_empty() { None } else { Some(bars) };
    }
    ModelEdit::Select(vec![])
}

/// 房号：第 `from`..`to` 小节标成第 `n` 房（已是就去掉）。所有声部一起标。
pub fn toggle_ending(doc: &mut ScoreDoc, si: usize, from: usize, to: usize, n: f64) -> ModelEdit {
    let Some(song) = doc.songs.get_mut(si) else { return err("me.noMeasure") };
    let cur = song.parts.first().and_then(|p| p.measures.get(from)).and_then(|m| m.barlines.as_ref()).and_then(|b| {
        b.iter().find(|x| x.location == BarLocation::Left && x.ending.as_ref().is_some_and(|e| e.kind == EndingType::Start))
    });
    let on = cur.is_some_and(|c| c.ending.as_ref().unwrap().numbers.contains(&n));
    for part in &mut song.parts {
        for (i, loc, kind) in [(from, BarLocation::Left, EndingType::Start), (to, BarLocation::Right, EndingType::Stop)] {
            let Some(m) = part.measures.get_mut(i) else { continue };
            let mut bars = m.barlines.take().unwrap_or_default();
            let old = bars.iter().position(|b| b.location == loc).map(|i| bars.remove(i));
            let mut b = old.unwrap_or_else(|| Barline::at(loc.clone()));
            b.oid = Oid::NONE;
            b.location = loc;
            if on {
                b.ending = None;
            } else {
                // 最后一房不封口（`discontinue`），前面的房封口
                let t = if kind == EndingType::Stop && n > 1.0 { EndingType::Discontinue } else { kind };
                b.ending = Some(Ending::new(vec![n], t, None));
            }
            let keep = b.style.is_some() || b.repeat.is_some() || b.ending.is_some() || b.jump.as_deref().is_some_and(|j| !j.is_empty());
            if keep {
                bars.push(b);
            }
            m.barlines = if bars.is_empty() { None } else { Some(bars) };
        }
    }
    ModelEdit::Select(vec![])
}

/// 跳转记号：segno / coda 挂在小节头，D.C. / D.S. / Fine 挂在小节尾（带 `<sound>`）。已有就去掉。
pub fn toggle_jump(doc: &mut ScoreDoc, si: usize, mi: usize, kind: &str) -> ModelEdit {
    let Some(m) = doc.songs.get_mut(si).and_then(|s| s.parts.first_mut()).and_then(|p| p.measures.get_mut(mi)) else { return err("me.noMeasure") };
    let end = matches!(kind, "dc" | "ds" | "fine");
    let text = match kind {
        "dc" => "D.C.",
        "ds" => "D.S.",
        "fine" => "Fine",
        _ => "",
    };
    let is = |d: &Direction| if kind == "segno" || kind == "coda" { d.kind == kind } else { d.kind == "words" && d.text.as_deref() == Some(text) };
    let mut dirs = m.directions.take().unwrap_or_default();
    if dirs.iter().any(is) {
        dirs.retain(|d| !is(d));
    } else {
        let at = if end { m.elements.len() as f64 } else { 0.0 };
        let d = if kind == "segno" || kind == "coda" {
            let mut d = Direction::of(kind);
            d.after_elements = Some(at);
            d.sound = Some(if kind == "segno" {
                Sound { segno: Some("segno".into()), ..Default::default() }
            } else {
                Sound { coda: Some("coda".into()), ..Default::default() }
            });
            d
        } else {
            let mut d = Direction::of("words");
            d.text = Some(text.into());
            d.after_elements = Some(at);
            d.sound = Some(match kind {
                "dc" => Sound { dacapo: Some(true), ..Default::default() },
                "ds" => Sound { dalsegno: Some("segno".into()), ..Default::default() },
                _ => Sound { fine: Some(true), ..Default::default() },
            });
            d
        };
        dirs.push(d);
    }
    m.directions = if dirs.is_empty() { None } else { Some(dirs) };
    ModelEdit::Select(vec![])
}
