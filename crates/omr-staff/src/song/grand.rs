//! 大谱表：花括号括着的上下两个槽位合成一个两谱表的声部（钢琴）。各槽位照常按「一行谱一个槽位」拼完、标完弧，最后一步才合：
//! 下谱表的事件记第 2 谱表、声部号加 4（同 MusicXML 惯例的 5、6），圆滑线号加 [`SLUR_NUMBERS`]（两行各开一条长弧时号不撞），
//! 下谱表小节起头的谱号进 `staff_attrs`（连同下谱表自己读到的调号、拍号）、行中换的谱号进 `mid`（都记第 2 谱表）；调号、拍号两谱表共用，上面那行没读出的取下面那行的。
use super::*;
use dolce_omr_core::sheet::music::ClefSign;

/// 哪几对相邻槽位（上面那个的下标）合成大谱表：同时印着这两个槽位的系统里，过半认出了花括号的；
/// 全曲一处花括号都没认出时，退到「相邻两槽位一个 G 谱号一个 F 谱号、都不带歌词」（花括号没认出的钢琴伴奏）。
pub(super) fn grand_pairs(pages: &[Page], slots_all: &[Vec<usize>], profiles: &[Vec<StaffProfile>], nparts: usize) -> Vec<usize> {
    let mut braced = vec![0usize; nparts];
    let mut both = vec![0usize; nparts];
    let mut sys_no = 0;
    for page in pages {
        for sys in &page.layout.systems {
            let slots = &slots_all[sys_no];
            for k in 0..slots.len().saturating_sub(1) {
                if slots[k + 1] == slots[k] + 1 {
                    both[slots[k]] += 1;
                    if sys.braces.contains(&k) {
                        braced[slots[k]] += 1;
                    }
                }
            }
            sys_no += 1;
        }
    }
    if braced.iter().any(|&b| b > 0) {
        return (0..nparts.saturating_sub(1)).filter(|&u| braced[u] * 2 > both[u]).collect();
    }
    // 各槽位的谱号（众数）与有没有词（过半）
    let mut clefs: Vec<Vec<Clef>> = vec![Vec::new(); nparts];
    let mut lyric = vec![(0usize, 0usize); nparts];
    for (rows, slots) in profiles.iter().zip(slots_all) {
        for (t, &u) in rows.iter().zip(slots) {
            clefs[u].extend(t.clef);
            lyric[u].0 += t.lyric as usize;
            lyric[u].1 += 1;
        }
    }
    let sign = |u: usize| {
        let mut c: Vec<(ClefSign, usize)> = Vec::new();
        for x in &clefs[u] {
            match c.iter_mut().find(|e| e.0 == x.sign) {
                Some(e) => e.1 += 1,
                None => c.push((x.sign, 1)),
            }
        }
        c.into_iter().max_by_key(|e| e.1).map(|e| e.0)
    };
    let sung = |u: usize| lyric[u].0 * 2 > lyric[u].1;
    let mut out = Vec::new();
    let mut u = 0;
    while u + 1 < nparts {
        if sign(u) == Some(ClefSign::G) && sign(u + 1) == Some(ClefSign::F) && !sung(u) && !sung(u + 1) {
            out.push(u);
            u += 2;
        } else {
            u += 1;
        }
    }
    out
}

/// 两手接力的琶音：一小节里左手弹完右手接着弹（谱面不印休止），各行自己从小节头数起拍，后接的那只手起早了。
/// 两行都不满拍、合起来正好满拍，且一行的音整个在另一行的右边：靠右的那行整体顺移到另一行弹完之后。
fn relay(up: &mut Measure, low: &mut Measure, full: u32) {
    let len = |m: &Measure| m.events.iter().map(|e| e.onset + e.divisions()).max().unwrap_or(0);
    let xs = |m: &Measure| {
        let v: Vec<f64> = m.events.iter().flat_map(|e| &e.src).filter_map(|h| h.src.at).map(|a| a.rect.cx()).collect();
        v.iter().copied().reduce(f64::min).zip(v.iter().copied().reduce(f64::max))
    };
    let (a, b) = (len(up), len(low));
    let (Some((u0, u1)), Some((l0, l1))) = (xs(up), xs(low)) else { return };
    if a == 0 || b == 0 || a + b != full {
        return;
    }
    let (late, by) = if u0 > l1 {
        (up, b)
    } else if l0 > u1 {
        (low, a)
    } else {
        return;
    };
    late.events.iter_mut().for_each(|e| e.onset += by);
    late.mid.iter_mut().filter_map(|m| m.onset.as_mut()).for_each(|o| *o += by);
}

/// MusicXML 圆滑线号（`number-level`）的上限。
const SLUR_NUMBER_MAX: u8 = 16;

/// 合并：`pairs` 是上面那个槽位的下标；`cross` 是跨谱表弧。回合并后的声部，与各槽位落到（第几声部, 第几谱表）。
pub(super) fn merge(parts: Vec<Part>, pairs: &[usize], cross: &[super::spans::CrossSpan]) -> (Vec<Part>, Vec<(usize, u8)>) {
    let n = parts.len();
    let mut out: Vec<Part> = Vec::new();
    let mut at = vec![(0usize, 1u8); n];
    let mut it = parts.into_iter().enumerate().peekable();
    while let Some((u, mut upper)) = it.next() {
        at[u] = (out.len(), 1);
        upper.staves = 1;
        if pairs.contains(&u) {
            if let Some((l, lower)) = it.next() {
                at[l] = (out.len(), 2);
                upper.staves = 2;
                let mut upper_lens: Vec<usize> = Vec::with_capacity(upper.measures.len());
                let mut time = None;
                for (m, mut low) in upper.measures.iter_mut().zip(lower.measures) {
                    time = m.attrs.time.or(low.attrs.time).or(time);
                    if let Some(t) = time {
                        relay(m, &mut low, measure_divisions(t));
                    }
                    upper_lens.push(m.events.len());
                    // 上面那行这一系统没印（拼接补的空小节，分谱合订里低音谱号的分谱落在下谱表槽位）：小节线、反复、房子取下面那行的
                    if m.events.is_empty() {
                        m.right = m.right.or(low.right);
                        m.repeat_end |= low.repeat_end;
                        m.repeat_start |= low.repeat_start;
                        m.ending_start = m.ending_start.take().or(low.ending_start);
                        m.ending_stop = m.ending_stop.take().or(low.ending_stop);
                        m.multi_rest = low.multi_rest;
                    }
                    // 调号、拍号两谱表共用：上面那行没读出、下面那行读出了的取下面的（不然合成大谱表后丢了）
                    m.attrs.key = m.attrs.key.or(low.attrs.key);
                    m.attrs.time = m.attrs.time.or(low.attrs.time);
                    // 下谱表自己读到的调号、拍号也记一份（写出端只取谱号；分谱合订切开时按谱表各自跟，见 `partbook::one_staff`）
                    if low.attrs.clef.is_some() || low.attrs.key.is_some() || low.attrs.time.is_some() {
                        m.staff_attrs.push(Attrs { clef: low.attrs.clef, key: low.attrs.key, time: low.attrs.time, staff: 2, onset: None });
                    }
                    m.mid.extend(low.mid.into_iter().filter_map(|a| a.clef.map(|c| Attrs { clef: Some(c), staff: 2, onset: a.onset, ..Attrs::default() })));
                    m.events.extend(low.events.into_iter().map(|mut e| {
                        e.staff = 2;
                        e.voice += 4;
                        for s in e.spans.iter_mut().filter(|s| s.kind == SpanKind::Slur) {
                            s.number += SLUR_NUMBERS;
                        }
                        e
                    }));
                }
                // 跨谱表弧另用一段号（上谱表 1..=N、下谱表 N+1..=2N 之后到 MusicXML 的上限 16）；开着的按（小节, 拍位）收，同一小节里前一条收了号就能再用
                let mut open: Vec<(u8, (usize, u32))> = Vec::new();
                for cs in cross.iter().filter(|cs| (cs.p1 == u && cs.p2 == l) || (cs.p1 == l && cs.p2 == u)) {
                    let (Some(&n1), Some(&n2)) = (upper_lens.get(cs.m1), upper_lens.get(cs.m2)) else { continue };
                    let e1 = if cs.p1 == l { n1 + cs.e1 } else { cs.e1 };
                    let e2 = if cs.p2 == l { n2 + cs.e2 } else { cs.e2 };
                    let (Some(a), Some(b)) = (upper.measures[cs.m1].events.get(e1), upper.measures[cs.m2].events.get(e2)) else { continue };
                    let (start, end) = ((cs.m1, a.onset), (cs.m2, b.onset));
                    open.retain(|o| o.1 >= start);
                    let Some(number) = (SLUR_NUMBERS * 2 + 1..=SLUR_NUMBER_MAX).find(|n| !open.iter().any(|o| o.0 == *n)) else { continue };
                    open.push((number, end));
                    let mark = SpanMark { kind: SpanKind::Slur, start: true, number, above: cs.above, pitch: None, grace: cs.graces.0, src: cs.src };
                    upper.measures[cs.m1].events[e1].spans.push(mark);
                    upper.measures[cs.m2].events[e2].spans.push(SpanMark { start: false, grace: cs.graces.1, ..mark });
                }
            }
        }
        out.push(upper);
    }
    (out, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dolce_omr_core::sheet::score::NoteType;

    #[test]
    fn merge_moves_lower_staff() {
        let ev = |v: u8| Event { voice: v, ..Event::new(vec![], NoteType::Quarter, 0, None) };
        let m = |e: Event, c: Clef| Measure { attrs: Attrs { clef: Some(c), ..Attrs::default() }, events: vec![e], ..Measure::default() };
        let parts = vec![
            Part { measures: vec![m(ev(1), Clef::TREBLE)], staves: 1, name: None, credits: None, tuning: None },
            Part { measures: vec![m(ev(1), Clef::TREBLE)], staves: 1, name: None, credits: None, tuning: None },
            Part { measures: vec![m(ev(2), Clef::BASS)], staves: 1, name: None, credits: None, tuning: None },
        ];
        let (out, at) = merge(parts, &[1], &[]);
        assert_eq!(out.len(), 2);
        assert_eq!(at, vec![(0, 1), (1, 1), (1, 2)]);
        assert_eq!(out[1].staves, 2);
        let low = &out[1].measures[0].events[1];
        assert_eq!((low.staff, low.voice), (2, 6));
        assert_eq!(out[1].measures[0].staff_attrs[0].clef, Some(Clef::BASS));
    }

    /// 左手三个八分、右手接着一个八分一个二分：合起来满拍，右手顺移一个半拍；左手也在右边响着的（不是接力）不动。
    #[test]
    fn relay_shifts_the_later_hand() {
        let ev = |ty: NoteType, onset: u32, x: f64| {
            let at = SrcBox { page: 1, rect: Rect::new(x, 0.0, 10.0, 8.0) };
            Event { onset, src: vec![HeadSrc { pitch: None, src: Src { rid: None, at: Some(at) } }], ..Event::new(vec![], ty, 0, None) }
        };
        let bar = |v: Vec<Event>| Measure { events: v, ..Measure::default() };
        let left = |x: f64| bar(vec![ev(NoteType::Eighth, 0, x), ev(NoteType::Eighth, 12, x + 20.0), ev(NoteType::Eighth, 24, x + 40.0)]);
        let right = bar(vec![ev(NoteType::Eighth, 0, 100.0), ev(NoteType::Half, 12, 120.0)]);
        let onsets = |m: &Measure| m.events.iter().map(|e| e.onset).collect::<Vec<_>>();
        let (mut u, mut l) = (right.clone(), left(20.0));
        relay(&mut u, &mut l, 96);
        assert_eq!((onsets(&u), onsets(&l)), (vec![36, 48], vec![0, 12, 24]));
        let (mut u, mut l) = (right, left(90.0));
        relay(&mut u, &mut l, 96);
        assert_eq!(onsets(&u), vec![0, 12]);
    }
}
