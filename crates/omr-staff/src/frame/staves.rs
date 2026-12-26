//! **找谱表**：逐列的黑白游程里找「五段细黑、四段间距相等」，串成轨迹，一行谱的五条线随 x 走（共用一条偏移曲线）。
//!
//! 不用行投影：行投影要一整行几乎全是墨，页面一斜一弯就抹平（2000 像素宽的页斜 0.5° 两端差一个线距）；
//! 逐列量的五连等距与页面斜不斜、弯不弯无关。歌词笔画、噪声凑不出五段等距的黑白相间。
//! 识别不推平、不纠斜：交出的谱表带曲线，下游一律按谱表局部坐标（`Staff::pos`）读。
use dolce_omr_core::geom::median;
use dolce_omr_core::image::Binary;
use dolce_omr_core::sheet::{LineCurve, Staff, Unit};
use std::cell::RefCell;
use std::sync::Arc;

/// 逐列取样的步长（像素）：谱线横跨整页，抽稀不影响。
pub(crate) const COL_STEP: usize = 4;
/// 线距下限（像素）；上限随长边放（高分辨率图线距能到六十来像素）。
pub(crate) const MIN_SPACE: f64 = 6.0;
pub(crate) const MAX_SPACE: f64 = 40.0;
/// 五连四个间距彼此的相对偏差上限。
const EVEN_TOL: f64 = 0.22;
/// 一段黑最厚多少（相对线距）：更厚的是符头、符杠、黑边。
const MAX_THICK: f64 = 0.45;
/// 候选线距离全页中位数超过这么多不要（同一页可能两种谱表大小）。
const SPACE_TOL: f64 = 0.2;
/// 同一轨迹相邻两次命中，中心 y 至多挪多少（相对线距）。
const TRACK_STEP: f64 = 0.5;
/// 五连的首末两条线要往左右都延续：在这几处（相对线距）各探一下有没有墨。加线只有两格来长，一条加线 + 四条谱线凑出的假五连过不了。
const CONT_PROBES: [f64; 2] = [1.6, 2.6];
/// 轨迹允许中断的宽度（相对线距）：密集的音符、符杠会把几列遮住。
const TRACK_GAP: f64 = 3.0;
/// 两截轨迹中心差不过这么多格：横向不重叠是同一行谱断成几截，重叠的是错开一条线凑出的假五连。
const SAME_STAFF: f64 = 2.5;
/// 一行谱至少有这么多取样列量到五连（占页宽取样列的比例，另有下限）。轨迹先短截也收、拼完再按列数筛：
/// 压满符杠的谱行逐列五连断成许多小截。
const STAFF_SUPPORT: f64 = 0.12;
const MIN_COLS: usize = 16;
/// 五条线都断成虚线的谱行（扫描件页底常见），同一列上很少五条都有墨，量到的列远不够。量到这么多列、又与已收的谱行不相叠
/// （中线隔 `BROKEN_AWAY` 格以上；相叠的是错开一条线的假五连）的先存疑，照本页谱行的左右端从头验到尾：
/// 每条线看左右半格的小窗，五条里四条有墨的列占到 `BROKEN_FILL` 才收。
const BROKEN_COLS: usize = 5;
const BROKEN_AWAY: f64 = 7.0;
const BROKEN_FILL: f64 = 0.7;
/// 偏移曲线的滑动中位数窗口（取样列数）。
const SMOOTH: usize = 9;
/// 谱行左右端内偏移起伏不过这么多像素（且整体不过一像素）的不挂曲线。
const FLAT_SPREAD: f64 = 1.5;
/// 往两头验墨定左右端：五条线里至少几条有墨才算谱线还在。
const EXTENT_LINES: usize = 4;

/// 一列上量到的五连。
#[derive(Clone, Debug)]
struct Hit {
    x: usize,
    ys: [f64; 5],
    space: f64,
    thick: f64,
}

impl Hit {
    fn cy(&self) -> f64 {
        self.ys[2]
    }
}

/// 五连的首末线在左右两边都接着走（见 `CONT_PROBES`）。探到图外的那一侧不查；斜页容上下各半格。
fn continues(bin: &Binary, h: &Hit) -> bool {
    let r = (h.space * 0.5).round() as i64;
    [h.ys[0], h.ys[4]].iter().all(|&y| {
        [-1.0, 1.0].iter().all(|&dir| {
            CONT_PROBES.iter().all(|&d| {
                let x = h.x as f64 + dir * d * h.space;
                if x < 0.0 || x >= bin.w as f64 {
                    return true;
                }
                (-r..=r).any(|dy| bin.ink(x as i64, y.round() as i64 + dy))
            })
        })
    })
}

/// 横向不重叠的两截是不是同一行谱（被密集音符隔断）：比**相邻两端**的中心（斜、弯的谱行两截各自的中位数可以差过一格），
/// 容半格加上两端间距的 2%（页面倾斜）。
fn ends_meet(a: &[Hit], b: &[Hit], space: f64) -> bool {
    let first = |v: &[Hit]| v.iter().min_by_key(|h| h.x).map(|h| (h.x, h.cy())).unwrap();
    let last = |v: &[Hit]| v.iter().max_by_key(|h| h.x).map(|h| (h.x, h.cy())).unwrap();
    let ((xa, ya), (xb, yb)) = if last(a).0 < first(b).0 { (last(a), first(b)) } else { (first(a), last(b)) };
    (ya - yb).abs() <= space * TRACK_STEP + xa.abs_diff(xb) as f64 * 0.02
}

/// 找一页的谱表；一行都凑不出（封面、歌词页、简谱页）回 None。谱表自上而下排好。
pub fn find_staves(bin: &Binary) -> Option<(Unit, Vec<Staff>)> {
    let max_space = MAX_SPACE.max((bin.w.max(bin.h) / 50) as f64);
    let tabs = crate::tab::find(bin);
    let in_tab = |h: &Hit| tabs.iter().any(|t| (t.left..=t.right).contains(&(h.x as f64)) && h.ys[0] >= t.top(h.x as f64) - t.space / 2.0 && h.ys[4] <= t.bottom(h.x as f64) + t.space / 2.0);
    let hits: Vec<Hit> = column_hits(bin, max_space).into_iter().filter(|h| !in_tab(h)).collect();
    if hits.len() < 20 {
        return None;
    }
    let space = median(&hits.iter().map(|h| h.space).collect::<Vec<_>>(), 0.0);
    let hits: Vec<Hit> = hits.into_iter().filter(|h| (h.space - space).abs() <= space * SPACE_TOL && continues(bin, h)).collect();
    let cols = bin.w.div_ceil(COL_STEP);
    let mut tracks = build_tracks(hits, space);
    tracks.sort_by_key(|t| std::cmp::Reverse(t.len()));

    // 按量到的列数从多到少收：与已收的横向重叠又挨着的是错开一条线的假五连，丢；横向不重叠的是同一行谱的另一截，并进去
    struct Row {
        hits: Vec<Hit>,
        cy: f64,
        x0: usize,
        x1: usize,
    }
    let mut rows: Vec<Row> = Vec::new();
    // 短截也收（压满符杠的谱行逐列五连断成许多几列长的小截），拼完再按列数筛
    for t in tracks {
        let cy = median(&t.iter().map(Hit::cy).collect::<Vec<_>>(), 0.0);
        let (x0, x1) = (t[0].x, t[t.len() - 1].x);
        let near: Vec<usize> = (0..rows.len()).filter(|&i| (rows[i].cy - cy).abs() < space * SAME_STAFF).collect();
        if near.iter().any(|&i| x0 <= rows[i].x1 && x1 >= rows[i].x0) {
            continue;
        }
        let joins = |r: &Row| ends_meet(&r.hits, &t, space);
        if let Some(&i) = near.iter().filter(|&&i| joins(&rows[i])).min_by(|&&a, &&b| (rows[a].cy - cy).abs().total_cmp(&(rows[b].cy - cy).abs())) {
            {
                let r = &mut rows[i];
                r.hits.extend(t);
                r.x0 = r.x0.min(x0);
                r.x1 = r.x1.max(x1);
                continue;
            }
        }
        rows.push(Row { hits: t, cy, x0, x1 });
    }
    // 收轨迹是长截在先，各截只与当时已立的行比：弯的谱行两头的长截隔得远、端点差过容限，各立一行，中间的短截随后补进来把口子填窄了，
    // 两行却不再回头比。收完再两两接一遍，先接口子最窄的
    loop {
        let mut best: Option<(usize, usize, usize)> = None;
        for i in 0..rows.len() {
            for j in 0..rows.len() {
                if i != j && rows[i].x1 < rows[j].x0 && ends_meet(&rows[i].hits, &rows[j].hits, space) {
                    let gap = rows[j].x0 - rows[i].x1;
                    if best.is_none_or(|b| gap < b.0) {
                        best = Some((gap, i, j));
                    }
                }
            }
        }
        let Some((_, i, j)) = best else { break };
        let r = std::mem::replace(&mut rows[j], Row { hits: Vec::new(), cy: 0.0, x0: 0, x1: 0 });
        rows[i].hits.extend(r.hits);
        rows[i].x1 = r.x1;
        rows.remove(j);
    }

    let need = MIN_COLS.max((cols as f64 * STAFF_SUPPORT) as usize);
    let mut staves: Vec<Staff> = Vec::new();
    let mut broken: Vec<Staff> = Vec::new();
    for r in rows {
        let mut xs: Vec<usize> = r.hits.iter().map(|h| h.x).collect();
        xs.dedup();
        if std::env::var("OMR_STAFF_DEBUG").is_ok() {
            eprintln!("谱行候选 cy {:.0} x{}~{}：{} 列（要 {need}）", r.cy, r.x0, r.x1, xs.len());
        }
        // 列数不够比例的，过了最低列数、又横跨页宽三分之一以上也留：压满符杠和字的谱行逐列五连漏得多
        if xs.len() < need && (xs.len() < MIN_COLS || r.x1 - r.x0 < bin.w / 3) {
            if xs.len() >= BROKEN_COLS {
                broken.push(make_staff(bin, &r.hits, r.x0, r.x1, cols));
            }
            continue;
        }
        staves.push(make_staff(bin, &r.hits, r.x0, r.x1, cols));
    }
    if staves.is_empty() {
        return None;
    }
    let end = |f: fn(&Staff) -> f64| median(&staves.iter().map(f).collect::<Vec<_>>(), 0.0);
    let (l, r) = (end(|s| s.left), end(|s| s.right));
    broken.retain(|b| staves.iter().all(|s| (s.ys[2] - b.ys[2]).abs() >= space * BROKEN_AWAY) && dashed_fill(bin, b, l, r) >= BROKEN_FILL);
    staves.extend(broken);
    staves.sort_by(|a, b| a.ys[0].total_cmp(&b.ys[0]));
    // 同一行谱认成两行：横向重叠、首线在重叠段中点差不过 `SAME_STAFF` 格的（真的两行谱至少隔一个谱表高）。
    // 差不过半格是两截都往外验墨延到整行，留横跨更长的那行；
    // 差一格上下的是错开一条线凑出的假五连——贴着首线或末线平行走的长弧、歌词延长线（斜页上谱线收拢处正好离末线一格），
    // 跟谱线凑成五连等距，逐列只在那一段量得到。留重叠段上五条线沿线有墨比例高的那行（`line_fill`）：
    // 量到五连的列数不行，假五连的几截轨迹按端点拼进同一行时能比真谱行还多（我主今复活 p2，假行一截错一条线、一截把弧当首线，
    // 走向和谱线相反）。两截各自的轨迹在收轨迹那步没碰上（先收的那截横向不重叠）才会到这里。
    let mut keep: Vec<Staff> = Vec::new();
    for s in staves {
        let dup = keep.iter_mut().find_map(|k| {
            let (l, r) = (k.left.max(s.left), k.right.min(s.right));
            let d = (k.top((l + r) / 2.0) - s.top((l + r) / 2.0)).abs();
            (l < r && d < space * SAME_STAFF).then_some((k, d < space * 0.5, l, r))
        });
        match dup {
            Some((k, true, ..)) if s.right - s.left > k.right - k.left => *k = s,
            Some((k, false, l, r)) if line_fill(bin, &s, l, r) > line_fill(bin, k, l, r) => *k = s,
            Some(_) => {}
            None => keep.push(s),
        }
    }
    let mut staves = keep;
    let thicks: Vec<f64> = staves.iter().flat_map(|s| s.thick).collect();
    let spaces: Vec<f64> = staves.iter().map(Staff::space).collect();
    let unit = Unit { space: median(&spaces, 0.0), thick: median(&thicks, 1.0) };
    let ones = single_line_staves(bin, &staves, &tabs, &unit);
    if !ones.is_empty() {
        staves.extend(ones);
        staves.sort_by(|a, b| a.ys[0].total_cmp(&b.ys[0]));
    }
    Some((unit, staves))
}

/// `[l, r]` 段上逐取样列、五条线各在线心上下（半个线宽加一像素）内有墨的比例：真谱表五条线全程有墨，
/// 错开一条线的假五连有一条落在弧、延长线外的空白里。
fn line_fill(bin: &Binary, s: &Staff, l: f64, r: f64) -> f64 {
    let (mut hit, mut all) = (0usize, 0usize);
    let mut x = l;
    while x <= r {
        for k in 0..5 {
            let yc = s.line_y(k, x).round() as i64;
            let h = (s.thick[k] / 2.0).ceil() as i64 + 1;
            all += 1;
            hit += (yc - h..=yc + h).any(|y| bin.ink(x as i64, y)) as usize;
        }
        x += COL_STEP as f64;
    }
    hit as f64 / all.max(1) as f64
}

/// `[l, r]` 段上逐取样列，五条线里至少 `EXTENT_LINES` 条在左右半格的小窗内有墨的比例（虚线也够得上）。
fn dashed_fill(bin: &Binary, s: &Staff, l: f64, r: f64) -> f64 {
    let half = (s.space() * 0.5).round() as i64;
    let (mut hit, mut all) = (0usize, 0usize);
    let mut x = l;
    while x <= r {
        let inked = |k: &usize| {
            let yc = s.line_y(*k, x).round() as i64;
            let h = (s.thick[*k] / 2.0).ceil() as i64 + 1;
            (x as i64 - half..=x as i64 + half).any(|xx| (yc - h..=yc + h).any(|y| bin.ink(xx, y)))
        };
        all += 1;
        hit += ((0..5).filter(inked).count() >= EXTENT_LINES) as usize;
        x += COL_STEP as f64;
    }
    hit as f64 / all.max(1) as f64
}

/// 单线谱：横线够长（不短过本页五线谱表宽的这个比例）。
const ONE_LINE_LEN: f64 = 0.35;
/// 单线谱：断成几截的轨迹，前一截的末点与后一截的首点横向、竖向差在这么多格以内的接成一道。
const ONE_LINE_JOIN: (f64, f64) = (4.0, 0.25);
/// 单线谱：沿线逐列线带里有墨的占比下限（实线连着；歌词延长的虚线一半是空）。
const ONE_LINE_FILL: f64 = 0.85;
/// 单线谱：小节线上下各伸出至少这么多格（照五线谱表的高度印；符干只伸一边），至多这么多格（再长是穿过两行之间的贯穿小节线）。
const ONE_LINE_BAR: f64 = 1.2;
const ONE_LINE_BAR_MAX: f64 = 3.0;
/// 单线谱：上下一格、两格处平行走着的线沿线有墨过这么多，是没认出来的五线谱行里的一条。
const ONE_LINE_SIBLING: f64 = 0.4;

/// **单线谱（打击乐）**：五线谱表之外一道细实横线，带两根以上上下对称穿过它的小节线。判据全是结构：
/// 逐列细游程且上下各 0.4 格内空、串成够长的一道、沿线逐列有墨（歌词延长虚线过不了）、上下一两格处没有平行的线（漏检的五线谱行）、
/// 两根以上上下各伸 `ONE_LINE_BAR`~`ONE_LINE_BAR_MAX` 格的竖笔穿过（小节线；符干只往一边伸，页框、标题下划线没有；
/// 钢琴两行之间的长渐强线也有贯穿小节线穿过，但伸得更远）。
/// 建成五线谱表：实线当第三线，上下四条按本页线距补出（`one_line`）——这种谱的小节线、谱号照五线谱表的高度印，判据照五线走。
/// 已认出的 TAB 带里不找：TAB 的弦线也是细实线、有小节线上下对称穿过，密排处上下邻弦被品位数字遮断，
/// 「上下有平行线」挡不住（GP 页一串和弦品位压满六根弦的小节，弦线收成单线谱、整行多出一个全是隐形休止的声部）。
fn single_line_staves(bin: &Binary, staves: &[Staff], tabs: &[crate::tab::TabStaff], unit: &Unit) -> Vec<Staff> {
    let (w, h) = (bin.w, bin.h);
    let space = unit.space;
    if staves.is_empty() || space <= 0.0 {
        return vec![];
    }
    let cols = w.div_ceil(COL_STEP);
    let col_of = |x: f64| ((x / COL_STEP as f64).round().max(0.0) as usize).min(cols - 1);
    let max_thick = 2.0f64.max(unit.thick * 2.0).max((space * 0.25).round()) as usize;
    let iso = 2.max((space * 0.4).round() as usize);
    let in_staff = |x: f64, y: f64| {
        staves.iter().any(|s| y > s.top(x) - space * 1.5 && y < s.bottom(x) + space * 1.5)
            || tabs.iter().any(|t| x >= t.left - t.space && x <= t.right + t.space && y > t.top(x) - t.space && y < t.bottom(x) + t.space)
    };
    // 逐列：细游程、上下各 iso 内空
    let mut hits: Vec<(usize, f64)> = Vec::new();
    for x in (0..w).step_by(COL_STEP) {
        let mut y = 0;
        while y < h {
            if bin.data[y * w + x] == 0 {
                y += 1;
                continue;
            }
            let a = y;
            while y < h && bin.data[y * w + x] != 0 {
                y += 1;
            }
            if y - a > max_thick {
                continue;
            }
            let clear = (a.saturating_sub(iso)..a.saturating_sub(1)).all(|yy| bin.data[yy * w + x] == 0) && (y + 1..(y + iso).min(h)).all(|yy| bin.data[yy * w + x] == 0);
            let c = a as f64 + (y - a - 1) as f64 / 2.0;
            if clear && !in_staff(x as f64, c) {
                hits.push((x, c));
            }
        }
    }
    // 串成轨迹：中心差不过一个线宽（至少 1.5 像素），横向空档不过两格
    let dy = unit.thick.max(1.5);
    let jump = space * 2.0;
    let mut open: Vec<Vec<(usize, f64)>> = Vec::new();
    let mut tracks: Vec<Vec<(usize, f64)>> = Vec::new();
    for p in hits {
        let mut k = 0;
        while k < open.len() {
            if (p.0 - open[k].last().unwrap().0) as f64 > jump {
                tracks.push(open.swap_remove(k));
            } else {
                k += 1;
            }
        }
        let best = open.iter_mut().filter(|o| o.last().unwrap().0 < p.0 && (o.last().unwrap().1 - p.1).abs() <= dy).min_by(|a, b| (a.last().unwrap().1 - p.1).abs().total_cmp(&(b.last().unwrap().1 - p.1).abs()));
        match best {
            Some(o) => o.push(p),
            None => open.push(vec![p]),
        }
    }
    tracks.extend(open);
    // 首尾相接、上下差不过一点的几截是同一道线：扫描件歪着走的线在台阶处、淡掉一小截处断开，只拿最长一截就丢了后半行
    tracks.retain(|t| t.len() >= 8);
    tracks.sort_by_key(|t| t[0].0);
    let mut k = 0;
    while k < tracks.len() {
        let end = *tracks[k].last().unwrap();
        let next = (0..tracks.len())
            .filter(|&j| j != k && tracks[j][0].0 > end.0)
            .filter(|&j| (tracks[j][0].0 - end.0) as f64 <= space * ONE_LINE_JOIN.0 && (tracks[j][0].1 - end.1).abs() <= dy.max(space * ONE_LINE_JOIN.1))
            .min_by_key(|&j| tracks[j][0].0);
        match next {
            Some(j) => {
                let t = std::mem::take(&mut tracks[j]);
                tracks[k].extend(t);
                tracks.remove(j);
                k -= (j < k) as usize;
            }
            None => k += 1,
        }
    }
    tracks.sort_by_key(|t| std::cmp::Reverse(t.len()));
    let staff_w = median(&staves.iter().map(|s| s.right - s.left).collect::<Vec<_>>(), 0.0);
    let min_len = (space * 8.0).max(staff_w * ONE_LINE_LEN);
    let mut out: Vec<Staff> = Vec::new();
    for pts in tracks {
        if pts.len() < 8 || ((pts[pts.len() - 1].0 - pts[0].0) as f64) < min_len * 0.6 {
            continue;
        }
        let y = median(&pts.iter().map(|p| p.1).collect::<Vec<_>>(), 0.0);
        if out.iter().any(|g| (g.ys[2] - y).abs() < space * 4.0 && (pts[0].0 as f64) <= g.right && (pts[pts.len() - 1].0 as f64) >= g.left) {
            continue;
        }
        let mut per: Vec<Vec<f64>> = vec![Vec::new(); cols];
        for p in &pts {
            per[col_of(p.0 as f64)].push(p.1 - y);
        }
        let raw: Vec<f64> = per.iter().map(|a| if a.is_empty() { f64::NAN } else { median(a, 0.0) }).collect();
        let curve = LineCurve { step: COL_STEP, d: fill_curve(&raw) };
        let y_at = |x: usize| y + curve.at(x as f64);
        let r = (unit.thick / 2.0).ceil() as i64 + 1;
        let ink_at = |x: usize, k: f64| {
            let yc = (y_at(x) + k * space).round() as i64;
            (yc - r..=yc + r).any(|yy| bin.ink(x as i64, yy))
        };
        // 左右端：从轨迹两头沿线逐列往外走，断口容一格（扫描件淡线成串点）
        let gap_max = 2.max(space.round() as usize);
        let walk = |from: usize, dir: i64| {
            let (mut end, mut gap) = (from, 0);
            let mut x = from as i64;
            while x >= 0 && (x as usize) < w {
                if ink_at(x as usize, 0.0) {
                    end = x as usize;
                    gap = 0;
                } else {
                    gap += 1;
                    if gap > gap_max {
                        break;
                    }
                }
                x += dir;
            }
            end
        };
        let (left, right) = (walk(pts[0].0, -1), walk(pts[pts.len() - 1].0, 1));
        let span = (right - left + 1) as f64;
        if ((right - left) as f64) < min_len || ((left..=right).filter(|&x| ink_at(x, 0.0)).count() as f64) < span * ONE_LINE_FILL {
            continue;
        }
        if [-2.0, -1.0, 1.0, 2.0].iter().any(|&k| (left..=right).filter(|&x| ink_at(x, k)).count() as f64 >= span * ONE_LINE_SIBLING) {
            continue;
        }
        // 上下对称穿过的竖笔（小节线）：线心上下各 ONE_LINE_BAR 格逐行有墨（容 0.2 格的断口）、又不连过 ONE_LINE_BAR_MAX 格；相邻几列算一根
        let reach = (space * ONE_LINE_BAR).round() as i64;
        let reach_max = (space * ONE_LINE_BAR_MAX).round() as i64;
        let vgap = 1.max((space * 0.2).round() as i64);
        let extent = |x: usize, yc: i64, dir: i64| {
            let (mut e, mut gap) = (0, 0);
            for k in 1..=reach_max + vgap + 1 {
                if bin.ink(x as i64, yc + dir * k) {
                    e = k;
                    gap = 0;
                } else {
                    gap += 1;
                    if gap > vgap {
                        break;
                    }
                }
            }
            e
        };
        let solid = |x: usize, y0: i64, y1: i64| {
            let mut gap = 0;
            for yy in y0..=y1 {
                if bin.ink(x as i64, yy) {
                    gap = 0;
                } else {
                    gap += 1;
                    if gap > vgap {
                        return false;
                    }
                }
            }
            true
        };
        let (mut bars, mut last) = (0, f64::NEG_INFINITY);
        for x in left..=right {
            let yc = y_at(x).round() as i64;
            if !solid(x, yc - reach, yc + reach) || extent(x, yc, -1) > reach_max || extent(x, yc, 1) > reach_max {
                continue;
            }
            if x as f64 - last > space * 0.5 {
                bars += 1;
            }
            last = x as f64;
        }
        if bars < 2 {
            continue;
        }
        let (lo, hi) = (col_of(left as f64)..=col_of(right as f64)).map(|c| curve.d[c] as f64).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
        let flat = hi - lo <= FLAT_SPREAD && ((hi + lo) / 2.0).abs() <= 1.0;
        out.push(Staff {
            ys: std::array::from_fn(|k| y + (k as f64 - 2.0) * space),
            thick: [unit.thick; 5],
            curve: if flat { None } else { Some(Arc::new(curve)) },
            left: left as f64,
            right: right as f64,
            one_line: true,
        });
    }
    out
}

/// 逐取样列找五连：相邻五段黑，各段不厚过间距的 `MAX_THICK`，四个间距彼此相差不过 `EVEN_TOL`。
/// 六线谱（吉他谱的 TAB）一列有六条等距的线，取五条也凑得成五连，这些命中由 [`find_staves`] 按认出的 TAB 带剔掉。
/// 不能在这一列就按「五连往下还接得上等距长线」剔：扫描谱里谱表上下隔一格常有加线、符杠这类长线，凑成六条的列很多，整列丢了谱表就断了。
fn column_hits(bin: &Binary, max_space: f64) -> Vec<Hit> {
    column_groups(bin, max_space, false)
        .into_iter()
        .map(|g| Hit { x: g.x, ys: std::array::from_fn(|k| g.ys[k]), space: g.space, thick: g.thick })
        .collect()
}

/// 一列上一组等距的线（五线谱五条、TAB 六七条）。
#[derive(Clone, Debug)]
pub(crate) struct Group {
    pub x: usize,
    pub ys: Vec<f64>,
    pub space: f64,
    pub thick: f64,
}

/// 一组至多几条线：七弦吉他的 TAB；再多是两行谱挨得只隔一格的巧合，不收。
pub(crate) const MAX_LINES: usize = 7;

/// 逐取样列找等距线组：先凑五连（判据同 [`column_hits`]），`extend` 时再往下接间距差不过 `EVEN_TOL` 的线，接到 [`MAX_LINES`] 为止；
/// 线组用掉的段不再参与这一列后面的凑法。
pub(crate) fn column_groups(bin: &Binary, max_space: f64, extend: bool) -> Vec<Group> {
    let mut out = Vec::new();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for x in (0..bin.w).step_by(COL_STEP) {
        runs.clear();
        let mut y = 0;
        while y < bin.h {
            if bin.data[y * bin.w + x] == 0 {
                y += 1;
                continue;
            }
            let a = y;
            while y < bin.h && bin.data[y * bin.w + x] != 0 {
                y += 1;
            }
            runs.push((a, y));
        }
        let ctr = |r: (usize, usize)| (r.0 + r.1 - 1) as f64 / 2.0;
        let mut i = 0;
        while i + 5 <= runs.len() {
            let c: Vec<f64> = runs[i..i + 5].iter().map(|&r| ctr(r)).collect();
            let gaps: Vec<f64> = c.windows(2).map(|p| p[1] - p[0]).collect();
            let (lo, hi) = gaps.iter().fold((f64::MAX, f64::MIN), |(l, h), &g| (l.min(g), h.max(g)));
            let mean = (c[4] - c[0]) / 4.0;
            let max_run = runs[i..i + 5].iter().map(|&(a, b)| b - a).max().unwrap_or(0) as f64;
            if mean >= MIN_SPACE && mean <= max_space && (hi - lo) <= mean * EVEN_TOL && max_run <= mean * MAX_THICK {
                let mut ys = c;
                let mut j = i + 5;
                while extend && j < runs.len() && ys.len() < MAX_LINES + 1 {
                    let g = ctr(runs[j]) - ys[ys.len() - 1];
                    if (g - mean).abs() > mean * EVEN_TOL || (runs[j].1 - runs[j].0) as f64 > mean * MAX_THICK || !long_line(bin, x, runs[j], mean) {
                        break;
                    }
                    ys.push(ctr(runs[j]));
                    j += 1;
                }
                let n = ys.len();
                let thick = runs[i..j].iter().map(|&(a, b)| (b - a) as f64).sum::<f64>() / n as f64;
                if n <= MAX_LINES {
                    let space = (ys[n - 1] - ys[0]) / (n - 1) as f64;
                    out.push(Group { x, ys, space, thick });
                }
                i = j; // 这几段用掉了（同一列下一行谱从下一段起）
            } else {
                i += 1;
            }
        }
    }
    out
}

/// 往下接第六条起的线要是长线：左右各 `LONG_REACH` 个线距处那一行（上下各放一像素）也有墨。
/// 谱表下一排等距的加线只有一个符头宽，接不上；TAB 弦线与谱线一样长（碰巧压着品位数字的列另一边照样有墨）。
const LONG_REACH: f64 = 2.0;

fn long_line(bin: &Binary, x: usize, run: (usize, usize), space: f64) -> bool {
    let d = (space * LONG_REACH).round() as i64;
    let ink = |xx: i64| xx >= 0 && (xx as usize) < bin.w && (run.0.saturating_sub(1)..(run.1 + 1).min(bin.h)).any(|y| bin.data[y * bin.w + xx as usize] != 0);
    ink(x as i64 - d) && ink(x as i64 + d)
}

/// 命中串成轨迹：按 x 扫，接到中心最近、相差不过半格、中断不过 `TRACK_GAP` 格的轨迹上。
fn build_tracks(mut hits: Vec<Hit>, space: f64) -> Vec<Vec<Hit>> {
    hits.sort_by(|a, b| a.x.cmp(&b.x).then(a.cy().total_cmp(&b.cy())));
    let gap = (space * TRACK_GAP).max((COL_STEP * 2) as f64);
    let mut open: Vec<Vec<Hit>> = Vec::new();
    let mut done: Vec<Vec<Hit>> = Vec::new();
    for h in hits {
        // 中断太久的轨迹收尾
        let mut k = 0;
        while k < open.len() {
            if (h.x - open[k].last().unwrap().x) as f64 > gap {
                done.push(open.swap_remove(k));
            } else {
                k += 1;
            }
        }
        let best = open
            .iter_mut()
            .filter(|t| t.last().unwrap().x < h.x && (t.last().unwrap().cy() - h.cy()).abs() <= space * TRACK_STEP)
            .min_by(|a, b| (a.last().unwrap().cy() - h.cy()).abs().total_cmp(&(b.last().unwrap().cy() - h.cy()).abs()));
        match best {
            Some(t) => t.push(h),
            None => open.push(vec![h]),
        }
    }
    done.extend(open);
    done
}

/// 一行谱的命中 → 谱表：五条线各取中位、共同偏移曲线、左右端、各线带厚。
fn make_staff(bin: &Binary, hits: &[Hit], x0: usize, x1: usize, cols: usize) -> Staff {
    let ys: [f64; 5] = std::array::from_fn(|k| median(&hits.iter().map(|h| h.ys[k]).collect::<Vec<_>>(), 0.0));
    let space = (ys[4] - ys[0]) / 4.0;
    let thick0 = median(&hits.iter().map(|h| h.thick).collect::<Vec<_>>(), 1.0);
    let mut per: Vec<Vec<f64>> = vec![Vec::new(); cols];
    for h in hits {
        let d: Vec<f64> = (0..5).map(|k| h.ys[k] - ys[k]).collect();
        per[(h.x / COL_STEP).min(cols - 1)].push(median(&d, 0.0));
    }
    let raw: Vec<f64> = per.iter().map(|a| if a.is_empty() { f64::NAN } else { median(a, 0.0) }).collect();
    let curve = LineCurve { step: COL_STEP, d: fill_curve(&raw) };
    let y_at = |k: usize, x: usize| ys[k] + curve.at(x as f64);

    // 左右端：沿曲线往外逐列验墨，断口容半格，连着一格有墨才挪端点（括号、乐器名的笔画擦到谱线那一带，不能一擦就把端点拉过去）
    let r = (thick0 / 2.0).ceil() as i64 + 1;
    // x 处五条线里有几条有墨够 `EXTENT_LINES`；`half` > 0 时每条线看左右 `half` 列的小窗（虚线）
    let present = |half: i64| {
        move |x: i64| {
            (0..5)
                .filter(|&k| {
                    let yc = y_at(k, x.max(0) as usize).round() as i64;
                    (x - half..=x + half).any(|xx| (yc - r..=yc + r).any(|y| bin.ink(xx, y)))
                })
                .count()
                >= EXTENT_LINES
        }
    };
    // **成片的阴影**（复印的黑边、装订沟）：三格宽、上下各出谱表三格的一条里过半是墨，端点走到它跟前为止——那里「五条线都在」不作数，
    // 左端被拽进黑边，系统线的窗口也跟着落进去，上下两个系统就连成一个。只看谱表里面不行：糊了的谱号、调号也填得满四个间，
    // 但它们出不了谱表多远；窗要比「方括号加系统线」两根粗竖笔宽一倍以上（一格半宽时那两笔就占过半）
    let shade_w = (space * 3.0).round().max(4.0) as i64;
    // 一列的 (行数, 墨数) 数过就记下：窗每走一步只多一列，整窗重数是同一批像素数上几十遍
    let columns: RefCell<Vec<Option<(usize, usize)>>> = RefCell::new(vec![None; bin.w + 2 * shade_w as usize + 2]);
    let column = |xx: i64| {
        let count = || {
            let (a, b) = (y_at(0, xx.max(0) as usize) - space * 3.0, y_at(4, xx.max(0) as usize) + space * 3.0);
            let ys = a.round() as i64..=b.round() as i64;
            (ys.clone().count(), ys.filter(|&y| bin.ink(xx, y)).count())
        };
        *columns.borrow_mut()[(xx + shade_w) as usize].get_or_insert_with(count)
    };
    let shaded = |x: i64| {
        // 图外算空白：图裁得紧时末端的终止线就在图边上，只数图内的几列会过半
        let (n, ink_n) = (x - shade_w / 2..=x + shade_w / 2).map(column).fold((0, 0), |s, c| (s.0 + c.0, s.1 + c.1));
        n > 0 && ink_n * 2 > n
    };
    let gap_max = 3.max((space * 0.5).round() as usize);
    let run_min = 4.max(space.round() as usize);
    let walk = |from: i64, dir: i64, ok: &dyn Fn(i64) -> bool| {
        let (mut end, mut gap, mut streak) = (from, 0, 0);
        let mut x = from;
        while x >= 0 && (x as usize) < bin.w {
            if shaded(x + dir * (shade_w / 2)) {
                break;
            }
            if ok(x) {
                gap = 0;
                streak += 1;
                if streak >= run_min {
                    end = x;
                }
            } else {
                streak = 0;
                gap += 1;
                if gap > gap_max {
                    break;
                }
            }
            x += dir;
        }
        end
    };
    // **虚线**：扫描件的谱线断成一截一截、各条线的断口错开（新编 026、f06、f07），逐列看常常只有两三条线有墨，左端停在谱号后面，
    // 系统线窗口落空。每条线看左右半格的小窗再走一遍，还不够远就放到一格窗（点状虚线）；走完往里退过整列全空、过半格宽的空白
    // （空白外是括号）、竖笔（系统线、方括号：开窗会把它的几列也算成「五条线都在」）与竖笔和谱线起点之间的空列；
    // 比逐列走得远出两格以上才用，实线的端点一像素不动。走到竖笔就停不行：谱号的竖笔也挡。
    let strict = present(0);
    let near = present(1);
    let dashed = present(1.max((space * 0.5).round() as i64));
    let dotted = present(1.max(space.round() as i64));
    // 竖笔：四个间的中点有三个以上有墨
    let vertical = |x: i64| (0..4).filter(|&k| bin.ink(x, ((y_at(k, x.max(0) as usize) + y_at(k + 1, x.max(0) as usize)) / 2.0).round() as i64)).count() >= 3;
    let blank = |x: i64| {
        (0..5).all(|k| {
            let yc = y_at(k, x.max(0) as usize).round() as i64;
            (yc - r..=yc + r).all(|y| !bin.ink(x, y))
        })
    };
    let walk_end = |from: i64, dir: i64| -> i64 {
        let a = walk(from, dir, &strict);
        let back = |mut b: i64| {
            let mut run = 0;
            let mut x = a;
            while (b - x) * dir > 0 {
                run = if blank(x) { run + 1 } else { 0 };
                if run as f64 > space * 0.5 {
                    b = x - dir * run;
                    break;
                }
                x += dir;
            }
            while (b - a) * dir > 0 && (vertical(b) || !near(b)) {
                b -= dir;
            }
            b
        };
        let b = back(walk(from, dir, &dashed));
        if std::env::var("OMR_STAFF_DEBUG").is_ok() {
            eprintln!("端点 y{:.0} 方向 {dir}：逐列 {a}，半格窗 {} → 退后 {b}；竖笔 {:?}", ys[0], walk(from, dir, &dashed), (a - 3..=a + 3).map(&vertical).collect::<Vec<_>>());
        }
        if ((b - a) * dir) as f64 > space * 2.0 {
            return b;
        }
        let c = back(walk(from, dir, &dotted));
        if ((c - a) * dir) as f64 > space * 2.0 {
            c
        } else {
            a
        }
    };
    // 从轨迹端点往里退一段再起步：连着 `run_min` 列有墨才挪端点，从端点本身起步的话最后几列（取样步长以内）挪不过去
    let left = walk_end((x0 + run_min).min(x1) as i64, -1).max(0) as usize;
    let right = walk_end(x1.saturating_sub(run_min).max(x0) as i64, 1).max(0) as usize;
    let (lo, hi) = (left / COL_STEP..=right / COL_STEP).filter_map(|c| curve.d.get(c)).fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v as f64), h.max(v as f64)));
    let flat = hi - lo <= FLAT_SPREAD && ((hi + lo) / 2.0).abs() <= 1.0;

    // 各线带厚：沿线取样，量线心所在纵向墨段的长度（不厚过两倍粗估线宽的才算，压着符头、符杠的列不算）
    let thick: [f64; 5] = std::array::from_fn(|k| {
        let mut v = Vec::new();
        let mut x = left;
        while x <= right {
            let yc = y_at(k, x).round() as i64;
            if let Some(y) = (yc - r..=yc + r).find(|&y| bin.ink(x as i64, y)) {
                let (mut a, mut b) = (y, y);
                while bin.ink(x as i64, a - 1) {
                    a -= 1;
                }
                while bin.ink(x as i64, b + 1) {
                    b += 1;
                }
                let len = (b - a + 1) as f64;
                if len <= thick0 * 2.0 {
                    v.push(len);
                }
            }
            x += COL_STEP * 2;
        }
        median(&v, thick0.round().max(1.0))
    });
    Staff { ys, thick, curve: if flat { None } else { Some(Arc::new(curve)) }, left: left as f64, right: right as f64, one_line: false }
}

/// 逐取样列的偏移（量不到是 NaN）补成整页一条：量到的列之间线性插值，两头按整段斜率（两两连线斜率的中位数）外推，
/// 再滑动中位数压掉单列的跳变。
pub(crate) fn fill_curve(raw: &[f64]) -> Vec<f32> {
    let known: Vec<usize> = (0..raw.len()).filter(|&i| !raw[i].is_nan()).collect();
    if known.is_empty() {
        return vec![0.0; raw.len()];
    }
    let every = (known.len() / 60).max(1);
    let pick: Vec<usize> = known.iter().copied().step_by(every).collect();
    let mut slopes = Vec::new();
    for a in 0..pick.len() {
        for b in a + 1..pick.len() {
            slopes.push((raw[pick[b]] - raw[pick[a]]) / (pick[b] - pick[a]) as f64);
        }
    }
    let slope = median(&slopes, 0.0);
    let (first, last) = (known[0], known[known.len() - 1]);
    let mut filled = vec![0.0; raw.len()];
    let mut prev = first;
    for c in 0..raw.len() {
        filled[c] = if c < first {
            raw[first] + slope * (c as f64 - first as f64)
        } else if c > last {
            raw[last] + slope * (c as f64 - last as f64)
        } else if !raw[c].is_nan() {
            prev = c;
            raw[c]
        } else {
            let next = (c + 1..raw.len()).find(|&n| !raw[n].is_nan()).unwrap_or(last);
            raw[prev] + (raw[next] - raw[prev]) * (c - prev) as f64 / (next - prev) as f64
        };
    }
    let half = SMOOTH / 2;
    (0..raw.len())
        .map(|c| {
            let a: Vec<f64> = (c.saturating_sub(half)..(c + half + 1).min(raw.len())).map(|k| filled[k]).collect();
            median(&a, 0.0) as f32
        })
        .collect()
}

/// 横段成谱表（[`staves_from_hsegs`]）：候选线要长过全页最长横段的这个比例；或左端与长线左端对齐、长过 `SHORT_STAFF` 个谱表高（末行短谱表）。
const HSEG_LONG: f64 = 0.35;
const SHORT_STAFF: f64 = 3.0;
/// 线距相对「谱表高的估计」的上下限（防吉他和弦图的品格线凑成谱表）。
const HSEG_GAP: (f64, f64) = (0.1, 0.4);
/// 往下推第 n 条线时的容差（相对线距）；五条按平均间距等距的兜底容差。
const HSEG_TOL: f64 = 0.2;
/// 五条的公共横跨至少是最短那条的这么多、且不短于这么多个谱表高。
const HSEG_SPAN: (f64, f64) = (0.8, 4.0);

/// **横段成谱表**（精确几何的横段：矢量页的谱线对象；判据照「左端对齐、等距、连着五条」）：
/// 拿每条候选当顶线、试后面几条当第二线定出线距，再按「已找到那几条的平均间距」往下推（误差不累积），推不出时按紧挨的五条平均间距等距兜底。
/// `height`：谱表高的估计（音乐字号；没有就按页宽估），只用来卡线距上下限。回各谱表与所用横段的下标。
///
/// 五条往下还接得上等距线的是六线谱（吉他谱 TAB），整组（六到七条）另回，不当谱表：回（谱表，TAB 各组所用横段的下标）。
///
/// 同一条线断成几段的（按小节分段画、在粗小节线或反复记号处断开；TAB 的弦线在每个品位数字处断开）先串成一条（[`chain`]），
/// 各组按线回横段下标（外层一条线、内层那条线串起的各段）。
pub fn staves_from_hsegs(hs: &[dolce_omr_core::sheet::prims::HSeg], height: f64) -> (Vec<(Staff, LineSegs)>, Vec<LineSegs>) {
    let chains = chain(hs, height);
    let lines: Vec<dolce_omr_core::sheet::prims::HSeg> = chains
        .iter()
        .map(|c| {
            let mut h = hs[c[0]];
            h.x0 = c.iter().map(|&i| hs[i].x0).fold(f64::MAX, f64::min);
            h.x1 = c.iter().map(|&i| hs[i].x1).fold(f64::MIN, f64::max);
            h
        })
        .collect();
    if std::env::var("OMR_CHAIN_DEBUG").is_ok() {
        for c in chains.iter().filter(|c| c.len() > 1) {
            eprintln!("串 y{:.1} {:?}", hs[c[0]].y, c.iter().map(|&i| format!("{:.0}-{:.0}w{:.2}", hs[i].x0, hs[i].x1, hs[i].w)).collect::<Vec<_>>());
        }
    }
    let (staves, tabs) = staves_from_lines(&lines, height);
    let back = |l: Vec<usize>| -> Vec<Vec<usize>> { l.into_iter().map(|k| chains[k].clone()).collect() };
    (staves.into_iter().map(|(s, l)| (s, back(l))).collect(), tabs.into_iter().map(back).collect())
}

/// 往下接的第六、七条线横向至少盖住前五条公共跨度的这么多（TAB 弦线与谱线等长）。
const TAB_COVER: f64 = 0.8;

/// 一组线：外层一条线、内层那条线由哪几段横段串成。
pub type LineSegs = Vec<Vec<usize>>;
/// [`staves_from_lines`] 的回：（谱表与五条线的下标，TAB 各组线的下标）。
type LinesFound = (Vec<(Staff, Vec<usize>)>, Vec<Vec<usize>>);

/// 串成一条线：同高（差不过线宽的一半）、线宽相近（差不过较粗的一半）、横向缝隙不过 `CHAIN_GAP` 个谱表高；
/// 串起来的线上有墨的长度要占它横跨的 `CHAIN_COVER` 以上（一排加线隔着音符排开，缝多墨少，不串）。
const CHAIN_GAP: f64 = 0.5;
const CHAIN_COVER: f64 = 0.6;

fn chain(hs: &[dolce_omr_core::sheet::prims::HSeg], height: f64) -> Vec<Vec<usize>> {
    let mut idx: Vec<usize> = (0..hs.len()).collect();
    idx.sort_by(|&a, &b| hs[a].y.total_cmp(&hs[b].y).then(hs[a].x0.total_cmp(&hs[b].x0)));
    let mut out: Vec<Vec<usize>> = Vec::new();
    for i in idx {
        let h = &hs[i];
        let tol = (h.w / 2.0).max(0.5);
        let hit = out.iter_mut().rev().take_while(|c| h.y - hs[c[0]].y <= tol).find(|c| {
            let last = &hs[*c.last().unwrap()];
            let x1 = c.iter().map(|&k| hs[k].x1).fold(f64::MIN, f64::max);
            (last.y - h.y).abs() <= tol && (last.w - h.w).abs() <= 0.5 * last.w.max(h.w) && h.x0 - x1 <= height * CHAIN_GAP
        });
        match hit {
            Some(c) => c.push(i),
            None => out.push(vec![i]),
        }
    }
    // 墨太稀的串拆回单段
    let mut res = Vec::new();
    for c in out {
        let span = c.iter().map(|&k| hs[k].x1).fold(f64::MIN, f64::max) - c.iter().map(|&k| hs[k].x0).fold(f64::MAX, f64::min);
        let ink: f64 = c.iter().map(|&k| hs[k].len()).sum();
        if c.len() > 1 && ink < span * CHAIN_COVER {
            res.extend(c.into_iter().map(|k| vec![k]));
        } else {
            res.push(c);
        }
    }
    res
}

/// [`staves_from_hsegs`] 的本体：`hs` 是已串好的线。
fn staves_from_lines(hs: &[dolce_omr_core::sheet::prims::HSeg], height: f64) -> LinesFound {
    let max_len = hs.iter().map(|h| h.len()).fold(0.0, f64::max);
    if max_len <= 0.0 {
        return (vec![], vec![]);
    }
    let mut tabs: Vec<Vec<usize>> = Vec::new();
    let long_lefts: Vec<f64> = hs.iter().filter(|h| h.len() >= max_len * 0.9).map(|h| h.x0).collect();
    let long_left = median(&long_lefts, 0.0);
    let mut cands: Vec<usize> = (0..hs.len()).filter(|&i| hs[i].len() >= max_len * HSEG_LONG || (hs[i].len() >= height * SHORT_STAFF && (hs[i].x0 - long_left).abs() <= height * 0.25)).collect();
    cands.sort_by(|&a, &b| hs[a].y.total_cmp(&hs[b].y));
    let mut used = vec![false; hs.len()];
    let mut out = Vec::new();
    let span_ok = |five: &[usize], d: f64| {
        let left = five.iter().map(|&i| hs[i].x0).fold(f64::MIN, f64::max);
        let right = five.iter().map(|&i| hs[i].x1).fold(f64::MAX, f64::min);
        let shortest = five.iter().map(|&i| hs[i].len()).fold(f64::MAX, f64::min);
        right - left >= shortest * HSEG_SPAN.0 && right - left >= d * 4.0 * HSEG_SPAN.1
    };
    for (ci, &i) in cands.iter().enumerate() {
        if used[i] {
            continue;
        }
        let mut picked: Option<Vec<usize>> = None;
        for &k in cands.iter().skip(ci + 1).take(3) {
            if used[k] || picked.is_some() {
                continue;
            }
            let d = hs[k].y - hs[i].y;
            if d < height * HSEG_GAP.0 {
                continue;
            }
            if d > height * HSEG_GAP.1 {
                break;
            }
            let mut five = vec![i, k];
            let mut dd = d;
            for n in 2..=4 {
                let want = hs[i].y + dd * n as f64;
                let best = cands.iter().copied().filter(|&c| !used[c] && !five.contains(&c)).map(|c| (c, (hs[c].y - want).abs())).filter(|&(_, e)| e < dd * HSEG_TOL).min_by(|a, b| a.1.total_cmp(&b.1));
                let Some((c, _)) = best else { break };
                five.push(c);
                dd = (hs[c].y - hs[i].y) / n as f64;
            }
            if five.len() == 5 && span_ok(&five, d) {
                picked = Some(five);
            }
        }
        if picked.is_none() && ci + 4 < cands.len() {
            let five: Vec<usize> = cands[ci..ci + 5].to_vec();
            if !five.iter().any(|&c| used[c]) {
                let ds: Vec<f64> = (1..5).map(|k| hs[five[k]].y - hs[five[k - 1]].y).collect();
                let avg = ds.iter().sum::<f64>() / 4.0;
                if avg >= height * HSEG_GAP.0 && avg <= height * HSEG_GAP.1 && ds.iter().all(|d| (d - avg).abs() <= avg * HSEG_TOL) && span_ok(&five, avg) {
                    picked = Some(five);
                }
            }
        }
        let Some(mut five) = picked else { continue };
        five.sort_by(|&a, &b| hs[a].y.total_cmp(&hs[b].y));
        // 往下接等距线：接得上的是 TAB。弦线与五条一样长（横向盖住五条公共跨度的 `TAB_COVER`）；
        // 谱表下一串加线隔得也等距、串起来也不短，但盖不住整行
        let dd = (hs[five[4]].y - hs[five[0]].y) / 4.0;
        let (l5, r5) = (five.iter().map(|&c| hs[c].x0).fold(f64::MIN, f64::max), five.iter().map(|&c| hs[c].x1).fold(f64::MAX, f64::min));
        let mut group = five.clone();
        while group.len() < MAX_LINES {
            let want = hs[*group.last().unwrap()].y + dd;
            let next = cands.iter().copied().filter(|&c| !used[c] && !group.contains(&c) && hs[c].x1.min(r5) - hs[c].x0.max(l5) >= (r5 - l5) * TAB_COVER).map(|c| (c, (hs[c].y - want).abs())).filter(|&(_, e)| e < dd * HSEG_TOL).min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((c, _)) = next else { break };
            group.push(c);
        }
        if group.len() > 5 {
            for &c in &group {
                used[c] = true;
            }
            tabs.push(group);
            continue;
        }
        for &c in &five {
            used[c] = true;
        }
        let left = five.iter().map(|&c| hs[c].x0).fold(f64::MAX, f64::min);
        let right = five.iter().map(|&c| hs[c].x1).fold(f64::MIN, f64::max);
        let ys = [0, 1, 2, 3, 4].map(|n| hs[five[n]].y);
        let thick = [0, 1, 2, 3, 4].map(|n| hs[five[n]].w.max(1.0));
        out.push((Staff { ys, thick, curve: None, left, right, one_line: false }, five.clone()));
    }
    out.sort_by(|a, b| a.0.ys[0].total_cmp(&b.0.ys[0]));
    (out, tabs)
}

/// 左端该对齐的谱行：个别行左段的谱线印得淡、断成碎点，逐列验墨（五条里要四条）走不过去，左端停在半路。
/// 同页谱行的左端是对齐排的（首行缩进除外）：左端比本页常见左端靠右一格半以上的，按放宽的验墨（五条里有两条、
/// 两格一窗里四分之一的列）往左走，走得到常见左端就挪过去；一路没有线墨的（真缩进）不动。
pub fn align_lefts(bin: &Binary, staves: &mut [Staff]) {
    if staves.len() < 3 {
        return;
    }
    let lefts: Vec<f64> = staves.iter().map(|s| s.left).collect();
    let target = median(&lefts, 0.0);
    for s in staves.iter_mut().filter(|s| !s.one_line) {
        let sp = s.space();
        if s.left - target <= sp * 1.5 {
            continue;
        }
        let r = (s.thick.iter().cloned().fold(0.0, f64::max) / 2.0).ceil() as i64 + 1;
        let lines_at = |x: i64| {
            (0..5)
                .filter(|&k| {
                    let yc = s.line_y(k, x as f64).round() as i64;
                    (yc - r..=yc + r).any(|y| bin.ink(x, y))
                })
                .count()
        };
        let win = (sp * 2.0).round() as i64;
        let mut x = s.left.round() as i64;
        let goal = target.round() as i64;
        while x > goal {
            let a = (x - win).max(goal);
            let hit = (a..x).filter(|&c| lines_at(c) >= 2).count();
            if (hit as f64) < (x - a) as f64 * 0.25 {
                break;
            }
            x = a;
        }
        if x == goal {
            s.left = target;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 画一页：两行谱（线距 12、线宽 2），第二行整体右斜 4 像素，外加几个符头大小的黑块。
    fn page() -> Binary {
        let (w, h) = (600, 300);
        let mut b = Binary::new(w, h);
        let mut put = |x: usize, y: usize| b.data[y * w + x] = 1;
        for (top, tilt) in [(40.0, 0.0), (160.0, 4.0)] {
            for k in 0..5 {
                for x in 50..560 {
                    let y = top + k as f64 * 12.0 + tilt * (x as f64 - 50.0) / 510.0;
                    put(x, y as usize);
                    put(x, y as usize + 1);
                }
            }
        }
        for (cx, cy) in [(200, 46), (320, 70), (400, 180)] {
            for y in cy - 5..cy + 5 {
                for x in cx - 7..cx + 7 {
                    put(x, y);
                }
            }
        }
        b
    }

    #[test]
    fn finds_two_staves() {
        let (unit, staves) = find_staves(&page()).expect("找得到");
        assert_eq!(staves.len(), 2);
        assert!((unit.space - 12.0).abs() < 0.6, "{unit:?}");
        let s = &staves[1];
        assert!((s.top(60.0) - 160.5).abs() < 1.5, "{}", s.top(60.0));
        assert!((s.top(540.0) - 164.0).abs() < 1.5, "{}", s.top(540.0));
        assert!(s.left <= 54.0 && s.right >= 555.0, "{} {}", s.left, s.right);
        assert!((staves[0].pos(300.0, staves[0].top(300.0) + 18.0) - 3.0).abs() < 0.2);
    }

    /// 谱表（线距 10）下接六线 TAB（线距 15，弦线在品位数字处断开、谱线在反复记号处断开）：一行谱表、一组六线。
    #[test]
    fn hsegs_staff_with_tab() {
        use dolce_omr_core::sheet::prims::HSeg;
        let seg = |x0: f64, x1: f64, y: f64| HSeg { x0, x1, y, w: 1.0, obj: 0 };
        let mut hs = Vec::new();
        for k in 0..5 {
            let y = 100.0 + 10.0 * k as f64;
            hs.push(seg(50.0, 400.0, y));
            hs.push(seg(406.0, 900.0, y));
        }
        for k in 0..6 {
            let y = 200.0 + 15.0 * k as f64;
            let mut x = 50.0;
            for gap in [180.0, 330.0, 600.0] {
                hs.push(seg(x, gap, y));
                x = gap + 12.0;
            }
            hs.push(seg(x, 900.0, y));
        }
        let (staves, tabs) = staves_from_hsegs(&hs, 45.0);
        assert_eq!(staves.len(), 1);
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].len(), 6);
        assert!(tabs[0].iter().all(|l| l.len() == 4));
        assert!(staves[0].0.left <= 50.0 && staves[0].0.right >= 900.0);
    }
}
