//! 线性符号：弧（[`arcs`]：圆滑线 / 延音线）、松叶（[`wedges`]）、房子（[`voltas`]）。
//!
//! 三样共用一批**细笔画**（`omr-core::sheet::curves`）：原图上纵向墨段不厚的墨逐列追踪成「一列一段墨」的笔画——
//! 符头、符干、符杠都比它厚，自然不在里面；粘在音符上的弧也因此与音符分开。不去线：谱线上的存疑像素不算墨，
//! 笔画贴着谱线走的那一截断开，按走向跨过谱线接回来（断口里只许是谱线、一根符干宽的墨、很短的白）。
//! 然后按形状分：拱着的是弧，直的成对张开的是松叶，直的、平的、左端垂着一截竖钩的是房子横线。
//! 这里只定「是什么、在哪、挂哪个和弦」；延音线与圆滑线之分要音高，跨行的接续要声部，都在整曲拼接时定（[`crate::song`]）。
pub mod arcs;
pub mod voltas;
pub mod wedges;

use crate::attrs::RowAttrs;
use crate::frame::ink::{BG, INK, LINE};
use crate::notes::RowNotes;
use crate::page::{Layout, PageFrame};
use dolce_omr_core::sheet::element::Probe;
use crate::text::PageText;
use dolce_omr_core::sheet::curves::{join_all, trace, JoinTol, Shape, Stroke};

/// 细墨：纵向墨段不厚过这么多（相对线距）。弧最厚处两三成格，符杠半格起。
const THIN: f64 = 0.45;
/// 追踪时不留比这窄的碎段（相对线距）。
const MIN_PIECE: f64 = 0.25;
/// 跨谱线拼接：断口最宽、其中符号墨（符干）与空白各最多多少（相对线距）。
const GAP_MAX: f64 = 3.0;
const GAP_INK: f64 = 0.35;
const GAP_BLANK: f64 = 0.3;
/// 拼接时顺走向延过去的纵向容差（相对线距；每列断口再放一点）。
const JOIN_DY: f64 = 0.3;
const JOIN_DY_PER: f64 = 0.12;
/// 笔画贴着另一条走（[`drop_covered`]）：纵向差、伸出去的长都不过这么多（相对线距）。
const COVER_SLACK: f64 = 0.35;
/// 弧肚子整个埋进谱线的两半（[`join_sunken`]）：断口里谱线比两侧同一条线厚的列至少占这么多。
const SUNK_THICK: f64 = 0.5;
/// 陡的弧尾（跨谱表琶音的弧起笔近乎竖直，纵向墨段厚过 [`THIN`]，按列追踪在那里断开）：弧端走向陡过这么多就改按行往外续描（[`steep_tail`]）。
const TAIL_SLOPE: f64 = 0.8;
/// 续描时一行里的墨段不宽过这么多、断口（谱线不算）不过这么多行（相对线距）。
const TAIL_THIN: f64 = 0.35;
const TAIL_GAP: f64 = 0.2;
/// 续描每走一格高，横向至少要往外挪这么多（相对线距）：不挪的是符干、小节线。
const TAIL_DRIFT: f64 = 0.12;

/// 一页的线性符号。
#[derive(Clone, Debug, Default)]
pub struct PageSpans {
    pub arcs: Vec<arcs::Arc>,
    pub wedges: Vec<wedges::Wedge>,
    pub voltas: Vec<voltas::Volta>,
}

/// 一条细笔画与它的形状。
pub struct Piece {
    pub stroke: Stroke,
    pub shape: Shape,
    /// 矢量页带曲线段的对象取样来的（本身就画成曲线）：判弧时不必再靠拱高与宽之比排除直线（[`arcs`]）。
    pub curve: bool,
}

impl Piece {
    pub fn width(&self) -> f64 {
        self.stroke.width()
    }
    pub fn mid_y(&self) -> f64 {
        (self.shape.a.1 + self.shape.b.1) / 2.0
    }
}

/// 细墨掩膜：符号墨里纵向墨段不厚过 `max` 像素的那些。
fn thin_mask(f: &PageFrame, max: usize) -> Vec<u8> {
    let (w, h) = (f.ink.w, f.ink.h);
    let mut m = vec![0u8; w * h];
    for x in 0..w {
        let mut y = 0;
        while y < h {
            if f.ink.tri[y * w + x] != INK {
                y += 1;
                continue;
            }
            let a = y;
            while y < h && f.ink.tri[y * w + x] == INK {
                y += 1;
            }
            if y - a <= max {
                for yy in a..y {
                    m[yy * w + x] = 1;
                }
            }
        }
    }
    m
}

/// 从弧的一端（`left` 左端）按行往外续描陡的一截，交出要补的各列墨段（自端点往外，逐列一段）。
/// 走向由那一端自己的斜率定（往上还是往下），每行取挨着上一行的那段窄墨；撞上宽墨（符头、谱号）、断开、不再往外挪（符干）就停。
fn steep_tail(f: &PageFrame, s: &Stroke, left: bool, sp: f64) -> Vec<(i32, i32)> {
    let k = s.end_slope(left, (sp * 0.5).max(3.0) as usize);
    if k.abs() < TAIL_SLOPE {
        return Vec::new();
    }
    let out = if left { -1i64 } else { 1 };
    // 往外走时 y 朝哪边：左端往左走，斜率为正的往上
    let dy = if (k > 0.0) == left { -1i64 } else { 1 };
    let (mut x, col) = if left { (s.x0, s.cols[0]) } else { (s.x1(), s.cols[s.cols.len() - 1]) };
    let x_end = x;
    let mut y = if dy < 0 { col.0 as i64 } else { col.1 as i64 };
    let (thin, gap_max, window) = ((TAIL_THIN * sp).max(3.0) as i64, (TAIL_GAP * sp).max(2.0) as i64, sp.round() as usize);
    let ink = |x: i64, y: i64| f.ink.at(x, y) == INK;
    let mut rows: Vec<(i64, i64)> = Vec::new();
    let mut gap = 0;
    loop {
        y += dy;
        if y < 0 || y >= f.ink.h as i64 {
            break;
        }
        // 断过几行，横向可能挪开的量也跟着放
        let near = [0, out, -out, 2 * out, 3 * out].into_iter().take(if gap > 0 { 5 } else { 3 }).map(|d| x + d).find(|&u| ink(u, y));
        let Some(u) = near else {
            if (-1..=1).any(|d| f.ink.at(x + d, y) == LINE) {
                continue;
            }
            gap += 1;
            if gap > gap_max {
                break;
            }
            continue;
        };
        let (mut a, mut b) = (u, u);
        while ink(a - 1, y) && b - a <= thin {
            a -= 1;
        }
        while ink(b + 1, y) && b - a <= thin {
            b += 1;
        }
        if b - a >= thin {
            // 撞上宽墨的是贴着符头、杠走的，不是弧尾
            return Vec::new();
        }
        gap = 0;
        x = if left { a } else { b };
        rows.push((x, y));
        if rows.len() > window && ((rows[rows.len() - 1 - window].0 - x).abs() as f64) < TAIL_DRIFT * sp {
            rows.truncate(rows.len() - 1 - window);
            break;
        }
    }
    let mut cols: Vec<(i32, i32)> = Vec::new();
    let mut last = if dy < 0 { col.0 } else { col.1 };
    for (x, y) in rows {
        let n = (x - x_end) * out;
        if n <= 0 {
            continue;
        }
        let y = y as i32;
        while (cols.len() as i64) < n {
            cols.push((last.min(y), last.max(y)));
        }
        let c = cols.last_mut().unwrap();
        *c = (c.0.min(y), c.1.max(y));
        last = y;
    }
    cols
}

/// 本来就宽过这么多（相对线距）的笔画才续描：碎段没有可靠的走向；单个符尾的弯钩按列只追得出一格上下，续到底就像一条陡的短弧。
const TAIL_MIN: f64 = 1.4;

/// 两端陡的各往外续描一截（[`steep_tail`]）。
fn extend_tails(f: &PageFrame, s: &mut Stroke, sp: f64) {
    if s.width() < TAIL_MIN * sp {
        return;
    }
    let (l, r) = (steep_tail(f, s, true, sp), steep_tail(f, s, false, sp));
    s.x0 -= l.len() as i64;
    s.cols.splice(0..0, l.into_iter().rev());
    s.cols.extend(r);
}

/// 续描（[`extend_tails`]）会走进原先没接上的碎段：整条贴着一条更宽的笔画走的去掉，免得一条弧认成两条。
fn drop_covered(v: &mut Vec<Stroke>, sp: f64) {
    let covered = |s: &Stroke, o: &Stroke| {
        let (a, b) = (s.x0.max(o.x0), s.x1().min(o.x1()));
        o.width() > s.width() && (b - a + 1) as f64 >= s.width() - COVER_SLACK * sp && (a..=b).all(|x| (s.mid(x) - o.mid(x)).abs() <= COVER_SLACK * sp)
    };
    let keep: Vec<bool> = v.iter().map(|s| !v.iter().any(|o| covered(s, o))).collect();
    let mut it = keep.into_iter();
    v.retain(|_| it.next().unwrap());
}

/// 肚子贴着一条谱线走的短弧（连两个八分音符的小圆滑线）只剩两头露在线外：左半往线上走、右半从线上折回来，
/// 顺走向延长（[`join_all`]）接不上。两半的走向相反、按二次曲线（断口里斜率匀着变）两头对得上，
/// 且断口里那条谱线比两侧厚（弧肚子叠在上面），或按这条曲线肚子本来就高不过一条谱线（整个藏在线里）的，是同一条弧。
fn join_sunken(f: &PageFrame, mut v: Vec<Stroke>, sp: f64) -> Vec<Stroke> {
    let span = (sp * 0.8).max(3.0) as usize;
    // x 处穿过 y 附近的谱线墨段的厚
    let run = |x: i64, y: i64| {
        let y = [0i64, -1, 1, -2, 2].iter().map(|d| y + d).find(|&u| f.ink.at(x, u) == LINE)?;
        let up = (0..).take_while(|d| f.ink.at(x, y - d) == LINE).count();
        let down = (0..).take_while(|d| f.ink.at(x, y + d) == LINE).count();
        Some(up + down - 1)
    };
    let sunk = |a: &Stroke, b: &Stroke, y: i64, belly: f64| {
        let side = sp.round() as i64;
        let mut near: Vec<usize> = (a.x0 - side..a.x0).chain(b.x1() + 1..=b.x1() + side).filter_map(|x| run(x, y)).collect();
        if near.is_empty() {
            return false;
        }
        near.sort_unstable();
        let normal = near[near.len() / 2];
        let gap: Vec<Option<usize>> = (a.x1() + 1..b.x0).map(|x| run(x, y)).collect();
        let thick = || gap.iter().flatten().filter(|&&r| r > normal).count() as f64 >= SUNK_THICK * gap.len() as f64;
        gap.iter().filter(|r| r.is_none()).count() as f64 <= GAP_INK * sp && (belly <= normal as f64 + 1.0 || thick())
    };
    v.sort_by_key(|s| s.x0);
    let mut i = 0;
    while i < v.len() {
        let a = &v[i];
        let (x1, ka) = (a.x1(), a.end_slope(false, span));
        let hit = (i + 1..v.len()).take_while(|&j| v[j].x0 - x1 - 1 <= (GAP_MAX * sp) as i64).find(|&j| {
            let b = &v[j];
            let (gap, kb) = (b.x0 - x1 - 1, b.end_slope(true, span));
            // 折回来的那一端就在谱线那一侧：左半往下走的，断口在两半的下沿；往上走的在上沿
            let y = if ka > 0.0 { a.cols[a.cols.len() - 1].1.max(b.cols[0].1) } else { a.cols[a.cols.len() - 1].0.min(b.cols[0].0) };
            let dy = b.mid(b.x0) - a.mid(x1);
            gap > 0 && ka * kb < 0.0 && (dy - (ka + kb) / 2.0 * (gap + 1) as f64).abs() <= JOIN_DY * sp && sunk(a, b, y as i64, (ka - kb).abs() * gap as f64 / 8.0)
        });
        match hit {
            Some(j) => {
                let b = v.remove(j);
                v[i].join(&b);
            }
            None => i += 1,
        }
    }
    v
}

/// 整页的细笔画（跨谱线接好的）。落在字行里的不要。
pub fn pieces(f: &PageFrame, text: &PageText) -> Vec<Piece> {
    let sp = f.unit.space;
    let mask = thin_mask(f, (THIN * sp).round().max(2.0) as usize);
    let raw = trace(&mask, f.ink.w, f.ink.h, (MIN_PIECE * sp).round().max(3.0) as usize);
    // 字行里的笔画（横、撇、捺）不当候选
    let in_text = |s: &Stroke| {
        let (cx, cy) = ((s.x0 + s.x1()) as f64 / 2.0, s.mid((s.x0 + s.x1()) / 2));
        text.bands.iter().flat_map(|b| b.lines.iter()).flat_map(|l| l.segs.iter()).any(|g| cx >= g.rect.x && cx <= g.rect.right() && cy >= g.rect.y && cy <= g.rect.bottom())
    };
    let raw: Vec<Stroke> = raw.into_iter().filter(|s| !in_text(s)).collect();
    let tol = JoinTol { max_gap: (GAP_MAX * sp) as i64, dy: JOIN_DY * sp, dy_per_gap: JOIN_DY_PER, span: (sp * 0.8).max(3.0) as usize };
    // 断口里顺两端连线走：谱线上的存疑像素随便过，符号墨只许一根符干那么宽，空白只许很短
    let passable = |a: &Stroke, b: &Stroke| {
        let (xa, xb) = (a.x1(), b.x0);
        let (ya, yb) = (a.mid(xa), b.mid(xb));
        let (mut ink, mut blank) = (0, 0);
        for x in xa + 1..xb {
            let y = (ya + (yb - ya) * (x - xa) as f64 / (xb - xa) as f64).round() as i64;
            let v = [0i64, -1, 1].iter().map(|d| f.ink.at(x, y + d)).find(|&v| v != BG).unwrap_or(BG);
            match v {
                LINE => {}
                INK => ink += 1,
                _ => blank += 1,
            }
        }
        ink as f64 <= GAP_INK * sp && blank as f64 <= GAP_BLANK * sp
    };
    let mut out = join_sunken(f, join_all(raw, tol, &passable), sp);
    out.iter_mut().for_each(|s| extend_tails(f, s, sp));
    drop_covered(&mut out, sp);
    out.into_iter().map(|stroke| Piece { shape: stroke.shape(), stroke, curve: false }).collect()
}

/// 一页的线性符号。
pub fn page_spans(f: &PageFrame, attrs: &[RowAttrs], notes: &[RowNotes], text: &PageText) -> PageSpans {
    let ps = pieces(f, text);
    judge(&f.layout, &f.ink, attrs, notes, ps)
}

/// 细笔画 → 弧、松叶、房子（像素页、矢量页同一份判据；`ink` 是回看墨迹的探针）。
pub fn judge(f: &Layout, ink: &dyn Probe, attrs: &[RowAttrs], notes: &[RowNotes], ps: Vec<Piece>) -> PageSpans {
    let wedges = wedges::wedges(f, attrs, &ps);
    let voltas = voltas::voltas(f, ink, attrs, &ps);
    let arcs = arcs::arcs(f, attrs, notes, &ps);
    PageSpans { arcs, wedges, voltas }
}
