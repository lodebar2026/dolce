//! 松叶（渐强 / 渐弱）：两条直的细笔画，一头挨着、另一头张开。整条连着尖的松叶在追踪时已在尖处分成两条边。
use super::Piece;
use crate::attrs::RowAttrs;
use crate::page::Layout;
use crate::text::classify::{LyricLine, RowText};

/// 一条边：宽度下限（相对线距）、离两端连线最远不过这么多（弧拱得高）、斜率上限、墨厚上限。
const ARM_MIN_W: f64 = 2.0;
const ARM_DEV: f64 = 0.2;
const ARM_SLOPE: f64 = 0.35;
const ARM_THICK: f64 = 0.3;
/// 两条边横向交叠不少于较长那条的这么多；尖的一头两边相隔不过、开口一头不少于 / 不多于这么多（相对线距），开口至少是尖的这么多倍。
const OVERLAP: f64 = 0.6;
/// `TIP_MAX` 试过放到 0.7（总谱线距小、松叶照常大小时尖端开着 0.6 格上下）：找到了但归属挪了、净得失为零，没改。
const TIP_MAX: f64 = 0.5;
const OPEN_MIN: f64 = 0.55;
const OPEN_MAX: f64 = 3.2;
const OPEN_RATIO: f64 = 2.0;
/// 续画的松叶离行首区右缘 / 谱表右端不过这么多格，纵向离那行谱不过这么多格。
const CUT_EDGE: f64 = 3.0;
const CUT_DY: f64 = 14.0;
/// 松叶在上面那行谱底线之下这么远（相对线距）以内，归上面那行。
const ABOVE_FAR: f64 = 14.0;
const BELOW_NEAR: f64 = 0.5;

/// 一条松叶：归哪一行谱（它上面那行）、横向范围、中线 y、尖在左（渐强）。
#[derive(Clone, Debug, PartialEq)]
pub struct Wedge {
    pub staff: usize,
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
    pub cresc: bool,
}

fn y0_near(s: &dolce_omr_core::sheet::staff::Staff, y: f64) -> bool {
    y >= s.ys[0] - CUT_DY * s.space() && y <= s.ys[4] + CUT_DY * s.space()
}

/// 印在两行谱之间的力度、松叶归哪一行：归上面那行（`far` 格以内；印在所属谱表的下方、歌词那一层），
/// 贴着下面那行谱（离它不到离上面那行的 [`BELOW_NEAR`]，声乐谱印在谱表上方的）归下面，上面没有谱表的也归下面。
/// 大谱表的两行之间不看贴着谁：左手自己的力度印在下面那行的下方，两行之间的都是整个声部的，记在上面那行。
/// 离上面那行多远从 `floor`（那行谱自己的歌词在这一处的下沿，没有词的是谱表底线）量起：印在声乐行下方的松叶被歌词挤下来，
/// 按谱表量常离下面那行更近。记号印在本行谱上方的排法里，松叶也常夹在上一行的词与本行谱的正中，两种排法的距离重叠，光看距离分不开——这样的仍归上面。
/// 试过取最近的一行：大谱表两行正中的力度、与歌词并排的力度一多半归错。
pub fn owner_row(f: &Layout, x: f64, y: f64, far: f64, floor: &dyn Fn(usize) -> Option<f64>) -> Option<usize> {
    let over = |k: &usize| x >= f.staves[*k].left - f.staves[*k].space() && x <= f.staves[*k].right + f.staves[*k].space();
    let at = |k: usize| x.clamp(f.staves[k].left, f.staves[k].right);
    let (top, bottom) = (|k: usize| f.staves[k].top(at(k)), |k: usize| f.staves[k].bottom(at(k)));
    let above = (0..f.staves.len()).filter(over).filter(|&k| bottom(k) < y && y - bottom(k) <= far * f.staves[k].space()).max_by(|&p, &q| bottom(p).total_cmp(&bottom(q)));
    let below = (0..f.staves.len()).filter(over).filter(|&k| top(k) > y).min_by(|&p, &q| top(p).total_cmp(&top(q)));
    let grand = |a: usize, b: usize| f.systems.iter().any(|s| s.braces.iter().any(|&k| s.staves.get(k) == Some(&a) && s.staves.get(k + 1) == Some(&b)));
    match (above, below) {
        (Some(a), Some(b)) if grand(a, b) => Some(a),
        (Some(a), Some(b)) if top(b) - y < BELOW_NEAR * (y - floor(a).map_or(bottom(a), |v| v.max(bottom(a)))) => Some(b),
        (Some(a), _) => Some(a),
        (None, b) => b,
    }
}

/// `text`：各行谱的歌词（与 `staves` 同序）。
pub fn wedges(f: &Layout, attrs: &[RowAttrs], text: &[RowText], pieces: &[Piece]) -> Vec<Wedge> {
    let sp = f.unit.space;
    // 谱表里的直笔画（没标成存疑的谱线残段、加粗的线）不当边：两端都在谱表里才算——贴着谱表印的松叶，张开的那头会伸进谱表
    let in_staff = |p: &Piece| {
        let x = (p.shape.a.0 + p.shape.b.0) / 2.0;
        f.staves.iter().any(|s| x >= s.left && x <= s.right && [p.shape.a, p.shape.b].iter().all(|q| s.covers(q.0, q.1, 0.3)))
    };
    let arms: Vec<&Piece> = pieces
        .iter()
        .filter(|p| p.width() >= ARM_MIN_W * sp && p.shape.up.max(p.shape.down) <= ARM_DEV * sp && p.shape.slope().abs() <= ARM_SLOPE && p.shape.thick <= ARM_THICK * sp && !in_staff(p))
        .collect();
    let mut out: Vec<Wedge> = Vec::new();
    let mut used = vec![false; arms.len()];
    for i in 0..arms.len() {
        for j in 0..arms.len() {
            if i == j || used[i] || used[j] {
                continue;
            }
            // u 在上、l 在下
            let (u, l) = (&arms[i].stroke, &arms[j].stroke);
            let (xa, xb) = (u.x0.max(l.x0), u.x1().min(l.x1()));
            if (xb - xa) as f64 <= OVERLAP * u.width().max(l.width()) {
                continue;
            }
            let (ga, gb) = (l.mid(xa) - u.mid(xa), l.mid(xb) - u.mid(xb));
            // 尖那头两边可以贴住（精确几何的尖端间距正好是 0），不能交叉
            if ga < 0.0 || gb < 0.0 || ga.max(gb) <= 0.0 {
                continue;
            }
            let (tip, open) = (ga.min(gb), ga.max(gb));
            // 跨行的松叶在行首、行尾截断，尖的那头本来就张着口：那头落在行首区之后 / 谱表右端附近的不限尖端间距（开口仍要是它的 `OPEN_RATIO` 倍）
            let tip_x = if ga < gb { u.x0.min(l.x0) } else { u.x1().max(l.x1()) } as f64;
            let cut = f.staves.iter().enumerate().any(|(k, s)| {
                let lead = attrs.get(k).map_or(s.left, |r| r.lead_end.max(s.left));
                let near = |e: f64| (tip_x - e).abs() <= CUT_EDGE * s.space();
                (if ga < gb { near(lead) } else { near(s.right) }) && y0_near(s, u.mid(xa))
            });
            if tip > TIP_MAX * sp && !cut || open < OPEN_MIN * sp || open > OPEN_MAX * sp || open < OPEN_RATIO * tip {
                continue;
            }
            let (x0, x1) = (u.x0.min(l.x0) as f64, u.x1().max(l.x1()) as f64);
            let y = (u.mid(xa) + l.mid(xa) + u.mid(xb) + l.mid(xb)) / 4.0;
            let mx = (x0 + x1) / 2.0;
            // 归它上面那行谱（松叶印在所属谱表的下方、歌词之上）；上面没有谱表的归下面最近的
            // 松叶头顶上那行谱的歌词（横向有音节与它交叠、整行在它上面）的下沿
            let floor = |k: usize| {
                let over = |l: &&LyricLine| !l.above && l.y1 <= y && l.row.syls.iter().any(|s| s.x + s.w / 2.0 >= x0 && s.x - s.w / 2.0 <= x1);
                text.get(k)?.lyrics.iter().filter(over).map(|l| l.y1).max_by(f64::total_cmp)
            };
            let Some(staff) = owner_row(f, mx, y, ABOVE_FAR, &floor) else { continue };
            used[i] = true;
            used[j] = true;
            out.push(Wedge { staff, x0, x1, y, cresc: ga < gb });
        }
    }
    // 声乐谱把记号印在本行谱上方的排法里，两行谱之间的那条按距离会归到上面那行；上面那行自己头顶上已有一条左右差不多的，
    // 它就不会再有一条，这条是下面那行的（大谱表两行之间的除外，见 [`owner_row`]）
    let same = |p: &Wedge, q: &Wedge| p.x1.min(q.x1) - p.x0.max(q.x0) >= OVERLAP * (p.x1 - p.x0).max(q.x1 - q.x0);
    let over = |w: &Wedge| w.y < f.staves[w.staff].ys[0];
    let below: Vec<usize> = (0..out.len()).filter(|&i| !over(&out[i]) && out.iter().any(|o| o.staff == out[i].staff && over(o) && same(o, &out[i]))).collect();
    for i in below {
        let k = out[i].staff;
        let next = f.systems.iter().find_map(|s| {
            let at = s.staves.iter().position(|&v| v == k)?;
            s.staves.get(at + 1).copied().filter(|_| !s.braces.contains(&at))
        });
        if let Some(n) = next {
            out[i].staff = n;
        }
    }
    out.sort_by(|a, b| a.staff.cmp(&b.staff).then(a.x0.total_cmp(&b.x0)));
    out
}
