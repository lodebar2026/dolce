//! 从音找延音线：紧邻的两个同音头之间，按「两端贴着头、朝外拱」的曲线回看墨迹。
//!
//! 小弧（两三格宽）的顶正好压在谱线上时，逐列追踪只剩两头各几列的碎墨，走向量不准、接不起来（[`super::join_sunken`] 要两半的走向对得上）；
//! 但两端落在哪儿由两个头定得死，弧形只剩离头多远、拱多高几个未知数：逐个试，埋在谱线里的列不作数，看得见的列都得有细墨。
use super::arcs::{Arc, ChordRef};
use super::THIN;
use crate::attrs::RowAttrs;
use crate::frame::ink::{Probe, INK, LINE};
use crate::notes::{Chord, RowNotes};
use crate::page::Layout;

/// 两个头心相距的范围（相对线距）：再宽的弧看得见的列多，追踪自己接得上。
const DX: (f64, f64) = (1.8, 7.0);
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
/// 弧宽的下限（相对线距）。
const MIN_W: f64 = 0.8;
/// 两个音之间的弧至少占头心相距的这么多：延音线从一个头画到另一个头，更窄的是夹在中间的临时记号、字的一笔。
const SPAN: f64 = 0.4;
/// 看得见的列里有细墨的占比、占全宽的比例下限；左右两半各至少有这么宽的墨（相对线距）。
const HIT: f64 = 0.9;
const SEEN: f64 = 0.4;
const HALF: f64 = 0.2;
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
                let Some((p, q, mid)) = fit(ink, y, from, to, min_w.max(MIN_W * sp), above, thin, sp) else { continue };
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
    /// 谱线、符干这类盖住弧的，不作数。
    Hidden,
    Blank,
}

fn look(ink: &dyn Probe, x: i64, y: f64, tol: i64, thin: f64) -> Seen {
    let y0 = y.round() as i64;
    let near = (0..=tol).flat_map(|d| [y0 - d, y0 + d]);
    let (mut hit, mut line) = (None, false);
    for v in near {
        match ink.at(x, v) {
            INK => {
                hit = Some(v);
                break;
            }
            LINE => line = true,
            _ => {}
        }
    }
    let Some(v) = hit else { return if line { Seen::Hidden } else { Seen::Blank } };
    let run = |d: i64| (1..).take_while(|k| ink.at(x, v + d * k) == INK).count() as i64;
    let (up, down) = (run(-1), run(1));
    if (up + down + 1) as f64 > thin {
        return Seen::Hidden;
    }
    Seen::Thin(v as f64 + (down - up) as f64 / 2.0)
}

type Point = (f64, f64);

/// 高在 `y` 的两个头之间朝 `above` 那侧拱的弧，左右两端的 x 落在 `from`、`to` 里：最合的一条的两端与弧顶的 y。
fn fit(ink: &dyn Probe, y: (f64, f64), from: (f64, f64), to: (f64, f64), min_w: f64, above: bool, thin: f64, sp: f64) -> Option<(Point, Point, f64)> {
    let out = if above { -1.0 } else { 1.0 };
    let tol = (0.08 * sp).round().max(1.0) as i64;
    let steps = |r: (f64, f64)| {
        let n = ((r.1 - r.0) / (STEP * sp)).round();
        (0..=n.max(-1.0) as i64).map(move |i| r.0 + i as f64 * STEP * sp)
    };
    let rel = |r: (f64, f64)| (r.0 * sp, r.1 * sp);
    let mut best: Option<(f64, (Point, Point, f64))> = None;
    for (x0, x1) in steps(from).flat_map(|a| steps(to).map(move |b| (a.round(), b.round()))) {
        if x1 - x0 < min_w {
            continue;
        }
        let width = x1 - x0 + 1.0;
        for (ey, arch) in steps(rel(END_Y)).flat_map(|e| steps(rel(ARCH)).map(move |a| (e, a))) {
            if arch > 0.6 * (x1 - x0) {
                continue;
            }
            let at = |x: f64| {
                let t = (x - x0) / (x1 - x0);
                y.0 + (y.1 - y.0) * t + out * (ey + arch * 4.0 * t * (1.0 - t))
            };
            let (mut blank, mut off) = (0usize, 0.0);
            let mut halves: [Vec<Point>; 2] = Default::default();
            for x in x0 as i64..=x1 as i64 {
                let y = at(x as f64);
                match look(ink, x, y, tol, thin * sp) {
                    Seen::Thin(m) => {
                        off += (m - y).abs();
                        halves[((x as f64) > (x0 + x1) / 2.0) as usize].push((x as f64, m));
                    }
                    Seen::Hidden => {}
                    Seen::Blank => blank += 1,
                }
                // 剩下的列全中也不够了
                if blank as f64 > (1.0 - HIT) * width {
                    break;
                }
            }
            let hits = (halves[0].len() + halves[1].len()) as f64;
            if hits < HIT * (hits + blank as f64) || hits < SEEN * width || halves.iter().any(|v| (v.len() as f64) < HALF * sp) {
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
    use crate::frame::ink::BG;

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
        fit(p, (50.0, 50.0), (4.0, 16.0), (27.0, 36.0), 16.0, above, THIN, 10.0)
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
    fn climb_is_signed() {
        assert!((climb(&[(0.0, 5.0), (1.0, 4.0), (2.0, 3.0)]) + 2.0).abs() < 1e-9);
        assert_eq!(climb(&[(0.0, 5.0)]), 0.0);
    }
}
