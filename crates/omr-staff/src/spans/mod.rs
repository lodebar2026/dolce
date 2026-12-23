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
use crate::text::classify::RowText;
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
/// 弧端续描（[`follow`]）：拿末端这么长一截（相对线距）拟合走向与弯度，往外一步一像素地外推。
const FOLLOW_FIT: f64 = 2.5;
/// 续描时沿法向找墨：偏离外推位置不过这么多、每看不见一格再放这么多；墨沿法向不厚过这么多才是弧（相对线距）。
const FOLLOW_OFF: f64 = 0.16;
const FOLLOW_OFF_PER: f64 = 0.1;
const FOLLOW_THIN: f64 = 0.36;
/// 看不见弧的一段最多多长（相对线距）：埋在谱线里、压在符杠或符干下、印断的白。
const FOLLOW_LINE: f64 = 3.0;
const FOLLOW_INK: f64 = 1.3;
const FOLLOW_BLANK: f64 = 0.4;
/// 尾巴细过一个像素的，位图上只隔一段落下孤零零的一两个像素：白过这么长以内遇着这样的点（沿法向不厚过两个像素、不出外推的曲线）也算见到。
const FOLLOW_DOTS: f64 = 1.4;
const FOLLOW_DOT_OFF: f64 = 0.12;
/// 埋过谱线、压过墨（不是短短的白）之后，要重新见到这么长的弧才算接上（相对线距）。
const FOLLOW_SEEN: f64 = 0.25;
/// 续描不穿过符头（头心周围这么大的框，相对线距）：弧收在头上，头另一侧的是干、是下一条弧。
const FOLLOW_HEAD: (f64, f64) = (0.75, 0.55);
/// 这一列竖着连成的墨长过这么多（相对线距），又长过按弧的走向该有的这么多倍的，是符干、小节线。
const FOLLOW_STEM: f64 = 1.0;
const FOLLOW_STEM_PER: f64 = 2.0;
/// 往外续到头的长度上限（相对线距）。
const FOLLOW_MAX: f64 = 14.0;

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

/// 末端几点在以走向为横轴的局部坐标里拟合 `v = a + b·u + c·u²`，交出 `(a, b, c)`；点太少为 None。
fn fit_quad(pts: &[(f64, f64)]) -> Option<(f64, f64, f64)> {
    if pts.len() < 4 {
        return None;
    }
    let (mut s, mut t) = ([0.0f64; 5], [0.0f64; 3]);
    for &(u, v) in pts {
        let mut p = 1.0;
        for (k, sk) in s.iter_mut().enumerate() {
            *sk += p;
            if k < 3 {
                t[k] += p * v;
            }
            p *= u;
        }
    }
    let det = |m: [[f64; 3]; 3]| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let m = [[s[0], s[1], s[2]], [s[1], s[2], s[3]], [s[2], s[3], s[4]]];
    let d = det(m);
    if d.abs() < 1e-6 {
        return None;
    }
    let col = |k: usize| {
        let mut n = m;
        for (row, &v) in n.iter_mut().zip(&t) {
            row[k] = v;
        }
        det(n) / d
    };
    Some((col(0), col(1), col(2)))
}

/// 从弧的一端（`left` 左端）顺着走向与弯度往外续描，交出要补的各列墨段（自端点往外，逐列一段）。
///
/// 按列追踪（[`trace`]）在几种地方会断在弧的半路上：陡的一截（纵向墨段厚过 [`THIN`]）、肚子或尾巴贴着谱线（像素全算在存疑里）、
/// 从符杠与符干底下穿过、尾巴细得印成一串点。这里不分是哪一种：拿末端一截拟合一条二次曲线往外推，沿法向看推到的地方有没有细墨；
/// 看不见时照推，只在谱线、墨、白各自的限度内（[`FOLLOW_LINE`] 等），重新见到了才算数——推到最后没再见到的那一截不要。
fn follow(f: &PageFrame, heads: &[(f64, f64)], s: &Stroke, left: bool, sp: f64) -> Vec<(i32, i32)> {
    let out = if left { -1.0 } else { 1.0 };
    let n = s.cols.len();
    let fit = FOLLOW_FIT * sp;
    // 由近及远取末端一截的中线
    let x_end = if left { s.x0 } else { s.x1() };
    // 已见到的点，末端在最后
    let mut seen: Vec<(f64, f64)> = (0..n.min(fit as usize)).rev().map(|i| if left { s.x0 + i as i64 } else { s.x1() - i as i64 }).map(|x| (x as f64, s.mid(x))).collect();
    let first = seen.len();
    let at = |x: f64, y: f64| f.ink.at(x.round() as i64, y.round() as i64);
    let thin = (FOLLOW_THIN * sp).max(3.0);
    // `v`：按走向与法向厚度，这一列该有多厚
    let upright = |x: f64, y: f64, v: f64| {
        let most = (FOLLOW_STEM * sp).max(FOLLOW_STEM_PER * v);
        let reach = |dir: f64| (1..).take_while(|&i| i as f64 <= most && at(x, y + dir * i as f64) == INK).count();
        (reach(1.0) + reach(-1.0) + 1) as f64 > most
    };
    let (mut line, mut ink, mut blank) = (0.0f64, 0.0f64, 0.0f64);
    // 看不见一段之后重新见到的点先记在这里，够长了才并进 `seen`
    let mut fresh: Vec<(f64, f64)> = Vec::new();
    let mut hidden = false;
    let mut frame: Option<((f64, f64), (f64, f64), (f64, f64, f64))> = None;
    let mut u = 0.0;
    for _ in 0..((FOLLOW_MAX + FOLLOW_LINE) * sp) as usize {
        if frame.is_none() {
            // 以末端为原点、末端一小截的走向为横轴
            let o = *seen.last().unwrap();
            let near = seen.iter().rev().find(|p| (p.0 - o.0).hypot(p.1 - o.1) >= 0.5 * sp).copied();
            let Some(q) = near else { break };
            let d = (o.0 - q.0).hypot(o.1 - q.1);
            let t = ((o.0 - q.0) / d, (o.1 - q.1) / d);
            let local: Vec<(f64, f64)> = seen.iter().rev().take_while(|p| (p.0 - o.0).hypot(p.1 - o.1) <= fit).map(|p| ((p.0 - o.0) * t.0 + (p.1 - o.1) * t.1, (p.1 - o.1) * t.0 - (p.0 - o.0) * t.1)).collect();
            let Some(q) = fit_quad(&local) else { break };
            frame = Some((o, t, q));
            u = 0.0;
        }
        u += 1.0;
        let (o, t, (a, b, c)) = frame.unwrap();
        let v = a + b * u + c * u * u;
        let (x, y) = (o.0 + t.0 * u - t.1 * v, o.1 + t.1 * u + t.0 * v);
        // 走到这里的切向、法向
        let k = b + 2.0 * c * u;
        let r = (1.0 + k * k).sqrt();
        let (tx, ty) = ((t.0 - t.1 * k) / r, (t.1 + t.0 * k) / r);
        // 不再往外走的不是弧尾（符干、小节线）
        if tx * out < 0.08 {
            break;
        }
        if heads.iter().any(|h| (h.0 - x).abs() <= FOLLOW_HEAD.0 * sp && (h.1 - y).abs() <= FOLLOW_HEAD.1 * sp) {
            break;
        }
        let (nx, ny) = (-ty, tx);
        let off = FOLLOW_OFF * sp + FOLLOW_OFF_PER * u;
        let near = (0..=(off.ceil() as i64)).flat_map(|d| [d as f64, -d as f64]).find(|d| at(x + nx * d, y + ny * d) == INK);
        let specks = blank > FOLLOW_BLANK * sp;
        let near = near.filter(|d| !specks || d.abs() <= (FOLLOW_DOT_OFF * sp).max(1.0));
        let run = near.map(|d| {
            let reach = |dir: f64| (1..).take_while(|&i| i as f64 <= thin + 1.0 && at(x + nx * (d + dir * i as f64), y + ny * (d + dir * i as f64)) == INK).count() as f64;
            let (hi, lo) = (reach(1.0), reach(-1.0));
            (d + (hi - lo) / 2.0, hi + lo + 1.0)
        });
        let on_line = [0.0, 1.0, -1.0].iter().any(|d| at(x + nx * d, y + ny * d) == LINE);
        match run {
            Some((d, w)) if w <= if specks { 2.0 } else { thin } && !upright(x + nx * d, y + ny * d, w / tx.abs()) => {
                let p = (x + nx * d, y + ny * d);
                if hidden {
                    fresh.push(p);
                    if fresh.len() as f64 >= FOLLOW_SEEN * sp {
                        seen.append(&mut fresh);
                        hidden = false;
                    } else {
                        continue;
                    }
                } else {
                    seen.push(p);
                }
                (line, ink, blank) = (0.0, 0.0, 0.0);
                frame = None;
                if (p.0 - x_end as f64).hypot(p.1 - s.mid(x_end)) > FOLLOW_MAX * sp {
                    break;
                }
                continue;
            }
            _ if on_line => line += 1.0,
            Some(_) => ink += 1.0,
            None => blank += 1.0,
        }
        fresh.clear();
        hidden |= line + ink > FOLLOW_BLANK * sp;
        if line > FOLLOW_LINE * sp || ink > FOLLOW_INK * sp || blank > FOLLOW_DOTS * sp || specks && near.is_some() {
            break;
        }
    }
    // 逐列一段墨
    let mut cols: Vec<(i32, i32)> = Vec::new();
    let mut last = s.mid(x_end).round() as i32;
    let half = (s.shape().thick / 2.0).max(0.5);
    for &(x, y) in &seen[first..] {
        let n = ((x.round() as i64 - x_end) as f64 * out) as i64;
        if n <= 0 {
            continue;
        }
        let y = y.round() as i32;
        // 断口按直线补
        let m = cols.len() as i64;
        let from = last;
        for g in m + 1..=n {
            let v = from + ((y - from) as f64 * (g - m) as f64 / (n - m) as f64).round() as i32;
            cols.push((last.min(v), last.max(v)));
            last = v;
        }
        let c = cols.last_mut().unwrap();
        *c = (c.0.min(y), c.1.max(y));
        last = y;
    }
    // 只见到一两个像素的不算
    if (cols.len() as f64) < half {
        cols.clear();
    }
    cols
}

/// 本来就宽过这么多、拱过这么多（相对线距）的笔画才续描：碎段没有可靠的走向，直的（松叶的臂、连谱横杠）没有弯度可推；
/// 单个符尾的弯钩按列只追得出一格上下，续到底就像一条陡的短弧。
const TAIL_MIN: f64 = 1.4;
const TAIL_ARCH: f64 = 0.1;

/// 弧的两端各往外续描一截（[`follow`]）。
fn extend_tails(f: &PageFrame, heads: &[(f64, f64)], s: &mut Stroke, sp: f64) {
    let shape = s.shape();
    if s.width() < TAIL_MIN * sp || shape.arch().0 < TAIL_ARCH * sp || shape.thick > arcs::THICK_MAX * sp {
        return;
    }
    let (l, r) = (follow(f, heads, s, true, sp), follow(f, heads, s, false, sp));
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

/// 首尾相接的两条弧（[`split_cusps`]）之间的尖：比两边的弧顶低这么多、两侧走向（各取 [`CUSP_SPAN`] 宽）差这么多（相对线距）。
/// 弧肚子搭在符杠上走一小段也有个浅尖（两成格）。
const CUSP_DEPTH: f64 = 0.35;
const CUSP_KINK: f64 = 0.35;
const CUSP_SPAN: f64 = 0.6;
/// 切开后的两半各要有这么宽（相对线距）：弧尾粘着的碎墨不当第二条弧。
const CUSP_HALF: f64 = 1.4;

/// 一个音头上前一条弧收、后一条弧起（圆滑线接延音线、一串延音线），两条弧的尖碰在一起，追成一条。
/// 一条弧从头到尾朝一侧拱；中间有个尖朝另一侧、两边又各自朝同一侧拱的，是两条，从尖上切开。
fn split_cusps(v: Vec<Stroke>, sp: f64) -> Vec<Stroke> {
    let (half, span) = ((CUSP_HALF * sp) as usize, (CUSP_SPAN * sp).max(3.0) as usize);
    let part = |s: &Stroke, a: usize, b: usize| Stroke { x0: s.x0 + a as i64, cols: s.cols[a..b].to_vec() };
    let low = |r: &[f64]| r.iter().fold(f64::MAX, |m, &v| m.min(v));
    let depth = |z: &[f64], i: usize| z[i] - low(&z[..i]).max(low(&z[i..]));
    let cusp = |s: &Stroke| -> Option<usize> {
        let n = s.cols.len();
        if n < 2 * half + 1 {
            return None;
        }
        // 朝上拱的弧之间，尖朝下（y 最大）；朝下拱的翻过来看
        [1.0, -1.0].into_iter().find_map(|dir| {
            let z: Vec<f64> = s.cols.iter().map(|c| dir * (c.0 + c.1) as f64 / 2.0).collect();
            let i = (half..n - half).max_by(|&i, &j| depth(&z, i).total_cmp(&depth(&z, j)))?;
            let depth = depth(&z, i);
            let (l, r) = (part(s, 0, i + 1), part(s, i, n));
            let kink = dir * (l.end_slope(false, span) - r.end_slope(true, span));
            let arched = [&l, &r].iter().all(|h| h.shape().arch().1 == (dir > 0.0));
            (arched && depth >= CUSP_DEPTH * sp && kink >= CUSP_KINK).then_some(i)
        })
    };
    // 次序照旧（后面同两端的弧先到先留）
    let mut todo: Vec<Stroke> = v.into_iter().rev().collect();
    let mut out = Vec::new();
    while let Some(s) = todo.pop() {
        match cusp(&s) {
            Some(i) => todo.extend([part(&s, i, s.cols.len()), part(&s, 0, i + 1)]),
            None => out.push(s),
        }
    }
    out
}

/// 一条笔画占一段字框宽的这么多，那段「字」就是它（[`pieces`]）。
const TEXT_ARC: f64 = 0.6;

/// 整页的细笔画（跨谱线接好的）。落在字行里的不要。
pub fn pieces(f: &PageFrame, notes: &[RowNotes], text: &PageText) -> Vec<Piece> {
    let sp = f.unit.space;
    let mask = thin_mask(f, (THIN * sp).round().max(2.0) as usize);
    let raw = trace(&mask, f.ink.w, f.ink.h, (MIN_PIECE * sp).round().max(3.0) as usize);
    // 字行里的笔画（横、撇、捺）不当候选。一整段字的框几乎就是这一条拱着的笔画的，是孤零零的短弧被当成字送去认了，不是字
    let in_text = |s: &Stroke| {
        let sh = s.shape();
        let arc = s.width() >= arcs::MIN_W * sp && sh.arch().0 >= arcs::MIN_ARCH * sp && sh.back() <= arcs::BACK_PER_ARCH * sh.arch().0;
        let (cx, cy) = ((s.x0 + s.x1()) as f64 / 2.0, s.mid((s.x0 + s.x1()) / 2));
        text.bands.iter().flat_map(|b| b.lines.iter()).flat_map(|l| l.segs.iter()).any(|g| cx >= g.rect.x && cx <= g.rect.right() && cy >= g.rect.y && cy <= g.rect.bottom() && !(arc && s.width() >= TEXT_ARC * g.rect.w))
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
    let heads: Vec<(f64, f64)> = notes.iter().flat_map(|r| &r.chords).flat_map(|c| &c.heads).map(|h| (h.x, h.y)).collect();
    out.iter_mut().for_each(|s| extend_tails(f, &heads, s, sp));
    drop_covered(&mut out, sp);
    let out = split_cusps(out, sp);
    out.into_iter().map(|stroke| Piece { shape: stroke.shape(), stroke, curve: false }).collect()
}

/// 一页的线性符号。
pub fn page_spans(f: &PageFrame, attrs: &[RowAttrs], notes: &[RowNotes], text: &PageText) -> PageSpans {
    let ps = pieces(f, notes, text);
    judge(&f.layout, &f.ink, attrs, notes, &text.rows, ps)
}

/// 细笔画 → 弧、松叶、房子（像素页、矢量页同一份判据；`ink` 是回看墨迹的探针）。
pub fn judge(f: &Layout, ink: &dyn Probe, attrs: &[RowAttrs], notes: &[RowNotes], text: &[RowText], ps: Vec<Piece>) -> PageSpans {
    let wedges = wedges::wedges(f, attrs, text, &ps);
    let voltas = voltas::voltas(f, ink, attrs, &ps);
    let arcs = arcs::arcs(f, attrs, notes, &ps);
    PageSpans { arcs, wedges, voltas }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 两个朝上拱的半周期首尾相接切成两条；单条弧、弧肚子上的浅坑不切。
    #[test]
    fn cusps_split_touching_arcs() {
        let sp = 16.0;
        let arch = |w: usize, h: f64| (0..=w).map(move |i| (100.0 - h * (std::f64::consts::PI * i as f64 / w as f64).sin()).round() as i32);
        let stroke = |ys: Vec<i32>| Stroke { x0: 10, cols: ys.into_iter().map(|y| (y, y + 2)).collect() };
        let two = split_cusps(vec![stroke(arch(60, 14.0).chain(arch(90, 16.0).skip(1)).collect())], sp);
        assert_eq!(two.iter().map(|s| (s.x0, s.x1())).collect::<Vec<_>>(), vec![(10, 70), (70, 160)]);
        assert_eq!(split_cusps(vec![stroke(arch(150, 20.0).collect())], sp).len(), 1);
        let dent = arch(150, 20.0).enumerate().map(|(i, y)| y + if (70..80).contains(&i) { 3 } else { 0 }).collect();
        assert_eq!(split_cusps(vec![stroke(dent)], sp).len(), 1);
    }
}
