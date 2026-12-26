//! **小节线**（在符头之前定）：竖段里纵贯一行谱（首线到末线）、两端不伸出谱表（或伸进同系统的邻行，贯穿小节线）、
//! 两端旁边没挂着符头那样的一团墨（那是符干）的，按相邻几根并成一条（双线、终止线、反复记号的粗细两笔）。
use crate::frame::ink::{Probe, VSeg, BG};
use crate::frame::systems::System;
pub use dolce_omr_core::sheet::music::BarStyle;
use dolce_omr_core::sheet::{Staff, Unit};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;

/// 两端可以超出首末线多少（相对线距）还算「不伸出谱表」。
const END_TOL: f64 = 0.6;
/// 两端要盖到首末线以内多少（相对线距）：短过这个的是谱表里的竖笔（升降号、符干）。
const REACH_TOL: f64 = 0.35;
/// 竖笔最宽（相对线距）：再宽是实心块。
const MAX_WIDTH: f64 = 0.8;
/// 旁边紧挨着一根纵贯细线的竖笔可以宽到这么多（相对线距）：终止线、反复记号的粗笔，扫描后墨晕开，常宽过 [`MAX_WIDTH`]。
/// 单独一根宽的不放：一列叠着的实心头、粗括号也是这个样子。
const FAT_WIDTH: f64 = 1.3;
/// 一组两笔时宽的那笔是窄的这么多倍就算一粗一细：小字号的页上细笔中位数量得偏宽，[`HEAVY`] 比不出来；同组两笔印在一处，浓淡相同，直接相比更准。
const PAIR_HEAVY: f64 = 1.6;
/// 粗笔从上到下一样宽：墨占不到竖段宽这么多（`.0`）的行，连着的一段不长过谱表高的这么多（`.1`，约两成线距）。紧跟在小节线
/// 后面的拍号数字（上下两个数字竖着连成一列）宽窄相当，但「4」的脚、「2」「3」的腰总有一段只剩一根细笔。
/// 不按外接框的填充率分，也不数够宽的行占多少：扫描毛糙的粗笔缺口零散，这两样都和数字混在一起。
const SOLID: (f64, f64) = (0.6, 0.05);
/// 粗笔：宽过细笔中位数的这个倍数（终止线、反复记号那一笔）。不取更大：扫描件细笔糊宽，粗细比只有 2 上下（新编 184）。
const HEAVY: f64 = 1.8;
/// 粗笔至少这么宽（相对线距）：细笔 0.1~0.16 格，粗笔半格上下。
const HEAVY_MIN: f64 = 0.28;
/// 几根竖笔相隔不过这么多（相对线距）并成一条小节线。
const GROUP_GAP: f64 = 1.0;
/// 谱行左端这么宽（相对线距）以内的竖笔是系统线 / 括号，不算小节线。
const START_ZONE: f64 = 0.8;
/// 端点旁符头窗：宽（相对线距）、窗里墨占比过这个就当挂着符头。
const HEAD_WIN: f64 = 1.2;
const HEAD_FILL: f64 = 0.35;
/// 竖笔在谱表里横向连着的墨（平方线距）过这个数就不是小节线（见 `attached`）。
const ATTACH: f64 = 0.4;
/// 粘着拍号的小节线（见 `glued_to_time`）：数字列宽（相对线距），左边连着的墨至多、上下两个数字各自的墨至少（平方线距）。
const TIME_COL: f64 = 1.6;
const GLUE_CLEAN: f64 = 0.1;
const GLUE_DIGIT: f64 = 0.45;
/// 端点旁挂着的空心头的孔（相对线距）：宽、高的范围，孔离竖笔至多多远，孔面积占外接盒至多多少（见 `ring_at_end`）。
const RING_W: (f64, f64) = (0.3, 1.1);
const RING_H: (f64, f64) = (0.3, 0.9);
const RING_GAP: f64 = 0.35;
const RING_FILL: f64 = 0.85;

/// 一行谱上的一条小节线。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Barline {
    /// 代表 x（几笔的中心）与左右缘。
    pub x: f64,
    pub x0: f64,
    pub x1: f64,
    pub style: BarStyle,
    /// 组成它的竖段（证据；系统内互证补出来的没有）。
    pub segs: Vec<VSeg>,
    pub src: BarSrc,
    /// 存疑：竖笔在谱表里横向连着一团墨（见 `attached`）。多行系统里要别的行作证才留；单行系统里留着带标记，由音符层按满拍裁。
    pub weak: bool,
    /// 左边有反复点（反复结束）、右边有反复点（反复开始）。
    pub repeat_left: bool,
    pub repeat_right: bool,
}

/// 小节线从哪来。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BarSrc {
    /// 本行的竖段。
    Seg,
    /// 同系统别的行有、本行回原图验到竖墨补的。
    Ink,
    /// 三行以上的系统过半的行都有、本行照多数补的（没验墨）。
    Vote,
}

/// 一行谱的小节线候选（未经系统内互证）。`above` / `below`：同系统上下邻行（贯穿小节线可以伸进去）。
pub fn staff_barlines<P: Probe + ?Sized>(ink: &P, segs: &[VSeg], s: &Staff, unit: &Unit, above: Option<&Staff>, below: Option<&Staff>) -> Vec<Barline> {
    barlines_with(ink, segs, s, unit, above, below, false)
}

/// 同 [`staff_barlines`]；`loose`：右边紧跟着拍号数字的（见 [`digits_after`]）也收，由调用方拿别的行作证。
fn barlines_with<P: Probe + ?Sized>(ink: &P, segs: &[VSeg], s: &Staff, unit: &Unit, above: Option<&Staff>, below: Option<&Staff>, loose: bool) -> Vec<Barline> {
    let sp = s.space();
    let all: Vec<VSeg> = segs
        .iter()
        .flat_map(|v| own_parts(ink, v, s, sp, above, below))
        .filter(|v| {
            let x = v.cx();
            // 谱行左端那根是系统线（框架层另认），不是小节线
            if x < s.left + sp * START_ZONE || x > s.right + sp || v.cols as f64 > sp * FAT_WIDTH {
                return false;
            }
            if !spans_staff(v, s, sp, above, below) {
                return false;
            }
            let (top, bot) = (s.top(x), s.bottom(x));
            let (y0, y1) = (v.y0 as f64, v.y1 as f64);
            // 几何精确时，两端正落在首末线（或伸进邻行的首末线）上的就是小节线：端点旁贴着的头是别的音（延音的和弦紧挨着小节线），不是挂在它上面的
            let tol = (s.thick[0] * 1.5).max(sp * 0.08);
            let on_line = |y: f64, a: f64, b: Option<f64>| (y - a).abs() <= tol || b.is_some_and(|b| (y - b).abs() <= tol);
            let snapped = ink.exact() && on_line(y0, top, above.map(|a| a.bottom(x))) && on_line(y1, bot, below.map(|b| b.top(x)));
            // 落在线上也可能是干：从首线下到末线的干（E4 音朝上的干、杠在首线上）——干端收在头里、不正落在线上（离线过 0.75 线宽），
            // 头贴着干长（零距离）；小节线两端正落在线上，旁边的音总隔着一点
            let tight = (s.thick[0] * 0.75).max(1.0);
            let off_line = !on_line(y0, top, above.map(|a| a.bottom(x))) || !on_line(y1, bot, below.map(|b| b.top(x))) || {
                let t = |y: f64, a: f64, b: Option<f64>| (y - a).abs() <= tight || b.is_some_and(|b| (y - b).abs() <= tight);
                !t(y0, top, above.map(|a| a.bottom(x))) || !t(y1, bot, below.map(|b| b.top(x)))
            };
            // 精确时只认挂在一侧的头：两侧同时有墨的是横穿过去的延音线、弧（跨小节线的延音线正从小节线下端穿过）
            let one_side = || head_sides(ink, v, sp, (s.thick[0].ceil() as i64).max(2)).iter().any(|&(l, r)| l != r);
            if snapped { !(off_line && one_side()) } else { !head_at_end(ink, v, s, sp) || (loose && digits_after(ink, v, sp)) }
        })
        .collect();
    let (mut cands, fat): (Vec<VSeg>, Vec<VSeg>) = all.into_iter().partition(|v| v.cols as f64 <= sp * MAX_WIDTH);
    let beside: Vec<VSeg> = fat.into_iter().filter(|f| cands.iter().any(|c| f.cols as f64 >= c.cols as f64 * HEAVY && (c.x0 as f64 - f.x1 as f64).max(f.x0 as f64 - c.x1 as f64) <= sp * GROUP_GAP && (c.x0 > f.x1 + 1 || f.x0 > c.x1 + 1)) && solid(ink, f)).collect();
    cands.extend(beside);
    cands.sort_by_key(|a| a.x0);
    let thin = {
        let mut w: Vec<f64> = cands.iter().map(|v| stroke(ink, v)).collect();
        w.sort_by(f64::total_cmp);
        w.get(w.len() / 2).copied().unwrap_or(unit.thick.round()).max(1.0)
    };
    // 旁边连着多少墨按并笔之前的竖段量：并过的框宽，拍号数字的斜笔也框了进去，量出来就小了
    let pieces = cands.clone();
    let att = |v: &VSeg| pieces.iter().filter(|p| p.x0 >= v.x0 && p.x1 <= v.x1).map(|p| attached(ink, p, s, sp)).fold(f64::INFINITY, f64::min);
    let mut out: Vec<Barline> = Vec::new();
    for v in cands {
        match out.last_mut() {
            Some(b) if (v.x0 as f64) - b.x1 <= sp * GROUP_GAP => {
                // 与前一笔之间没有一列空白的是同一笔：线略歪、边上有缺口时，竖段按列切出首尾相叠的两截，不是双线
                match b.segs.last_mut().filter(|_| v.x0 as f64 <= b.x1 + 1.0) {
                    Some(p) => *p = VSeg { x0: p.x0.min(v.x0), x1: p.x1.max(v.x1), y0: p.y0.min(v.y0), y1: p.y1.max(v.y1), cols: p.cols.max(v.cols) },
                    None => b.segs.push(v),
                }
                b.x1 = b.x1.max(v.x1 as f64);
            }
            _ => out.push(Barline { x: v.cx(), x0: v.x0 as f64, x1: v.x1 as f64, style: BarStyle::Regular, segs: vec![v], src: BarSrc::Seg, weak: false, repeat_left: false, repeat_right: false }),
        }
    }
    for b in &mut out {
        // 一组里有孤立的一笔、也有旁边连着一团墨的（紧挨着小节线的符干）：只留孤立的
        if b.segs.len() >= 2 {
            let lone: Vec<VSeg> = b.segs.iter().copied().filter(|v| att(v) < attach_max()).collect();
            if !lone.is_empty() && lone.len() < b.segs.len() {
                b.x0 = lone.iter().map(|v| v.x0).min().unwrap() as f64;
                b.x1 = lone.iter().map(|v| v.x1).max().unwrap() as f64;
                b.segs = lone;
            }
        }
        // 宽的那笔不是实心的一条：紧跟在小节线后面的拍号数字，不是终止线的粗笔
        if b.segs.len() >= 2 {
            let bar: Vec<VSeg> = b.segs.iter().copied().filter(|v| stroke(ink, v) < thin * HEAVY || solid(ink, v)).collect();
            if !bar.is_empty() && bar.len() < b.segs.len() {
                b.x0 = bar.iter().map(|v| v.x0).min().unwrap() as f64;
                b.x1 = bar.iter().map(|v| v.x1).max().unwrap() as f64;
                b.segs = bar;
            }
        }
        b.x = (b.x0 + b.x1) / 2.0;
        b.repeat_left = repeat_dots(ink, s, b.x0 - sp * 1.1, b.x0 - 2.0);
        b.repeat_right = repeat_dots(ink, s, b.x1 + 2.0, b.x1 + sp * 1.1);
        // 挂空心头的孔只在单行系统里看：多行系统里干只出现在一行，本就由同 x 互证摘掉；
        // 在那里也看孔，真小节线旁的头、扫描噪点围出的孔会把整簇标成存疑摘掉（合唱谱净亏）
        let single = above.is_none() && below.is_none();
        b.weak = b.segs.iter().all(|v| att(v) >= attach_max() || (single && ring_at_end(ink, v, s, sp)));
        let ws: Vec<f64> = b.segs.iter().map(|v| stroke(ink, v)).collect();
        let mut heavy: Vec<bool> = ws.iter().map(|&w| w >= thin * HEAVY && w >= sp * HEAVY_MIN).collect();
        if let [p, q] = ws[..] {
            if p.max(q) >= p.min(q) * PAIR_HEAVY && p.max(q) >= sp * HEAVY_MIN {
                heavy = vec![p > q, q > p];
            }
        }
        b.style = match heavy.as_slice() {
            [true] => BarStyle::Heavy,
            [_] => BarStyle::Regular,
            [false, false, ..] => BarStyle::LightLight,
            [false, true, ..] => BarStyle::LightHeavy,
            [true, false, ..] => BarStyle::HeavyLight,
            _ => BarStyle::Heavy,
        };
    }
    out
}

/// 竖笔的笔画宽（像素）：逐行数竖段框里的墨取中位。线歪着走时竖段跨的列数比笔画宽，两根一样的细线会比出一粗一细来。
fn stroke<P: Probe + ?Sized>(ink: &P, v: &VSeg) -> f64 {
    if ink.exact() {
        return v.cols as f64;
    }
    let w: Vec<f64> = (v.y0 as i64..=v.y1 as i64).map(|y| (v.x0 as i64..=v.x1 as i64).filter(|&x| ink.at(x, y) == crate::frame::ink::INK).count() as f64).filter(|&n| n > 0.0).collect();
    dolce_omr_core::geom::median(&w, v.cols as f64)
}

/// 竖段是实心的一条（见 [`SOLID`]）。
fn solid<P: Probe + ?Sized>(ink: &P, v: &VSeg) -> bool {
    let full = |y: i64| (v.x0 as i64..=v.x1 as i64).filter(|&x| ink.at(x, y) != BG).count() as f64 >= SOLID.0 * v.cols as f64;
    let (mut run, mut gap) = (0usize, 0usize);
    for y in v.y0 as i64..=v.y1 as i64 {
        run = if full(y) { 0 } else { run + 1 };
        gap = gap.max(run);
    }
    ink.exact() || gap as f64 <= SOLID.1 * v.len() as f64
}

/// 竖笔从首线走到末线、两端不伸出谱表（或伸进同系统的邻行）。
fn spans_staff(v: &VSeg, s: &Staff, sp: f64, above: Option<&Staff>, below: Option<&Staff>) -> bool {
    let x = v.cx();
    let (top, bot) = (s.top(x), s.bottom(x));
    let (y0, y1) = (v.y0 as f64, v.y1 as f64);
    y0 <= top + sp * REACH_TOL
        && y1 >= bot - sp * REACH_TOL
        && (y0 >= top - sp * END_TOL || above.is_some_and(|a| y0 <= a.bottom(x) + sp * END_TOL))
        && (y1 <= bot + sp * END_TOL || below.is_some_and(|b| y1 >= b.top(x) - sp * END_TOL))
}

/// 右边**粘着**一列拍号数字的竖笔（换拍处数字印得贴着小节线，扫描后墨连成一片）的 x：连着的墨只在右边、左边干净，
/// 右边一个数字宽的窗里上下两半各有一个数字那么多墨。单行看不够作准（朝下的干右上挂头、右下挂旗也是这个样子），由调用方拿别的行作证。
fn glued_to_time<P: Probe + ?Sized>(ink: &P, segs: &[VSeg], s: &Staff, above: Option<&Staff>, below: Option<&Staff>) -> Vec<f64> {
    let sp = s.space();
    let half = |x0: i64, a: f64, b: f64| {
        let n = (a.round() as i64..=b.round() as i64).map(|y| (x0..=x0 + (sp * TIME_COL).round() as i64).filter(|&x| ink.at(x, y) == crate::frame::ink::INK).count()).sum::<usize>();
        n as f64 / (sp * sp)
    };
    segs.iter()
        .flat_map(|v| own_parts(ink, v, s, sp, above, below))
        .filter(|v| v.cx() >= s.left + sp * START_ZONE && v.cx() <= s.right - sp && v.cols as f64 <= sp * MAX_WIDTH && spans_staff(v, s, sp, above, below))
        .filter(|v| {
            let (l, r) = attached_sides(ink, v, s, sp);
            let (x, x0) = (v.cx(), v.x1 as i64 + 2);
            l <= GLUE_CLEAN && r >= ATTACH && half(x0, s.top(x), s.y_of(x, 3.8)) >= GLUE_DIGIT && half(x0, s.y_of(x, 4.2), s.bottom(x)) >= GLUE_DIGIT
        })
        .map(|v| v.cx())
        .collect()
}

/// 反复点：[xa, xb] 这一条里，第二间与第三间（音级位置 3、5）各有一个孤立的小圆点——各自的墨不大不小、
/// 上下左右都不过大半格，点与点之间的中线一带没有符号墨。
fn repeat_dots<P: Probe + ?Sized>(ink: &P, s: &Staff, xa: f64, xb: f64) -> bool {
    let sp = s.space();
    let xm = (xa + xb) / 2.0;
    let (xa, xb) = (xa.round() as i64, xb.round() as i64);
    let dot = |pos: f64| {
        let (y0, y1) = (s.y_of(xm, pos - 0.85).round() as i64, s.y_of(xm, pos + 0.85).round() as i64);
        let (mut n, mut lx, mut hx, mut ly, mut hy) = (0usize, i64::MAX, i64::MIN, i64::MAX, i64::MIN);
        for y in y0..=y1 {
            for x in xa..=xb {
                if ink.at(x, y) == crate::frame::ink::INK {
                    n += 1;
                    lx = lx.min(x);
                    hx = hx.max(x);
                    ly = ly.min(y);
                    hy = hy.max(y);
                }
            }
        }
        let a = n as f64 / (sp * sp);
        (0.05..=0.4).contains(&a) && ((hx - lx + 1) as f64) <= sp * 0.7 && ((hy - ly + 1) as f64) <= sp * 0.7 && ((hx - lx + 1) as f64) >= sp * 0.2 && ly > y0 && hy < y1
    };
    let mid_clear = {
        let (y0, y1) = (s.y_of(xm, 3.9).round() as i64, s.y_of(xm, 4.1).round() as i64);
        (y0..=y1).all(|y| (xa..=xb).all(|x| ink.at(x, y) != crate::frame::ink::INK))
    };
    dot(3.0) && dot(5.0) && mid_clear
}

fn attach_max() -> f64 {
    std::env::var("OMR_ATTACH").ok().and_then(|v| v.parse().ok()).unwrap_or(ATTACH)
}

/// 竖段在谱表范围内横向连着的墨（竖笔列以外、与它八邻接连通的符号墨，谱线存疑像素不算）有多大（平方线距）。
/// 小节线是孤立的一笔；挂着空心头的干、共用一根竖笔的降号肚子、升号的横杠都连着一团。
/// 几何精确时（矢量页）竖段是单独的线对象，压在它上面的头、杠是别的对象，连着的墨按定义为 0。
fn attached<P: Probe + ?Sized>(ink: &P, v: &VSeg, s: &Staff, sp: f64) -> f64 {
    let (l, r) = attached_sides(ink, v, s, sp);
    l + r
}

/// 同 [`attached`]，左右两边分开量。
fn attached_sides<P: Probe + ?Sized>(ink: &P, v: &VSeg, s: &Staff, sp: f64) -> (f64, f64) {
    if ink.exact() {
        return (0.0, 0.0);
    }
    let x = v.cx();
    let (ya, yb) = ((s.top(x) - sp * 0.5).floor() as i64, (s.bottom(x) + sp * 0.5).ceil() as i64);
    let (xa, xb) = (v.x0 as i64 - (sp * 1.5) as i64, v.x1 as i64 + (sp * 1.5) as i64);
    let (w, h) = ((xb - xa + 1) as usize, (yb - ya + 1) as usize);
    let mut seen = vec![false; w * h];
    let mut stack: Vec<(i64, i64)> = Vec::new();
    let is_ink = |x: i64, y: i64| ink.at(x, y) == crate::frame::ink::INK;
    for y in ya.max(v.y0 as i64)..=yb.min(v.y1 as i64) {
        for x in v.x0 as i64..=v.x1 as i64 {
            if is_ink(x, y) {
                seen[(y - ya) as usize * w + (x - xa) as usize] = true;
                stack.push((x, y));
            }
        }
    }
    let (mut l, mut r) = (0usize, 0usize);
    while let Some((x, y)) = stack.pop() {
        l += (x < v.x0 as i64 - 1) as usize;
        r += (x > v.x1 as i64 + 1) as usize;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = (x + dx, y + dy);
                if nx < xa || nx > xb || ny < ya || ny > yb {
                    continue;
                }
                let i = (ny - ya) as usize * w + (nx - xa) as usize;
                if !seen[i] && is_ink(nx, ny) {
                    seen[i] = true;
                    stack.push((nx, ny));
                }
            }
        }
    }
    (l as f64 / (sp * sp), r as f64 / (sp * sp))
}

/// 竖段的上端或下端旁边（左右一个半线距、上下约一格的框里）紧贴着竖笔有一个封闭的孔、大小像空心头的孔、形状是椭圆不是方的：
/// 这是挂着空心头（二分音符）的干。头在第一间、干朝上的二分音符，干从头一直伸到首线，纵贯谱表；
/// 头是斜椭圆，上下沿贴着谱线、在墨层里标成存疑，与干只隔着两三列存疑像素，[`attached`] 只走墨像素量不出它，
/// 这根干就被当成小节线（空心头又因「孔贴着小节线」被拒，头连同小节一起丢）。
/// 不改 `attached` 去跨存疑像素：那样被圆滑线横穿、原本就连着一截弧的真小节线也量过了阈值。
/// 找孔时谱线（含存疑像素）都当壁：间里的头，环的上下沿并在谱线里。小节线与旁边竖笔在两线间夹出的空当也是封闭的，
/// 但它四边是直的、几乎填满外接盒（[`RING_FILL`]），头的孔是斜椭圆；双纵线、终止线两笔之间的空当对侧是竖笔（[`far_wall_is_stroke`]）。
fn ring_at_end<P: Probe + ?Sized>(ink: &P, v: &VSeg, s: &Staff, sp: f64) -> bool {
    if ink.exact() {
        return false;
    }
    let _ = s;
    let wall = |x: i64, y: i64| ink.at(x, y) != BG;
    let side_w = (sp * 1.6).round() as i64;
    let (above, below) = ((sp * 1.3).round() as i64, (sp * 1.3).round() as i64);
    let gap = (sp * RING_GAP).round() as i64;
    for yend in [v.y0 as i64, v.y1 as i64] {
        for left in [true, false] {
            // 框把竖笔自己也包进去（孔紧贴着它，竖笔是这一侧的壁）
            let (xa, xb) = if left { (v.x0 as i64 - side_w, v.x1 as i64) } else { (v.x0 as i64, v.x1 as i64 + side_w) };
            let (ya, yb) = (yend - above, yend + below);
            let (w, h) = ((xb - xa + 1) as usize, (yb - ya + 1) as usize);
            let mut seen = vec![false; w * h];
            for sy in ya..=yb {
                for sx in xa..=xb {
                    let i0 = (sy - ya) as usize * w + (sx - xa) as usize;
                    if seen[i0] || wall(sx, sy) {
                        continue;
                    }
                    // 一团背景（四邻接）：碰到框边的不封闭
                    seen[i0] = true;
                    let mut stack = vec![(sx, sy)];
                    let (mut n, mut open, mut lx, mut hx, mut ly, mut hy) = (0i64, false, sx, sx, sy, sy);
                    while let Some((x, y)) = stack.pop() {
                        n += 1;
                        (lx, hx, ly, hy) = (lx.min(x), hx.max(x), ly.min(y), hy.max(y));
                        if x == xa || x == xb || y == ya || y == yb {
                            open = true;
                        }
                        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            let (nx, ny) = (x + dx, y + dy);
                            if nx < xa || nx > xb || ny < ya || ny > yb {
                                continue;
                            }
                            let j = (ny - ya) as usize * w + (nx - xa) as usize;
                            if !seen[j] && !wall(nx, ny) {
                                seen[j] = true;
                                stack.push((nx, ny));
                            }
                        }
                    }
                    if open {
                        continue;
                    }
                    let (hw, hh) = ((hx - lx + 1) as f64, (hy - ly + 1) as f64);
                    let near = if left { v.x0 as i64 - 1 - hx } else { lx - v.x1 as i64 - 1 };
                    let cy = (ly + hy) as f64 / 2.0;
                    if (RING_W.0..=RING_W.1).contains(&(hw / sp))
                        && (RING_H.0..=RING_H.1).contains(&(hh / sp))
                        && near <= gap
                        && (n as f64) <= hw * hh * RING_FILL
                        && (cy - yend as f64).abs() <= sp * 1.0
                        && !far_wall_is_stroke(&wall, if left { lx - 1 } else { hx + 1 }, cy.round() as i64, sp)
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// 孔对侧的壁（列 `x`，从孔心行 `cy` 起往上下连着走）是不是一道竖笔：连着的墨超过两个线距。
/// 双纵线、终止线两笔之间被谱线围出的方空当，两侧都是贯穿谱表的竖笔；空心头的对侧是弯着的头壁，只比孔高出一圈笔画。
/// 允许左右挪一列（壁不一定正对孔边那一列）。
fn far_wall_is_stroke(wall: &impl Fn(i64, i64) -> bool, x: i64, cy: i64, sp: f64) -> bool {
    let lim = (sp * 2.0).round() as i64;
    (x - 1..=x + 1).any(|cx| {
        let run = |dir: i64| (1..=lim).take_while(|d| wall(cx, cy + d * dir)).count() as i64;
        // 孔心行本身在对侧壁上要有墨才算这一列
        wall(cx, cy) && 1 + run(1) + run(-1) > lim
    })
}

/// 竖段的上端或下端旁边（左或右一个符头宽的窗）墨很满：挂着符头，是符干不是小节线。窗里的谱线存疑像素不算墨。
fn head_at_end<P: Probe + ?Sized>(ink: &P, v: &VSeg, s: &Staff, sp: f64) -> bool {
    let _ = s;
    // 贴着竖笔的那一小条（符头是挂在干上的：紧挨着就有墨；隔着一截白的是旁边另一个音的头、符杠的一截）
    head_at_end_near(ink, v, sp, (sp * 0.35).round().max(2.0) as i64)
}

/// 同 [`head_at_end`]，贴着竖笔那一小条的宽（像素）由调用方定。
fn head_at_end_near<P: Probe + ?Sized>(ink: &P, v: &VSeg, sp: f64, near: i64) -> bool {
    head_sides(ink, v, sp, near).iter().any(|&(l, r)| l || r)
}

/// 竖笔右边紧贴着一列填满谱表的墨（新拍号的两个数字）：上下两端右侧都有墨、左侧都没有。符干只有一端挂头。
fn digits_after<P: Probe + ?Sized>(ink: &P, v: &VSeg, sp: f64) -> bool {
    head_sides(ink, v, sp, (sp * 0.35).round().max(2.0) as i64) == [(false, true), (false, true)]
}

/// 竖段上端、下端各自左右两侧有没有挂着符头（判法同 [`head_at_end_near`]）。
fn head_sides<P: Probe + ?Sized>(ink: &P, v: &VSeg, sp: f64, near: i64) -> [(bool, bool); 2] {
    let hw = (sp * HEAD_WIN).round() as i64;
    let hh = (sp * 0.5).round() as i64;
    let fill = |xa: i64, xb: i64, y0: i64, y1: i64| {
        let (mut n, mut ink_n) = (0, 0);
        for y in y0..=y1 {
            for x in xa..=xb {
                n += 1;
                ink_n += (ink.at(x, y) == crate::frame::ink::INK) as i32;
            }
        }
        n > 0 && ink_n as f64 / n as f64 >= HEAD_FILL
    };
    let (l, r) = (v.x0 as i64, v.x1 as i64);
    [v.y0 as i64, v.y1 as i64].map(|yend| {
        (
            fill(l - hw, l - 1, yend - hh, yend + hh) && fill(l - near, l - 1, yend - hh, yend + hh),
            fill(r + 1, r + hw, yend - hh, yend + hh) && fill(r + 1, r + near, yend - hh, yend + hh),
        )
    })
}

/// 长竖段横跨过这么多格就按本行那一截重量（见 [`own_parts`]）；细笔本身只有 0.1~0.2 格。
const SKEW_COLS: f64 = 0.4;
/// 淡小节线（见 [`faint_bars`]）：每行墨占比至少、各行平均至少、两侧半格处至多。
const FAINT_ROW: f64 = 0.6;
const FAINT_ALL: f64 = 0.8;
const FAINT_SIDE: f64 = 0.1;
/// 三行以上行行够浓（没有一行淡得不够数）、两侧又一点墨都没有的，各行平均降到这么多：虚点印的小节线一列里本来就空着两三成，
/// 斑点、符头、横杠总会蹭着两侧一点。
const FAINT_ALL_BARE: f64 = 0.7;
const FAINT_START: f64 = 10.0;
/// 靠「行行都有」补的小节线离已认出的至少这么远（相对线距）：紧跟在小节线后面的是新拍号，数字 4 的竖笔行行同 x（看哪神的羔羊第 40 小节）。
const NEAR_BAR: f64 = 3.0;

/// 系统内互证的横向容差（相对线距）：扫描件歪一点，隔着歌词的两行就错开几像素；小节线与相邻的干至少隔一格。
const SYS_XTOL: f64 = 0.6;
/// 行末这么多格以内不互证（各行右端参差，别的行的那一根常是谱行右界）。
const LINE_END: f64 = 1.5;

/// 一个系统里竖线的歪斜（往下每像素 x 挪多少）。扫描件整页转了一点，隔着歌词的两行同一根小节线就错开一格上下，按绝对 x 归簇各行互相否掉。
/// 三个候选：不歪、谱线斜率的反号（整页旋转）、各行左端连线（系统线印得是竖直的；旋转之外还有错切时与谱线斜率对不上）；
/// 取让最多小节线行行对齐的那个，打平取先列的——端点量得不准时不会把本来对得上的弄歪。
/// 回（歪斜, 与它打平的另外几档）：小节线多半断着的页上认出的竖线太少，几个候选常常打平，那几档留给 [`faint_bars`] 自己裁。
fn lean<P: Probe + ?Sized>(ink: &P, bars: &[Vec<Barline>], staves: &[Staff], g: &[usize], tol: f64) -> (f64, Vec<f64>) {
    if ink.exact() {
        return (0.0, vec![]);
    }
    let mid = |i: usize| (staves[i].ys[0] + staves[i].ys[4]) / 2.0;
    let median = |v: &[f64]| dolce_omr_core::geom::median(v, 0.0);
    let tilt: Vec<f64> = g.iter().map(|&i| &staves[i]).filter(|s| s.right > s.left).map(|s| -(s.top(s.right) - s.top(s.left)) / (s.right - s.left)).collect();
    let left: Vec<f64> = g.windows(2).map(|w| (staves[w[1]].left - staves[w[0]].left) / (mid(w[1]) - mid(w[0])).max(1.0)).collect();
    let score = |k: f64| -> usize {
        g.windows(2)
            .map(|w| {
                let dx = k * (mid(w[1]) - mid(w[0]));
                bars[w[0]].iter().filter(|a| bars[w[1]].iter().any(|b| (b.x - dx - a.x).abs() <= tol)).count()
            })
            .sum()
    };
    let mut best = (0.0, score(0.0));
    for k in [median(&tilt), median(&left)] {
        let n = score(k);
        if n > best.1 {
            best = (k, n);
        }
    }
    if std::env::var("OMR_SYS_DEBUG").is_ok() {
        eprintln!("歪斜 y{:.0} 谱线 {:.4} 左端 {:.4} → {:.4}（对上 {}，不歪 {}）", staves[g[0]].ys[0], median(&tilt), median(&left), best.0, best.1, score(0.0));
    }
    let tied = [median(&tilt), median(&left)].into_iter().filter(|&k| k != best.0 && score(k) == best.1).collect();
    (best.0, tied)
}

/// 贯穿两行以上的竖笔歪着走，整段横跨的列远宽过笔画本身（You Are 首页大谱表的小节线跨 15 列、笔宽 4 列），
/// 拿整段的宽与中心去判，不是嫌宽就是位置偏出去。横跨过 [`SKEW_COLS`] 格的长竖段改取落在本行谱表里的那一截：
/// 逐行（谱线那几行不算）量笔画左右缘取中位；上下端收到首末线——两端确实伸进邻行的才收，别的照原样由端点判据裁。
/// 双纵线、终止线歪着走时两笔的列叠在一起，取竖段时并成了一根：多半的行里是两段墨的，拆回两笔。
/// 用不着改取的回原样一根。
fn own_parts<P: Probe + ?Sized>(ink: &P, v: &VSeg, s: &Staff, sp: f64, above: Option<&Staff>, below: Option<&Staff>) -> Vec<VSeg> {
    if ink.exact() || (v.cols as f64) <= sp * SKEW_COLS || (v.len() as f64) < sp * 6.0 {
        return vec![*v];
    }
    let (top, bot) = (s.top(v.cx()).round() as i64, s.bottom(v.cx()).round() as i64);
    if v.y0 as i64 > top + (sp * REACH_TOL) as i64 || (v.y1 as i64) < bot - (sp * REACH_TOL) as i64 {
        return vec![*v];
    }
    let is_ink = |x: i64, y: i64| ink.at(x, y) == crate::frame::ink::INK;
    // 各行的墨段；一段的、两段的分开攒
    let mut rows: [Vec<Vec<(i64, i64)>>; 2] = Default::default();
    for y in top..=bot {
        let mut runs: Vec<(i64, i64)> = Vec::new();
        for x in (v.x0 as i64..=v.x1 as i64).filter(|&x| is_ink(x, y)) {
            match runs.last_mut() {
                Some(r) if r.1 + 1 == x => r.1 = x,
                _ => runs.push((x, x)),
            }
        }
        if let n @ 1..=2 = runs.len() {
            rows[n - 1].push(runs);
        }
    }
    let Some(rows) = rows.iter().find(|r| r.len() as i64 * 2 >= bot - top) else { return vec![*v] };
    let mid = |f: &dyn Fn(&Vec<(i64, i64)>) -> i64| dolce_omr_core::geom::median(&rows.iter().map(|r| f(r) as f64).collect::<Vec<_>>(), 0.0).round() as usize;
    let strokes: Vec<(usize, usize)> = (0..rows[0].len()).map(|i| (mid(&|r| r[i].0), mid(&|r| r[i].1))).map(|(l, r)| (l, r.max(l))).collect();
    // 笔画本身就有这么宽（终止线的粗笔）、不是歪出来的：照原样，免得粗细比量小了
    if matches!(strokes[..], [(l, r)] if (r - l + 1) * 2 > v.cols) {
        return vec![*v];
    }
    // 只伸出谱表、没通到邻行的是高音的干（天父世界第 1 小节倚音后的 B♭5），端头照原样留给端点判据
    let y0 = if above.is_some_and(|a| v.y0 as f64 <= a.bottom(v.cx()) + sp * END_TOL) { top.max(0) as usize } else { v.y0 };
    let y1 = if below.is_some_and(|b| v.y1 as f64 >= b.top(v.cx()) - sp * END_TOL) { bot.max(0) as usize } else { v.y1 };
    strokes.into_iter().map(|(l, r)| VSeg { x0: l, x1: r, y0, y1, cols: r - l + 1 }).collect()
}

/// 印得很淡的小节线（一两列宽、断成虚点）标准图上连不成竖段，一整个系统一根都没有（奇妙的祝福首页）。松阈值图上逐列量：
/// 折正歪斜后同一处**行行**都有竖墨、合起来断得不多，两侧各半格处又是干净的，才认——
/// 符干、升降号的竖笔、数字旁边总贴着头、横杠，两侧不干净；单看一行断墨太多，不够作准。
/// 网点化的扫描件浓淡不匀，一个系统里常有一行淡得只剩几点（成爲我異象第 3 页）：不超过三分之一的行可以不够浓，两侧仍要干净，其余行照原来的浓度要求。
/// 淡归淡，那一列总该比「干净」的两侧黑；全空的行另外标出来由调用处裁——别的行恰好同列立着符干时（祝福首页），空的那行正是反证。
/// 头落在谱表外的干谱表里两侧也干净（齐唱的加线音行行同 x），所以首末线外一截也要看：竖墨伸出去的要一路通到邻行。回（各行的 x, 有没有全空的行）。
fn faint_bars<P: Probe + ?Sized>(ink: &P, rows: &[&Staff], shift: &[f64], sp: f64) -> Vec<(Vec<f64>, bool)> {
    // 一列的墨占比：谱线上下那几行不算（谱线自己就有墨）
    let measure = |s: &Staff, x: i64, w: i64| {
        let fx = x as f64;
        let ys = (s.top(fx).ceil() as i64 + 1..s.bottom(fx).floor() as i64).filter(|&y| (0..5).all(|k| (s.line_y(k, fx) - y as f64).abs() > s.thick[k] + 1.0));
        let (mut n, mut hit) = (0usize, 0usize);
        for y in ys {
            n += 1;
            hit += (x - w..=x + w).any(|xx| ink.at(xx, y) != BG || ink.faint(xx, y)) as usize;
        }
        hit as f64 / n.max(1) as f64
    };
    // 逐列扫，每列左右各让几列找最黑的：同一列会问上许多遍，算过的记下（键：行、列、半宽）
    let known: RefCell<HashMap<(usize, i64, i64), f64>> = RefCell::default();
    let cover = |k: usize, x: i64, w: i64| *known.borrow_mut().entry((k, x, w)).or_insert_with(|| measure(rows[k], x, w));
    let half = (sp * 0.5).round() as i64;
    let reach = (sp * 0.2).round() as i64;
    let clean = |k: usize, x: i64| cover(k, x - half, 0) <= FAINT_SIDE && cover(k, x + half, 0) <= FAINT_SIDE;
    // [ya, yb] 里 x 左右各一列有墨的行占比
    let band = |x: i64, ya: f64, yb: f64| {
        let ys = ya.round() as i64..=yb.round() as i64;
        let n = ys.clone().count().max(1);
        ys.filter(|&y| (x - 1..=x + 1).any(|xx| ink.at(xx, y) != BG || ink.faint(xx, y))).count() as f64 / n as f64
    };
    // 第 k 行的 x 往上、往下伸出首末线的：要么没有墨，要么一路通到邻行的谱表
    let ends = |k: usize, x: &[f64]| {
        let (s, c) = (rows[k], x[k]);
        let (top, bot) = (s.top(c), s.bottom(c));
        let through = |a: usize, b: usize| {
            let (ya, yb) = (rows[a].bottom(x[a]), rows[b].top(x[b]));
            let steps = 8;
            // 歪着走：分段按两行的 x 插值
            (0..steps).map(|i| {
                let (p, q) = (i as f64 / steps as f64, (i + 1) as f64 / steps as f64);
                band((x[a] + (x[b] - x[a]) * (p + q) / 2.0).round() as i64, ya + (yb - ya) * p, ya + (yb - ya) * q)
            }).sum::<f64>() / steps as f64 >= FAINT_ROW
        };
        let c = c.round() as i64;
        (band(c, top - sp * 0.9, top - sp * 0.4) <= 0.3 || (k > 0 && through(k - 1, k))) && (band(c, bot + sp * 0.4, bot + sp * 0.9) <= 0.3 || (k + 1 < rows.len() && through(k, k + 1)))
    };
    // 行首的谱号、调号、拍号行行同 x，拍号的竖笔（4）两侧也干净：让过去
    let (from, to) = (rows[0].left + sp * FAINT_START, rows[0].right - sp * LINE_END);
    let mut out: Vec<(f64, (Vec<f64>, bool))> = Vec::new();
    for x in from.ceil() as i64..=to.floor() as i64 {
        let mut got = Vec::new();
        let (mut sum, mut pale, mut blank) = (0.0, 0usize, false);
        for (k, d) in (0..rows.len()).zip(shift) {
            let c = x + d.round() as i64;
            let best = (-reach..=reach).map(|e| (cover(k, c + e, 1), c + e)).fold((0.0, c), |a, b| if b.0 > a.0 || (b.0 == a.0 && (b.1 - c).abs() < (a.1 - c).abs()) { b } else { a });
            // 淡得不够数的行墨点太少，列也对不准：两侧干净就放着，位置取系统的列
            let col = if best.0 < FAINT_ROW { c } else { best.1 };
            if !clean(k, col) {
                break;
            }
            if best.0 < FAINT_ROW {
                pale += 1;
                blank |= best.0 <= FAINT_SIDE;
            } else {
                sum += best.0;
            }
            got.push(col as f64);
        }
        let bare = || rows.len() >= 3 && pale == 0 && got.iter().enumerate().all(|(k, &c)| cover(k, c as i64 - half, 0) == 0.0 && cover(k, c as i64 + half, 0) == 0.0);
        if got.len() < rows.len() {
            continue;
        }
        let dense = if bare() { FAINT_ALL_BARE } else { FAINT_ALL };
        if pale * 3 > rows.len() || sum < dense * (rows.len() - pale) as f64 || !(0..rows.len()).all(|k| ends(k, &got)) {
            continue;
        }
        // 相邻几列都过的取合计最高的
        match out.last_mut() {
            Some(l) if got[0] - l.1.0[0] <= sp * GROUP_GAP => {
                if sum > l.0 {
                    *l = (sum, (got, blank));
                }
            }
            _ => out.push((sum, (got, blank))),
        }
    }
    out.into_iter().map(|e| e.1).collect()
}

/// 一页各行谱的小节线：先逐行出候选（贯穿小节线只许伸进同系统的邻行），再在多行系统里按同 x 互证——
/// 别的行有、本行没有的回原图验墨补（三行以上过半的行都有就照补）；只有少数行有、别的行原图同处也没有贯穿谱行的竖墨的摘掉。
pub fn page_barlines<P: Probe + ?Sized>(ink: &P, segs: &[VSeg], staves: &[Staff], systems: &[System], unit: &Unit) -> Vec<Vec<Barline>> {
    let mut out: Vec<Vec<Barline>> = vec![Vec::new(); staves.len()];
    for sys in systems {
        let g = &sys.staves;
        for (k, &i) in g.iter().enumerate() {
            let above = if k > 0 { Some(&staves[g[k - 1]]) } else { None };
            let below = g.get(k + 1).map(|&j| &staves[j]);
            out[i] = staff_barlines(ink, segs, &staves[i], unit, above, below);
        }
        // 单行系统没有别的行作证：存疑的留着、带标记，交给音符层按满拍裁
        if g.len() < 2 {
            continue;
        }
        let sp = unit.space;
        let xtol = sp * SYS_XTOL;
        // 竖线歪斜：各行的 x 折到第一行再比（`shift[k]`：第 k 行比第一行右移多少）
        let (slant, tied) = lean(ink, &out, staves, g, xtol);
        let shift_of = |k: f64| -> Vec<f64> { g.iter().map(|&i| k * (staves[i].ys[2] - staves[g[0]].ys[2])).collect() };
        let shift = shift_of(slant);
        // 各行候选按 x 归簇：(行在系统里的序, 下标, 折正的 x)
        let mut all: Vec<(usize, usize, f64)> = g.iter().enumerate().flat_map(|(k, &i)| out[i].iter().enumerate().map(move |(j, b)| (k, j, b.x))).collect();
        for e in &mut all {
            e.2 -= shift[e.0];
        }
        all.sort_by(|a, b| a.2.total_cmp(&b.2));
        let mut clusters: Vec<Vec<(usize, usize, f64)>> = Vec::new();
        for e in all {
            match clusters.last_mut() {
                Some(c) if e.2 - c.last().unwrap().2 <= xtol => c.push(e),
                _ => clusters.push(vec![e]),
            }
        }
        let n = g.len();
        let mut add: Vec<(usize, f64, BarSrc)> = Vec::new();
        let mut drop: Vec<(usize, usize)> = Vec::new();
        for c in &clusters {
            // 簇里全是存疑的（没有一行是孤立的一笔）：摘掉
            if c.iter().all(|e| out[g[e.0]][e.1].weak) {
                drop.extend(c.iter().map(|e| (e.0, e.1)));
                continue;
            }
            let mut rows: Vec<usize> = c.iter().map(|e| e.0).collect();
            rows.sort();
            rows.dedup();
            if rows.len() == n {
                continue;
            }
            let mut xs: Vec<f64> = c.iter().map(|e| e.2).collect();
            xs.sort_by(f64::total_cmp);
            let x = xs[xs.len() / 2];
            let missing: Vec<usize> = (0..n).filter(|k| !rows.contains(k)).collect();
            // 行末不互证
            if missing.iter().chain(rows.iter()).any(|&k| x + shift[k] > staves[g[k]].right - sp * LINE_END) {
                continue;
            }
            let inside = |k: usize| x + shift[k] >= staves[g[k]].left + sp;
            if n >= 3 && rows.len() * 2 > n {
                add.extend(missing.iter().filter(|&&k| inside(k)).map(|&k| (k, x + shift[k], BarSrc::Vote)));
                continue;
            }
            // 别的行回原图验墨：行行都验到才补
            let found: Vec<Option<i64>> = missing.iter().map(|&k| bar_at(ink, &staves[g[k]], x + shift[k], xtol.round() as i64, false)).collect();
            if found.iter().all(|f| f.is_some()) && missing.iter().all(|&k| inside(k)) {
                add.extend(missing.iter().zip(&found).map(|(&k, f)| (k, f.unwrap() as f64, BarSrc::Ink)));
                continue;
            }
            // 少数行有、别的行同处也没有贯穿谱行的竖墨：摘掉
            if rows.len() * 3 <= n || n == 2 {
                let backed = missing.iter().filter(|&&k| bar_at(ink, &staves[g[k]], x + shift[k], xtol.round() as i64, true).is_some()).count();
                if (n == 2 && backed == 0) || (n >= 3 && (backed + rows.len()) * 3 <= n) {
                    drop.extend(c.iter().map(|e| (e.0, e.1)));
                }
            }
        }
        drop.sort();
        for &(k, j) in drop.iter().rev() {
            out[g[k]].remove(j);
        }
        // 端头旁有墨被否的竖笔：小节线后面紧跟着新拍号，数字贴着它，上下两端都像挂着符头。三行以上的系统里行行同 x 都有才认。
        // 只看行行都有不行：各部齐唱同一个音，干的长短位置也一样（永恒的主第 23 小节），所以候选还要过 `digits_after`
        if n >= 3 && !ink.exact() {
            let wide: Vec<Vec<f64>> = g
                .iter()
                .enumerate()
                .map(|(k, &i)| {
                    let above = if k > 0 { Some(&staves[g[k - 1]]) } else { None };
                    let below = g.get(k + 1).map(|&j| &staves[j]);
                    barlines_with(ink, segs, &staves[i], unit, above, below, true).iter().map(|b| b.x - shift[k]).collect()
                })
                .collect();
            for &x in &wide[0] {
                let known = |k: usize| out[g[k]].iter().any(|b| (b.x - shift[k] - x).abs() <= sp * NEAR_BAR) || add.iter().any(|a| a.0 == k && (a.1 - shift[k] - x).abs() <= sp * NEAR_BAR);
                if (0..n).any(known) || x + shift[0] > staves[g[0]].right - sp * LINE_END {
                    continue;
                }
                let hit: Vec<f64> = wide.iter().filter_map(|w| w.iter().copied().find(|y| (y - x).abs() <= xtol)).collect();
                if hit.len() == n {
                    add.extend(hit.iter().enumerate().map(|(k, y)| (k, y + shift[k], BarSrc::Ink)));
                }
            }
        }
        // 数字粘着小节线的（见 `glued_to_time`）：各行同一处都连着墨、全存疑，上面整簇摘掉了。过半的行都是这副样子就认，其余行照补
        if n >= 3 && !ink.exact() {
            let glued: Vec<Vec<f64>> = (0..n)
                .map(|k| glued_to_time(ink, segs, &staves[g[k]], (k > 0).then(|| &staves[g[k - 1]]), g.get(k + 1).map(|&j| &staves[j])).iter().map(|x| x - shift[k]).collect())
                .collect();
            let mut xs: Vec<f64> = glued.iter().flatten().copied().collect();
            xs.sort_by(f64::total_cmp);
            for x in xs {
                let known = |k: usize| out[g[k]].iter().any(|b| (b.x - shift[k] - x).abs() <= sp * NEAR_BAR) || add.iter().any(|a| a.0 == k && (a.1 - shift[k] - x).abs() <= sp * NEAR_BAR);
                if (0..n).any(known) {
                    continue;
                }
                let hit: Vec<Option<f64>> = glued.iter().map(|w| w.iter().copied().find(|y| (y - x).abs() <= xtol)).collect();
                if hit.iter().flatten().count() * 2 > n {
                    add.extend(hit.iter().enumerate().map(|(k, y)| (k, y.unwrap_or(x) + shift[k], if y.is_some() { BarSrc::Ink } else { BarSrc::Vote })));
                }
            }
        }
        if !ink.exact() {
            let rows: Vec<&Staff> = g.iter().map(|&i| &staves[i]).collect();
            let mut faint = faint_bars(ink, &rows, &shift, sp);
            // 歪斜没分出高下的：换一档折正后整列对得上的更多，就用那一档。
            // 只给三行以上的系统用：两行谱换一档歪斜，隔行同拍的符干就能凑成一列；三行以上全凑在一列的不是巧合
            for &k in tied.iter().filter(|_| rows.len() >= 3) {
                let other = faint_bars(ink, &rows, &shift_of(k), sp);
                if other.len() > faint.len() {
                    faint = other;
                }
            }
            for (hit, blank) in faint {
                // 这一行附近已认出的小节线离这一列多远。就在这一列上的是佐证（只有一两行印得浓、不够互证的），隔着一截的才是冲突
                let near = |k: usize| out[g[k]].iter().map(|b| b.x).chain(add.iter().filter(|a| a.0 == k).map(|a| a.1)).map(|x| (x - hit[k]).abs()).fold(f64::MAX, f64::min);
                let known = |k: usize| near(k) <= sp * NEAR_BAR && near(k) > xtol;
                // 有一行全空的，要有别的行已经认出小节线作证
                if blank && !(0..rows.len()).any(|k| near(k) <= xtol) {
                    continue;
                }
                // 标准图上行行都连成一根、却短一截没顶到首线或末线的是符干（两行同奏，祢話如甘霖）。
                // 伸出本行的不算：贯穿小节线在两行之间断开、前后两截各缺一头，正要靠这里认回来（破碎扫描第 4 页）
                let stem = |k: usize| {
                    let (top, bot) = (rows[k].top(hit[k]), rows[k].bottom(hit[k]));
                    let (end, short) = (sp * END_TOL, sp * REACH_TOL);
                    segs.iter().any(|v| {
                        let (y0, y1) = (v.y0 as f64, v.y1 as f64);
                        (v.cx() - hit[k]).abs() <= sp * 0.3 && y0 >= top - end && y1 <= bot + end && (y0 > top + short || y1 < bot - short) && y1.min(bot) - y0.max(top) >= sp * 3.5
                    })
                };
                if !(0..n).any(known) && !(0..n).all(stem) {
                    let lack: Vec<_> = hit.iter().enumerate().filter(|&(k, _)| near(k) > xtol).map(|(k, &x)| (k, x, BarSrc::Ink)).collect();
                    if !lack.is_empty() && std::env::var("OMR_SYS_DEBUG").is_ok() {
                        eprintln!("淡小节线 y{:.0} {hit:?} 补 {} 行", rows[0].ys[0], lack.len());
                    }
                    add.extend(lack);
                }
            }
        }
        for (k, x, src) in add {
            let v = &mut out[g[k]];
            v.push(Barline { x, x0: x, x1: x, style: BarStyle::Regular, segs: vec![], src, weak: false, repeat_left: false, repeat_right: false });
            v.sort_by(|a, b| a.x.total_cmp(&b.x));
        }
    }
    out
}

/// 原图上验这一行在 `cx` 左右 `range` 像素内有没有一根小节线模样的竖墨，有则回它的列：
/// 从首线走到末线（逐行可左右挪一列，总共漂不过 0.15 格），断墨不过 6%、最长断口不过两像素；除谱线那几行外横向墨宽的行不多（贴着符头、穿过升号的过不了）；
/// `through` 为假时上下各往外 0.4~0.9 格不能有墨（符干、系统线会伸出去）。
pub fn bar_at<P: Probe + ?Sized>(ink: &P, st: &Staff, cx: f64, range: i64, through: bool) -> Option<i64> {
    let sp = st.space();
    let on = |x: i64, y: i64| ink.at(x, y) != BG;
    // 顺着竖墨走时松阈值图上有墨也算连着（扫描件印淡的小节线断成几截，新编 233 第 2 系统）；判宽、判伸出谱表只看标准图
    let trace = |x: i64, y: i64| on(x, y) || ink.faint(x, y);
    let run_w = |x: i64, y: i64| {
        let (mut a, mut b) = (x, x);
        while on(a - 1, y) {
            a -= 1;
        }
        while on(b + 1, y) {
            b += 1;
        }
        b - a + 1
    };
    let top = st.top(cx).round() as i64;
    let bottom = st.bottom(cx).round() as i64;
    let rows = (bottom - top + 1) as f64;
    let inked = |xa: i64, xb: i64, y0: i64, y1: i64| (y0..=y1).filter(|&y| (xa - 1..=xb + 1).any(|x| on(x, y))).count() as f64 / ((y1 - y0 + 1).max(1)) as f64;
    let c = cx.round() as i64;
    for d in 0..=range {
        for x0 in if d == 0 { vec![c] } else { vec![c - d, c + d] } {
            let (mut x, mut miss, mut run, mut worst, mut wide, mut lo, mut hi) = (x0, 0, 0, 0, 0, x0, x0);
            let mut ok = true;
            for y in top..=bottom {
                if trace(x, y) {
                    run = 0;
                } else if trace(x - 1, y) {
                    x -= 1;
                    run = 0;
                } else if trace(x + 1, y) {
                    x += 1;
                    run = 0;
                } else {
                    miss += 1;
                    run += 1;
                    worst = worst.max(run);
                    continue;
                }
                if ((x - x0).abs() as f64) > sp * 0.15 {
                    ok = false;
                    break;
                }
                if run_w(x, y) as f64 > sp * 0.4 {
                    wide += 1;
                }
                lo = lo.min(x);
                hi = hi.max(x);
            }
            // 断口：最长不过半格、合计不过一成多（扫描件印淡的小节线断成几截，新编 233 第 2 系统低音行断 10 像素；调用时已有别的行作证）
            if !ok || miss as f64 > rows * 0.12 || worst as f64 > (sp * 0.5).max(2.0) || wide as f64 > rows * 0.3 {
                continue;
            }
            if !through && (inked(lo, hi, (top as f64 - sp * 0.9).round() as i64, (top as f64 - sp * 0.4).round() as i64) > 0.3 || inked(lo, hi, (bottom as f64 + sp * 0.4).round() as i64, (bottom as f64 + sp * 0.9).round() as i64) > 0.3) {
                continue;
            }
            return Some(x0);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::ink::{InkLayers, WithSoft};
    use crate::frame::staves::find_staves;
    use dolce_omr_core::image::Binary;

    const W: usize = 700;

    /// 两行谱（线距 12、线宽 2，首线 40、160），左端系统线连着。
    fn page() -> Binary {
        let mut b = Binary::new(W, 260);
        for top in [40usize, 160] {
            for k in 0..5 {
                for x in 50..660 {
                    b.data[(top + k * 12) * W + x] = 1;
                    b.data[(top + k * 12 + 1) * W + x] = 1;
                }
            }
        }
        rule(&mut b, |_| 50, 40..210, 1);
        b
    }

    /// 竖笔（两列宽）；`gap` 不为 1 的断成虚点（每 6 行印 3 行）。
    fn rule(b: &mut Binary, x: impl Fn(usize) -> usize, ys: std::ops::Range<usize>, gap: usize) {
        for y in ys.filter(|y| gap == 1 || y % 6 < 3) {
            b.data[y * W + x(y)] = 1;
            b.data[y * W + x(y) + 1] = 1;
        }
    }

    fn bars(b: &Binary, soft: Option<&Binary>) -> Vec<Vec<f64>> {
        let (unit, staves) = find_staves(b).unwrap();
        assert_eq!(staves.len(), 2);
        let ink = InkLayers::new(b, &staves, &unit);
        let segs = ink.vsegs((unit.space * 3.0) as usize, unit.thick.ceil() as usize);
        let sys = [System { staves: vec![0, 1], linked: true, braces: vec![], bracketed: vec![] }];
        page_barlines(&WithSoft { ink: &ink, soft }, &segs, &staves, &sys, &unit).iter().map(|r| r.iter().map(|b| b.x).collect()).collect()
    }

    /// 贯穿两行、歪着走的小节线：横跨的列宽过一格，各行按自己那一截定位。
    #[test]
    fn slanted_through_bar() {
        let mut b = page();
        rule(&mut b, |y| 320 - (y - 40) / 18, 40..210, 1);
        let got = bars(&b, None);
        assert_eq!(got.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1], "{got:?}");
        assert!((got[0][0] - got[1][0] - 120.0 / 18.0).abs() <= 2.0, "{got:?}");
    }

    /// 印成虚点的小节线：标准图上断、松图上连着，两行同处都有就认；只有一行有的不认。
    #[test]
    fn faint_bar_needs_every_row() {
        let mut b = page();
        let mut soft = b.clone();
        for top in [40, 160] {
            rule(&mut b, |_| 320, top..top + 50, 2);
            rule(&mut soft, |_| 320, top..top + 50, 1);
        }
        rule(&mut b, |_| 450, 40..90, 2);
        rule(&mut soft, |_| 450, 40..90, 1);
        let got = bars(&b, Some(&soft));
        assert_eq!(got.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1], "{got:?}");
        assert!((got[0][0] - 320.0).abs() <= 2.0, "{got:?}");
    }
}
