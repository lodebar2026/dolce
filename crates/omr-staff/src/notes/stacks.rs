//! **密叠的实心头**：按三度叠着的和弦小而密，扫描时头里白点成片、上下头连成一柱墨，种子框撑不满，只认出其中一两个头。
//! 干已知时头柱在干的哪一侧是定的（朝上在左、朝下在右），柱里挨着叠了几个头由柱高就数得出来：
//! 一个头高加若干格。数出来比认出的多的，照这一摞的音级补齐。
//!
//! 头柱要自己站得住：每一行的墨都够宽、高合整数格、中点合音级格点、每个头的框里墨过半、柱外两侧没有同时伸出去的横墨（符杠）。
use super::heads::{Head, HeadKind, InkSum, Template};
use super::resolve::Claims;
use super::stems::{self, Stem};
use super::heads::HeadKind::Filled;
use crate::frame::ink::{InkLayers, INK, LINE};
use crate::page::PageFrame;

/// 柱里一行的墨至少占头宽的多少：上下两个头相接处最窄。
const ROW_INK: f64 = 0.35;
/// 柱里连着多高（相对线距）的窄行就算断开。
const ROW_GAP: f64 = 0.12;
/// 照 [`ROW_INK`] 量，一个头多高（相对线距）。
const HEAD_H: f64 = 0.9;
/// 柱高离整数个头最多差多少（相对线距），中点离音级格点最多差多少（音级）。
const H_TOL: f64 = 0.3;
const POS_TOL: f64 = 0.45;
/// 各个头的框里墨至少占多少、全柱平均至少多少：空心头叠成的柱里白的多。
const CELL_FILL: f64 = 0.55;
const MEAN_FILL: f64 = 0.7;
/// 最空的头至少有最满的头的多少：一摞头印得一样密，磨也一样磨；一个满实、旁边那个半空的，
/// 半空的是贴着头的附点、字或记号。
const EVEN_FILL: f64 = 0.75;
/// 一摞最多几个头：一只手的跨度约一个八度，三度叠三度叠不过四个；再高的是终止线的粗线一类。
const MAX_HEADS: i32 = 4;
/// 干至少伸出柱外多长（相对线距）。
const STEM_OUT: f64 = 1.2;

/// 过 (cx, cy) 的头柱的上下沿。
fn column(solid: &InkLayers, cx: f64, cy: f64, w: f64, sp: f64) -> (i64, i64) {
    let (a, b) = ((cx - w / 2.0).round() as i64, (cx + w / 2.0).round() as i64);
    let need = (ROW_INK * w).ceil() as usize;
    let gap = (ROW_GAP * sp).round().max(1.0) as i64;
    let y0 = cy.round() as i64;
    let walk = |d: i64| {
        let (mut end, mut y, mut miss) = (y0, y0, 0);
        while miss <= gap && (y - y0).abs() < (8.0 * sp) as i64 {
            y += d;
            let (mut ink, mut line) = (0, 0);
            for x in a..=b {
                match solid.at(x, y) {
                    INK => ink += 1,
                    LINE => line += 1,
                    _ => {}
                }
            }
            if ink >= need {
                (end, miss) = (y, 0);
            } else if line < need {
                miss += 1;
            }
        }
        end
    };
    (walk(-1), walk(1))
}

/// 补齐密叠的头。`bare`：没挂上干的种子，也拿来找柱。
#[allow(clippy::too_many_arguments)]
pub(super) fn fill(f: &PageFrame, solid: &InkLayers, sum: &InkSum, tpl: &Template, sp_of: &dyn Fn(usize) -> f64, claims: &Claims, floor: f64, bare: &[Head], all: &mut Vec<(Head, Option<Stem>)>) {
    let debug = std::env::var_os("OMR_STACK_DEBUG").is_some();
    let anchors: Vec<Head> = all.iter().filter(|(h, st)| h.kind == Filled && st.is_some()).map(|(h, _)| h.clone()).chain(bare.iter().cloned()).collect();
    // 看过的柱：(谱行, 柱心, 上沿, 下沿)
    let mut seen: Vec<(usize, f64, f64, f64)> = Vec::new();
    for h in anchors {
        let sp = sp_of(h.staff);
        let w = tpl.head_width() * sp;
        if seen.iter().any(|&(s, x, a, b)| s == h.staff && (x - h.x).abs() < w / 2.0 && (a..=b).contains(&h.y)) {
            continue;
        }
        let (ya, yb) = column(solid, h.x, h.y, w, sp);
        let (ya, yb) = (ya as f64, yb as f64);
        seen.push((h.staff, h.x, ya, yb));
        let tall = (yb - ya + 1.0) / sp - HEAD_H;
        let n = tall.round() as i32 + 1;
        if !(2..=MAX_HEADS).contains(&n) || (tall - (n - 1) as f64).abs() > H_TOL {
            continue;
        }
        let s = &f.staves[h.staff];
        let mid = ((ya + yb) / 2.0 - s.y_of(h.x, 0.0)) / (s.space() / 2.0);
        let top = (mid - (n - 1) as f64).round() as i32;
        if (mid - (n - 1) as f64 - top as f64).abs() > POS_TOL {
            continue;
        }
        let here = |o: &Head| o.staff == h.staff && (o.x - h.x).abs() < w / 2.0 && o.y > ya && o.y < yb;
        let known: Vec<&(Head, Option<Stem>)> = all.iter().filter(|(o, _)| here(o)).collect();
        if known.iter().any(|(o, _)| o.kind != HeadKind::Filled) {
            continue;
        }
        let want: Vec<i32> = (0..n).map(|k| top + 2 * k).collect();
        let mut had: Vec<i32> = known.iter().map(|(o, _)| o.pos).collect();
        had.sort_unstable();
        had.dedup();
        if had.len() >= want.len() {
            continue;
        }
        let ys: Vec<f64> = want.iter().map(|&p| s.y_of(h.x, p as f64)).collect();
        let (bw, bh) = ((0.8 * w).round() as i64, (0.6 * sp).round() as i64);
        let fills: Vec<f64> = ys
            .iter()
            .map(|&y| {
                let (x0, y0) = (h.x.round() as i64 - bw / 2, y.round() as i64 - bh / 2);
                sum.count(x0, y0, x0 + bw, y0 + bh) as f64 / (bw * bh) as f64
            })
            .collect();
        let mean = fills.iter().sum::<f64>() / n as f64;
        // 符杠：同一行上柱外两侧都连着墨
        let bar = (ya as i64..=yb as i64).filter(|&y| [-1.0, 1.0].iter().all(|d| solid.at((h.x + d * 1.1 * w).round() as i64, y) == INK)).count() as f64;
        // 干：已认的里头伸出柱外的，没有就从柱两端的头各找一次
        let true_stem = |st: &Stem| if st.up { st.x as f64 > h.x && (st.top as f64) < ya - STEM_OUT * sp } else { (st.x as f64) < h.x && st.bottom as f64 > yb + STEM_OUT * sp };
        let mut found: Vec<Stem> = known.iter().filter_map(|(_, st)| st.filter(|st| true_stem(st))).collect();
        let edges = ((h.x - w / 2.0).round() as i64, (h.x + w / 2.0).round() as i64);
        let taken = |x: i64| claims.bar_col(h.staff, x);
        // 完整的干先找，两端都没有才认印成短截的
        for broken in [false, true] {
            if !found.is_empty() {
                break;
            }
            for y in [ys[0], ys[ys.len() - 1]] {
                let end = Head { y, ..h.clone() };
                let st = if broken { stems::broken_stem(&f.stem_ink(), &end, sp, f.unit.thick, edges, &taken) } else { stems::find_stem(&f.stem_ink(), &end, sp, f.unit.thick, Some(edges), &taken) };
                found.extend(st.filter(true_stem));
            }
        }
        if debug {
            eprintln!("叠头 行 {} ({:.0}, {ya}..{yb}) 高 {tall:.2} 音级 {want:?} 已有 {had:?} 满 {fills:.2?} 杠 {bar} 干 {found:?}", h.staff, h.x);
        }
        let Some(mut st) = found.first().copied() else { continue };
        let (lo, hi) = fills.iter().fold((f64::MAX, 0.0f64), |(a, b), &v| (a.min(v), b.max(v)));
        if mean < MEAN_FILL || lo < EVEN_FILL * hi || fills.iter().any(|&v| v < CELL_FILL) || bar > 0.3 * sp || found.iter().any(|o| o.up != st.up) {
            continue;
        }
        (st.top, st.bottom) = (st.top.min(ya as i64), st.bottom.max(yb as i64));
        let mut add: Vec<(Head, Option<Stem>)> = Vec::new();
        for ((&pos, &y), &fill) in want.iter().zip(&ys).zip(&fills) {
            let old = known.iter().find(|(o, _)| o.pos == pos).map(|(o, _)| o.clone());
            let score = tpl.score(solid, h.x, y, sp).max(floor);
            add.push((old.unwrap_or(Head { y, pos, kind: Filled, fill, score, acc: None, cross: false, rid: None, ..h.clone() }), Some(st)));
        }
        all.retain(|(o, _)| !here(o));
        all.extend(add);
    }
}
