//! 从音找延音线：紧邻的两个同音头之间，按「两端贴着头、朝外拱」的曲线回看墨迹。
//!
//! 弧（两三格宽的小弧尤其多）的顶正好压在谱线上时，逐列追踪只剩两头各几列的碎墨，走向量不准、接不起来（[`super::join_sunken`] 要两半的走向对得上）；
//! 但两端落在哪儿由两个头定得死，弧形只剩离头多远、拱多高几个未知数：逐个试，埋在谱线里的列不作数，看得见的列都得有细墨。
use super::arcs::{Arc, ChordRef};
use super::THIN;
use crate::attrs::RowAttrs;
use crate::frame::ink::{Probe, BG, INK, LINE};
use crate::notes::{Chord, RowNotes};
use crate::page::Layout;
use dolce_omr_core::sheet::Staff;

/// 两个头心相距的范围（相对线距）：宽弧也收——顶平平地埋在谱线里的，两头露出来的照样只有短短一截，追踪接不上。
/// 上限只为省时：再宽的弧两头离得远，拱得高，压不满一条谱线。
const DX: (f64, f64) = (1.8, 16.0);
/// 弧端离头心的横向范围（起端要让开朝上的干，离得远些）、纵向范围、拱高范围与步长（相对线距）。
const FROM_X: (f64, f64) = (0.4, 1.6);
const END_X: (f64, f64) = (0.4, 1.3);
const END_Y: (f64, f64) = (0.1, 1.3);
const ARCH: (f64, f64) = (0.25, 1.0);
const STEP: f64 = 0.1;
/// 换系统处的半条：行首的左端离首音头心、行尾的右端离谱表右端的范围；行首的左端不早于行首区之前这么多（相对线距）。
const STUB_X: (f64, f64) = (1.4, 3.4);
const EDGE_X: (f64, f64) = (-0.2, 0.8);
const LEAD: f64 = 0.4;
/// 起端带单个符尾、弧画在符尾那一侧的：起笔让到符尾右边，离干的范围（相对线距；旗宽八九成格）。
const PAST_FLAG: (f64, f64) = (0.9, 1.8);
/// 这种小弧的止端离后一个头心的范围（相对线距）：弧画得短，收笔离头比常态远；
/// 至少让出头的半宽再加一道白缝，否则旗尾与头的左上轮廓凑得出一条弧（下限取 0.4 试过，新编多出十条假的）。
const PAST_FLAG_END: (f64, f64) = (1.0, 2.0);
/// 这种小弧两头陡得成了竖腿，纵向墨段比 [`THIN`] 厚，放宽到这么多才不当成符干跳过（跳过就只剩平顶，看不出是拱的）。
const LEG: f64 = 0.65;
/// 这种小弧自成一块墨：从弧上连出去的墨不超出弧框这么多（相对线距）。
/// 连着后一个头的轮廓，或没认出来的临时记号的一笔，一漫就是整个头、整个记号。
const ALONE: f64 = 0.35;
/// 弧顶压在谱线上、两尾并进谱线的：标成谱线的列比谱线带厚出这么多像素，厚出来的是弧的墨；
/// 露在外头的弧顶是罩着弧中点的连续一段细墨，至少占全宽的这么多（断成几截、偏在一头的是线边毛糙，中间粗的是升号的横笔）。
/// 倒过来弧顶埋进谱线、两尾露着的：两头各有一截连续的细墨朝弧顶爬出 [`TAIL`]（相对线距），贴着线走的毛糙爬不出来。
const BULGE: f64 = 0.8;
const CAP: f64 = 0.25;
const TAIL: f64 = 0.15;
/// 弧宽的下限（相对线距）。
const MIN_W: f64 = 0.8;
/// 两个音之间的弧至少占头心相距的这么多：延音线从一个头画到另一个头，更窄的是夹在中间的临时记号、字的一笔。
const SPAN: f64 = 0.4;
/// 看得见的列里有细墨的占比、占全宽的比例下限；左右两半各至少有这么宽的墨（相对线距）。
const HIT: f64 = 0.9;
const SEEN: f64 = 0.4;
const HALF: f64 = 0.2;
/// 逐列细看之前先隔这么多列抽看一遍（只为快，不改结果）。
const PEEK: usize = 4;
/// 左右两半的墨各自朝弧顶走的落差（相对线距）：平的是加线、延长线的断头。
const RISE: f64 = 0.08;
/// 已认出的弧与这一条中点高差不过这么多（相对线距）是同一条。
const SAME_DY: f64 = 0.75;

/// `known`：已经认出的弧，重着的不再收。
pub fn between(f: &Layout, ink: &dyn Probe, attrs: &[RowAttrs], notes: &[RowNotes], known: &[Arc]) -> Vec<Arc> {
    let mut out: Vec<Arc> = Vec::new();
    for (si, st) in f.staves.iter().enumerate() {
        let sp = st.space();
        let chords = &notes[si].chords;
        // 一个头上下两侧各试一次，先成的算；`from`、`to`：两端的 x 各可以落在哪一段
        let mut seek = |min_w: f64, y: (f64, f64), from: (f64, f64), to: (f64, f64), (start, end): (Option<ChordRef>, Option<ChordRef>), flag: Option<bool>, thin: f64| {
            for above in [true, false].into_iter().filter(|&s| flag != Some(s)) {
                let w = min_w.max(MIN_W * sp);
                let Some((p, q, mid)) = fit(ink, None, y, from, to, w, above, thin, sp).or_else(|| fit(ink, (thin == THIN).then_some(st), y, from, to, w, above, thin, sp)) else { continue };
                if thin == LEG && !alone(ink, p, q, mid, sp) {
                    continue;
                }
                let cx = (p.0 + q.0) / 2.0;
                let same = |k: &Arc| {
                    let (l, r) = (k.a.0.max(p.0), k.b.0.min(q.0));
                    let y = (k.a.1 + k.b.1) / 2.0;
                    k.staff == si && k.a.0 < cx && k.b.0 > cx && r - l >= 0.5 * (q.0 - p.0) && (y - mid).abs().min((y - (p.1 + q.1) / 2.0).abs()) <= SAME_DY * sp
                };
                if !known.iter().chain(&out).any(same) {
                    if std::env::var_os("OMR_TIE_DEBUG").is_some() {
                        eprintln!("由音找弧 行{si} ({:.0},{:.0})→({:.0},{:.0}) 顶 {mid:.0} {} 起 {:?} 止 {:?} 格 {sp:.1}", p.0, p.1, q.0, q.1, if above { "上" } else { "下" }, start.map(|c| c.x), end.map(|c| c.x));
                    }
                    out.push(Arc { staff: si, end_staff: si, a: p, b: q, above, start, end });
                    break;
                }
            }
        };
        // 起端的音带着符尾：旗从干端斜着出来再折回，在头的那一侧拼成个「∧」，像一条弧，那一侧不从头边找起，
        // 只找让过了旗的（夹在旗与后一个头之间、一格来宽的小弧）
        let flag = |c: &Chord| c.stem.filter(|_| c.tails > 0 && !c.beamed).map(|s| s.up);
        let off = |x: f64, r: (f64, f64), d: f64| if d > 0.0 { (x + r.0 * sp, x + r.1 * sp) } else { (x - r.1 * sp, x - r.0 * sp) };
        for a in chords {
            let dx = |c: &Chord| (c.x - a.x) / sp;
            for b in chords.iter().filter(|c| (DX.0..=DX.1).contains(&dx(c))) {
                if chords.iter().any(|c| dx(c) > 0.4 && dx(c) < dx(b) - 0.4) || b.heads.iter().any(|h| h.acc.is_some()) {
                    // 止端和弦里哪个头带着临时记号，记号就夹在两个和弦之间，笔画凑得出弧来
                    continue;
                }
                let min_w = SPAN * (b.x - a.x);
                for (g, h) in a.heads.iter().filter_map(|g| Some((g, b.heads.iter().find(|h| h.pos == g.pos)?))) {
                    let ends = (Some(ChordRef::of(a)), Some(ChordRef::of(b)));
                    seek(min_w, (g.y, h.y), off(g.x, FROM_X, 1.0), off(h.x, END_X, -1.0), ends, flag(a), THIN);
                    if let (Some(up), Some(s)) = (flag(a), a.stem) {
                        seek(0.0, (g.y, h.y), off(s.x as f64, PAST_FLAG, 1.0), off(h.x, PAST_FLAG_END, -1.0), ends, Some(!up), LEG);
                    }
                }
            }
        }
        let (Some(first), Some(last)) = (chords.first(), chords.last()) else { continue };
        let lead = attrs.get(si).map_or(st.left, |r| r.lead_end.max(st.left)) - LEAD * sp;
        for c in chords.iter().filter(|c| c.x - first.x <= 0.4 * sp) {
            for h in c.heads.iter().filter(|h| h.acc.is_none()) {
                let from = off(h.x, STUB_X, -1.0);
                seek(0.0, (h.y, h.y), (from.0.max(lead), from.1), off(h.x, END_X, -1.0), (None, Some(ChordRef::of(c))), None, THIN);
            }
        }
        for c in chords.iter().filter(|c| last.x - c.x <= 0.4 * sp && (st.right - c.x) / sp <= DX.1) {
            for h in &c.heads {
                seek(0.0, (h.y, h.y), off(h.x, FROM_X, 1.0), off(st.right, EDGE_X, -1.0), (Some(ChordRef::of(c)), None), flag(c), THIN);
            }
        }
    }
    out
}

/// 一列在 `y` 上下一两个像素里看到的。
enum Seen {
    /// 细墨，交出它的纵向中点。
    Thin(f64),
    /// 谱线上鼓出来的弧墨（见 [`BULGE`]），交出鼓出那一侧的墨边。
    Bulge(f64),
    /// 谱线、符干这类盖住弧的，不作数。
    Hidden,
    Blank,
}

/// 标成谱线的一段竖墨（过 (x, v)）比谱线带厚出来的弧墨：交出厚出那一侧的墨边与线心的 y。
fn bulge(ink: &dyn Probe, st: &Staff, x: i64, v: i64) -> Option<(f64, f64)> {
    let k = (0..5).min_by(|&a, &b| (st.line_y(a, x as f64) - v as f64).abs().total_cmp(&(st.line_y(b, x as f64) - v as f64).abs()))?;
    let run = |d: i64| (1..).take_while(|n| ink.at(x, v + d * n) != BG).last().unwrap_or(0);
    let (a, b) = ((v - run(-1)) as f64, (v + run(1)) as f64);
    let (yc, t) = (st.line_y(k, x as f64), st.thick[k]);
    // 厚出来的那一侧：弧在线的上边就取上沿，下边取下沿，往里收半个笔画
    let edge = if yc - a > b - yc { (a + 0.5).min(yc) } else { (b - 0.5).max(yc) };
    (b - a + 1.0 >= t + BULGE).then_some((edge, yc))
}

/// 一列在第 `y0` 行上下看到的，还没跟弧该在的精确 y 比。
#[derive(Clone, Copy)]
enum Cell {
    Thin(f64),
    /// 谱线上鼓出来的墨边、线心
    Bulge(f64, f64),
    Hidden,
    Blank,
}

/// [`probe_cell`] 的账：各条试的弧走的多是同一批格子，每格只看一回墨。
struct Looks<'a> {
    ink: &'a dyn Probe,
    st: Option<&'a Staff>,
    tol: i64,
    thin: f64,
    x0: i64,
    y0: i64,
    h: usize,
    cells: Vec<Option<Cell>>,
}

impl Looks<'_> {
    fn at(&mut self, x: i64, y: f64) -> Seen {
        let y0 = y.round() as i64;
        let i = (x - self.x0) as usize * self.h + (y0 - self.y0) as usize;
        let cell = match self.cells[i] {
            Some(c) => c,
            None => *self.cells[i].insert(probe_cell(self.ink, self.st, x, y0, self.tol, self.thin)),
        };
        match cell {
            Cell::Thin(m) => Seen::Thin(m),
            // 与弧该在的 y 不在线的同一侧的不算
            Cell::Bulge(edge, yc) if (edge - yc) * (y - yc) >= 0.0 => Seen::Bulge(edge),
            Cell::Bulge(..) | Cell::Hidden => Seen::Hidden,
            Cell::Blank => Seen::Blank,
        }
    }
}

fn probe_cell(ink: &dyn Probe, st: Option<&Staff>, x: i64, y0: i64, tol: i64, thin: f64) -> Cell {
    let near = (0..=tol).flat_map(|d| [y0 - d, y0 + d]);
    let (mut hit, mut line) = (None, None);
    for v in near {
        match ink.at(x, v) {
            INK => {
                hit = Some(v);
                break;
            }
            LINE => line = line.or(Some(v)),
            _ => {}
        }
    }
    let Some(v) = hit else {
        return match (line, st) {
            (Some(v), Some(st)) => bulge(ink, st, x, v).map_or(Cell::Hidden, |(edge, yc)| Cell::Bulge(edge, yc)),
            (Some(_), None) => Cell::Hidden,
            _ => Cell::Blank,
        };
    };
    let run = |d: i64| (1..).take_while(|k| ink.at(x, v + d * k) == INK).count() as i64;
    let (up, down) = (run(-1), run(1));
    if (up + down + 1) as f64 > thin {
        return Cell::Hidden;
    }
    Cell::Thin(v as f64 + (down - up) as f64 / 2.0)
}

type Point = (f64, f64);

/// 高在 `y` 的两个头之间朝 `above` 那侧拱的弧，左右两端的 x 落在 `from`、`to` 里：最合的一条的两端与弧顶的 y。
/// 给了 `st` 的连谱线上的鼓包一起看。
#[allow(clippy::too_many_arguments)]
fn fit(ink: &dyn Probe, st: Option<&Staff>, y: (f64, f64), from: (f64, f64), to: (f64, f64), min_w: f64, above: bool, thin: f64, sp: f64) -> Option<(Point, Point, f64)> {
    let out = if above { -1.0 } else { 1.0 };
    let tol = (0.08 * sp).round().max(1.0) as i64;
    let steps = |r: (f64, f64)| {
        let n = ((r.1 - r.0) / (STEP * sp)).round();
        (0..=n.max(-1.0) as i64).map(move |i| r.0 + i as f64 * STEP * sp)
    };
    let rel = |r: (f64, f64)| (r.0 * sp, r.1 * sp);
    // 试的弧都落在这个框里（步数取整，末一步可能越过范围半步）
    let pad = (STEP * sp).ceil() as i64 + 2;
    let reach = out * (END_Y.1 + ARCH.1) * sp;
    let (bx0, bx1) = (from.0.floor() as i64 - pad, to.1.ceil() as i64 + pad);
    let (by0, by1) = ((y.0.min(y.1) + reach.min(0.0)).floor() as i64 - pad, (y.0.max(y.1) + reach.max(0.0)).ceil() as i64 + pad);
    let h = (by1 - by0 + 1) as usize;
    let mut looks = Looks { ink, st, tol, thin: thin * sp, x0: bx0, y0: by0, h, cells: vec![None; (bx1 - bx0 + 1).max(0) as usize * h] };
    let mut bare: Vec<Point> = Vec::new();
    let mut halves: [Vec<Point>; 2] = Default::default();
    let mut best: Option<(f64, (Point, Point, f64))> = None;
    for (x0, x1) in steps(from).flat_map(|a| steps(to).map(move |b| (a.round(), b.round()))) {
        if x1 - x0 < min_w {
            continue;
        }
        let width = x1 - x0 + 1.0;
        let few = |blank: usize| blank as f64 <= (1.0 - HIT) * width;
        'arch: for (ey, arch) in steps(rel(END_Y)).flat_map(|e| steps(rel(ARCH)).map(move |a| (e, a))) {
            if arch > 0.6 * (x1 - x0) {
                continue;
            }
            let at = |x: f64| {
                let t = (x - x0) / (x1 - x0);
                y.0 + (y.1 - y.0) * t + out * (ey + arch * 4.0 * t * (1.0 - t))
            };
            // 先隔几列抽着看：试的弧绝大多数落在空处，抽到的空列已经超数的不必从头逐列走
            let mut blank = 0usize;
            for x in (x0 as i64..=x1 as i64).step_by(PEEK) {
                blank += matches!(looks.at(x, at(x as f64)), Seen::Blank) as usize;
                if !few(blank) {
                    continue 'arch;
                }
            }
            let (mut blank, mut off, mut bulged) = (0usize, 0.0, false);
            bare.clear();
            halves.iter_mut().for_each(Vec::clear);
            for x in x0 as i64..=x1 as i64 {
                let y = at(x as f64);
                let seen = looks.at(x, y);
                match seen {
                    Seen::Thin(m) | Seen::Bulge(m) => {
                        if matches!(seen, Seen::Bulge(_)) { bulged = true } else { bare.push((x as f64, m)) }
                        off += (m - y).abs();
                        halves[((x as f64) > (x0 + x1) / 2.0) as usize].push((x as f64, m));
                    }
                    Seen::Hidden => {}
                    Seen::Blank => blank += 1,
                }
                // 剩下的列全中也不够了
                if !few(blank) {
                    continue 'arch;
                }
            }
            let hits = (halves[0].len() + halves[1].len()) as f64;
            if hits < HIT * (hits + blank as f64) || hits < SEEN * width || halves.iter().any(|v| (v.len() as f64) < HALF * sp) {
                continue;
            }
            if bulged && !st.is_some_and(|st| capped(&bare, st, x0, x1)) && !tailed(&bare, x0, x1, out, sp) {
                continue;
            }
            if climb(&halves[0]) * out < RISE * sp || -climb(&halves[1]) * out < RISE * sp {
                continue;
            }
            let score = hits - blank as f64 - 0.5 * off;
            if best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, ((x0, at(x0)), (x1, at(x1)), at((x0 + x1) / 2.0))));
            }
        }
    }
    best.map(|b| b.1)
}

/// 露在谱线外头的细墨 `bare` 里，有没有罩着弧中点的连续一段（见 [`CAP`]）。
/// 弧顶要离开线心：正坐在线心上的一段是谱线自己印粗了、没标成谱线。
fn capped(bare: &[Point], st: &Staff, x0: f64, x1: f64) -> bool {
    let (c, need) = (((x0 + x1) / 2.0).floor(), CAP * (x1 - x0 + 1.0));
    let reach = |d: f64| (0..).take_while(|&k| bare.iter().any(|p| p.0 == c + d * k as f64)).count() as f64;
    let (l, r) = (reach(-1.0), reach(1.0));
    let top: Vec<f64> = bare.iter().filter(|p| p.0 > c - l && p.0 < c + r).map(|p| (0..5).map(|k| (st.line_y(k, p.0) - p.1).abs()).fold(f64::MAX, f64::min)).collect();
    l + r - 1.0 >= need && l.min(r) >= 0.25 * need && top.iter().sum::<f64>() >= BULGE * top.len() as f64
}

/// 露在谱线外头的细墨 `bare` 是不是两头各一截朝弧顶爬的尾巴（见 [`TAIL`]）。
fn tailed(bare: &[Point], x0: f64, x1: f64, out: f64, sp: f64) -> bool {
    let tail = |pts: &mut dyn Iterator<Item = &Point>, end: f64| {
        let mut run: Vec<Point> = Vec::new();
        for p in pts {
            if (p.0 - run.last().map_or(end, |q| q.0)).abs() > if run.is_empty() { HALF * sp } else { 1.0 } {
                break;
            }
            run.push(*p);
        }
        // 从弧端往弧顶数的，落差照这个方向算
        run.len() as f64 >= HALF * sp && (run[run.len() - 1].1 - run[0].1) * out >= TAIL * sp && climb(&run) * out >= TAIL * sp
    };
    tail(&mut bare.iter(), x0) && tail(&mut bare.iter().rev(), x1)
}

/// 两端 `p`、`q`、顶高 `mid` 的弧，它的墨是不是自成一块（见 [`ALONE`]；谱线隔开的不算连着）。
fn alone(ink: &dyn Probe, p: Point, q: Point, mid: f64, sp: f64) -> bool {
    let m = ALONE * sp;
    let (x0, x1) = ((p.0 - m).floor() as i64, (q.0 + m).ceil() as i64);
    let (y0, y1) = ((p.1.min(q.1).min(mid) - m).floor() as i64, (p.1.max(q.1).max(mid) + m).ceil() as i64);
    let tol = (0.08 * sp).round().max(1.0) as i64;
    let mut stack: Vec<(i64, i64)> = Vec::new();
    for x in p.0 as i64..=q.0 as i64 {
        let t = (x as f64 - p.0) / (q.0 - p.0);
        let base = p.1 + (q.1 - p.1) * t;
        let y = (base + (mid - (p.1 + q.1) / 2.0) * 4.0 * t * (1.0 - t)).round() as i64;
        stack.extend((y - tol..=y + tol).map(|v| (x, v)).filter(|&(x, v)| ink.at(x, v) == INK));
    }
    let mut seen: std::collections::HashSet<(i64, i64)> = stack.iter().copied().collect();
    while let Some((x, y)) = stack.pop() {
        if x <= x0 || x >= x1 || y <= y0 || y >= y1 {
            return false;
        }
        for n in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
            if ink.at(n.0, n.1) == INK && seen.insert(n) {
                stack.push(n);
            }
        }
    }
    true
}

/// 一截墨自左而右的落差：按最小二乘直线算，个别列的毛刺不作数。
fn climb(v: &[Point]) -> f64 {
    let n = v.len() as f64;
    let (mx, my) = (v.iter().map(|p| p.0).sum::<f64>() / n, v.iter().map(|p| p.1).sum::<f64>() / n);
    let (sxy, sxx) = v.iter().fold((0.0, 0.0), |(p, q), u| (p + (u.0 - mx) * (u.1 - my), q + (u.0 - mx).powi(2)));
    if sxx == 0.0 { 0.0 } else { sxy / sxx * (v[v.len() - 1].0 - v[0].0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 线距 10 的一块空谱面：两个头心在 (0,50)、(40,50)，上方画一条从 x=6 到 34、顶在 y=38 的细弧。
    struct Page {
        arch: f64,
        line: Option<i64>,
        to: i64,
    }

    impl Probe for Page {
        fn width(&self) -> usize {
            60
        }
        fn height(&self) -> usize {
            80
        }
        fn at(&self, x: i64, y: i64) -> u8 {
            if self.line == Some(y) {
                return LINE;
            }
            let t = (x - 6) as f64 / 28.0;
            let c = 43.0 - self.arch * 4.0 * t * (1.0 - t);
            if (6..=self.to).contains(&x) && (y as f64 - c).abs() <= 1.0 { INK } else { BG }
        }
    }

    fn find(p: &Page, above: bool) -> Option<(Point, Point, f64)> {
        fit(p, None, (50.0, 50.0), (4.0, 16.0), (27.0, 36.0), 16.0, above, THIN, 10.0)
    }

    #[test]
    fn finds_small_arc_between_heads() {
        let page = Page { arch: 5.0, line: None, to: 34 };
        let (p, q, mid) = find(&page, true).expect("细弧");
        assert!((p.0 - 6.0).abs() <= 3.0 && (q.0 - 34.0).abs() <= 3.0 && (mid - 38.0).abs() <= 1.5, "{p:?} {q:?} {mid}");
        // 顶埋在谱线里照样认；另一侧没有墨
        assert!(find(&Page { line: Some(38), ..page }, true).is_some());
        assert!(find(&Page { arch: 5.0, line: None, to: 34 }, false).is_none());
    }

    #[test]
    fn rejects_flat_or_half() {
        assert!(find(&Page { arch: 0.0, line: None, to: 34 }, true).is_none());
        assert!(find(&Page { arch: 5.0, line: None, to: 18 }, true).is_none());
    }

    #[test]
    fn exposed_part_of_buried_arc() {
        let st = Staff { ys: [30.0, 40.0, 50.0, 60.0, 70.0], thick: [2.0; 5], curve: None, left: 0.0, right: 60.0, one_line: false };
        let run = |a: i64, b: i64, y: &dyn Fn(f64) -> f64| (a..=b).map(|x| (x as f64, y(x as f64))).collect::<Vec<Point>>();
        // 弧顶露在线上方、罩着中点；坐在线心上的、偏在一头的不是
        assert!(capped(&run(14, 26, &|_| 38.0), &st, 6.0, 34.0));
        assert!(!capped(&run(14, 26, &|_| 40.0), &st, 6.0, 34.0));
        assert!(!capped(&run(6, 18, &|_| 38.0), &st, 6.0, 34.0));
        // 两尾各自朝弧顶爬；平着走的、只有一头的不是
        let (l, r) = (run(6, 10, &|x| 50.0 - x), run(30, 34, &|x| 10.0 + x));
        let flat = [run(6, 10, &|_| 44.0), run(30, 34, &|_| 44.0)].concat();
        assert!(tailed(&[l.clone(), r].concat(), 6.0, 34.0, -1.0, 10.0));
        assert!(!tailed(&flat, 6.0, 34.0, -1.0, 10.0));
        assert!(!tailed(&l, 6.0, 34.0, -1.0, 10.0));
    }

    #[test]
    fn climb_is_signed() {
        assert!((climb(&[(0.0, 5.0), (1.0, 4.0), (2.0, 3.0)]) + 2.0).abs() < 1e-9);
        assert_eq!(climb(&[(0.0, 5.0)]), 0.0);
    }
}
