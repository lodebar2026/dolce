//! **裁决**：各路候选（实心种子、孔里找出的空心头与全音符）在这里按归属与互斥一次取舍，再成和弦。
//!
//! - 归属（[`Claims`]）：框架层定下的小节线占着的竖笔，不再当符干。
//! - 互斥：争同一处墨的相邻音级候选，按模板分取总分最高的一组互不相争的（[`pick`]）；同一根干上的假头（[`chord_rules`]）。
use super::heads::{same_ink, Head, HeadKind};
use super::stems;
use super::Chord;
use crate::frame::ink::Probe;
use crate::page::Layout;

/// 符杠端头当成的假头：离干端不到 `BEAM_END`、所在行横向墨宽过 `BEAM_WIDE`（相对线距）。
/// 十六分音符的断杠在内层，离干端可达 `INNER_BEAM_END`（外层还有一条主杠）。
const BEAM_END: f64 = 0.6;
const INNER_BEAM_END: f64 = 1.5;
const BEAM_WIDE: f64 = 1.6;
const OUTER_BEAM_WIDE: f64 = 0.8;

/// 候选正中的墨柱（中间几列上下各一格内有墨的行数，取中位）够这么高（相对线距）的，才容得下差三度的两个头：
/// 一个头高一格，两个头两格，取正中。不要求连着：两个头之间常留一丝白。
pub const LONE_RUN: f64 = 1.5;

/// 已经归了框架层的墨：各行谱定下的小节线（不带存疑标记、由本行竖段认出的）占的列。
pub struct Claims {
    bars: Vec<Vec<(i64, i64)>>,
}

impl Claims {
    pub fn new(f: &Layout) -> Self {
        let bars = f.bars.iter().map(|row| row.iter().filter(|b| !b.weak && !b.segs.is_empty()).flat_map(|b| b.segs.iter().map(|s| (s.x0 as i64 - 1, s.x1 as i64 + 1))).collect()).collect();
        Claims { bars }
    }

    /// 第 `si` 行谱的 `x` 列是定下的小节线的一笔。
    pub fn bar_col(&self, si: usize, x: i64) -> bool {
        self.bars.get(si).is_some_and(|r| r.iter().any(|&(a, b)| a <= x && x <= b))
    }
}

/// 争同一处墨的候选里取一组互不相争、总分最高的。`w[i]`：候选 i 的分（越大越可信，须为正）。回留下的下标。
///
/// 上下叠着的三度两个头（中间夹一条加线或谱线）连成一柱墨，正中那个音级上种子框也撑得满；
/// 只按「谁最满留谁」会把两个头并成中间那一个。两头的两个候选互不相争，合起来的分比中间一个高。
///
/// 反过来，骑在间上的一个头印得肿时，上下两条线上的候选也各够得着门槛，两个低分合起来同样胜过中间那个高分。
/// 分开这两种靠墨柱的高：`tall(i)` 是候选 i 正中那几列的墨有没有两个头高（见 [`LONE_RUN`]），没有的，
/// 夹着它的上下两个候选也算相争，三个里只留一个。
pub fn pick(heads: &[Head], w: &[f64], sp_of: &dyn Fn(usize) -> f64, tall: &dyn Fn(usize) -> bool) -> Vec<usize> {
    let n = heads.len();
    let mut comp: Vec<usize> = (0..n).collect();
    fn root(c: &mut [usize], mut i: usize) -> usize {
        while c[i] != i {
            c[i] = c[c[i]];
            i = c[i];
        }
        i
    }
    let clash = |i: usize, j: usize| same_ink(&heads[i], &heads[j], sp_of(heads[i].staff));
    // 候选按 x 排好的话只用比邻近的；这里不假定次序，量不大，直接两两比
    for i in 0..n {
        for j in i + 1..n {
            if clash(i, j) {
                let (a, b) = (root(&mut comp, i), root(&mut comp, j));
                comp[a] = b;
            }
        }
    }
    // 夹着一个独头的上下两个候选
    let mut rivals: Vec<(usize, usize)> = Vec::new();
    for m in 0..n {
        let side = |d: i32| (0..n).filter(move |&i| heads[i].pos - heads[m].pos == d).filter(|&i| clash(i, m)).collect::<Vec<_>>();
        let (lo, hi) = (side(-1), side(1));
        if !lo.is_empty() && !hi.is_empty() && !tall(m) {
            rivals.extend(lo.iter().flat_map(|&a| hi.iter().map(move |&b| (a, b))));
        }
    }
    let clash = |i: usize, j: usize| clash(i, j) || rivals.contains(&(i, j)) || rivals.contains(&(j, i));
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for i in 0..n {
        groups.entry(root(&mut comp, i)).or_default().push(i);
    }
    let mut keep = Vec::new();
    for g in groups.into_values() {
        if g.len() == 1 {
            keep.push(g[0]);
            continue;
        }
        // 组不大（一柱叠着的头）：逐个取或不取搜一遍；太大的退回贪心
        if g.len() > 16 {
            let mut order = g.clone();
            order.sort_by(|&a, &b| w[b].total_cmp(&w[a]));
            let mut got: Vec<usize> = Vec::new();
            for i in order {
                if !got.iter().any(|&j| clash(i, j)) {
                    got.push(i);
                }
            }
            keep.extend(got);
            continue;
        }
        let mut best = (f64::MIN, 0u32);
        for mask in 1u32..(1 << g.len()) {
            let on: Vec<usize> = (0..g.len()).filter(|&k| mask >> k & 1 == 1).map(|k| g[k]).collect();
            if on.iter().enumerate().any(|(a, &i)| on[a + 1..].iter().any(|&j| clash(i, j))) {
                continue;
            }
            let sum: f64 = on.iter().map(|&i| w[i]).sum();
            if sum > best.0 {
                best = (sum, mask);
            }
        }
        keep.extend((0..g.len()).filter(|&k| best.1 >> k & 1 == 1).map(|k| g[k]));
    }
    keep.sort_unstable();
    keep
}

/// 同一根干上的假头。
pub fn chord_rules<P: Probe + ?Sized>(f: &Layout, ink: &P, c: &mut Chord) {
    // 干的两端各贴着一个「头」：真和弦的干总要伸出最外面的头一截，贴着干端的那个是符杠的端头（杠够厚时撑得满种子框）
    // 或两层杠之间的白缝，它上下两行横向都连着一长条墨；内层断杠离干端稍远、外侧干端处还有一条外层主杠。
    if let Some(st) = c.stem {
        let sp = f.staves[c.heads[0].staff].space();
        let (near, inner, wide, outer_w) = (BEAM_END * sp, INNER_BEAM_END * sp, (BEAM_WIDE * sp) as i64, (OUTER_BEAM_WIDE * sp) as i64);
        // 实心的量头里的两行；「空心」的（两层杠与两根干围出的白缝被当成孔）量孔外上下两层杠所在的行
        let is_bar = |h: &Head| {
            let off = ((if h.kind == HeadKind::Filled { 0.2 } else { 0.35 }) * sp).round() as i64;
            [-off, off].iter().any(|d| (-1..=1).any(|dx| stems::width_at(ink, h.x.round() as i64 + dx * (sp * 0.3) as i64, h.y.round() as i64 + d, wide) > wide))
        };
        let has_outer_beam = |h: &Head, y0: i64, y1: i64| {
            let cx = h.x.round() as i64;
            let step = (sp * 0.25).round().max(1.0) as i64;
            (y0..=y1).any(|y| (-1..=1).any(|dx| stems::width_at(ink, cx + dx * step, y, outer_w) > outer_w))
        };
        while c.heads.len() >= 2 {
            let (top, bot) = (c.heads[0].clone(), c.heads.last().unwrap().clone());
            let (dt, db) = ((top.y - st.top as f64).abs(), (bot.y - st.bottom as f64).abs());
            if dt >= inner || db >= inner {
                break;
            }
            if dt < near && db < near {
                if is_bar(&top) {
                    c.heads.remove(0);
                } else if is_bar(&bot) {
                    c.heads.pop();
                } else if top.kind == HeadKind::Filled && bot.kind == HeadKind::Filled {
                    // 斜杠在每一行上只有短短一截，量不出长条：两个里模板分低的那个是杠端
                    if top.score < bot.score {
                        c.heads.remove(0);
                    } else {
                        c.heads.pop();
                    }
                } else {
                    break;
                }
            } else if db < near && has_outer_beam(&top, st.top, (top.y - 0.65 * sp).round() as i64) {
                c.heads.remove(0);
            } else if dt < near && has_outer_beam(&bot, (bot.y + 0.65 * sp).round() as i64, st.bottom) {
                c.heads.pop();
            } else {
                break;
            }
        }
        // 先按头定干的朝向，供 `beams::tails` 探对自由端；混有假空心头时按实心头定
        let mixed = c.heads.iter().any(|h| h.kind == HeadKind::Filled) && c.heads.iter().any(|h| h.kind != HeadKind::Filled);
        let hi = c.heads.iter().filter(|h| !mixed || h.kind == HeadKind::Filled).map(|h| h.y).fold(f64::MAX, f64::min);
        let lo = c.heads.iter().filter(|h| !mixed || h.kind == HeadKind::Filled).map(|h| h.y).fold(f64::MIN, f64::max);
        c.stem.as_mut().unwrap().up = hi - st.top as f64 >= st.bottom as f64 - lo;
    }
}

/// [`ring_stacks`]：竖墨伸出最外两个头心不过这么多（相对线距）：半个头高再容一道环壁。
const RING_STACK_OVER: f64 = 0.8;
/// [`ring_stacks`]：旁边另有和弦、横距在这么多以内（相对线距）的，是琶音波线与那个和弦夹出的空当：波线紧挨着和弦，隔不出一个头宽。
const RING_STACK_NEAR: f64 = 2.0;

/// 三个以上空心头叠着、「干」上下都不出最外两头的头高：真的干从最外一头伸出去两三格，这不是干。
/// 自成一列的是叠着的全音符，各环侧壁连成了一道竖墨，改成全音符；
/// 紧挨着另一个和弦的，是琶音波线与和弦、谱线围出的一摞格子，整摞删掉。
pub fn ring_stacks(chords: &mut Vec<Chord>, space: impl Fn(usize) -> f64) {
    let stack = |c: &Chord| {
        let Some(st) = c.stem else { return false };
        let sp = space(c.heads[0].staff);
        let (hi, lo) = c.heads.iter().fold((f64::MAX, f64::MIN), |(a, b), h| (a.min(h.y), b.max(h.y)));
        c.heads.len() >= 3
            && !c.beamed
            && c.tails == 0
            && c.heads.iter().all(|h| h.kind != HeadKind::Filled)
            && st.top as f64 >= hi - RING_STACK_OVER * sp
            && st.bottom as f64 <= lo + RING_STACK_OVER * sp
    };
    let xs: Vec<f64> = chords.iter().map(|c| c.x).collect();
    let mut i = 0;
    chords.retain_mut(|c| {
        i += 1;
        if !stack(c) {
            return true;
        }
        let near = RING_STACK_NEAR * space(c.heads[0].staff);
        if xs.iter().enumerate().any(|(k, x)| k != i - 1 && (x - c.x).abs() <= near) {
            return false;
        }
        c.stem = None;
        c.heads.iter_mut().for_each(|h| h.kind = HeadKind::Whole);
        true
    });
}

/// 同一根干上实心、空心混着（如符尾/弧线与谱线围出的白被当成空心头）：
/// 有符尾或符杠的必是实心；光干的看实心头认得牢不牢：模板分到 `sure`（比本页实心头的中位数差不了多少）的有一个就以实心为准，
/// 混进来的空心头是弧线、临时号、网点围出的白；一个都没有的以空心为准，实心头是孔被填死的空心头或杂墨。
/// 从前按最贴干端的头型留，真的实心和弦常因头上沿一个假空心头整组丢掉（當預備耶和華的路、等候我的王、In the Bleak p5）。
/// 矢量路字形认得准、头不带分，`sure` 给 `f64::MAX`，仍按最贴干端的头型留。
/// 另一种头一律删，不改型：试过删掉的改成留下那种（以实心为准时空心也改实心；光干整组改二分），都多出一批和弦音。
pub fn resolve_mixed_kinds(c: &mut Chord, sure: f64) {
    if let (Some(st), true) = (c.stem, c.heads.len() >= 2) {
        let base = if c.tails > 0 || c.beamed {
            if c.heads.iter().any(|h| h.kind == HeadKind::Filled) {
                HeadKind::Filled
            } else {
                return;
            }
        } else {
            let end_dist = |h: &Head| (h.y - st.top as f64).abs().min((h.y - st.bottom as f64).abs());
            // 实心头里有认得牢的以实心为准，都认不牢的以空心为准（`sure` 给无穷大的除外）
            if c.heads.iter().any(|h| h.kind == HeadKind::Filled && h.score >= sure) {
                HeadKind::Filled
            } else if sure < f64::MAX {
                c.heads.iter().map(|h| h.kind).find(|&k| k != HeadKind::Filled).unwrap_or(HeadKind::Filled)
            } else {
                c.heads.iter().min_by(|a, b| end_dist(a).total_cmp(&end_dist(b))).unwrap().kind
            }
        };
        let n = c.heads.len();
        c.heads.retain(|h| h.kind == base);
        // 只在真删了头时重算 x（`same_column` 对齐过的拍点 x 不动）
        if c.heads.len() != n {
            c.x = c.heads.iter().map(|h| h.x).sum::<f64>() / c.heads.len() as f64;
        }
    }
    // 干的朝向按整个和弦定：自由端是离头远的那一端（单看一个头时，和弦里两个头之间那截细干会被当成伸出去的一段）
    if let Some(st) = c.stem.as_mut() {
        let (hi, lo) = (c.heads.first().unwrap().y, c.heads.last().unwrap().y);
        st.up = hi - st.top as f64 >= st.bottom as f64 - lo;
    }
}
