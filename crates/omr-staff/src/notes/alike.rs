//! **照本页样张补认临时记号**。
//!
//! [`super::marks`] 按墨块读形：一块墨就是一个记号（或能从头左缘切出一条）才认得出。记号与邻头、加线、符杠粘成一大块，
//! 或自己磨断成几截时，块的外形不再是记号，读不出来——印得却常常清清楚楚。同一份谱的记号是同一副字模印的：
//! 拿本页已经挂上头的记号当样张，在还没带记号的头左边、与样张离头同样高低的地方逐像素比对，像到与本页样张互相之间一样就是。
//!
//! 像不像看两个二值图的相关系数（phi）：粘着的邻墨只扣一点分，横竖笔的排布对不上则掉到零附近；
//! 存疑像素（谱线）不参与。门槛不设定值，取样张互比的下沿（[`FLOOR_Q`]），印得花的页自然放低。
//!
//! 记号自己的横笔、方孔先被认成符头（升号两道横认成两个实心头、还原号的方孔认成空心头）或休止的，像得过门槛就由记号顶掉它们：
//! 符头、休止只凭局部的墨认，样张比的是整个记号。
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
/// 没到门槛的，到了门槛的这么多倍、左右两半又各自像到 [`HALF_FLOOR`]，也算：记号常磨掉一角、粘着邻墨，整体分数低一截，两半却都对得上。
/// 小节线、符干冒充降号的只对得上竖笔那一半（另一半为零）。降号笔画少、容易蒙对，倍数高些。
const SOFT: f64 = 0.8;
const SOFT_FLAT: f64 = 0.86;
const HALF_FLOOR: f64 = 0.45;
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
/// 没到门槛的压着头不能过这么多：前一个音的干加这个头的左缘，正好像降号的竖笔加肚子。
const OVERLAP_SOFT: f64 = 0.1;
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
    phi_in(f, p, x, y, step, 0..p.w as usize)
}

/// 只比样张的 `cols` 这几列。
fn phi_in(f: &PageFrame, p: &Proof, x: i64, y: i64, step: usize, cols: std::ops::Range<usize>) -> f64 {
    let (iw, ih) = (f.ink.w as i64, f.ink.h as i64);
    if x < 0 || y < 0 || x + p.w > iw || y + p.h > ih {
        return 0.0;
    }
    let (mut n, mut a, mut np, mut nq) = (0u32, 0u32, 0u32, 0u32);
    for j in (0..p.h as usize).step_by(step) {
        let row = &f.ink.tri[(y as usize + j) * f.ink.w + x as usize..][cols.clone()];
        let pat = &p.px[j * p.w as usize..][cols.clone()];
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

/// 左右两半各自的 [`phi`] 里差的那个：小节线、符干对得上降号的竖笔，另一半却是空的。
fn weaker_half(f: &PageFrame, p: &Proof, x: i64, y: i64) -> f64 {
    let mid = p.w as usize / 2;
    phi_in(f, p, x, y, 1, 0..mid).min(phi_in(f, p, x, y, 1, mid..p.w as usize))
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
/// `from_of`：各行行首谱号、调号到哪儿为止，那里头差一点的不收（印花了的调号降号与还原号同形；像足了的照收，行首区量宽了时会盖到第一个音的记号）。
pub fn by_example(f: &PageFrame, sum: &InkSum, from_of: impl Fn(usize) -> f64, rows: &mut [RowNotes], placed: &mut [Vec<(usize, Rect)>]) {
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
        let disc = |h: &super::heads::Head| Rect::new(h.x - HEAD_HALF * sp, h.y - 0.5 * sp, 1.2 * sp, sp);
        let from = from_of(si) - 0.3 * sp;
        let mut hits: Vec<(f64, usize, usize, i8, Rect, bool)> = Vec::new();
        for (ci, c) in row.chords.iter().enumerate() {
            let most = c.heads.iter().map(|h| h.x).fold(f64::MAX, f64::min) - HEAD_HALF * sp;
            for (hi, h) in c.heads.iter().enumerate().filter(|(_, h)| h.acc.is_none()) {
                // 记号自己被认成的假头并进了这个和弦时，最左的是假头，从这个头自己的左缘再找一遍
                let own = h.x - HEAD_HALF * sp;
                let lefts = [Some(most), (own - most > 0.4 * sp).then_some(own)];
                let mut got: Vec<(f64, f64, i8, Rect)> = kinds
                    .iter()
                    .flat_map(|k| lefts.iter().flatten().map(move |l| (k, *l)))
                    .map(|(k, left)| {
                        let p = &k.best;
                        let xs = ((left - GAP.1 * sp) as i64 - p.w, (left - GAP.0 * sp) as i64 - p.w);
                        let ys = ((h.y + p.dy - DY * sp).round() as i64, (h.y + p.dy + DY * sp).round() as i64);
                        let (v, x, y) = search(f, sum, p, xs, ys, step);
                        (v, k.floor, k.alter, Rect::new(x as f64, y as f64, p.w as f64, p.h as f64))
                    })
                    .collect();
                got.sort_by(|a, b| b.0.total_cmp(&a.0));
                let (v, floor, alter, r) = got[0];
                let next = got.iter().find(|g| g.2 != alter).map_or(0.0, |g| g.0);
                let soft = floor * if alter < 0 { SOFT_FLAT } else { SOFT };
                if v < soft || v - next < LEAD || (v < floor && r.x < from) {
                    continue;
                }
                let half = kinds.iter().find(|k| k.alter == alter).map_or(0.0, |k| weaker_half(f, &k.best, r.x as i64, r.y as i64));
                if dbg {
                    eprintln!("照样张 行{si} 头({:.0},{:.0}) {alter} {v:.2}/{floor:.2} 次 {next:.2} 半 {half:.2} 首 {from:.0} @{:.0},{:.0}", h.x, h.y, r.x, r.y);
                }
                if v >= floor || half >= HALF_FLOOR {
                    hits.push((v, ci, hi, alter, r, v < floor));
                }
            }
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut fake: Vec<(usize, usize)> = Vec::new();
        for (v, ci, hi, alter, r, soft) in hits {
            if fake.contains(&(ci, hi)) || row.chords[ci].heads[hi].acc.is_some() || placed[si].iter().any(|(_, o)| overlap(&r, o) > OVERLAP) {
                continue;
            }
            // 压着的头：心在记号框里的是记号自己的横笔、方孔认成的，连同它一起换成记号；心在框外的是旁边的真头，这里就不会是记号。
            // 降号的肚子加竖笔本就与带干的空心头同形，像也不作数
            let on: Vec<(usize, usize)> = (0..row.chords.len()).flat_map(|a| (0..row.chords[a].heads.len()).map(move |b| (a, b))).filter(|&(a, b)| overlap(&r, &disc(&row.chords[a].heads[b])) > 0.0 && !fake.contains(&(a, b))).collect();
            let covers = |&(a, b): &(usize, usize)| {
                let h = &row.chords[a].heads[b];
                (r.x..=r.right()).contains(&h.x) && (r.y..=r.bottom()).contains(&h.y)
            };
            let area: f64 = on.iter().filter(|q| !covers(q)).map(|&(a, b)| overlap(&r, &disc(&row.chords[a].heads[b]))).fold(0.0, f64::max);
            let eaten: Vec<(usize, usize)> = on.into_iter().filter(|q| covers(q)).collect();
            if area > if soft { OVERLAP_SOFT } else { OVERLAP } || (alter < 0 && !eaten.is_empty()) || eaten.contains(&(ci, hi)) || eaten.iter().any(|&(a, b)| row.chords[a].heads[b].acc.is_some()) {
                continue;
            }
            if dbg && !eaten.is_empty() {
                eprintln!("样张顶掉假头 行{si} {alter} {v:.2} 框{:.0},{:.0} 头 {}", r.x, r.y, eaten.len());
            }
            fake.extend(eaten);
            row.chords[ci].heads[hi].acc = Some(alter);
            placed[si].push((ci, r));
            row.rests.retain(|q| {
                let q = Rect::new(q.rect.0, q.rect.1, q.rect.2, q.rect.3);
                let gone = alter >= 0 && (r.x..=r.right()).contains(&q.cx()) && (r.y..=r.bottom()).contains(&q.cy());
                if dbg && gone {
                    eprintln!("样张顶掉休止 行{si} {alter} {v:.2} 框{:.0},{:.0}", r.x, r.y);
                }
                !gone
            });
        }
        if fake.is_empty() {
            continue;
        }
        for &(a, b) in &fake {
            row.chords[a].heads[b].score = f64::NAN;
        }
        for c in &mut row.chords {
            c.heads.retain(|h| !h.score.is_nan());
        }
        // 摘空了的和弦去掉，已挂记号的和弦下标跟着挪
        let mut at = Vec::with_capacity(row.chords.len());
        let mut n = 0;
        for c in &row.chords {
            at.push(n);
            n += usize::from(!c.heads.is_empty());
        }
        row.chords.retain(|c| !c.heads.is_empty());
        placed[si].iter_mut().for_each(|q| q.0 = at[q.0]);
    }
}
