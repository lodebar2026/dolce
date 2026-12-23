//! 线性符号：弧（圆滑线 / 延音线）。数字行上方的细墨逐列追踪成笔画（`omr-core::sheet::curves`，与五线谱同一层），
//! 朝上拱、两端落在音上的是弧；两端的音相邻且同音高的是延音线，其余是圆滑线。
use crate::frame::RowFrame;
use crate::notes::RowNotes;
use crate::frame::digit_cell;
use dolce_omr_core::image::Rect;
use crate::prep::Ink;
use crate::result::Tuplet;
use dolce_omr_core::ocr::cache::CachedOcr;
use dolce_omr_core::sheet::curves::{join_all, trace, JoinTol, Stroke};

/// 细墨：纵向墨段不厚过这么多（相对字号）。
const THIN: f64 = 0.22;
/// 弧最窄、拱最矮（相对字号）。
const MIN_W: f64 = 0.7;
const MIN_ARCH: f64 = 0.08;

/// 跨行圆滑线的两半：一条弧跨过换行时画成两半——上一行行末一段拖到右界（开口），下一行行首一段从首音左缘之前起笔（收口）。
#[derive(Clone, Copy, Debug, Default)]
pub struct Halves {
    /// 开口弧起在这个音上
    pub open: Option<usize>,
    /// 收口弧收在这个音上
    pub head: Option<usize>,
    /// 行首一截平的细笔画（拱不起来、只往右平着或往下落），也收在首音上：单看分不出是不是弧，上一行有开口半弧时才当收口
    pub weak_head: Option<usize>,
}

/// 单声部按行序配对。合唱谱按声部传入行号，见 `pair_chain`。
pub fn pair_halves(notes: &mut [RowNotes], halves: &[Halves]) {
    pair_chain(notes, halves, &(0..halves.len()).collect::<Vec<_>>());
}

/// 行尾有开口、同声部下一行有收口才接。只有末音接首音才是时间相邻。
pub(crate) fn pair_chain(notes: &mut [RowNotes], halves: &[Halves], chain: &[usize]) {
    for rows in chain.windows(2) {
        let (i, j) = (rows[0], rows[1]);
        let (Some(a), Some(b)) = (halves[i].open, halves[j].head.or(halves[j].weak_head)) else { continue };
        let (from, to) = (&notes[i].nums[a], &notes[j].nums[b]);
        if from.digit == 0 || to.digit == 0 {
            continue;
        }
        if a + 1 == notes[i].nums.len() && b == 0 && from.digit != crate::result::RHYTHM_DIGIT
            && from.digit == to.digit && from.octave == to.octave && from.accidental == to.accidental
        {
            notes[i].nums[a].tie_start = true;
            notes[j].nums[b].tie_stop = true;
        } else {
            notes[i].nums[a].slur_start += 1;
            notes[j].nums[b].slur_stop += 1;
        }
    }
}

/// 一行谱上方的弧，记到两端的音上。`y_min`：上方带的顶（上一行的歌词底）。回这一行的跨行半弧，留给 [`pair_halves`] 配对。
pub fn arcs(ink: &Ink, row: &RowFrame, rn: &mut RowNotes, y_min: f64, ocr: &CachedOcr) -> Halves {
    let h = row.h();
    let w = ink.w();
    let wf = w as f64;
    let top_min = row.top_at(0.0).min(row.top_at(wf));
    let top_max = row.top_at(0.0).max(row.top_at(wf));
    let ya = y_min.max(top_min - h * 1.5).max(0.0) as i64;
    let yb = (top_max + h * 0.25).ceil() as i64;
    let mut halves = Halves::default();
    if yb <= ya + 2 + (h * 0.25) as i64 || rn.nums.len() < 2 {
        return halves;
    }
    // 行的右界：末条小节线或末音右缘
    let row_right = rn.barline_xs.iter().copied().chain(rn.nums.iter().map(|n| n.bbox.right())).fold(f64::MIN, f64::max);
    let first_left = rn.nums[0].bbox.x;
    let thin = (THIN * h).round().max(2.0) as i64;
    // 数字之间的列放到数字顶下 0.25 字号：低平的弧两端落到与数字顶齐平（四声部圣哉三一歌「(1̇ 5)」）
    let gap = (h * 0.25).round() as i64;
    let in_num = |x: i64| rn.nums.iter().any(|n| x as f64 >= n.bbox.x - 2.0 && (x as f64) < n.bbox.right() + 2.0) || rn.barline_xs.iter().any(|&b| (b - x as f64).abs() <= h * 0.2);
    // 细墨掩膜（带顶 ya 起）追出的笔画
    let traced = |ya: i64| -> Vec<Stroke> {
        let hh = (yb - ya) as usize;
        // 细墨掩膜：数字顶以上、纵向墨段不厚的墨
        let mut mask = vec![0u8; w * hh];
        for x in 0..w as i64 {
            let lim = (row.top_at(x as f64) - 1.0).floor() as i64 + if x as f64 > first_left && (x as f64) < row_right && !in_num(x) { gap } else { 0 };
            let mut y = ya;
            while y < lim.min(yb) {
                if !ink.at(x, y) {
                    y += 1;
                    continue;
                }
                let a = y;
                while ink.at(x, y) {
                    y += 1;
                }
                // 墨段从上面的带外伸进来的（上一行的字）也按整段长算
                let mut top = a;
                while a == ya && ink.at(x, top - 1) && a - top <= thin {
                    top -= 1;
                }
                if y - top <= thin && y <= lim + 1 {
                    for yy in a..y.min(yb) {
                        mask[(yy - ya) as usize * w + x as usize] = 1;
                    }
                }
            }
        }
        // 已认作八度点的独立小块不是弧的一截：弧端落在高音点旁边时，点被接进笔画成了回折，整道弧被丢（迦南 1790「(6 1̇)」）
        for c in ink.comps().iter().filter(|c| rn.nums.iter().any(|n| n.oct_dots.iter().any(|o| o.0 == c.id))) {
            for y in (c.rect.y as i64).max(ya)..(c.rect.bottom().ceil() as i64).min(yb) {
                for x in (c.rect.x as i64).max(0)..(c.rect.right().ceil() as i64).min(w as i64) {
                    if ink.owns(c, x, y) {
                        mask[(y - ya) as usize * w + x as usize] = 0;
                    }
                }
            }
        }
        let raw = trace(&mask, w, hh, (h * 0.15).max(3.0) as usize);
        let tol = JoinTol { max_gap: (h * 0.45) as i64, dy: h * 0.12, dy_per_gap: 0.35, span: (h * 0.3).max(3.0) as usize };
        join_all(raw, tol, &|_, _| true)
    };
    let strokes: Vec<Stroke> = traced(ya);
    // 外弧罩着内弧（泥土音乐 107「(6̣ (1 1 -))」：长弧 6̣→第二个 1，底下小弧 1→1 同一个落脚音）：外弧要让开内弧、拱得更高，
    // 弧顶出了上面的带（数字顶上一个半字号），只追到一截脚。带顶再抬半个字号另追一遍，下面只收罩着已认出的内弧的
    let ya2 = y_min.max(top_min - h * 2.0).max(0.0) as i64;
    let lifted: Vec<Stroke> = if ya2 < ya { traced(ya2) } else { Vec::new() };
    arc_dots(ink, row, rn, &strokes, ya);
    // 候选弧：(左端音, 右端音, 宽, 弧顶中点) 与对应的笔画下标
    let mut found: Vec<(usize, usize, f64, (f64, f64))> = Vec::new();
    let mut found_strokes: Vec<Vec<usize>> = Vec::new();
    let mut flats: Vec<(usize, usize, f64, (f64, f64))> = Vec::new();
    let mut flats_strokes: Vec<Vec<usize>> = Vec::new();
    let dbg = std::env::var("OMR_ARC_DEBUG").is_ok();
    for (si, s) in strokes.iter().enumerate() {
        if dbg && s.width() >= h * 0.3 {
            let sh = s.shape();
            let (arch, up) = sh.arch();
            eprintln!("  笔 x{:.0}-{:.0} y{:.0}/{:.0} 宽{:.0} 拱{arch:.1} 上{up} 回{:.1} 粗{:.1} 峰{:.2}", sh.a.0, sh.b.0, sh.a.1 + ya as f64, sh.b.1 + ya as f64, s.width(), sh.back(), sh.thick, sh.peak);
        }
        let sh = s.shape();
        // 跨行的半弧：细、两端都离数字顶不远、从音那头往外拱起（最高处比落音那头高 0.1 字号以上）。
        // 开口弧右端顶到行右界（行内正常收尾的弧离右界还差一个音）；收口弧左端起在首音左缘之前（行内起弧的从首音质心附近起笔）
        if s.width() >= h * 0.5 && sh.thick <= h * 0.2 && sh.back() <= h * 0.15 {
            let (ax, ay) = (sh.a.0, sh.a.1 + ya as f64);
            let (bx, by) = (sh.b.0, sh.b.1 + ya as f64);
            let top = s.top() as f64 + ya as f64;
            let near = |x: f64| rn.nums.iter().enumerate().map(|(i, n)| (i, (n.bbox.cx() - x).abs())).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|p| p.1 <= h * 0.9).map(|p| p.0);
            if halves.open.is_none() && bx >= row_right - h * 0.3 && row.top_at(ax) - ay <= h && top <= ay - h * 0.1 && near(bx).is_none_or(|j| Some(j) == near(ax) || rn.nums[j].bbox.right() < ax) {
                if let Some(i) = near(ax) {
                    halves.open = Some(i);
                    continue;
                }
            }
            // 收在首音自己头上的短半弧（「(5,_ | 5,-)」行首那半截只从首音左缘外起笔、落在首音头顶）：左端也就近到首音
            let on_first = near(ax) == Some(0) && near(bx) == Some(0);
            if halves.head.is_none() && ax <= first_left && row.top_at(bx) - by <= h && top <= by - h * 0.1 && (on_first || near(ax).is_none_or(|i| i == 0 && rn.nums[0].bbox.x > bx)) {
                if let Some(j) = near(bx) {
                    halves.head = Some(j);
                    continue;
                }
            }
            // 跨行弧的尾巴在行首常只剩平平一截（迦南 2038「(6- | 6--)」行首那段只往右低 4px）
            if halves.weak_head.is_none() && ax <= first_left && row.top_at(bx) - by <= h && ay <= by + 1.0 && sh.slope().abs() <= 0.2 && on_first {
                halves.weak_head = Some(0);
            }
        }
        if s.width() < h * MIN_W {
            continue;
        }
        let (arch, up) = sh.arch();
        // M 形：两道相邻的小弧在中间那个音上接成一笔，整笔中间凹下去（嵌在一道大弧底下的「((2 (3) 3))」）——在中间的音处劈成两道
        if !up && arch >= h * MIN_ARCH && sh.thick <= h * 0.2 {
            let (ax, bx) = (sh.a.0, sh.b.0);
            let (ay, by) = (sh.a.1 + ya as f64, sh.b.1 + ya as f64);
            if row.top_at(ax) - ay <= h * 1.0 && row.top_at(bx) - by <= h * 1.0 {
                let near = |x: f64| rn.nums.iter().enumerate().map(|(i, n)| (i, (n.bbox.cx() - x).abs())).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|p| p.1 <= h * 0.9).map(|p| p.0);
                let mid = rn.nums.iter().enumerate().filter(|(_, n)| n.bbox.cx() > ax + h * 0.3 && n.bbox.cx() < bx - h * 0.3).min_by(|a, b| (a.1.bbox.cx() - (ax + bx) / 2.0).abs().total_cmp(&(b.1.bbox.cx() - (ax + bx) / 2.0).abs())).map(|p| p.0);
                if let (Some(i), Some(m), Some(j)) = (near(ax), mid, near(bx)) {
                    if i < m && m < j && j - i == 2 {
                        for (p, q) in [(i, m), (m, j)] {
                            if !found.iter().any(|f| f.0 == p && f.1 == q) {
                                found.push((p, q, 0.0, ((ax + bx) / 2.0, ay.min(by))));
                                found_strokes.push(vec![si]);
                            }
                        }
                    }
                }
            }
            continue;
        }
        // 弧尾粘着小号波音（记号段已认出、挂在端上的音上，1771「(3 2̃)」）：波音的锯齿把回折量撑大，不看回折
        let orn_end = [sh.a.0, sh.b.0].iter().any(|&x| rn.nums.iter().any(|n| n.ornament.is_some() && (n.bbox.cx() - x).abs() <= h * 0.9));
        // 罩着三个以上同音的长延音弧印得平（青年诗歌 206「(1' | 1'--- | 1'--)」宽 12 字号、只拱 0.16 字号）：两端的下钩追不进笔画，
        // 只剩平顶一截、端头略垂，拱高按宽算不够、背面也鼓出同样多。平、细、两端都落在音头上方一个字号内、罩着的音全是同一音高的，收成一道弧
        if sh.thick <= h * 0.2 && s.width() >= h * 3.0 && sh.slope().abs() <= 0.05 && sh.up.max(sh.down) <= h * 0.4 && sh.up >= h * MIN_ARCH {
            let (ax, ay) = (sh.a.0, sh.a.1 + ya as f64);
            let (bx, by) = (sh.b.0, sh.b.1 + ya as f64);
            let near = |x: f64| rn.nums.iter().enumerate().map(|(i, n)| (i, (n.bbox.cx() - x).abs())).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|p| p.1 <= h * 0.9).map(|p| p.0);
            let lim = h * if near(ax).is_some_and(|k| rn.nums[k].octave > 0) { 1.5 } else { 1.0 };
            if let (Some(i), Some(j)) = (near(ax), near(bx)) {
                let same = j >= i + 2 && rn.nums[i..=j].iter().all(|n| n.digit != 0 && n.digit == rn.nums[i].digit && n.octave == rn.nums[i].octave);
                let close = (0.0..=lim).contains(&(row.top_at(ax) - ay)) && (0.0..=lim).contains(&(row.top_at(bx) - by));
                // 中间哪个音头顶成谷（两边都比它高出 0.15 字号）的是首尾相接的几道延音线接成了一笔（主祢真伟大「(5__ | (5---) | 5)」），不收
                let (x0, x1) = (s.x0, s.x1());
                let r = (h * 0.3).round() as i64;
                let peak = |a: i64, b: i64| (a..=b).map(|x| s.mid(x)).fold(f64::MAX, f64::min);
                let valley = same
                    && (i + 1..j).any(|k| {
                        let xm = rn.nums[k].bbox.cx().round() as i64;
                        xm - r > x0 && xm + r < x1 && {
                            let low = (xm - r..=xm + r).map(|x| s.mid(x)).fold(f64::MIN, f64::max);
                            low - peak(x0, xm - r).max(peak(xm + r, x1)) >= h * 0.15
                        }
                    });
                if same && close && !valley && !found.iter().any(|f| f.0 == i && f.1 == j) {
                    found.push((i, j, s.width(), ((ax + bx) / 2.0, ay.min(by) - sh.up)));
                    found_strokes.push(vec![si]);
                    continue;
                }
            }
        }
        if !up || arch < h * MIN_ARCH || arch < s.width() * 0.025 || arch > h * 1.3 || (sh.back() > arch * 0.35 && !orn_end) || sh.thick > h * 0.2 || sh.peak < 0.12 || sh.peak > 0.88 {
            // 平直的方括号式连音括线「┌3┐」（青年诗歌 21 箭之歌）：拱不够、不是弧，只留作多连音候选——顶上读得出罩着的音数才算
            if arch < h * MIN_ARCH && s.width() >= h * 1.2 && sh.thick <= h * 0.2 && sh.slope().abs() <= 0.15 {
                let (ax, ay) = (sh.a.0, sh.a.1 + ya as f64);
                let (bx, by) = (sh.b.0, sh.b.1 + ya as f64);
                let near = |x: f64| rn.nums.iter().enumerate().map(|(i, n)| (i, (n.bbox.cx() - x).abs())).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|p| p.1 <= h * 0.9).map(|p| p.0);
                let top = ay.min(by) - if up { arch } else { 0.0 };
                if row.top_at(ax) - ay <= h * 1.5 && row.top_at(bx) - by <= h * 1.5 {
                    if let (Some(i), Some(j)) = (near(ax), near(bx)) {
                        if j >= i + 2 {
                            flats.push((i, j, s.width(), ((ax + bx) / 2.0, top)));
                            flats_strokes.push(vec![si]);
                        }
                    }
                }
            }
            continue;
        }
        // 两端离数字顶不远（端上的音头顶有高音点的，弧架在点上方，再让出半个字号：爱主颂 95「(2̇ 3̇)」）
        let (ax, ay) = (sh.a.0, sh.a.1 + ya as f64);
        let (bx, by) = (sh.b.0, sh.b.1 + ya as f64);
        let near = |x: f64| rn.nums.iter().enumerate().map(|(i, n)| (i, (n.bbox.cx() - x).abs())).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|p| p.1 <= h * 0.9).map(|p| p.0);
        // 端上的音头顶有高音点、波音的，弧架在它们上方，各再让出一截（迦南 2252「(3 2̃)」弧在波音上）
        let reach = |k: Option<usize>| h * (1.0 + if k.is_some_and(|k| rn.nums[k].octave > 0) { 0.5 } else { 0.0 } + if k.is_some_and(|k| rn.nums[k].ornament.is_some()) { 0.6 } else { 0.0 });
        // 弧为让开一端的记号整体抬高，两端都按让得多的那端算
        let lim = reach(near(ax)).max(reach(near(bx)));
        if row.top_at(ax) - ay > lim || row.top_at(bx) - by > lim || sh.slope().abs() > 0.35 {
            continue;
        }
        // 整体右偏半个音的排版（圣徒诗歌 11「(3 1) (6̣ 2)」弧脚起在首音右缘外）：按两端配的音组（弧宽对音距、整体偏移取一半）
        // 是一字多音的形、按最近端配的不是，就改用前者
        let fit = fit_ends(rn, ax, bx, h);
        let (i, j) = match (near(ax), near(bx), fit) {
            (Some(i), Some(j), Some(f)) if i < j && (i, j) != f => if melisma(rn, f) && !melisma(rn, (i, j)) { f } else { (i, j) },
            (Some(i), Some(j), _) if i < j => (i, j),
            (_, _, Some(f)) if melisma(rn, f) => f,
            _ => continue,
        };
        if found.iter().any(|f| f.0 == i && f.1 == j) {
            continue;
        }
        // 两道相邻的弧在中间音头上接成一笔、整笔仍朝上拱（迦南 2252「(2 (3) 3)」）：中间那个音上方是个谷——两边的拱顶都比谷底高出
        // 0.15 字号以上——在谷底劈成两道
        if j == i + 2 {
            let xm = rn.nums[i + 1].bbox.cx().round() as i64;
            let (x0, x1) = (s.x0, s.x1());
            let r = (h * 0.3).round() as i64;
            if xm - r > x0 && xm + r < x1 {
                let low = (xm - r..=xm + r).map(|x| s.mid(x)).fold(f64::MIN, f64::max);
                let peak = |a: i64, b: i64| (a..=b).map(|x| s.mid(x)).fold(f64::MAX, f64::min);
                let (pl, pr) = (peak(x0, xm - r), peak(xm + r, x1));
                if low - pl.max(pr) >= h * 0.15 {
                    for (p, q) in [(i, i + 1), (i + 1, j)] {
                        if !found.iter().any(|f| f.0 == p && f.1 == q) {
                            found.push((p, q, 0.0, ((ax + bx) / 2.0, ay.min(by))));
                            found_strokes.push(vec![si]);
                        }
                    }
                    // 谷底正上方还有墨（外弧从上面过）：是外弧底下套着 V 形两道内弧（迦南 1940「((3 (2) 2))」，笔追的是内弧），外弧也留
                    let top_at_m = s.cols[(xm - x0) as usize].0 as i64 + ya;
                    let over = (pl.min(pr) as i64 + ya - (h * 0.3) as i64..top_at_m - 1).any(|y| ink.at(xm, y));
                    if !over {
                        continue;
                    }
                }
            }
        }
        found.push((i, j, s.width(), ((ax + bx) / 2.0, ay.min(by) - arch)));
        found_strokes.push(vec![si]);
    }
    // 罩着内弧的外弧（见上 `lifted`）：弧顶出了原来的带，弧形同一般的弧，两端落在音上方一个半字号内（内弧把它垫高），
    // 罩着的音里有一道已认出的弧、外弧整段压在那道弧顶上方 0.15 字号以上
    if !found.is_empty() {
        let near = |x: f64| rn.nums.iter().enumerate().map(|(i, n)| (i, (n.bbox.cx() - x).abs())).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|p| p.1 <= h * 0.9).map(|p| p.0);
        let mut outer: Vec<(usize, usize, f64, (f64, f64))> = Vec::new();
        for s in &lifted {
            // 弧顶在原来的带里的，第一遍已经追过整笔（首尾相接两道弧接成的一笔劈开后不留整道，2252「(2_ (3_) 3)」），不再收
            if s.width() < h * MIN_W || s.top() as i64 + ya2 >= ya {
                continue;
            }
            let sh = s.shape();
            let (arch, up) = sh.arch();
            if !up || arch < h * MIN_ARCH || arch < s.width() * 0.025 || arch > h * 1.3 || sh.back() > arch * 0.35 || sh.thick > h * 0.2 || sh.peak < 0.12 || sh.peak > 0.88 || sh.slope().abs() > 0.35 {
                continue;
            }
            let (ax, ay) = (sh.a.0, sh.a.1 + ya2 as f64);
            let (bx, by) = (sh.b.0, sh.b.1 + ya2 as f64);
            if row.top_at(ax) - ay > h * 1.5 || row.top_at(bx) - by > h * 1.5 {
                continue;
            }
            let (Some(i), Some(j)) = (near(ax), near(bx)) else { continue };
            let top = ay.min(by) - arch;
            if i >= j || found.iter().chain(outer.iter()).any(|f| f.0 == i && f.1 == j) {
                continue;
            }
            if found.iter().any(|f| i <= f.0 && f.1 <= j && (f.0, f.1) != (i, j) && top < f.3 .1 - h * 0.15) {
                outer.push((i, j, s.width(), ((ax + bx) / 2.0, top)));
            }
        }
        for f in outer {
            found.push(f);
            found_strokes.push(Vec::new());
        }
    }
    // 中间断开、缺口里嵌小号数字的连音弧「⌒3⌒」（诗歌本 1）：左半往右升、右半往右落，缺口两个半字号内（青年诗歌 192 缺口里的小 3 两边留白宽）、两半里端高低相近——拼成一道，只留作多连音候选
    {
        let near = |x: f64| rn.nums.iter().enumerate().map(|(i, n)| (i, (n.bbox.cx() - x).abs())).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|p| p.1 <= h * 0.9).map(|p| p.0);
        let shapes: Vec<_> = strokes.iter().enumerate().filter(|(_, s)| s.width() >= h * 0.5).map(|(si, s)| (si, s.shape())).filter(|(_, sh)| sh.thick <= h * 0.2).collect();
        for &(li, ref l) in &shapes {
            for &(ri, ref r) in &shapes {
                let gap = r.a.0 - l.b.0;
                if gap < 0.0 || gap > h * 2.5 || l.a.1 - l.b.1 < h * 0.1 || r.b.1 - r.a.1 < h * 0.1 || (l.b.1 - r.a.1).abs() > h * 0.5 {
                    continue;
                }
                let (ay, by) = (l.a.1 + ya as f64, r.b.1 + ya as f64);
                if row.top_at(l.a.0) - ay > h * 1.5 || row.top_at(r.b.0) - by > h * 1.5 {
                    continue;
                }
                if let (Some(i), Some(j)) = (near(l.a.0), near(r.b.0)) {
                    if j >= i + 2 {
                        flats.push((i, j, r.b.0 - l.a.0, ((l.b.0 + r.a.0) / 2.0, (l.b.1 + r.a.1) / 2.0 + ya as f64)));
                        flats_strokes.push(vec![li, ri]);
                    }
                }
            }
        }
    }
    // 嵌套双弧（迦南诗选「((5_ (6_) 6))」）：外弧罩三个音，底下两道小弧从外弧上分出来、往中间那个音头顶落成一个 V，
    // 与外弧粘成一块，追笔画只追出外弧。中间那个音两侧各一个字号内逐列从数字顶往上数墨段（到外弧顶），一侧有 0.3 字号、另一侧 0.2 字号以上的列数出两段就是（八度点只占一两列）
    // 罩四个音的「((2 3) (3 2))」同理：左内弧往第二个音头顶落、右内弧从第三个音头顶起，各在那个音朝外弧中段的一侧数出两段（迦南 1782）
    for k in 0..found.len() {
        let (i, j, _, (_, my)) = found[k];
        let has_l = found.iter().any(|f| f.0 == i && f.1 == i + 1);
        let has_r = found.iter().any(|f| f.0 == i + 2 && f.1 == j);
        if j == i + 3 && !(has_l && has_r) {
            let cx = |n: usize| rn.nums[n].bbox.cx();
            let two_runs = |x: i64| {
                let mut runs = 0;
                let mut prev = false;
                let mut y = (row.top_at(x as f64) - 1.0).floor() as i64;
                while y as f64 >= my - h * 0.25 {
                    let on = ink.at(x, y);
                    if on && !prev {
                        runs += 1;
                    }
                    prev = on;
                    y -= 1;
                }
                runs >= 2
            };
            let side = |a: f64, b: f64| (a.ceil() as i64..=b.floor() as i64).filter(|&x| two_runs(x)).count() as f64;
            let (b, c) = (cx(i + 1), cx(i + 2));
            let (l, r) = (side((b - h).max((cx(i) + b) / 2.0), b - 1.0), side(c + 1.0, (c + h).min((c + cx(j)) / 2.0)));
            // 第二、三个音之间中段：「((2 3) (3 2))」两道内弧在这里各自落下、只剩外弧一段；
            // 「(3. (4 (3) 2))」第二道内弧整个架在这两个音上、外弧底下还有一段（迦南 1921，后一道内弧在末音处并进外弧）
            let mid = side(b + (c - b) * 0.25, c - (c - b) * 0.25);
            if std::env::var("OMR_ARC_DEBUG").is_ok() {
                eprintln!("  嵌套四 {i}-{j} 两段列 左{l} 右{r} 中{mid}");
            }
            if !has_l && !has_r && mid >= (c - b) * 0.5 * 0.6 {
                found.push((i + 1, i + 2, 0.0, ((b + c) / 2.0, my)));
                found_strokes.push(Vec::new());
                if l >= h * 0.3 {
                    found.push((i, i + 1, 0.0, ((cx(i) + b) / 2.0, my)));
                    found_strokes.push(Vec::new());
                }
                if r >= h * 0.3 {
                    found.push((i + 2, j, 0.0, ((c + cx(j)) / 2.0, my)));
                    found_strokes.push(Vec::new());
                }
                continue;
            }
            // 一侧的内弧已单独追出来的，另一侧够 0.3 字号就补
            let (add_l, add_r) = match (has_l, has_r) {
                (false, false) => {
                    let ok = l.min(r) >= h * 0.2 && l.max(r) >= h * 0.3;
                    (ok, ok)
                }
                (true, _) => (false, r >= h * 0.3),
                (_, true) => (l >= h * 0.3, false),
            };
            if add_l {
                found.push((i, i + 1, 0.0, ((cx(i) + b) / 2.0, my)));
                found_strokes.push(Vec::new());
            }
            if add_r {
                found.push((i + 2, j, 0.0, ((c + cx(j)) / 2.0, my)));
                found_strokes.push(Vec::new());
            }
            continue;
        }
        if j != i + 2 || found.iter().any(|f| (f.0 == i && f.1 == i + 1) || (f.0 == i + 1 && f.1 == j)) {
            continue;
        }
        let cx = |n: usize| rn.nums[n].bbox.cx();
        let two_runs = |x: i64| {
            let mut runs = 0;
            let mut prev = false;
            let mut y = (row.top_at(x as f64) - 1.0).floor() as i64;
            while y as f64 >= my - h * 0.25 {
                let on = ink.at(x, y);
                if on && !prev {
                    runs += 1;
                }
                prev = on;
                y -= 1;
            }
            runs >= 2
        };
        let m = cx(i + 1);
        // 弧顶中间立着小号数字的是三连音括线（数字也数得出两段），不按单侧内弧收
        let mx = (cx(i) + cx(j)) / 2.0;
        let numbered = ink.comps().iter().any(|k| {
            let b = &k.rect;
            (b.cx() - mx).abs() <= h * 0.5 && b.h >= h * 0.3 && b.h <= h * 0.9 && b.w >= h * 0.12 && b.w <= h * 0.6 && b.bottom() <= my + h * 0.45 && b.bottom() >= my - h * 0.35 && b.bottom() < row.top_at(b.cx())
        });
        let side = |a: f64, b: f64| (a.ceil() as i64..=b.floor() as i64).filter(|&x| two_runs(x)).count() as f64;
        let (l, r) = (side((m - h).max((cx(i) + m) / 2.0), m - 1.0), side(m + 1.0, (m + h).min((m + cx(j)) / 2.0)));
        if std::env::var("OMR_ARC_DEBUG").is_ok() {
            eprintln!("  嵌套 {i}-{j} 两段列 左{l} 右{r} 中{m:.0} 顶{my:.0} 字号{h:.0} 行顶{:.0}", row.top_at(m));
        }
        if l.max(r) >= h * 0.3 && l.min(r) >= h * 0.2 {
            found.push((i, i + 1, 0.0, ((cx(i) + m) / 2.0, my)));
            found_strokes.push(Vec::new());
            found.push((i + 1, j, 0.0, ((m + cx(j)) / 2.0, my)));
            found_strokes.push(Vec::new());
        } else if l >= h * 0.3 && r < h * 0.1 && !numbered {
            // 只一侧分出内弧（迦南 2252「(2_ (3_) 3)」：外弧下只有中间到末音那一道延音线）
            found.push((i, i + 1, 0.0, ((cx(i) + m) / 2.0, my)));
            found_strokes.push(Vec::new());
        } else if r >= h * 0.3 && l < h * 0.1 && !numbered {
            found.push((i + 1, j, 0.0, ((m + cx(j)) / 2.0, my)));
            found_strokes.push(Vec::new());
        }
    }
    // 多连音：弧顶上（或嵌在弧顶里）立着一个小号数字，读出来正是弧罩着的音数——组里各音记同一份比例，不再当圆滑线
    let mut tuplets: Vec<usize> = Vec::new();
    let n_arcs = found.len();
    for (f, fs) in flats.into_iter().zip(flats_strokes) {
        if !found.iter().any(|g| g.0 == f.0 && g.1 == f.1) {
            found.push(f);
            found_strokes.push(fs);
        }
    }
    for (fi, &(i, j, _, (mx, my))) in found.iter().enumerate() {
        let cnt = j - i + 1;
        if !(3..=7).contains(&cnt) || rn.nums[i..=j].iter().any(|n| n.tuplet.is_some()) {
            continue;
        }
        // 块底可比弧顶低半个字号：断开的「⌒3⌒」拼起来时弧顶取的是两半里端的中点，数字嵌在缺口里、底比里端低（青年诗歌 206 第 2 行低 0.47 字号）
        let cand = ink.comps().iter().find(|k| {
            let b = &k.rect;
            (b.cx() - mx).abs() <= h * 0.5 && b.h >= h * 0.3 && b.h <= h * 0.9 && b.w >= h * 0.12 && b.w <= h * 0.6 && b.bottom() <= my + h * 0.5 && b.bottom() >= my - h * 0.35 && b.bottom() < row.top_at(b.cx())
        });
        // 数字压在弧（括线）顶上、与弧粘成一块的（第一声呼求前奏「⌐3⌐」）：没有单独的块，就在弧顶居中开一个字宽的窗读，
        // 窗里两侧的弧墨读成横杠，只看读出的数字
        let rect = match cand {
            Some(k) => k.rect,
            None => Rect::new(mx - h * 0.3, my - h * 0.6, h * 0.6, h * 0.85),
        };
        let Ok(t) = crate::read::cells(ink, ocr, &[rect], |_| if cand.is_some() { digit_cell(ink, &rect) } else { strip_line_cell(ink, &rect) }) else { continue };
        let digits: String = t[0].chars().filter(|c| c.is_ascii_digit()).collect();
        if std::env::var("OMR_ARC_DEBUG").is_ok() {
            eprintln!("  连音数字 {i}-{j} 窗 {:.0},{:.0} {:.0}x{:.0} 单块{} 读「{}」", rect.x, rect.y, rect.w, rect.h, cand.is_some(), t[0]);
        }
        let ok = if cand.is_some() { t[0].trim() == cnt.to_string() } else { digits == cnt.to_string() && t[0].trim().chars().all(|c| c.is_ascii_digit() || "-_一—~".contains(c)) };
        if !ok {
            continue;
        }
        // 连音数字先被记号段当成了倚音（赞美诗歌 936「⌒3⌒」）：摘掉；记进 mark_ink 免得上方带当成和弦读
        if let Some(k) = cand {
            rn.mark_ink.push(k.id);
        }
        for n in rn.nums.iter_mut() {
            n.grace.retain(|g| !(g.bbox.right() > rect.x && g.bbox.x < rect.right() && g.bbox.bottom() > rect.y && g.bbox.y < rect.bottom()));
        }
        let actual = cnt as u32;
        let normal = if actual == 3 { 2 } else { 4 };
        for (k, n) in rn.nums[i..=j].iter_mut().enumerate() {
            n.tuplet = Some(Tuplet { actual, normal, start: k == 0, stop: k + 1 == cnt });
        }
        tuplets.push(fi);
    }
    let tuplet_spans: Vec<(usize, usize)> = tuplets.iter().filter(|&&fi| fi >= n_arcs).map(|&fi| (found[fi].0, found[fi].1)).collect();
    let mut confirmed_strokes: Vec<usize> = Vec::new();
    for (fi, (i, j, _, _)) in found.into_iter().enumerate() {
        let is_tup = tuplets.contains(&fi);
        if (!is_tup && fi >= n_arcs) || (!is_tup && tuplet_spans.iter().any(|&(ti, tj)| i >= ti && j <= tj && j - i < tj - ti)) {
            continue;
        }
        confirmed_strokes.extend(&found_strokes[fi]);
        if is_tup {
            continue;
        }
        let (a, b) = (&rn.nums[i], &rn.nums[j]);
        let tie = j == i + 1 && a.digit == b.digit && a.octave == b.octave && a.digit != 0;
        if tie {
            rn.nums[i].tie_start = true;
            rn.nums[j].tie_stop = true;
        } else {
            rn.nums[i].slur_start += 1;
            rn.nums[j].slur_stop += 1;
        }
    }
    // 已认出的弧与连音括线（含端头粘着高音点、被数字劈成两半的半弧）：不让上方带误读成和弦残渣（青年诗歌 178、200）。
    // 只遮墨过半落在笔画上的块：顶上挨着和弦字的块不遮；和弦字自己被当成弧的（青年诗歌 53「Am」的 m 拱顶）竖腿占了大半，也不遮
    for &si in &confirmed_strokes {
        let s = &strokes[si];
        for k in ink.comps() {
            if k.rect.right() <= s.x0 as f64 || k.rect.x >= s.x1() as f64 || k.rect.bottom() < (s.top() as i64 + ya) as f64 || k.rect.y > (s.bottom() as i64 + ya) as f64 || k.rect.h > h * 1.1 || rn.mark_ink.contains(&k.id) {
                continue;
            }
            let xa = (k.rect.x.floor() as i64).max(s.x0);
            let xb = (k.rect.right().ceil() as i64).min(s.x1());
            let mut local_top = i64::MAX;
            let mut on = 0usize;
            for x in xa..=xb {
                let (c0, c1) = s.cols[(x - s.x0) as usize];
                let (gy0, gy1) = (c0 as i64 + ya, c1 as i64 + ya);
                local_top = local_top.min(gy0);
                on += (gy0..=gy1).filter(|&y| ink.owns(k, x, y)).count();
            }
            if on as f64 >= k.area * 0.5 && k.rect.y >= local_top as f64 - 3.0 {
                rn.mark_ink.push(k.id);
            }
        }
    }
    halves
}

/// 高音点粘在弧上（迦南 1850「6 1̇ 1̇」两条内弧在点上首尾相接、外弧的脚也压着它）：连通块里点不单独成块，数字顶上又隔着空白。
/// 在还没有八度点的音头顶开窗（中线左右 0.3 字号、往上 0.75 字号），扣掉弧笔画本身（每列笔画墨段上下各放一像素；笔画在点那几列
/// 断开、拼接时按两端连线补上的也算），剩下的墨按 4 邻接取团：贴着笔画、横向不碰窗边、近圆够实、宽高在 0.12~0.45 字号的是点。
/// 弧端陡下来那截竖墨扣不干净，剩的是瘦高条，过不了宽高比。
fn arc_dots(ink: &Ink, row: &RowFrame, rn: &mut RowNotes, strokes: &[Stroke], ya: i64) {
    let h = row.h();
    // 本行独立的点（八度点、附点）的中位宽：粘在弧上的点与它们一般大
    let wf = ink.w() as f64;
    let (ra, rb) = (row.top_at(0.0).min(row.top_at(wf)) - h * 1.2, row.bottom_at(0.0).max(row.bottom_at(wf)) + h * 1.6);
    let dws: Vec<f64> = ink.comps().iter().filter(|k| k.cy > ra && k.cy < rb && crate::notes::dot_like(k, h)).map(|k| k.rect.w).collect();
    if dws.is_empty() {
        return;
    }
    let dot_w = dolce_omr_core::geom::median(&dws, 0.0);
    // 各笔画的中线与半粗：墨段比笔画中位粗厚出一半以上的「胖列」（点粘在那儿）中线按两侧正常列插值，在端头的按端头走向外推
    let paths: Vec<(i64, Vec<f64>, f64)> = strokes
        .iter()
        .filter(|s| s.width() >= h * 0.3)
        .map(|s| {
            let th: Vec<f64> = s.cols.iter().map(|c| (c.1 - c.0 + 1) as f64).collect();
            let t = dolce_omr_core::geom::median(&th, 1.0);
            let fat: Vec<bool> = th.iter().map(|&v| v > t * 1.5 + 1.0).collect();
            let raw: Vec<f64> = s.cols.iter().map(|c| (c.0 + c.1) as f64 / 2.0).collect();
            let n = raw.len();
            let mut mids = raw.clone();
            let good: Vec<usize> = (0..n).filter(|&i| !fat[i]).collect();
            if !good.is_empty() {
                for i in (0..n).filter(|&i| fat[i]) {
                    let l = good.iter().rev().find(|&&g| g < i).copied();
                    let r = good.iter().find(|&&g| g > i).copied();
                    mids[i] = match (l, r) {
                        (Some(l), Some(r)) => raw[l] + (raw[r] - raw[l]) * (i - l) as f64 / (r - l) as f64,
                        (Some(l), None) => {
                            let l0 = good.iter().rev().nth(3.min(good.len() - 1)).copied().unwrap_or(l);
                            raw[l] + if l > l0 { (raw[l] - raw[l0]) / (l - l0) as f64 * (i - l) as f64 } else { 0.0 }
                        }
                        (None, Some(r)) => {
                            let r0 = good.get(3.min(good.len() - 1)).copied().unwrap_or(r);
                            raw[r] - if r0 > r { (raw[r0] - raw[r]) / (r0 - r) as f64 * (r - i) as f64 } else { 0.0 }
                        }
                        (None, None) => raw[i],
                    };
                }
            }
            (s.x0, mids, t / 2.0 + 1.0)
        })
        .collect();
    for n in rn.nums.iter_mut() {
        if n.octave != 0 || n.digit == 0 || n.digit == crate::result::RHYTHM_DIGIT {
            continue;
        }
        let cx = n.bbox.cx();
        // 窄字窗宽 ±0.4 字号（别的 ±0.3）：「1」上的点常偏到框心一侧，弧脚又从那侧落下来（青年诗歌 5「2̇⌒1̇」）
        let half = if n.bbox.w < h * 0.6 { 0.4 } else { 0.3 };
        let (xa, xb) = ((cx - h * half).round() as i64, (cx + h * half).round() as i64);
        let (wa, wb) = ((n.bbox.y - h * 0.75).round() as i64, n.bbox.y.round() as i64 - 1);
        if wb <= wa {
            continue;
        }
        let on_stroke = |x: i64, y: i64| {
            paths.iter().any(|(x0, mids, half)| x >= *x0 && x < x0 + mids.len() as i64 && (y as f64 - mids[(x - x0) as usize] - ya as f64).abs() <= *half)
        };
        let (ww, wh) = ((xb - xa + 1) as usize, (wb - wa + 1) as usize);
        let mut res = vec![0u8; ww * wh];
        let mut any_stroke = false;
        for y in wa..=wb {
            for x in xa..=xb {
                if ink.at(x, y) {
                    if on_stroke(x, y) {
                        any_stroke = true;
                    } else {
                        res[(y - wa) as usize * ww + (x - xa) as usize] = 1;
                    }
                }
            }
        }
        if !any_stroke {
            continue;
        }
        // 4 邻接取团
        let mut seen = vec![false; ww * wh];
        let mut found = false;
        for start in 0..ww * wh {
            if res[start] == 0 || seen[start] || found {
                continue;
            }
            let (mut x0, mut x1, mut y0, mut y1, mut touch) = (usize::MAX, 0, usize::MAX, 0, false);
            let mut stack = vec![start];
            seen[start] = true;
            while let Some(i) = stack.pop() {
                let (x, y) = (i % ww, i / ww);
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
                // 团按 4 邻接取；与笔画墨斜角相接也算粘着（连通块按 8 邻接，点只斜挨弧脚一角就与弧成了一块，1801「(1̇ 2̇)」）
                for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < 0 || ny < 0 || nx >= ww as i64 || ny >= wh as i64 {
                        continue;
                    }
                    let j = ny as usize * ww + nx as usize;
                    if (dx == 0 || dy == 0)
                        && res[j] == 1 && !seen[j] {
                            seen[j] = true;
                            stack.push(j);
                            continue;
                        }
                    if res[j] == 0 && ink.at(xa + nx, wa + ny) {
                        touch = true;
                    }
                }
            }
            // 连同那几列里与它连着的笔画墨一起量：点被笔画压去一条，剩的团是扁的
            let (mut ft, mut fb) = (y0 as i64 + wa, y1 as i64 + wa);
            for x in x0..=x1 {
                let gx = xa + x as i64;
                for y in y0..=y1 {
                    if res[y * ww + x] == 1 {
                        let gy = wa + y as i64;
                        let mut t = gy;
                        while ink.at(gx, t - 1) && gy - t < (h * 0.5) as i64 {
                            t -= 1;
                        }
                        let mut b = gy;
                        while ink.at(gx, b + 1) && b < wb && b - gy < (h * 0.5) as i64 {
                            b += 1;
                        }
                        ft = ft.min(t);
                        fb = fb.max(b);
                    }
                }
            }
            let (bw, bh) = ((x1 - x0 + 1) as f64, (fb - ft + 1) as f64);
            let filled = (ft..=fb).map(|y| (xa + x0 as i64..=xa + x1 as i64).filter(|&x| ink.at(x, y)).count()).sum::<usize>() as f64;
            let area = filled as usize;
            let y1 = (fb - wa) as usize;
            let edge = x0 == 0 || x1 == ww - 1;
            let gap = (wb - (wa + y1 as i64)) as f64;
            if std::env::var("OMR_DOT_DEBUG").is_ok() && area >= 4 && touch && !edge {
                eprintln!("  弧点 音x{:.0} 团{bw}x{bh} 实{:.2} 隔{gap} 点宽{dot_w}", cx, area as f64 / (bw * bh));
            }
            // 挂在括线、弧端竖钩下的点（「⌐3⌐」三连音括线两端，第一声呼求前奏；青年诗歌 200 弯钩下的「1̇」）：团是棒棒糖形——
            // 底下一个本行点那么宽（七成半以上，弧端的笔尖窄）的方块实而圆，上面是比点窄一半的细颈。
            // 圆点中段总有几行墨满一个点宽；圆滑线往下收的笔尖斜着走，外框虽宽、至多一行凑到点宽，上下马上收窄（青年诗歌 178「(6,. 1) (2 3)」）
            let lolly = bh > bw * 1.3 && bw >= dot_w * 0.75 && {
                let (xa0, xa1) = (xa + x0 as i64, xa + x1 as i64);
                let rows: Vec<f64> = (fb - bw.round() as i64 + 1..=fb).map(|y| (xa0..=xa1).filter(|&x| ink.at(x, y)).count() as f64).collect();
                let head: f64 = rows.iter().sum();
                let full = rows.iter().filter(|&&v| v >= dot_w * 0.8).count();
                let neck: Vec<f64> = (ft..fb - bw.round() as i64).map(|y| (xa0..=xa1).filter(|&x| ink.at(x, y)).count() as f64).collect();
                head >= bw * bw * 0.7 && full >= 2 && !neck.is_empty() && dolce_omr_core::geom::median(&neck, 0.0) <= bw * 0.5
            };
            // 夹在弧脚与数字顶之间、上下都粘着的点（青年诗歌 5「3̇⌒」）：团连着弧墨量，墨略稀；宽正是本行点宽、不比宽高出四成就收
            let snug = gap < 1.0 && bw >= dot_w * 0.9 && bw <= dot_w * 1.2 && bh <= bw * 1.4 && area as f64 >= bw * bh * 0.6;
            if touch && !edge && bw >= h * 0.12 && bh >= h * 0.12 && bw >= dot_w * 0.6 && bw <= dot_w * 1.5 && (lolly || (bh <= bw * 1.65 && bw / bh <= 1.8 && area as f64 >= bw * bh * 0.7) || snug) && gap >= if snug { 0.0 } else { 1.0 } && gap <= h * 0.6 {
                found = true;
                if std::env::var("OMR_DOT_DEBUG").is_ok() {
                    eprintln!("  弧点收 音x{:.0} y{:.0} 团{bw}x{bh} 实{:.2} 隔{gap} 点宽{dot_w}", cx, n.bbox.y, filled / (bw * bh));
                }
            }
        }
        if found {
            n.octave = 1;
        }
    }
}

/// 房子：谱行上方一道够长（≥ 6 字号）、与本行音的横向范围交叠过半的横墨，
/// 左端有下垂的立脚（房括号 ⌐ 必有；歌词、弧、减时线这些长横墨没有）。窗口从数字顶上 3.4 字号起（行内有弧时括线被顶得很高），
/// 不越过上一行音底下半个字号（那里是上一行的减时线）。房号是括线左端内侧连着的一串小块，逐块读数；读不出时按阅读序 1、2 轮。
/// 立脚短到二值化后没了的（青年诗歌 178「⌐1」只剩一道横线）：左端紧挨着读得出 1~7 的房号才收，读不出号就不当房子。
/// 括线罩着的头一个音记 `ending_start`、末一个音记 `ending_stop`。
pub fn endings(ink: &Ink, rows: &[RowFrame], notes: &mut [RowNotes], ocr: &CachedOcr) {
    let w = ink.w() as i64;
    let mut found: Vec<(usize, Rect, Vec<Rect>, bool)> = Vec::new();
    for (ri, rn) in notes.iter().enumerate() {
        if rn.nums.is_empty() {
            continue;
        }
        let num_h = dolce_omr_core::geom::median(&rn.nums.iter().map(|n| n.bbox.h).collect::<Vec<_>>(), rows[ri].h());
        let row_top = dolce_omr_core::geom::median(&rn.nums.iter().map(|n| n.bbox.y).collect::<Vec<_>>(), 0.0);
        let (nx0, nx1) = (rn.nums[0].bbox.x, rn.nums[rn.nums.len() - 1].bbox.right());
        let prev_bottom = if ri > 0 { notes[ri - 1].nums.iter().map(|n| n.bbox.bottom()).fold(f64::MIN, f64::max) } else { f64::MIN };
        let y0 = (row_top - num_h * 3.4).floor().max((prev_bottom + num_h * 0.5).ceil()).max(0.0) as i64;
        let y1 = (row_top - num_h * 0.3).ceil() as i64;
        let mut runs: Vec<Rect> = Vec::new();
        for y in y0..=y1 {
            let (mut start, mut last) = (-1i64, -1i64);
            for x in 0..=w {
                let on = x < w && ink.at(x, y);
                if on {
                    if start < 0 {
                        start = x;
                    }
                    last = x;
                }
                if start >= 0 && ((!on && x - last > 1) || x == w) {
                    let rw = (last - start + 1) as f64;
                    let ov = ((last + 1) as f64).min(nx1) - (start as f64).max(nx0);
                    if rw >= num_h * 6.0 && ov >= rw.min(nx1 - nx0) * 0.5 {
                        runs.push(Rect::new(start as f64, y as f64, rw, 1.0));
                    }
                    start = -1;
                    last = -1;
                }
            }
        }
        // 一道横线一到三像素厚，相邻几行重复出现：每段只留最长的
        runs.sort_by(|a, b| b.w.total_cmp(&a.w));
        let mut uniq: Vec<Rect> = Vec::new();
        for r in runs {
            if !uniq.iter().any(|u| (r.right().min(u.right()) - r.x.max(u.x)).max(0.0) >= r.w.min(u.w) * 0.8 && (r.y - u.y).abs() <= 3.0) {
                uniq.push(r);
            }
        }
        for b in uniq {
            // 左端下垂的立脚。b.y 是横线里最长那一像素行，未必是线顶：从 b.y - 4 起往下数竖墨，
            // 竖墨要比横线本身厚（在括线正中量）多出立脚那么长，否则粗横线自己就凑够了
            let need = (num_h * 0.14).round().max(3.0) as i64;
            let y_top = (b.y as i64 - 4).max(0);
            let mid = (b.x + b.w / 2.0) as i64;
            let thick = {
                let (mut t, mut d) = (b.y as i64, b.y as i64);
                while t > y_top && ink.at(mid, t - 1) {
                    t -= 1;
                }
                while d - t < (num_h * 0.3) as i64 && ink.at(mid, d + 1) {
                    d += 1;
                }
                d - t + 1
            };
            let hook = (b.x as i64..=(b.x as i64 + (num_h * 0.25).round().max(1.0) as i64)).any(|x| {
                let mut run = 0;
                (y_top..(b.y + num_h * 1.6) as i64).any(|y| {
                    run = if ink.at(x, y) { run + 1 } else { 0 };
                    run >= thick + need
                })
            });
            // 长而平的延音弧（青年诗歌 206「2 - - - | 2 - -」）：弧顶那段也够长，弧脚往下弯像立脚；但弧过了这段两头还往外、往下接着走，
            // 房子的括线到头是直角（左端立脚下垂，外边没墨）。从两头沿笔画往外追（每列在上一列墨顶上 2、下 4 像素内找墨），
            // 两头都连着走出 0.3 字号、且往下落了的是弧；挨着却不相连的数字、小节线追不上来
            let beyond = |from: f64, dir: f64| {
                let steps = (num_h * 0.3).round().max(2.0) as i64;
                let mut cy = b.y as i64;
                for k in 1..=steps {
                    let x = (from + dir * k as f64).round() as i64;
                    match (cy - 2..=cy + 4).find(|&y| ink.at(x, y)) {
                        Some(y) => cy = y,
                        None => return false,
                    }
                }
                cy > b.y as i64
            };
            if beyond(b.x, -1.0) && beyond(b.right() - 1.0, 1.0) {
                continue;
            }
            let mut near: Vec<&Rect> = ink
                .comps()
                .iter()
                .map(|k| &k.rect)
                .filter(|r| r.cx() >= b.x - num_h * 1.5 && r.cx() <= b.x + num_h * 5.0 && r.cy() >= b.y - num_h * 0.2 && r.cy() <= b.y + num_h * 0.65 && r.h >= num_h * 0.18 && r.h <= num_h * 0.95 && r.w <= num_h * 0.9)
                .collect();
            near.sort_by(|a, b| a.x.total_cmp(&b.x));
            // 号与号之间的点（`1.`）只有数字三成高；断在头一个大空当
            let h_max = near.iter().map(|r| r.h).fold(0.0, f64::max);
            let mut labels: Vec<Rect> = Vec::new();
            for r in near {
                if r.h < h_max * 0.55 {
                    continue;
                }
                if labels.last().is_some_and(|l| r.x - l.right() > num_h * 1.2) {
                    break;
                }
                labels.push(*r);
            }
            // 没有立脚的：头一个号要紧挨括线左端
            if !hook && !labels.first().is_some_and(|l| l.cx() <= b.x + num_h * 1.5) {
                continue;
            }
            found.push((ri, b, labels, hook));
        }
    }
    found.sort_by(|a, b| a.1.y.total_cmp(&b.1.y).then(a.1.x.total_cmp(&b.1.x)));
    let rects: Vec<Rect> = found.iter().flat_map(|f| f.2.iter().copied()).collect();
    let texts = crate::read::cells(ink, ocr, &rects, |i| digit_cell(ink, &rects[i])).unwrap_or_else(|_| vec![String::new(); rects.len()]);
    let mut at = 0;
    let mut nth = 0;
    for (ri, b, labels, hook) in found.iter() {
        let mut nums: Vec<u8> = Vec::new();
        for t in &texts[at..at + labels.len()] {
            if let Some(d) = crate::frame::digit_of(t).filter(|d| (1..=7).contains(d)) {
                if !nums.contains(&d) {
                    nums.push(d);
                }
            }
        }
        at += labels.len();
        if nums.is_empty() {
            if !hook {
                continue;
            }
            nums.push((nth % 2) as u8 + 1);
        }
        nth += 1;
        let number = nums.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(",");
        let rn = &mut notes[*ri];
        let num_h = rows[*ri].h();
        let covered: Vec<usize> = (0..rn.nums.len()).filter(|&k| rn.nums[k].bbox.cx() >= b.x - num_h * 0.5 && rn.nums[k].bbox.cx() <= b.right() + num_h * 0.5).collect();
        let (Some(&a), Some(&z)) = (covered.first(), covered.last()) else { continue };
        rn.nums[a].ending_start = Some(number.clone());
        rn.nums[z].ending_stop = Some(number);
        // 房号、号后的点（`1.`，读号时按高矮剔了）与括线本身不让上方带当和弦读：
        // 号的墨只在找号的那块地方（同 `near`）里、到最后一个号为止，号外的和弦字不碰
        let label_end = labels.iter().map(|l| l.right()).fold(f64::MIN, f64::max);
        for k in ink.comps() {
            let r = &k.rect;
            let label_ink = r.x >= b.x - num_h * 1.5 && r.right() <= label_end + num_h * 0.3 && r.cy() >= b.y - num_h * 0.2 && r.cy() <= b.y + num_h * 0.65 && r.h <= num_h * 0.95 && r.w <= num_h * 0.9;
            let bracket = r.w >= num_h * 3.0 && r.x < b.right() && r.right() > b.x && r.y <= b.y + 1.0 && r.bottom() >= b.y - 1.0 && r.y >= b.y - num_h * 0.5;
            if label_ink || bracket {
                rn.mark_ink.push(k.id);
            }
        }
    }
}

/// 窗里横穿两边的线（括线、弧）抹掉、只留数字：两侧窗边一两像素内都有墨的行是线行；线行以外有墨的列是数字的横向范围，
/// 裁到这个范围（线行在范围外的墨随之裁掉）送检。
fn strip_line_cell(ink: &Ink, r: &Rect) -> dolce_omr_core::ocr::surface::Gray {
    let (x0, y0, x1, y1) = (r.x.round() as i64, r.y.round() as i64, r.right().round() as i64, r.bottom().round() as i64);
    let edge = |y: i64, xs: std::ops::RangeInclusive<i64>| xs.into_iter().any(|x| ink.at(x, y));
    let line: Vec<bool> = (y0..y1).map(|y| edge(y, x0..=x0 + 1) && edge(y, x1 - 2..=x1 - 1)).collect();
    let cols: Vec<i64> = (x0..x1).filter(|&x| (y0..y1).enumerate().any(|(k, y)| !line[k] && ink.at(x, y))).collect();
    let (Some(&a), Some(&b)) = (cols.first(), cols.last()) else { return digit_cell(ink, r) };
    let (w, h) = ((b - a + 1) as usize, (y1 - y0) as usize);
    let mut g = dolce_omr_core::ocr::surface::Gray::new(w, h, 255);
    for (k, y) in (y0..y1).enumerate() {
        for x in a..=b {
            if ink.at(x, y) {
                g.data[k * w + (x - a) as usize] = 0;
            }
        }
    }
    dolce_omr_core::ocr::surface::fit_cell(&trim_gray(&g))
}

/// 裁掉四周的白边。
fn trim_gray(g: &dolce_omr_core::ocr::surface::Gray) -> dolce_omr_core::ocr::surface::Gray {
    let ink = |x: usize, y: usize| g.data[y * g.w + x] < 128;
    let rows: Vec<usize> = (0..g.h).filter(|&y| (0..g.w).any(|x| ink(x, y))).collect();
    let cols: Vec<usize> = (0..g.w).filter(|&x| (0..g.h).any(|y| ink(x, y))).collect();
    let (Some(&t), Some(&bt), Some(&l), Some(&rt)) = (rows.first(), rows.last(), cols.first(), cols.last()) else { return g.clone() };
    let (w, h) = (rt - l + 1, bt - t + 1);
    let mut out = dolce_omr_core::ocr::surface::Gray::new(w, h, 255);
    for y in 0..h {
        for x in 0..w {
            out.data[y * w + x] = g.data[(y + t) * g.w + x + l];
        }
    }
    out
}

/// 按弧的两端配起止音：弧宽对音距、整体偏移取一半。
fn fit_ends(rn: &RowNotes, ax: f64, bx: f64, h: f64) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize, f64)> = None;
    for (i, a) in rn.nums.iter().enumerate() {
        let dl = ax - a.bbox.cx();
        if dl.abs() > h * 1.2 {
            continue;
        }
        for (j, b) in rn.nums.iter().enumerate().skip(i + 1) {
            let dr = bx - b.bbox.cx();
            if dr.abs() > h * 1.2 {
                continue;
            }
            let cost = (dr - dl).abs() + (dl + dr).abs() / 2.0;
            if best.is_none_or(|b| cost < b.2) {
                best = Some((i, j, cost));
            }
        }
    }
    best.map(|b| (b.0, b.1))
}

/// 一字多音的形：起音有词、其后各音在各段都没词。
fn melisma(rn: &RowNotes, (i, j): (usize, usize)) -> bool {
    let has = |k: usize| rn.nums[k].lyrics.iter().any(|t| !t.is_empty());
    j > i && has(i) && (i + 1..=j).all(|k| !has(k))
}
