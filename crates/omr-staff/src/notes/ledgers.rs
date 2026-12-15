//! **加线**：谱表外的头的证据。实心种子、空心头的孔两路共用同一个判据（[`ledger_ok`]）。
use super::heads::Head;
use crate::frame::ink::INK;
use crate::page::PageFrame;

/// 谱表外的头要有加线作证：从谱表到头之间的**每一条**加线位置上，头的左边或右边都伸出一截细横墨
/// （纵向不比谱线厚多少）。歌词、标题里的笔画凑不齐这一串。`half_w`：头的半宽（像素）。
pub fn ledger_ok(f: &PageFrame, h: &Head, half_w: f64) -> bool {
    if (-1..=9).contains(&h.pos) {
        return true;
    }
    let s = &f.staves[h.staff];
    let sp = s.space();
    let last = if h.pos < 0 { h.pos + (h.pos & 1) } else { h.pos - (h.pos & 1) };
    let slack = ((0.15 * sp).round() as i64).max(1);
    let max_t = (f.unit.thick * 2.0).ceil() as i64 + 1;
    let (a, b) = ((half_w + 0.05 * sp).round() as i64, (half_w + 0.3 * sp).round() as i64);
    let x = h.x.round() as i64;
    // (px, py) 处是细横墨：有墨，所在纵向墨段不厚
    let thin = |px: i64, py: i64| {
        if f.ink.at(px, py) != INK {
            return false;
        }
        let (mut u, mut d) = (py, py);
        while py - u <= max_t && f.ink.at(px, u - 1) == INK {
            u -= 1;
        }
        while d - py <= max_t && f.ink.at(px, d + 1) == INK {
            d += 1;
        }
        d - u < max_t
    };
    let lines: Vec<i32> = if h.pos < 0 { (last..=-2).step_by(2).collect() } else { (10..=last).step_by(2).collect() };
    lines.iter().all(|&line| {
        let y = s.y_of(h.x, line as f64).round() as i64;
        [-1, 1].iter().any(|&dir| (a..=b).any(|d| (-slack..=slack).any(|dy| thin(x + dir * d, y + dy))))
    })
}

/// 实心头的半宽（相对线距）：查加线用。
pub const FILLED_HALF_W: f64 = 0.65;


/// 谱表外的孔（音级 `at`，孔心 (`x`, `cy`)、孔半宽 `hole_half` 像素）按实际量到的最近一条加线重算音级。
/// 扫描件上加线离谱表的距离常比按最外一格线距外推的多出零点几格（纸张伸缩、排版时加线另画），
/// 孔心按外推算出的音级就偏离格点（两个空心头上下叠着挂在一条加线上时尤甚）。
/// 头外圈左右伸出的那截加线（离孔心 孔半宽+0.25..0.55 格）上量细横墨的中心行，离推算位置不过 0.4 格才认；
/// 量不到就给 `None`，照原样判。只看离头最近的那条加线：头挂在它上下，音级相对它定。
pub fn ledger_pos(f: &PageFrame, si: usize, x: f64, cy: f64, hole_half: f64, at: f64) -> Option<f64> {
    if (-1.0..=9.0).contains(&at) {
        return None;
    }
    let s = &f.staves[si];
    let sp = s.space();
    // 离头最近的加线：谱表外、在孔心与谱表之间（或正穿过孔心）的那个偶数音级
    let line = if at > 9.0 { (at / 2.0).floor() as i32 * 2 } else { (at / 2.0).ceil() as i32 * 2 };
    if !(line >= 10 || line <= -2) {
        return None;
    }
    let y0 = s.y_of(x, line as f64);
    let max_t = (f.unit.thick * 2.0).ceil() as i64 + 1;
    let tol = (0.4 * sp).round() as i64;
    let (a, b) = ((hole_half + 0.25 * sp).round() as i64, (hole_half + 0.55 * sp).round() as i64);
    let mut sides: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for (k, dir) in [-1i64, 1].into_iter().enumerate() {
        let ys = &mut sides[k];
        for d in a..=b {
            let px = x.round() as i64 + dir * d;
            // 这一列在推算位置 ±tol 里的细墨段（纵向不比谱线厚多少）：只有一段才收
            let mut runs: Vec<(i64, i64)> = Vec::new();
            let mut py = y0.round() as i64 - tol;
            while py <= y0.round() as i64 + tol {
                if f.ink.at(px, py) == INK {
                    let (mut u, mut e) = (py, py);
                    while py - u <= max_t && f.ink.at(px, u - 1) == INK {
                        u -= 1;
                    }
                    while e - py <= max_t && f.ink.at(px, e + 1) == INK {
                        e += 1;
                    }
                    runs.push((u, e));
                    py = e + 1;
                } else {
                    py += 1;
                }
            }
            if let [(u, e)] = runs[..] {
                if e - u < max_t {
                    ys.push((u + e) as f64 / 2.0);
                }
            }
        }
    }
    // 加线是穿过头的一条横线：左右两侧都得量到（各至少两列），且各列中心行差不过一个线宽。
    // 文字、记号的笔画也会在一侧量出几列细横墨（歌词字落在谱表外的加线区）
    if sides.iter().any(|v| v.len() < 2) {
        return None;
    }
    let mut ys: Vec<f64> = sides.concat();
    ys.sort_by(f64::total_cmp);
    if ys[ys.len() - 1] - ys[0] > f.unit.thick.max(2.0) {
        return None;
    }
    let ly = ys[ys.len() / 2];
    Some(line as f64 + (cy - ly) / (sp / 2.0))
}
