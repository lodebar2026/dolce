//! 弧（圆滑线 / 延音线）：拱着的细笔画，两端各挂一个和弦；行首、行尾只挂得上一端的是跨行的半条。
use super::Piece;
use crate::attrs::RowAttrs;
use crate::notes::{Chord, RowNotes};
use crate::page::Layout;

/// 弧的宽度下限、拱高下限（相对线距）；拱高还不得低于宽的这么多、不得高过宽的这么多（延长记号的拱又短又高）。
/// 「不低于宽的这么多」防的是微斜的直线（歌词延长线、松叶的臂）；矢量曲线对象（[`Piece::curve`]）本身画成曲线，不受它限：
/// Guitar Pro 转曲 PDF 跨两小节的全音符延音线宽三十多格、拱高只半格（宽的 1.5%）。
const MIN_W: f64 = 1.1;
const MIN_ARCH: f64 = 0.15;
const ARCH_PER_W: f64 = 0.03;
const ARCH_MAX_PER_W: f64 = 0.45;
/// 背面（不朝拱的一侧）鼓出不过这么多（相对线距）与拱高的这么多。
const BACK_MAX: f64 = 0.12;
const BACK_PER_ARCH: f64 = 0.3;
/// 墨厚（各列中位）不过这么多（相对线距）；两端连线的斜率上限；拱顶不在最外这一截里。
const THICK_MAX: f64 = 0.32;
const SLOPE_MAX: f64 = 1.2;
const SLOPE_MAX_CROSS: f64 = 2.2;
const PEAK_EDGE: f64 = 0.12;
/// 挂端：弧端在和弦左 / 右多远以内（相对线距；起端在头心稍右、止端在头心稍左是常态）。
const END_OUT: f64 = 1.0;
const END_IN: f64 = 2.0;
const END_BIAS: f64 = 0.6;
/// 弧端离和弦（各头、干端）纵向不过这么多（相对线距）；宽弧躲中间高/低音时端头离得更远。
const END_DY: f64 = 2.6;
const END_DY_WIDE: f64 = 4.5;
const END_DY_CROSS: f64 = 7.5;
const WIDE_W: f64 = 7.0;
/// 跨谱表弧两端朝另一行谱方向的高差下限（相对线距）。
const CROSS_RISE: f64 = 2.0;
/// 跨行的半条：空着的那一端要越过本行最外的和弦这么多、离谱表端不过这么多（相对线距）。
const OPEN_PAST: f64 = 0.8;
const OPEN_EDGE: f64 = 3.5;

/// 指认一个和弦：它的 x 与最上面那个头的 y（同一拍点上下两个声部各带干的两个和弦 x 相同）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChordRef {
    pub x: f64,
    pub y: f64,
}

impl ChordRef {
    fn of(c: &Chord) -> Self {
        ChordRef { x: c.x, y: c.heads[0].y }
    }
}

/// 一条弧。
#[derive(Clone, Debug, PartialEq)]
pub struct Arc {
    pub staff: usize,
    /// 止端所在谱行（同谱行弧与 `staff` 相同；跨谱表弧为另一行）。
    pub end_staff: usize,
    /// 两端（像素）。
    pub a: (f64, f64),
    pub b: (f64, f64),
    /// 朝上拱（画在音的上方）。
    pub above: bool,
    /// 起端、止端挂的和弦；空着的一端是跨行的（弧画到行尾 / 从行首来）。
    pub start: Option<ChordRef>,
    pub end: Option<ChordRef>,
}

/// 和弦纵向占的几处（各头、干端）里离 `y` 最近的距离。
fn dy_to(c: &Chord, y: f64) -> f64 {
    let tips = c.stem.iter().flat_map(|s| [s.top as f64, s.bottom as f64]);
    c.heads.iter().map(|h| h.y).chain(tips).map(|v| (v - y).abs()).fold(f64::MAX, f64::min)
}

/// 弧的一端 `(x, y)` 在这一行里挂哪个和弦：回 `(和弦下标, 花费)`。`start`：起端（和弦在弧端左边一点）。
fn anchor_with(chords: &[Chord], sp: f64, (x, y): (f64, f64), start: bool, out: f64, max_dy: f64, above: Option<bool>) -> Option<(usize, f64)> {
    let (lo, hi) = if start { (x - END_IN * sp, x + out * sp) } else { (x - out * sp, x + END_IN * sp) };
    let want = if start { x - END_BIAS * sp } else { x + END_BIAS * sp };
    chords
        .iter()
        .enumerate()
        .filter(|(_, c)| c.x >= lo && c.x <= hi)
        .map(|(i, c)| (i, c, dy_to(c, y)))
        .filter(|&(_, c, dy)| {
            dy <= max_dy * sp
                && (dy <= END_DY * sp
                    || above.is_none_or(|ab| c.heads.iter().any(|h| if ab { y < h.y } else { y > h.y })))
        })
        .map(|(i, c, dy)| (i, ((c.x - want).abs() + 0.4 * dy) / sp))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

fn anchor(chords: &[Chord], sp: f64, p: (f64, f64), start: bool, wide: bool, above: bool) -> Option<(usize, f64)> {
    anchor_with(chords, sp, p, start, END_OUT, END_DY, None)
        .or_else(|| wide.then(|| anchor_with(chords, sp, p, start, END_OUT, END_DY_WIDE, Some(above))).flatten())
}

/// 挤窄的延音线：两个紧挨着的符头之间放不下正常的弧，排版软件画成一个窄而深的 U / ∩（宽不到 [`MIN_W`]、拱高过宽的
/// [`ARCH_MAX_PER_W`]，过不了 [`arch_like`]）。形状由调用方认（矢量页：单环曲线对象，开口一侧两端到顶、中间只剩底上一层墨），
/// 这里只挂两端：`(x0, x1)` 左右缘、`y` 开口那一侧的边（两端所在高度）、`above` 朝上拱（∩）。
/// 两端挂的必须是本行左右紧邻的两个和弦（中间没有别的拍点），且对象在两者之间——它只在这种挤着的地方出现。
pub fn squeezed_tie(f: &Layout, notes: &[RowNotes], (x0, x1): (f64, f64), y: f64, above: bool) -> Option<Arc> {
    let (a, b) = ((x0, y), (x1, y));
    let cx = (x0 + x1) / 2.0;
    let mut best: Option<(Arc, f64)> = None;
    for (si, st) in f.staves.iter().enumerate() {
        let sp = st.space();
        if y < st.top(cx) - 7.0 * sp || y > st.bottom(cx) + 7.0 * sp {
            continue;
        }
        let chords = &notes[si].chords;
        let (Some((i, ci)), Some((j, cj))) = (anchor(chords, sp, a, true, false, above), anchor(chords, sp, b, false, false, above)) else { continue };
        let (xi, xj) = (chords[i].x, chords[j].x);
        let between = chords.iter().any(|c| c.x > xi + 0.3 * sp && c.x < xj - 0.3 * sp);
        if xi < cx && cx < xj && !between && best.as_ref().is_none_or(|o| ci + cj < o.1) {
            best = Some((Arc { staff: si, end_staff: si, a, b, above, start: Some(ChordRef::of(&chords[i])), end: Some(ChordRef::of(&chords[j])) }, ci + cj));
        }
    }
    best.map(|(arc, _)| arc)
}

/// 像不像弧。
fn arch_like(p: &Piece, sp: f64, slope_max: f64, perp: bool) -> bool {
    let (arch, _) = p.shape.arch();
    let w = p.width();
    let slope = p.shape.slope();
    let thick = if perp { p.shape.thick / (1.0 + slope * slope).sqrt() } else { p.shape.thick };
    w >= MIN_W * sp
        && arch >= (MIN_ARCH * sp).max(if p.curve { 0.0 } else { ARCH_PER_W * w })
        && arch <= ARCH_MAX_PER_W * w
        && p.shape.back() <= (BACK_MAX * sp).max(BACK_PER_ARCH * arch)
        && thick <= THICK_MAX * sp
        && slope.abs() <= slope_max
        && p.shape.peak > PEAK_EDGE
        && p.shape.peak < 1.0 - PEAK_EDGE
}

/// 同两端的两条弧横向重合过窄的那条这么多、两端平均高差过这么多格（相对线距）：叠着画的两条（和弦里两个音各一条延音线），都留。
const STACKED_OVERLAP: f64 = 0.5;
const STACKED_DY: f64 = 0.75;

pub fn arcs(f: &Layout, attrs: &[RowAttrs], notes: &[RowNotes], pieces: &[Piece]) -> Vec<Arc> {
    let mut out: Vec<(Arc, f64)> = Vec::new();
    for p in pieces {
        if !arch_like(p, f.unit.space, SLOPE_MAX_CROSS, true) {
            continue;
        }
        let (a, b) = (p.shape.a, p.shape.b);
        let (_, above) = p.shape.arch();
        // 各行谱里各自找两端，取挂得最好的那一行；两端都挂上的优先
        let mut best: Option<(Arc, f64)> = None;
        for (si, st) in f.staves.iter().enumerate() {
            let sp = st.space();
            let my = (a.1 + b.1) / 2.0;
            let mx = (a.0 + b.0) / 2.0;
            if my < st.top(mx) - 7.0 * sp || my > st.bottom(mx) + 7.0 * sp || !arch_like(p, sp, SLOPE_MAX, false) {
                continue;
            }
            let wide = p.width() >= WIDE_W * sp;
            let chords = &notes[si].chords;
            let (s, e) = (anchor(chords, sp, a, true, wide, above), anchor(chords, sp, b, false, wide, above));
            let cand = match (s, e) {
                (Some((i, ci)), Some((j, cj))) if chords[i].x < chords[j].x => Some((Some(ChordRef::of(&chords[i])), Some(ChordRef::of(&chords[j])), ci + cj)),
                (Some((i, ci)), _) => {
                    // 画到行尾：越过本行最后一个和弦、离谱表右端不远。起端是本行最后一个和弦（跨行延音线）；
                    // 矢量曲线对象本身是一整条弧（不是没接上的碎段），起端在前面的也收：跨行的圆滑线罩着行末几个音（八段锦中音笙第 52 小节）
                    let last = chords.last().map_or(f64::MIN, |c| c.x);
                    (b.0 > last + OPEN_PAST * sp && b.0 >= st.right - OPEN_EDGE * sp && (p.curve || chords[i].x >= last - 1.0)).then_some((Some(ChordRef::of(&chords[i])), None, ci + 10.0))
                }
                (None, Some((j, cj))) => {
                    // 从行首来：起在本行第一个和弦之前、离行首区不远；止端是第一个和弦（矢量曲线对象同上，止端可在后面）
                    let first = chords.first().map_or(f64::MAX, |c| c.x);
                    let lead = attrs.get(si).map_or(st.left, |r| r.lead_end.max(st.left));
                    (a.0 < first - OPEN_PAST * sp && a.0 <= lead + OPEN_EDGE * sp && (p.curve || chords[j].x <= first + 1.0)).then_some((None, Some(ChordRef::of(&chords[j])), cj + 10.0))
                }
                _ => None,
            };
            if let Some((start, end, cost)) = cand {
                if best.as_ref().is_none_or(|b| cost < b.1) {
                    best = Some((Arc { staff: si, end_staff: si, a, b, above, start, end }, cost));
                }
            }
        }
        // 跨谱表弧：花括号大谱表两行之间（如钢琴左右手琶音圆滑线）
        if best.is_none() {
            let mx = (a.0 + b.0) / 2.0;
            let my = (a.1 + b.1) / 2.0;
            for sys in &f.systems {
                for &bi in &sys.braces {
                    let Some((&u, &l)) = sys.staves.get(bi).zip(sys.staves.get(bi + 1)) else { continue };
                    let sp = (f.staves[u].space() + f.staves[l].space()) / 2.0;
                    if p.width() < 2.0 * sp || my < f.staves[u].top(mx) - 7.0 * sp || my > f.staves[l].bottom(mx) + 7.0 * sp || !arch_like(p, sp, SLOPE_MAX_CROSS, true) {
                        continue;
                    }
                    let wide = p.width() >= WIDE_W * sp;
                    for (s1, s2) in [(u, l), (l, u)] {
                        // 跨谱表弧从一行谱的音斜着通到另一行谱的音：止端比起端朝另一行谱那边挪过 `CROSS_RISE` 格；
                        // 两端差不多高的是挂在某一行谱上的弧（另一端没挂上），不在这里硬挂到另一行
                        let rise = if s1 == u { b.1 - a.1 } else { a.1 - b.1 };
                        if rise < CROSS_RISE * sp {
                            continue;
                        }
                        let c1 = &notes[s1].chords;
                        let c2 = &notes[s2].chords;
                        let s = anchor(c1, sp, a, true, wide, above).or_else(|| {
                            (a.1 >= f.staves[u].top(a.0) - 2.0 * sp && a.1 <= f.staves[l].bottom(a.0) + 2.0 * sp)
                                .then(|| anchor_with(c1, sp, a, true, END_OUT, END_DY_CROSS, None))
                                .flatten()
                        });
                        let e = anchor(c2, sp, b, false, wide, above).or_else(|| {
                            (b.1 >= f.staves[u].top(b.0) - 2.0 * sp && b.1 <= f.staves[l].bottom(b.0) + 2.0 * sp)
                                .then(|| anchor_with(c2, sp, b, false, END_OUT, END_DY_CROSS, None))
                                .flatten()
                        });
                        if let (Some((i, ci)), Some((j, cj))) = (s, e) {
                            if c2[j].x > c1[i].x + 0.8 * sp {
                                let cost = ci + cj;
                                if best.as_ref().is_none_or(|b| cost < b.1) {
                                    best = Some((Arc { staff: s1, end_staff: s2, a, b, above, start: Some(ChordRef::of(&c1[i])), end: Some(ChordRef::of(&c2[j])) }, cost));
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some((arc, _)) = best {
            // 同样两端的只留最宽的一条（没接上的碎段）。横向大半重合、上下错开一格以上的是和弦里各音各自的延音线，不是碎段
            let sp = f.staves[arc.staff].space();
            let stacked = |o: &Arc| {
                let ov = arc.b.0.min(o.b.0) - arc.a.0.max(o.a.0);
                let dy = (arc.a.1 + arc.b.1 - o.a.1 - o.b.1).abs() / 2.0;
                ov >= STACKED_OVERLAP * (arc.b.0 - arc.a.0).min(o.b.0 - o.a.0) && dy >= STACKED_DY * sp
            };
            match out.iter_mut().find(|(o, _)| o.staff == arc.staff && o.end_staff == arc.end_staff && o.start == arc.start && o.end == arc.end && o.above == arc.above && !stacked(o)) {
                Some(o) if p.width() > o.1 => *o = (arc, p.width()),
                Some(_) => {}
                None => out.push((arc, p.width())),
            }
        }
    }
    out.into_iter().map(|(a, _)| a).collect()
}
