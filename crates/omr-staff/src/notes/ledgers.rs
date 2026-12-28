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

/// 相邻两条加线（最近的一条与谱表外侧那条线）的间距范围（相对线距）、加线彼此的间距、连同紧挨谱表那一段的间距最多差多少。
const WALK_GAP: (f64, f64) = (0.75, 1.55);
const WALK_EVEN: f64 = 0.3;
const WALK_FIRST: f64 = 0.5;
/// 头心离最外一条加线不过 `WALK_ON`（相对线距）算骑在线上；离它半个加线间距（量到的，不是线距）、差不过 `WALK_HANG` 算挂在线外一级。
/// 挂着的位置照量到的间距算：和弦名的字母圈离字脚那截横比半个间距远，单给一个固定上限会收进来。
const WALK_ON: f64 = 0.3;
/// 实心头的头心由墨段量，粘着加线、干头的会偏，多放一档。
const WALK_HANG: f64 = 0.15;
const WALK_HANG_FILLED: f64 = 0.25;

/// 照实际印着的加线从谱表一条条数到头，给头的音级。有的字体加线间距比谱表的线距大三四成，按线距外推的位置
/// 从第一条起就落空（[`ledger_ok`] 不认），第二条已差大半格，音级也多算一级。
/// 比外推的判据多要两样：每条加线头的左右两侧都量得到、同高；各段间距大致相等。
/// `hollow`：空心头，`h.y` 就是孔心；实心种子的 y 是贴着外推格点取的，头心另按头正中那一列的墨段量。
pub fn ledger_walk(f: &PageFrame, h: &Head, half_w: f64, hollow: bool) -> Option<i32> {
    if (-1..=9).contains(&h.pos) {
        return None;
    }
    let s = &f.staves[h.staff];
    let sp = s.space();
    let dir = if h.pos < 0 { -1.0 } else { 1.0 };
    let edge = s.y_of(h.x, if h.pos < 0 { 0.0 } else { 8.0 });
    let max_t = (f.unit.thick * 2.0).ceil() as i64 + 1;
    let (a, b) = ((half_w + 0.05 * sp).round() as i64, (half_w + 0.3 * sp).round() as i64);
    let x = h.x.round() as i64;
    // 离谱表外侧那条线多远（往外为正）的范围里找：到头心再过 WALK_ON
    let far = (h.y - edge) * dir + WALK_ON * sp;
    let (y0, y1) = (edge + dir * 0.5 * sp, edge + dir * far);
    let (lo, hi) = (y0.min(y1).round() as i64, y0.max(y1).round() as i64);
    // 一侧各列上细横墨的中心行，近的并成一条，给到谱表的距离
    let side = |d0: i64| {
        let mut ys: Vec<f64> = Vec::new();
        for d in a..=b {
            let px = x + d0 * d;
            let mut y = lo;
            while y <= hi {
                if f.ink.at(px, y) != INK {
                    y += 1;
                    continue;
                }
                let (mut u, mut e) = (y, y);
                while y - u <= max_t && f.ink.at(px, u - 1) == INK {
                    u -= 1;
                }
                while e - y <= max_t && f.ink.at(px, e + 1) == INK {
                    e += 1;
                }
                if e - u < max_t {
                    ys.push(((u + e) as f64 / 2.0 - edge) * dir);
                }
                y = e + 1;
            }
        }
        ys.sort_by(f64::total_cmp);
        let mut out: Vec<Vec<f64>> = Vec::new();
        for v in ys {
            match out.last_mut() {
                Some(g) if v - g[g.len() - 1] <= 1.0 => g.push(v),
                _ => out.push(vec![v]),
            }
        }
        out.into_iter().filter(|g| g.len() >= 2).map(|g| g[g.len() / 2]).collect::<Vec<f64>>()
    };
    let (l, r) = (side(-1), side(1));
    let tol = f.unit.thick.max(2.0);
    let lines: Vec<f64> = l.iter().filter_map(|&v| r.iter().find(|&&w| (v - w).abs() <= tol).map(|&w| (v + w) / 2.0 / sp)).collect();
    let last = *lines.last()?;
    let gaps: Vec<f64> = std::iter::once(0.0).chain(lines.iter().copied()).zip(&lines).map(|(p, q)| q - p).collect();
    let span = |gs: &[f64]| gs.iter().fold((f64::MAX, 0f64), |(m, n), &g| (m.min(g), n.max(g)));
    let ((min, max), (lo, hi)) = (span(&gaps), span(&gaps[1..]));
    // 紧挨谱表的那一段常比加线之间的宽（谱线、加线分两次画，或扫描伸缩），多放一档；加线彼此之间照旧要匀
    if min < WALK_GAP.0 || max > WALK_GAP.1 || hi - lo > WALK_EVEN || max - min > WALK_FIRST {
        return None;
    }
    let cy = h.y.round() as i64;
    let cap = (0.9 * sp) as i64;
    let run = |d: i64| (0..=cap).take_while(|&k| f.ink.at(x, cy + d * k) == INK).last().unwrap_or(0);
    let mid = if hollow { h.y } else { cy as f64 + (run(1) - run(-1)) as f64 / 2.0 };
    let c = (mid - edge) * dir / sp - last;
    let n = 2 * lines.len() as i32 + if c.abs() <= WALK_ON { 0 } else if (c - last / lines.len() as f64 / 2.0).abs() <= if hollow { WALK_HANG } else { WALK_HANG_FILLED } { 1 } else { return None };
    Some(if h.pos < 0 { -n } else { 8 + n })
}

/// 谱表外的孔（音级 `at`，包围盒 `hole`）按实际量到的最近一条加线重算音级。
/// 扫描件上加线离谱表的距离常比按最外一格线距外推的多出或少零点几格（纸张伸缩、排版时加线另画），
/// 孔心按外推算出的音级就偏离格点（两个空心头上下叠着挂在一条加线上时尤甚）。
/// 头外圈左右伸出的那截加线（离孔心 孔半宽+0.25..0.55 格）上量细横墨的中心行，离推算位置不过 0.4 格才认；
/// 两侧量不到（扫描件加线短、几乎不伸出头外）时看加线是否横穿孔心（[`through_hole`]）。
/// 量不到就给 `None`，照原样判。只看离头最近的那条加线：头挂在它上下，音级相对它定。
pub fn ledger_pos(f: &PageFrame, si: usize, hole: (i64, i64, i64, i64), at: f64) -> Option<f64> {
    let (x, cy, hole_half) = (hole.0 as f64 + hole.2 as f64 / 2.0, hole.1 as f64 + hole.3 as f64 / 2.0, hole.2 as f64 / 2.0);
    if (-1.0..=9.0).contains(&at) {
        return None;
    }
    let s = &f.staves[si];
    let sp = s.space();
    // 离头最近的加线：谱表外、在孔心与谱表之间（或正穿过孔心）的那个偶数音级。
    // 孔心落在最外一格谱线与第一条加线之间（-2..-1、9..10）时取第一条加线：加线也会比外推的近，
    // 挂在第一条加线上的头孔心就算到了谱表那一侧（加线没量到时照原样判，谱表外第一格里的头不受影响）
    let line = if at > 9.0 { ((at / 2.0).floor() as i32 * 2).max(10) } else { ((at / 2.0).ceil() as i32 * 2).min(-2) };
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
        return through_hole(f, hole, y0, tol, max_t).map(|ly| line as f64 + (cy - ly) / (sp / 2.0));
    }
    let mut ys: Vec<f64> = sides.concat();
    ys.sort_by(f64::total_cmp);
    if ys[ys.len() - 1] - ys[0] > f.unit.thick.max(2.0) {
        return None;
    }
    let ly = ys[ys.len() / 2];
    Some(line as f64 + (cy - ly) / (sp / 2.0))
}

/// 加线横穿孔心：孔（找孔的墨层抹掉了细横线）中间一半的列上，原图在孔的包围盒里各有一段细墨、上下都是白，
/// 离推算位置 `y0` 不过 `tol`，过半的列量到且中心行差不过一个线宽，给中心行。
/// 挂在第一条加线上的全音符：扫描件加线短，只在头外露出一两个像素，可它穿过孔的那一截总在
fn through_hole(f: &PageFrame, (hx, hy, hw, hh): (i64, i64, i64, i64), y0: f64, tol: i64, max_t: i64) -> Option<f64> {
    let cols: Vec<i64> = (hx + hw / 4..=hx + hw - 1 - hw / 4).collect();
    let mut ys = Vec::new();
    for &px in &cols {
        let mut runs: Vec<(i64, i64)> = Vec::new();
        let mut py = hy + 1;
        while py < hy + hh - 1 {
            if !f.bin.ink(px, py) {
                py += 1;
                continue;
            }
            let u = py;
            while py < hy + hh - 1 && f.bin.ink(px, py) {
                py += 1;
            }
            runs.push((u, py - 1));
        }
        if let [(u, e)] = runs[..] {
            let c = (u + e) as f64 / 2.0;
            if e - u < max_t && !f.bin.ink(px, u - 1) && !f.bin.ink(px, e + 1) && (c - y0).abs() <= tol as f64 {
                ys.push(c);
            }
        }
    }
    if ys.len() * 2 < cols.len() || ys.is_empty() {
        return None;
    }
    ys.sort_by(f64::total_cmp);
    (ys[ys.len() - 1] - ys[0] <= f.unit.thick.max(2.0)).then(|| ys[ys.len() / 2])
}
