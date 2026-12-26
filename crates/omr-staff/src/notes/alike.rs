//! **照本页样张补认临时记号**。
//!
//! [`super::marks`] 按墨块读形：一块墨就是一个记号（或能从头左缘切出一条）才认得出。记号与邻头、加线、符杠粘成一大块，
//! 或自己磨断成几截时，块的外形不再是记号，读不出来——印得却常常清清楚楚。同一份谱的记号是同一副字模印的：
//! 拿本页已经挂上头的记号当样张，在还没带记号的头左边、与样张离头同样高低的地方逐像素比对，像到与本页样张互相之间一样就是。
//!
//! 像不像看两个二值图的相关系数（phi）：粘着的邻墨只扣一点分，横竖笔的排布对不上则掉到零附近；
//! 存疑像素（谱线）不参与。门槛不设定值，取样张互比的下沿（[`FLOOR_Q`]），印得花的页自然放低。
use super::heads::InkSum;
use super::RowNotes;
use crate::page::PageFrame;
use dolce_omr_core::image::Rect;

/// 一种记号至少这么多个样张才比；最多取这么多个（多了只费时间）。
const MIN_SEEN: usize = 3;
const MAX_SEEN: usize = 12;
/// 门槛取样张互比分数的这一分位，且不低于中位的 [`FLOOR_MID`]（样张只有三四个时低分位就是最差的那一个，
/// 混进一个误挂的便形同没有门槛）；再低也不低于 [`FLOOR`]。中位都到不了 [`FLOOR`] 的，样张自己就不像，这种记号不比。
const FLOOR_Q: f64 = 0.25;
const FLOOR_MID: f64 = 0.9;
const FLOOR: f64 = 0.65;
/// 升号两竖之间隔着横笔，窄过这么多（相对线距）的是磨剩一竖的残形：当字模会把小节线、符干都认成升号。
const SHARP_W: f64 = 0.6;
/// 比第二像的那一种记号至少高出这么多。
const LEAD: f64 = 0.08;
/// 记号右缘到和弦最左头左缘的空隙（相对线距）。
const GAP: (f64, f64) = (-0.35, 1.6);
/// 高低可偏离样张这么多（相对线距）。
const DY: f64 = 0.3;
/// 与已认出的记号、与头心盘重叠过这么多（占样张面积）就不是新的记号。
const OVERLAP: f64 = 0.25;
const HEAD_HALF: f64 = 0.6;

struct Proof {
    /// 样张像素（0 底、1 墨、2 存疑）。
    px: Vec<u8>,
    w: i64,
    h: i64,
    ink: u32,
    /// 上沿离头心（像素，向下为正）。
    dy: f64,
}

struct Kind {
    alter: i8,
    best: Proof,
    floor: f64,
}

/// 样张 `p` 左上角放在 (x, y) 时与页面墨的相关系数。`step`：隔几个像素取一个。
fn phi(f: &PageFrame, p: &Proof, x: i64, y: i64, step: usize) -> f64 {
    let (iw, ih) = (f.ink.w as i64, f.ink.h as i64);
    if x < 0 || y < 0 || x + p.w > iw || y + p.h > ih {
        return 0.0;
    }
    let (mut n, mut a, mut np, mut nq) = (0u32, 0u32, 0u32, 0u32);
    for j in (0..p.h as usize).step_by(step) {
        let row = &f.ink.tri[(y as usize + j) * f.ink.w + x as usize..][..p.w as usize];
        let pat = &p.px[j * p.w as usize..][..p.w as usize];
        for (&s, &t) in row.iter().zip(pat).step_by(step) {
            if s != 2 && t != 2 {
                n += 1;
                a += (s & t) as u32;
                np += t as u32;
                nq += s as u32;
            }
        }
    }
    let (n, a, np, nq) = (n as f64, a as f64, np as f64, nq as f64);
    let d = np * (n - np) * nq * (n - nq);
    if d <= 0.0 { 0.0 } else { (n * a - np * nq) / d.sqrt() }
}

/// 在 (x0..=x1, y0..=y1) 里放样张，最像的一处（分、左上角）。先隔着找，再在最好处细找。
fn search(f: &PageFrame, sum: &InkSum, p: &Proof, (x0, x1): (i64, i64), (y0, y1): (i64, i64), step: usize) -> (f64, i64, i64) {
    let mut best = (0.0, x0, y0);
    for y in (y0..=y1).step_by(step) {
        for x in (x0..=x1).step_by(step) {
            // 墨不到样张一半的地方不会像
            if sum.count(x, y, x + p.w, y + p.h) * 2 < p.ink {
                continue;
            }
            let v = phi(f, p, x, y, step);
            if v > best.0 {
                best = (v, x, y);
            }
        }
    }
    if best.0 <= 0.0 {
        return best;
    }
    let (bx, by, r) = (best.1, best.2, step as i64);
    let mut fine = (0.0, bx, by);
    for y in (by - r).max(y0)..=(by + r).min(y1) {
        for x in (bx - r).max(x0)..=(bx + r).min(x1) {
            let v = phi(f, p, x, y, 1);
            if v > fine.0 {
                fine = (v, x, y);
            }
        }
    }
    fine
}

fn proof(f: &PageFrame, r: &Rect, dy: f64) -> Proof {
    let (x, y, w, h) = (r.x.round() as i64, r.y.round() as i64, r.w.round() as i64, r.h.round() as i64);
    let px: Vec<u8> = (0..h).flat_map(|j| (0..w).map(move |i| (i, j))).map(|(i, j)| f.ink.at(x + i, y + j)).collect();
    let ink = px.iter().filter(|&&v| v == 1).count() as u32;
    Proof { px, w, h, ink, dy }
}

fn overlap(a: &Rect, b: &Rect) -> f64 {
    let w = a.right().min(b.right()) - a.x.max(b.x);
    let h = a.bottom().min(b.bottom()) - a.y.max(b.y);
    if w <= 0.0 || h <= 0.0 { 0.0 } else { w * h / (a.w * a.h) }
}

/// 给还没带记号的头照样张补认。`placed`：各行已挂上的记号（和弦下标、外框），补认的也记进去。
pub fn by_example(f: &PageFrame, sum: &InkSum, rows: &mut [RowNotes], placed: &mut [Vec<(usize, Rect)>]) {
    let dbg = std::env::var_os("OMR_DBG").is_some();
    let sp = f.unit.space;
    let step = ((sp / 9.0) as usize).max(1);
    // 样张：外框与它最像挂在上面的那个头（带记号、高低最近）
    let mut seen: [Vec<Rect>; 3] = Default::default();
    let mut dys: [Vec<f64>; 3] = Default::default();
    for (si, row) in rows.iter().enumerate() {
        if (f.staves[si].space() / sp - 1.0).abs() > 0.06 {
            continue;
        }
        for (ci, r) in &placed[si] {
            let near = row.chords[*ci].heads.iter().filter_map(|h| h.acc.map(|a| (a, h.y))).min_by(|a, b| {
                let at = |a: &(i8, f64)| (if a.0 < 0 { r.bottom() - 0.5 * sp } else { r.cy() } - a.1).abs();
                at(a).total_cmp(&at(b))
            });
            if let Some((a, y)) = near.filter(|n| n.0 <= 0 || r.w >= SHARP_W * sp) {
                seen[(a + 1) as usize].push(*r);
                dys[(a + 1) as usize].push(r.y - y);
            }
        }
    }
    let kinds: Vec<Kind> = (0..3)
        .filter_map(|k| {
            if seen[k].len() < MIN_SEEN {
                return None;
            }
            let every = seen[k].len().div_ceil(MAX_SEEN);
            let ps: Vec<(Rect, Proof)> = seen[k].iter().zip(&dys[k]).step_by(every).map(|(r, d)| (*r, proof(f, r, *d))).collect();
            // 每个样张拿到别的样张那儿比，最像大家的一个当字模
            let slack = (0.25 * sp).ceil() as i64;
            let mut best: Option<(f64, usize, Vec<f64>)> = None;
            for (i, (_, p)) in ps.iter().enumerate() {
                let mut v: Vec<f64> = ps
                    .iter()
                    .enumerate()
                    .filter(|&(j, _)| j != i)
                    .map(|(_, (r, _))| {
                        let (x, y) = ((r.cx() - p.w as f64 / 2.0).round() as i64, (r.cy() - p.h as f64 / 2.0).round() as i64);
                        search(f, sum, p, (x - slack, x + slack), (y - slack, y + slack), step).0
                    })
                    .collect();
                v.sort_by(f64::total_cmp);
                let mid = v[v.len() / 2];
                if best.as_ref().is_none_or(|b| mid > b.0) {
                    best = Some((mid, i, v));
                }
            }
            let (mid, i, v) = best.filter(|b| b.0 >= FLOOR)?;
            let floor = v[(v.len() as f64 * FLOOR_Q) as usize].max(FLOOR_MID * mid).max(FLOOR);
            let mut d = dys[k].clone();
            d.sort_by(f64::total_cmp);
            let mut p = ps.into_iter().nth(i)?.1;
            p.dy = d[d.len() / 2];
            if dbg {
                eprintln!("样张 {} 个数 {} 门槛 {floor:.2} 中位 {:.2} {}x{}", k as i32 - 1, seen[k].len(), mid, p.w, p.h);
            }
            Some(Kind { alter: k as i8 - 1, best: p, floor })
        })
        .collect();
    if kinds.is_empty() {
        return;
    }
    for (si, row) in rows.iter_mut().enumerate() {
        if (f.staves[si].space() / sp - 1.0).abs() > 0.06 {
            continue;
        }
        let discs: Vec<Rect> = row.chords.iter().flat_map(|c| &c.heads).map(|h| Rect::new(h.x - HEAD_HALF * sp, h.y - 0.5 * sp, 1.2 * sp, sp)).collect();
        let mut hits: Vec<(f64, usize, usize, i8, Rect)> = Vec::new();
        for (ci, c) in row.chords.iter().enumerate() {
            let left = c.heads.iter().map(|h| h.x).fold(f64::MAX, f64::min) - HEAD_HALF * sp;
            for (hi, h) in c.heads.iter().enumerate().filter(|(_, h)| h.acc.is_none()) {
                let mut got: Vec<(f64, f64, i8, Rect)> = kinds
                    .iter()
                    .map(|k| {
                        let p = &k.best;
                        let xs = ((left - GAP.1 * sp) as i64 - p.w, (left - GAP.0 * sp) as i64 - p.w);
                        let ys = ((h.y + p.dy - DY * sp).round() as i64, (h.y + p.dy + DY * sp).round() as i64);
                        let (v, x, y) = search(f, sum, p, xs, ys, step);
                        (v, k.floor, k.alter, Rect::new(x as f64, y as f64, p.w as f64, p.h as f64))
                    })
                    .collect();
                got.sort_by(|a, b| b.0.total_cmp(&a.0));
                let (v, floor, alter, r) = got[0];
                let next = got.get(1).map_or(0.0, |g| g.0);
                if dbg && v > 0.4 {
                    eprintln!("照样张 行{si} 头({:.0},{:.0}) {alter} {v:.2}/{floor:.2} 次 {next:.2} @{:.0},{:.0}", h.x, h.y, r.x, r.y);
                }
                if v >= floor && v - next >= LEAD {
                    hits.push((v, ci, hi, alter, r));
                }
            }
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, ci, hi, alter, r) in hits {
            if placed[si].iter().any(|(_, o)| overlap(&r, o) > OVERLAP) || discs.iter().any(|d| overlap(&r, d) > OVERLAP) {
                continue;
            }
            row.chords[ci].heads[hi].acc = Some(alter);
            placed[si].push((ci, r));
        }
    }
}
