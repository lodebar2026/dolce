//! 矢量页的**细笔画原语**：曲线对象与不竖、不厚、不是谱线的直线段逐列取样成
//! 「一列一段墨」的 [`Stroke`]，交与位图同一份的弧、松叶、房子判据（`spans::judge`）。
//!
//! 矢量对象本来分开画：弧压着歌词、贴着符头都不粘，不用细墨掩膜、不用跨谱线拼接。
//! 同一条弧画两遍（填充的月牙 + 描边加粗）的，对象库已并成一组（`twin_of`），这里按组取外沿：只出一条笔画。
//! 曲线对象来的笔画标 [`Piece::curve`]（本身就是曲线，判弧不靠拱高与宽之比）；两个紧挨着的符头之间挤窄画的 U / ∩ 形延音线
//! 过不了普通弧判据，按对象形状另认（[`squeezed`]）。
use crate::spans::arcs::THICK_MAX;
use crate::spans::Piece;
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::curves::Stroke;
use dolce_omr_core::source::vector::{ObjSrc, VKind, VLine, VObj, VecPage};

/// 细：直线段线宽不过这么多（相对线距；同位图的细墨上限）。更厚的是符杠、粗小节线。
const THIN: f64 = 0.45;
/// 笔画至少这么宽（相对线距；同位图的碎段下限）。
const MIN_PIECE: f64 = 0.25;

/// 对象在竖线 `x` 上的墨的上下沿：填充取各环与竖线交点的最上最下；描边取交点上下各加半个线宽。
fn obj_extent(o: &VObj, x: f64) -> Option<(f64, f64)> {
    let mut ys: Vec<f64> = Vec::new();
    for r in &o.rings {
        let n = r.len();
        let segs = if o.fill { n } else { n.saturating_sub(1) };
        for i in 0..segs {
            let (p, q) = (r[i], r[(i + 1) % n]);
            let (lo, hi) = if p.0 <= q.0 { (p, q) } else { (q, p) };
            if x < lo.0 || x > hi.0 || hi.0 - lo.0 <= 1e-9 {
                continue;
            }
            ys.push(lo.1 + (hi.1 - lo.1) * (x - lo.0) / (hi.0 - lo.0));
        }
    }
    let (a, b) = (ys.iter().copied().fold(f64::MAX, f64::min), ys.iter().copied().fold(f64::MIN, f64::max));
    if ys.is_empty() {
        return None;
    }
    let half = if o.fill { 0.0 } else { (o.stroke / 2.0).max(0.5) };
    Some((a - half, b + half))
}

/// 直线段在竖线 `x` 上的墨。描边折线的斜边也逐段取（松叶两臂常是一条 M L L 折线，只留横竖就整个丢）。
fn line_extent(l: &VLine, x: f64) -> Option<(f64, f64)> {
    let (lo, hi) = if l.a.0 <= l.b.0 { (l.a, l.b) } else { (l.b, l.a) };
    if x < lo.0 || x > hi.0 || hi.0 - lo.0 <= 1e-9 {
        return None;
    }
    let y = lo.1 + (hi.1 - lo.1) * (x - lo.0) / (hi.0 - lo.0);
    let half = (l.w / 2.0).max(0.5);
    Some((y - half, y + half))
}

/// 在 `[x0, x1]` 上逐列（列心）取样成笔画；取不到的列沿用上一列。
fn sample(x0: f64, x1: f64, ext: &dyn Fn(f64) -> Option<(f64, f64)>) -> Option<Stroke> {
    let (a, b) = (x0.floor() as i64, x1.ceil() as i64 - 1);
    if b < a {
        return None;
    }
    let mut cols: Vec<(i32, i32)> = Vec::with_capacity((b - a + 1) as usize);
    let mut last: Option<(i32, i32)> = None;
    for x in a..=b {
        let c = ext(x as f64 + 0.5).map(|(t, u)| {
            let t = t.floor() as i32;
            (t, (u.ceil() as i32 - 1).max(t))
        });
        match c.or(last) {
            Some(c) => {
                cols.push(c);
                last = Some(c);
            }
            None if cols.is_empty() => continue,
            None => return None,
        }
    }
    let lead = (b - a + 1) as usize - cols.len();
    (!cols.is_empty()).then(|| Stroke { x0: a + lead as i64, cols })
}

/// 两个曲线对象端点相接：端点相距不过这么多（相对线距）。
const CHAIN_GAP: f64 = 0.12;
/// 一条弧的两条边：外框横向交叠占窄的那个的这么多，纵向也交叠。
const EDGE_OVERLAP: f64 = 0.6;

/// 两个对象在共同的横向范围里（取五处）墨心的纵向距离，取中位。一条弧的上下两沿相隔不过弧厚；
/// 和弦里叠着的两条延音线外框也交叠，但上下错开约一格，不能并。
fn edge_gap(a: &VObj, b: &VObj) -> f64 {
    let (x0, x1) = (a.rect.x.max(b.rect.x), a.rect.right().min(b.rect.right()));
    let mid = |o: &VObj, x: f64| obj_extent(o, x).map(|(t, u)| (t + u) / 2.0);
    let v: Vec<f64> = (1..=5).filter_map(|k| x_at(x0, x1, k)).filter_map(|x| Some((mid(a, x)? - mid(b, x)?).abs())).collect();
    dolce_omr_core::geom::median(&v, 0.0)
}

fn x_at(x0: f64, x1: f64, k: usize) -> Option<f64> {
    (x1 > x0).then(|| x0 + (x1 - x0) * k as f64 / 6.0)
}

/// 折线的两个端点。
fn ends(o: &VObj) -> Option<[(f64, f64); 2]> {
    let r = o.rings.first()?;
    Some([*r.first()?, *r.last()?])
}

/// 一个描边对象里装着几条弧的半截（八段锦叠着的延音线：上一条的收口与下一条的左半画在同一个对象里，外框又高又窄，
/// 归类成了字形）：按子路径拆开，外框挨着的归一块，扁平的各块当曲线。
fn split_curves(vp: &VecPage) -> Vec<VObj> {
    let mut out = Vec::new();
    for o in vp.objs.iter().filter(|o| o.kind == VKind::Glyph && o.curved && !o.fill && o.rings.len() >= 2 && matches!(o.src, ObjSrc::Path(_))) {
        let closed = |g: &Vec<(f64, f64)>| g.first() == g.last();
        if o.rings.iter().any(closed) {
            continue;
        }
        let mut parts: Vec<(Rect, Vec<Vec<(f64, f64)>>)> = Vec::new();
        for g in &o.rings {
            let (x0, x1) = g.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
            let (y0, y1) = g.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
            // 收口的短竖线不成弧
            if x1 - x0 < y1 - y0 {
                continue;
            }
            let r = Rect::new(x0, y0, x1 - x0, y1 - y0);
            match parts.iter_mut().find(|(q, _)| q.x <= r.right() && q.right() >= r.x && q.y <= r.bottom() && q.bottom() >= r.y) {
                Some(q) => {
                    q.0 = q.0.union(&r);
                    q.1.push(g.clone());
                }
                None => parts.push((r, vec![g.clone()])),
            }
        }
        out.extend(parts.into_iter().map(|(rect, rings)| VObj { kind: VKind::Curve, rect, subpaths: rings.len(), rings, twin_of: None, ..o.clone() }));
    }
    out
}

/// 曲线对象分组（并查）：画两遍的（`twin_of`）、外框大半交叠的（一条弧的上下两条边）、端点相接的（一段接一段）归一组。
fn curve_groups<'a>(vp: &'a VecPage, split: &'a [VObj], sp: f64) -> Vec<Vec<&'a VObj>> {
    let cs: Vec<&VObj> = vp.objs.iter().chain(split).filter(|o| o.kind == VKind::Curve).collect();
    let mut up: Vec<usize> = (0..cs.len()).collect();
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let tol = CHAIN_GAP * sp;
    let mut order: Vec<usize> = (0..cs.len()).collect();
    order.sort_by(|&a, &b| cs[a].rect.x.total_cmp(&cs[b].rect.x));
    for (k, &i) in order.iter().enumerate() {
        for &j in &order[k + 1..] {
            let (a, b) = (cs[i], cs[j]);
            if b.rect.x > a.rect.right() + tol {
                break;
            }
            let twin = a.twin_of == Some(b.id) || b.twin_of == Some(a.id);
            let xo = a.rect.right().min(b.rect.right()) - a.rect.x.max(b.rect.x);
            let yo = a.rect.bottom().min(b.rect.bottom()) - a.rect.y.max(b.rect.y);
            let edges = !a.fill && !b.fill && xo >= EDGE_OVERLAP * a.rect.w.min(b.rect.w) && yo > 0.0 && edge_gap(a, b) <= THICK_MAX * sp;
            let chain = match (ends(a), ends(b)) {
                (Some(ea), Some(eb)) if !a.fill && !b.fill => ea.iter().any(|p| eb.iter().any(|q| (p.0 - q.0).hypot(p.1 - q.1) <= tol)),
                _ => false,
            };
            if twin || edges || chain {
                let (ri, rj) = (root(&mut up, i), root(&mut up, j));
                up[ri] = rj;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<&VObj>> = std::collections::BTreeMap::new();
    for (i, &c) in cs.iter().enumerate() {
        let r = root(&mut up, i);
        groups.entry(r).or_default().push(c);
    }
    groups.into_values().collect()
}

/// 一页的细笔画。`staff_lines`：谱线段（`vp.lines` 的下标）；`sp`：线距。
pub fn pieces(vp: &VecPage, staff_lines: &[usize], sp: f64) -> Vec<Piece> {
    let mut out: Vec<(Stroke, bool)> = Vec::new();
    // 曲线对象：画两遍的（填充 + 描边）、一条弧的上下两条边、一段接一段拼起来的，并成一组按组取外沿
    let split = split_curves(vp);
    for g in curve_groups(vp, &split, sp) {
        let (x0, x1) = (g.iter().map(|o| o.rect.x).fold(f64::MAX, f64::min), g.iter().map(|o| o.rect.right()).fold(f64::MIN, f64::max));
        if x1 - x0 < MIN_PIECE * sp {
            continue;
        }
        let ext = |x: f64| g.iter().filter_map(|t| obj_extent(t, x)).reduce(|p, q| (p.0.min(q.0), p.1.max(q.1)));
        out.extend(sample(x0, x1, &ext).map(|s| (s, true)));
    }
    // 直线段：谱线、竖的、厚的、短的不要
    for (i, l) in vp.lines.iter().enumerate() {
        if staff_lines.contains(&i) || l.is_v() || l.w > THIN * sp || (l.b.0 - l.a.0).abs() < MIN_PIECE * sp {
            continue;
        }
        out.extend(sample(l.a.0.min(l.b.0), l.a.0.max(l.b.0), &|x| line_extent(l, x)).map(|s| (s, false)));
    }
    out.into_iter().map(|(stroke, curve)| Piece { shape: stroke.shape(), stroke, curve }).collect()
}

/// 挤窄延音线的外框（相对线距）：宽在这之间、高不过这么多（符尾也是窄的单环曲线，但有两三格高）。
/// 宽上限不取普通弧的宽下限：一格多宽的也有拱高过宽一半、普通弧判据不收的（在你呼召之地第 20 小节，宽 1.2 格高 1 格）；
/// 与普通弧两边都认的按两端去重。
const SQUEEZE_W: (f64, f64) = (0.25, 2.0);
const SQUEEZE_H: (f64, f64) = (0.4, 1.5);
/// U 形：中线上的墨只在拱底这一侧的这么多高以内（开口那一半是空的）；左右最外这么宽以内，墨都伸到开口那一侧的这么多高以内（臂尖）。
const SQUEEZE_MID: f64 = 0.45;
const SQUEEZE_SIDE_AT: f64 = 0.3;
const SQUEEZE_SIDE: f64 = 0.25;

/// U / ∩ 形的单环曲线对象：两个紧挨着的符头之间挤窄画的延音线（Guitar Pro 转曲 PDF 的同音短延音线就是这样，宽半格、高一格）。
/// 判形状：中线上的墨只在拱底一侧薄薄一层，左右两边的墨都伸到开口那一侧的边。回 `(外框, 朝上拱)`；挂不挂得上和弦由
/// [`crate::spans::arcs::squeezed_tie`] 定。
pub fn squeezed(objs: &[VObj], sp: f64) -> Vec<(Rect, bool)> {
    let mut out = Vec::new();
    for o in objs.iter().filter(|o| o.kind == VKind::Curve && o.subpaths == 1 && o.twin_of.is_none()) {
        let r = o.rect;
        if r.w < SQUEEZE_W.0 * sp || r.w >= SQUEEZE_W.1 * sp || r.h < SQUEEZE_H.0 * sp || r.h > SQUEEZE_H.1 * sp {
            continue;
        }
        let at = |f: f64| obj_extent(o, r.x + f * r.w);
        let Some(mid) = at(0.5) else { continue };
        // 左 / 右最外一截里墨的最上沿与最下沿（臂尖）
        let side = |from: f64| {
            (0..=6).filter_map(|k| at(from + SQUEEZE_SIDE_AT * k as f64 / 6.0)).fold((f64::MAX, f64::MIN), |a, e| (a.0.min(e.0), a.1.max(e.1)))
        };
        let (l, rt) = (side(0.0), side(1.0 - SQUEEZE_SIDE_AT));
        // U：拱底在下（弧画在音下方、朝下拱）；∩ 反之
        let u = mid.0 >= r.y + (1.0 - SQUEEZE_MID) * r.h && l.0 <= r.y + SQUEEZE_SIDE * r.h && rt.0 <= r.y + SQUEEZE_SIDE * r.h;
        let n = mid.1 <= r.y + SQUEEZE_MID * r.h && l.1 >= r.bottom() - SQUEEZE_SIDE * r.h && rt.1 >= r.bottom() - SQUEEZE_SIDE * r.h;
        if u != n {
            out.push((r, n));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_sampled_per_column() {
        let l = VLine { obj: 0, a: (10.0, 20.0), b: (30.0, 30.0), w: 2.0 };
        let s = sample(10.0, 30.0, &|x| line_extent(&l, x)).unwrap();
        assert_eq!((s.x0, s.x1()), (10, 29));
        // 列心 10.5 处中线 20.25，上下各一：19.25 ~ 21.25
        assert_eq!(s.cols[0], (19, 21));
        assert!(s.cols.iter().all(|c| c.1 >= c.0));
    }

    fn curve(ring: Vec<(f64, f64)>) -> VObj {
        let (x0, x1) = ring.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
        let (y0, y1) = ring.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        VObj {
            id: 0,
            kind: VKind::Curve,
            src: dolce_omr_core::source::vector::ObjSrc::Path(0),
            rect: Rect::new(x0, y0, x1 - x0, y1 - y0),
            rings: vec![ring],
            fill: true,
            stroke: 0.0,
            curved: true,
            subpaths: 1,
            twin_of: None,
        }
    }

    #[test]
    fn squeezed_u_and_cap() {
        // 宽 9、高 18 的 U（线距 18）：外沿 0,0 → 4.5,18 → 9,0，内沿收回 1 个单位
        let u = vec![(0.0, 0.0), (2.0, 14.0), (4.5, 18.0), (7.0, 14.0), (9.0, 0.0), (8.0, 0.0), (6.0, 13.0), (4.5, 16.0), (3.0, 13.0), (1.0, 0.0)];
        let cap: Vec<(f64, f64)> = u.iter().map(|&(x, y)| (x, 18.0 - y)).collect();
        let got: Vec<bool> = squeezed(&[curve(u), curve(cap)], 18.0).into_iter().map(|(_, above)| above).collect();
        assert_eq!(got, vec![false, true]);
        // 实心的一团（符尾、符头）两边与中线都满，不算
        assert!(squeezed(&[curve(vec![(0.0, 0.0), (9.0, 0.0), (9.0, 18.0), (0.0, 18.0)])], 18.0).is_empty());
    }
}
