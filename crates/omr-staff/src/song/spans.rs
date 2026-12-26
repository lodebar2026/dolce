//! 弧：一行谱的弧挂到事件上、跨系统的半条接起来，全曲收尾时分延音线 / 圆滑线并编号；多小节休止展开时弧端跟着顺移。
use super::*;

/// 弧端指认和弦的容差（相对线距；满拍裁决删过头的和弦 x 会挪一点）。
pub(super) const ARC_CHORD: f64 = 0.6;

/// 同时开着的圆滑线最多几条（MusicXML 的编号 1~6）。
pub(super) const SLUR_NUMBERS: u8 = 6;

/// 弧的一端落在哪个事件上（全曲小节下标、小节内事件下标）。
#[derive(Clone)]
pub(super) struct End {
    pub(super) measure: usize,
    pub(super) event: usize,
    pub(super) onset: u32,
    pub(super) voice: u8,
    pub(super) pitches: Vec<Pitch>,
    /// 落在这个音前面的第几个倚音上。
    pub(super) grace: Option<usize>,
}

/// 一条两端都定了的弧。`adjacent`：两端之间同声部没有别的音（延音线的「时间相邻」）。
pub(super) struct SpanRec {
    pub(super) a: End,
    pub(super) b: End,
    pub(super) above: bool,
    pub(super) adjacent: bool,
    /// 矢量页来的：几何与音高都是准的，音高对不上的不当延音线，也不补连全的和弦（[`mark_spans`]）。
    pub(super) exact: bool,
    /// 认出时发的号（种类等定了延音线 / 圆滑线再改）与框。
    pub(super) src: Src,
}

/// 画到行尾、等下一个系统接的半条弧。`last`：起端是这一行同声部的最后一个音。
pub(super) struct Pending {
    pub(super) end: End,
    pub(super) above: bool,
    pub(super) sys: usize,
    pub(super) last: bool,
    /// 下一个系统没有续段时改收在这里：起端之后本行最后一个音（只有矢量页给）。
    pub(super) alt: Option<End>,
    pub(super) src: Src,
    /// 在哪一行谱（报可疑用）。
    pub(super) at: Locus,
}

impl Pending {
    /// 没等到续段、也没有别处可收的半条：丢掉，报一条可疑。
    pub(super) fn doubt(&self) -> Option<Doubt> {
        self.src.at.filter(|_| self.alt.is_none()).map(|s| Doubt::new(Locus { measure: Some(self.end.measure), ..self.at }, s.rect, codes::SLUR_OPEN))
    }

    /// 没等到续段：弧尾拖到行末小节线的圆滑线（矢量页的弧不会漏认续段），收在本行最后一个音上。
    pub(super) fn settle(self) -> Option<SpanRec> {
        let b = self.alt?;
        Some(SpanRec { a: self.end, b, above: self.above, adjacent: false, exact: true, src: self.src })
    }
}

/// 多小节休止展开：`extra` 是 (系统内第 j 小节, 要补几个)；补的小节各一个整小节休止，第 j 小节的右线（样式、反复结束）挪到补的最后一个上，
/// 第 j 小节记下连自己共几小节（`Measure::multi_rest`，写出端照谱面并回一个）。
/// 这一行已记下的弧端、等着接的半条弧，小节号在 j 之后的跟着顺移。
pub(super) fn expand_multi_rests(ms: &mut Vec<Measure>, extra: &[(usize, usize)], from: usize, recs: &mut [SpanRec], pending: &mut [Pending]) {
    for &(j, k) in extra.iter().rev() {
        if j >= ms.len() || k == 0 {
            continue;
        }
        let (right, rep_end) = (ms[j].right.take(), std::mem::take(&mut ms[j].repeat_end));
        ms[j].multi_rest = k as u32 + 1;
        for n in 0..k {
            let mut m = Measure::default();
            m.events.push(Event::new(vec![], dolce_omr_core::sheet::score::NoteType::Whole, 0, None));
            if n + 1 == k {
                (m.right, m.repeat_end) = (right, rep_end);
            }
            ms.insert(j + 1 + n, m);
        }
        let at = from + j;
        for r in recs.iter_mut() {
            for e in [&mut r.a, &mut r.b] {
                if e.measure > at {
                    e.measure += k;
                }
            }
        }
        for e in pending.iter_mut().flat_map(|q| std::iter::once(&mut q.end).chain(q.alt.as_mut())).filter(|e| e.measure > at) {
            e.measure += k;
        }
    }
}

/// 跨谱表弧（两端在不同谱行、合并成大谱表后挂到事件上）。
pub(super) struct CrossSpan {
    pub(super) p1: usize,
    pub(super) m1: usize,
    pub(super) e1: usize,
    pub(super) p2: usize,
    pub(super) m2: usize,
    pub(super) e2: usize,
    /// 两端各落在第几个倚音上。
    pub(super) graces: (Option<usize>, Option<usize>),
    pub(super) above: bool,
    pub(super) src: Src,
}

pub(super) fn find_anchor(anchors: &[Anchor], c: ChordRef, sp: f64) -> Option<usize> {
    let off = |i: usize| (anchors[i].x - c.x).abs() + (anchors[i].y - c.y).abs();
    (0..anchors.len()).filter(|&i| (anchors[i].x - c.x).abs() <= ARC_CHORD * sp).min_by(|&a, &b| off(a).total_cmp(&off(b)))
}

pub(super) fn arc_rect(arc: &Arc, sp: f64) -> Rect {
    let (x0, x1) = (arc.a.0.min(arc.b.0), arc.a.0.max(arc.b.0));
    let (y0, y1) = (arc.a.1.min(arc.b.1), arc.a.1.max(arc.b.1));
    let (y0, y1) = if arc.above { (y0 - sp, y1) } else { (y0, y1 + sp) };
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// 起端的音正好响到止端才收：中间那些音是同时响着的另一层（左手长低音上面的四分音符，与它归在同一个声部里），不算隔着。
/// 只看矢量页：位图的时值会读错，小节长也跟着错。
fn held(ms: &[Measure], anchors: &[Anchor], exact: bool, i: usize, j: usize) -> bool {
    let len = |bar: usize| ms[bar].events.iter().map(|e| e.onset + e.divisions()).max().unwrap_or(0);
    let (a, b) = (&anchors[i], &anchors[j]);
    let (e, g) = (&ms[a.bar].events[a.event], &ms[b.bar].events[b.event]);
    let until = e.onset + e.divisions();
    exact && !e.pitches.is_empty() && (a.bar == b.bar && until == g.onset || a.bar + 1 == b.bar && g.onset == 0 && until == len(a.bar))
}

/// 一行谱的弧挂到事件上：两端都有的直接记；画到行尾的留给下一个系统同一声部从行首来的那半条接。
#[allow(clippy::too_many_arguments)]
pub(super) fn row_arcs(arcs: &[(usize, &Arc)], anchors: &[Anchor], ms: &[Measure], from: usize, sp: f64, exact: bool, sys: usize, pending: &mut Vec<Pending>, recs: &mut Vec<SpanRec>, ids: &mut Ids, at: Locus, doubts: &mut Vec<Doubt>) {
    let (keep, stale) = std::mem::take(pending).into_iter().partition(|p| p.sys + 1 >= sys);
    *pending = keep;
    let stale: Vec<Pending> = stale;
    doubts.extend(stale.iter().filter_map(Pending::doubt));
    recs.extend(stale.into_iter().filter_map(Pending::settle));
    let find = |c: ChordRef| find_anchor(anchors, c, sp);
    let end = |i: usize| {
        let a = &anchors[i];
        let e = &ms[a.bar].events[a.event];
        End { measure: from + a.bar, event: a.event, onset: e.onset, voice: a.voice, pitches: e.pitches.clone(), grace: None }
    };
    let end_at = |i: usize, c: Option<ChordRef>| End { grace: c.and_then(|c| c.grace), ..end(i) };
    let same = |i: usize, j: usize| anchors[i].bar == anchors[j].bar && anchors[i].event == anchors[j].event;
    let beat = |i: usize| (anchors[i].bar, ms[anchors[i].bar].events[anchors[i].event].onset);
    // 一段拍点里有没有与第 i 个同声部的别的音
    let voiced = |range: std::ops::Range<usize>, i: usize| range.into_iter().any(|k| anchors[k].voice == anchors[i].voice && !same(k, i));
    // 两端之间没有别的音。与哪一端同一拍点的另一个声部不算隔着：两个声部在止端并成一个和弦的，归了上声部，起端的上声部音就排在下声部音后面
    let next_to = |i: usize, j: usize| {
        let inner = |v: usize| (i + 1..j).any(|k| anchors[k].voice == anchors[v].voice && beat(k) != beat(i) && beat(k) != beat(j));
        held(ms, anchors, exact, i, j) || !inner(i) && !inner(j)
    };
    // 两端声部不同、又没有共同音高的：同一拍点上两个声部并排着，弧端挨近了另一个声部的头。换一端到同拍点的另一个声部、两端就连着同一个音的，换过去；
    // 只换一端，免得把上声部换音、下声部留音的圆滑线认成延音线
    let settle = |i: usize, j: usize, above: bool| {
        let pitches = |i: usize| &ms[anchors[i].bar].events[anchors[i].event].pitches;
        if exact || anchors[i].voice == anchors[j].voice || pitches(i).iter().any(|p| pitches(j).contains(p)) {
            return (i, j);
        }
        let other = |i: usize| (0..anchors.len()).filter(move |&k| k != i && beat(k) == beat(i) && !same(k, i));
        other(i).map(|k| (k, j)).chain(other(j).map(|k| (i, k))).find(|&(i, j)| anchors[i].voice == anchors[j].voice && next_to(i.min(j), i.max(j)) && ties_between(&end(i), &end(j), above)).unwrap_or((i, j))
    };
    let mut incoming: Vec<(usize, &Arc, usize)> = Vec::new();
    for &(ak, arc) in arcs {
        let rect = arc_rect(arc, sp);
        match (arc.start.and_then(find), arc.end.and_then(find)) {
            (Some(i), Some(j)) if i < j && !same(i, j) => {
                let on_grace = [arc.start, arc.end].iter().flatten().any(|c| c.grace.is_some());
                let (i, j) = if on_grace { (i, j) } else { settle(i, j, arc.above) };
                let adjacent = next_to(i.min(j), i.max(j));
                recs.push(SpanRec { a: end_at(i, arc.start), b: end_at(j, arc.end), above: arc.above, adjacent, exact, src: ids.src(ids.arc(ak), RidKind::Slur, rect) });
            }
            (Some(i), None) if arc.end.is_none() => pending.push(Pending { end: end_at(i, arc.start), above: arc.above, sys, last: !voiced(i + 1..anchors.len(), i), alt: (i + 1..anchors.len()).rev().find(|&k| exact && anchors[k].voice == anchors[i].voice && !same(k, i)).map(end), src: ids.src(ids.arc(ak), RidKind::Slur, rect), at }),
            (None, Some(j)) if arc.start.is_none() => incoming.push((ak, arc, j)),
            (Some(i), Some(_)) => doubts.push(Doubt::new(Locus { measure: Some(from + anchors[i].bar), ..at }, ids.at(rect).rect, codes::SLUR_LOOSE)),
            _ => {}
        }
    }
    // 从行首来的半条接上一行画到行尾的：同侧的优先，再是「末音 → 首音」（跨行延音线）与罩着几个音的各配各的；
    // 几条一起挑，配得最合的先接——逐条接的话，行首那条延音线会抢走上一行仅有的一条圆滑线
    while !incoming.is_empty() {
        let to_first = |j: usize| !voiced(0..j, j);
        let rank = |p: &Pending, arc: &Arc, j: usize| (p.above != arc.above, p.last != to_first(j));
        let pick = (0..incoming.len()).flat_map(|k| (0..pending.len()).map(move |n| (k, n))).filter(|&(_, n)| pending[n].sys + 1 == sys).min_by_key(|&(k, n)| rank(&pending[n], incoming[k].1, incoming[k].2));
        let Some((k, n)) = pick else { break };
        let (_, arc, j) = incoming.remove(k);
        let p = pending.remove(n);
        recs.push(SpanRec { a: p.end, b: end_at(j, arc.end), above: arc.above, adjacent: p.last && to_first(j), exact, src: p.src });
    }
    // 上一行没有可接的：弧尖早于头一个音一两格的写法也有，罩着几个音的从本行头一个音起（位图；矢量页的续段不会漏认）
    for (ak, arc, j) in incoming.into_iter().filter(|_| !exact) {
        doubts.push(Doubt::new(Locus { measure: Some(from + anchors[j].bar), ..at }, ids.at(arc_rect(arc, sp)).rect, codes::SLUR_OPEN));
        if let Some(i) = (0..j).find(|&i| anchors[i].x > arc.a.0 && !same(i, j)) {
            let adjacent = next_to(i, j);
            recs.push(SpanRec { a: end(i), b: end_at(j, arc.end), above: arc.above, adjacent, exact, src: ids.src(ids.arc(ak), RidKind::Slur, arc_rect(arc, sp)) });
        }
    }
}

/// 弧朝的那一侧最外的音高（画在上方的取最高、下方的取最低）。
pub(super) fn outer(e: &End, above: bool) -> Option<Pitch> {
    let k = |p: &&Pitch| (p.octave, p.step, p.alter);
    if above { e.pitches.iter().max_by_key(k).copied() } else { e.pitches.iter().min_by_key(k).copied() }
}

/// 这条弧连的共同音高是不是两端里至少一端朝弧那一侧最外的音：延音线贴着它连的那个头画；
/// 共用一根干的两个声部，上声部换音、下声部不动时罩在上面的是圆滑线——共同音在两端都不是最上面的。
/// 只在一端最外的，留着的音要比换掉的多才算（漏了头、读偏了一个头、或只留下一个声部）：两端各有对方没有的音，
/// 是整个和弦平着走，碰巧共一个音（A+C → F+A），罩着的是圆滑线。
/// 试过按「弧端纵向贴着同音级的头（1.3 格内）」分延音线，撤了：漏了头的和弦上延音线离认出的头远，独唱、合唱都退。
pub(super) fn ties_outer(r: &SpanRec) -> bool {
    ties_between(&r.a, &r.b, r.above)
}

fn ties_between(a: &End, b: &End, above: bool) -> bool {
    let held = |e: &End| outer(e, above).is_some_and(|p| a.pitches.contains(&p) && b.pitches.contains(&p));
    let shared = a.pitches.iter().filter(|p| b.pitches.contains(p)).count();
    let turned = a.pitches.len().min(b.pitches.len()).saturating_sub(shared);
    held(a) && held(b) || (held(a) || held(b)) && (turned == 0 || shared > turned)
}

/// 临时升降号只管到小节线，跨小节线的延音线把它带到下一小节的那个音上，谱面不再印记号：相邻两端同一线间、止端没有明印记号的，止端随起端的升降。
/// 按时间先后走，一个音连着几条延音线的一路带下去。
fn carry_alters(part: &mut Part, recs: &mut [SpanRec]) {
    recs.sort_by_key(|r| (r.a.measure, r.a.onset));
    for n in 0..recs.len() {
        let r = &recs[n];
        if !r.adjacent || r.b.measure != r.a.measure + 1 || r.a.grace.or(r.b.grace).is_some() {
            continue;
        }
        let (at, ev) = ((r.b.measure, r.b.event), &part.measures[r.b.measure].events[r.b.event]);
        let line = |p: &Pitch| (p.step, p.octave);
        let turned: Vec<(Pitch, Pitch)> = r.b.pitches.iter().filter(|q| !ev.shown.iter().any(|s| line(&s.0) == line(q))).filter_map(|q| r.a.pitches.iter().find(|p| line(p) == line(q) && p.alter != q.alter).map(|p| (*q, *p))).collect();
        let one = |q: &mut Pitch| *q = turned.iter().find(|t| t.0 == *q).map_or(*q, |t| t.1);
        let turn = |ps: &mut Vec<Pitch>| ps.iter_mut().for_each(one);
        let mut b = r.b.clone();
        turn(&mut b.pitches);
        if turned.is_empty() || !ties_between(&r.a, &b, r.above) {
            continue;
        }
        for r in recs.iter_mut() {
            for e in [&mut r.a, &mut r.b].into_iter().filter(|e| (e.measure, e.event) == at) {
                turn(&mut e.pitches);
            }
        }
        let ev = &mut part.measures[at.0].events[at.1];
        turn(&mut ev.pitches);
        turn(&mut ev.cross);
        ev.src.iter_mut().filter_map(|h| h.pitch.as_mut()).for_each(one);
    }
}

/// 全曲的弧落到事件上：两端同声部相邻、共同音高在朝弧那一侧最外的是延音线（记在那个音上；同两端的其余几条各连一个音），
/// 其余是圆滑线，同时开着的几条各用一个号。交出和弦里只连了一部分的，等全曲看完再补。
pub(super) fn mark_spans(part: &mut Part, mut recs: Vec<SpanRec>) -> LoneTies {
    carry_alters(part, &mut recs);
    let key = |e: &End| (e.measure, e.onset, e.voice, e.event);
    // 同两端的几条里，连最外那个音的排前面（和弦里一起连的其余几条跟着它算延音线）
    recs.sort_by_key(|r| (key(&r.a), key(&r.b), !ties_outer(r)));
    // 开着的圆滑线：(号, 止端)
    let mut open: Vec<(u8, (usize, u32, u8, usize))> = Vec::new();
    // 已记的延音线：(起端事件, 止端事件, 起端的音, 止端的音)
    type Tied = ((usize, usize), (usize, usize), Pitch, Pitch);
    let mut tied: Vec<Tied> = Vec::new();
    let mut slurred: Vec<((usize, usize), (usize, usize), bool)> = Vec::new();
    for r in &recs {
        let (ka, kb) = ((r.a.measure, r.a.event), (r.b.measure, r.b.event));
        let mut shared: Vec<Pitch> = r.a.pitches.iter().filter(|p| r.b.pitches.contains(p)).copied().filter(|p| !tied.iter().any(|t| t.0 == ka && t.1 == kb && (t.2 == *p || t.3 == *p))).collect();
        shared.sort_by_key(|p| (p.octave, p.step));
        // 和弦里几个音一起连：同两端已有延音线、这一条又没有剩下的共同音高（有个头音高读偏了），照样是延音线，各记在还空着的音上
        let free = |e: &End, start: bool| {
            let mut v: Vec<Pitch> = e.pitches.iter().copied().filter(|p| !tied.iter().any(|t| t.0 == ka && t.1 == kb && (if start { t.2 } else { t.3 }) == *p)).collect();
            v.sort_by_key(|p| (p.octave, p.step));
            if r.above { v.last().copied() } else { v.first().copied() }
        };
        let grouped = tied.iter().any(|t| t.0 == ka && t.1 == kb);
        // 落在倚音上的不是两个主音相连，不当延音线
        let pair = if !r.adjacent || r.a.grace.or(r.b.grace).is_some() {
            None
        } else if !shared.is_empty() && (grouped || ties_outer(r)) {
            // 画在上方的连最高的那个共同音，下方的连最低的
            let p = if r.above { shared[shared.len() - 1] } else { shared[0] };
            Some((p, p))
        } else if grouped {
            // 剩下的音不在同一线间上，就是并着画的圆滑线（两个声部一个留音、一个换音）
            free(&r.a, true).zip(free(&r.b, false)).filter(|(p, q)| (p.step, p.octave) == (q.step, q.octave))
        } else {
            None
        };
        let src = |kind: RidKind| Src { rid: r.src.rid.map(|x| Rid { kind, ..x }), at: r.src.at };
        let (mark, stop_pitch) = if let Some((pa, pb)) = pair {
            tied.push((ka, kb, pa, pb));
            (SpanMark { kind: SpanKind::Tied, start: true, number: 1, above: r.above, pitch: Some(pa), grace: None, src: src(RidKind::Tie) }, Some(pb))
        } else {
            // 同两端又来一条：画在同一侧的是同一条弧的碎段，画在另一侧的是另一条（并成一个和弦的上下两个声部各一条）。
            // 位图上已有延音线、两端又没有别的音剩下的不再收圆滑线：和弦里几条延音线，有一条连的头没认出来
            if slurred.contains(&(ka, kb, r.above)) || !r.exact && grouped && (free(&r.a, true).is_none() || free(&r.b, false).is_none()) {
                continue;
            }
            open.retain(|o| o.1 >= key(&r.a));
            let Some(number) = (1..=SLUR_NUMBERS).find(|n| !open.iter().any(|o| o.0 == *n)) else { continue };
            open.push((number, key(&r.b)));
            slurred.push((ka, kb, r.above));
            (SpanMark { kind: SpanKind::Slur, start: true, number, above: r.above, pitch: None, grace: r.a.grace, src: src(RidKind::Slur) }, None)
        };
        part.measures[r.a.measure].events[r.a.event].spans.push(mark);
        part.measures[r.b.measure].events[r.b.event].spans.push(SpanMark { start: false, pitch: stop_pitch, grace: r.b.grace, ..mark });
    }
    let mut lone = LoneTies::default();
    for r in recs.iter().filter(|r| !r.exact) {
        let (a, b) = ((r.a.measure, r.a.event), (r.b.measure, r.b.event));
        let here: Vec<&Tied> = tied.iter().filter(|t| t.0 == a && t.1 == b).collect();
        let Some(first) = here.first().map(|t| t.2).filter(|_| !lone.gaps.iter().any(|g| g.0 == a && g.1 == b)) else { continue };
        let shared = r.a.pitches.iter().filter(|p| r.b.pitches.contains(p));
        let missing: Vec<(Pitch, bool)> = shared.clone().filter(|p| !here.iter().any(|t| t.2 == **p || t.3 == **p)).map(|p| (*p, (p.octave, p.step) > (first.octave, first.step))).collect();
        lone.whole |= missing.is_empty() && shared.count() > 1;
        lone.gaps.push((a, b, missing));
    }
    lone
}

/// 位图上两个紧邻的和弦已认出延音线、两端都有的其余几个音却没连上的地方：(起端事件, 止端事件, 没连上的音与弧朝上与否)。
#[derive(Default)]
pub(super) struct LoneTies {
    gaps: Vec<((usize, usize), (usize, usize), Vec<(Pitch, bool)>)>,
    /// 见过几个共同音全连着的和弦。
    pub(super) whole: bool,
}

impl LoneTies {
    /// 和弦延过去是整个延，其余几个音也连上：挤在头与头之间的那几条常压在谱线上或贴着头，单靠墨迹认不全。
    /// 也有整份谱和弦上只画一条的写法，全曲一处连全的都没见过（[`LoneTies::whole`]）就不补，由调用方看。
    pub(super) fn fill(self, part: &mut Part) {
        for (a, b, missing) in self.gaps {
            for (p, above) in missing {
                let mark = SpanMark { kind: SpanKind::Tied, start: true, number: 1, above, pitch: Some(p), grace: None, src: Src::default() };
                part.measures[a.0].events[a.1].spans.push(mark);
                part.measures[b.0].events[b.1].spans.push(SpanMark { start: false, ..mark });
            }
        }
    }
}
