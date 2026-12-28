//! **符杠与符尾**：在符干的自由端（离头远的那一端）两侧各探一列，数贴着干的厚墨段。
//!
//! - 一段厚墨沿直线一路连到同一行另一根符干同样位置的厚墨段，是**符杠**（两端都有干才成立）；两根干各记一层。
//! - 已有符杠的干上，另一段到不了别的干的厚墨是**断杠**（附点节奏里的半截杠），也记一层。
//! - 一层符杠都没有的干，右侧贴着的厚墨段是**符尾**，几段就是几条。
//! - 杠连着的干编成一组（`Chord::beam`），写出端按组写 `<beam>`。
//!
//! 探的是原图（谱线上的存疑像素算墨：杠压着线的地方本来就连着）；孤零零的谱线比杠薄得多，过不了厚度下限。
use super::{Chord, RowNotes};
use crate::frame::ink::{Probe, BG, INK};
use dolce_omr_core::sheet::Staff;

/// 探测列离干多远（相对线距）：出了干的宽度、还在符尾根部最厚的那一段里。
/// 弯出去的符尾到 `PROBE` 处可能已变细，无符杠时再贴近干根部（`FLAG_PROBE`）探一次，并要求 `PROBE` 处仍有实墨。
const PROBE: f64 = 0.35;
const FLAG_PROBE: f64 = 0.26;
/// 探杠前先把杠身上的碎孔填掉（面积上限，单位线距²）：网点印刷的杠满是针眼，竖着量一段断成几段。
/// 上限压得比两道杠之间被两根干围死的那条白缝小得多（放到 0.12 就有被碎墨截短的白缝连带填掉，两层并成一层）。
pub const SPECK_AREA: f64 = 0.06;
/// 厚墨段的纵向厚度范围（相对线距）。下限另不低于谱线线宽的 `OVER_LINE` 倍多一像素：朝下的干上斜着扫上去的符尾，
/// 根部纵向只有 0.2 格出头，仍比谱线厚得多。
const THICK: (f64, f64) = (0.18, 1.0);
const OVER_LINE: f64 = 1.25;
/// 粘成一段的双杠（[`fat_from`]）：厚到本页单道杠的这么多倍、且不薄于这么多（相对线距），上限再放到这么多（相对线距）；
/// 拆开的两道各离段中心这么多（占段厚）。本页单道杠的厚度取已连上的杠段的这个分位，至少要这么多段。
const FAT_TIMES: f64 = 1.75;
const FAT: (f64, f64) = (1.0, 1.5);
const FAT_OFF: f64 = 0.3;
const FAT_SINGLE: f64 = 0.25;
const FAT_COUNT: usize = 8;
/// 自由端外多探这么多（另加最陡的杠在探测列上比干那一列高出的那截 `SLOPE_MAX`×`PROBE`：陡短杠把墨段顶出窗口，整段不收）、往头的方向最多探这么多（相对线距）；离最近的头留这么多。
const BEYOND: f64 = 0.3;
const REACH: f64 = 3.2;
/// 杠层从干端起一层挨一层：第一段的中心离干端不过这么多、后面每段离前一段不过这么多（相对线距）。断了就不再往下数
/// （再远的厚墨是邻近的符头、下一个音的临时记号）。
const FIRST_AT: f64 = 1.3;
const NEXT_AT: f64 = 1.1;
const HEAD_CLEAR: f64 = 0.8;
/// 两段厚墨的中心相差不到这么多（相对线距）算同一层（一根干左右两侧的同一条杠）。
const SAME_LAYER: f64 = 0.4;
/// 符杠最陡的斜率，沿途取这么多个点、每点上下容这么多（相对线距）。
const SLOPE_MAX: f64 = 0.7;
const SAMPLES: usize = 7;
const PATH_TOL: f64 = 0.2;
/// 一条杠相邻两根干最远隔这么多（相对线距）。
const SPAN_MAX: f64 = 12.0;
/// 比主杠更靠外的断杠至少有主杠的几成厚：一组里的杠一样厚（糊印的扫描件粗细差到六成），弧端不到一半。
const STUB_THICK: f64 = 0.5;
/// 杠横穿中间一根干时，干端最多越过杠这么多（相对线距）还算挂在这条杠上。
const CROSS_OVER: f64 = 2.0;

/// 干差一点没量到杠（[`grown`]）：干端往外断口最宽这么多、左右各容这么多、最多续这么长；续到的杠至少这么厚（相对线距）。
const GROW_GAP: f64 = 0.4;
const GROW_SIDE: f64 = 0.15;
const GROW_MAX: f64 = 2.2;
const GROW_THICK: f64 = 0.3;
/// 杠追到离干那一列这么近就算贴着干（相对线距，至少一像素，见 [`attached`]）。
const ATTACH_SLACK: f64 = 0.15;
/// 照已连成的杠续干（[`pulled_to`]）：干端离杠最远这么多（相对线距）。
const PULL_MAX: f64 = 1.5;
/// 逐步往邻干传，最多传几趟（一条杠上的干数）。
const PULL_ROUNDS: usize = 8;
/// 里层杠外面那条两头都够不着的杠（[`beyond_both`]）：沿途有实墨的列占比下限、厚度与里层之比的范围。
const TWIN_COVER: f64 = 0.9;
const TWIN_THICK: (f64, f64) = (0.6, 1.5);

/// 连上的一条杠：(左干, 右干, 左端 (x, y), 右端 (x, y))，下标指按 x 排好的干。
type Joined = (usize, usize, (i64, f64), (i64, f64));

/// 列 `x` 上 [y0, y1] 里够厚的墨段的中心 y。
///
/// 墨段还得**贴着干**（[`attached`]）。行末小节线与谱线交叉处常胖出一像素，
/// 探测列正落在小节线左缘时，那一像素上下夹着谱线的存疑墨也够得上厚度下限，横向却只靠谱线连到干，不是杠
/// （破碎 m64、m89、m97 系统末一组十六分多数一层读成三十二分）。杠、断杠、符尾都从干上长出来，实墨连得到干。
///
/// 厚到 `fat` 像素的当两道粘死的杠，拆成两层（见 [`fat_from`]）；不拆给 `f64::MAX`。
#[allow(clippy::too_many_arguments)]
fn thick_runs<P: Probe + ?Sized>(ink: &P, x: i64, y0: i64, y1: i64, sp: f64, line: f64, stem_x: i64, fat: f64) -> Vec<f64> {
    let max_t = if fat < f64::MAX { FAT.1 } else { THICK.1 } * sp;
    let min_t = (THICK.0 * sp).max(OVER_LINE * line + 1.0);
    let mut out = Vec::new();
    let mut y = y0;
    while y <= y1 {
        if ink.at(x, y) == BG {
            y += 1;
            continue;
        }
        let (mut a, mut b) = (y, y);
        while ink.at(x, a - 1) != BG && y - a < max_t as i64 + 2 {
            a -= 1;
        }
        while ink.at(x, b + 1) != BG && b - a < max_t as i64 + 2 {
            b += 1;
        }
        let t = (b - a + 1) as f64;
        let has_ink = (a..=b).any(|yy| ink.at(x, yy) == INK);
        if has_ink && t >= min_t && t <= max_t && (t <= THICK.1 * sp || t >= fat) && a >= y0 && b <= y1 && attached(ink, x, (a, b), stem_x, ((ATTACH_SLACK * sp) as i64).max(1)) {
            let mid = (a + b) as f64 / 2.0;
            if t >= fat {
                out.extend([mid - FAT_OFF * t, mid + FAT_OFF * t]);
            } else {
                out.push(mid);
            }
        }
        y = b + 1;
    }
    out
}

/// 本页的双杠粘死成一段时，厚到几像素算两道：网点印刷、影印糊的谱上两道杠中间那条白缝满是碎墨，竖着量是一整段，
/// 只记得到一层，再厚一点还过不了厚度上限、整段丢掉（當那天使歌聲消失的钢琴十六分成片读成八分、四分）。
/// 尺子是本页已连上的杠段厚度的低分位（单道杠），本页杠段不够多时不拆。
fn fat_from<P: Probe + ?Sized>(ink: &P, stemmed: &[(usize, usize, f64)], sides: [(&[(i64, Vec<f64>)], &[Vec<bool>]); 2]) -> f64 {
    let mut t: Vec<f64> = Vec::new();
    for (runs, used) in sides {
        for ((&(_, _, sp), (x, ys)), us) in stemmed.iter().zip(runs).zip(used) {
            t.extend(ys.iter().zip(us).filter(|(_, u)| **u).map(|(&y, _)| run_thick(ink, *x, y) as f64 / sp));
        }
    }
    if t.len() < FAT_COUNT {
        return f64::MAX;
    }
    t.sort_by(f64::total_cmp);
    (t[(t.len() as f64 * FAT_SINGLE) as usize] * FAT_TIMES).max(FAT.0)
}

/// 墨段 [a, b]（列 `x`）贴着干（`stem_x`）：两条任一成立。
/// - 段里有一行从干那一列横贯到 `x` 全是实墨。符尾、平杠靠这一条（符尾近干处往外张，逐列追时中心偏得多）。
/// - 段里的实墨逐列往干追：每列留下与上一列留下的行竖向相邻（差一行以内）的实墨，追到干旁一列不断，
///   且追到的墨中心离起点竖向偏不过杠的最陡斜率（[`SLOPE_MAX`]）乘列数。斜杠靠这一条：在探测列与干之间升降过一个杠厚，
///   没有一行横贯（只要横贯，矢量扬琴谱的斜杠成片丢层）；只追到干旁一列，是因为矢量页的干细过一像素，按格心取样时干那一列常取不到墨。
///   偏移上限挡的是陡的细弧横过干：竖着量也够厚，逐列又追得过去（破碎 m48）。
/// 追到离干那一列 `slack` 以内就算：干那一列是按头缘那几行定的，歪着的干到了杠那头会偏出一两像素，那一列在杠上已经没有墨。
/// 只隔着谱线（存疑墨）相连的，两条都在那里断开。
fn attached<P: Probe + ?Sized>(ink: &P, x: i64, (a, b): (i64, i64), stem_x: i64, slack: i64) -> bool {
    if (a..=b).any(|yy| (stem_x.min(x)..=stem_x.max(x)).all(|xx| ink.at(xx, yy) == INK)) {
        return true;
    }
    let mut cur: Vec<i64> = (a..=b).filter(|&yy| ink.at(x, yy) == INK).collect();
    let step = if stem_x < x { -1 } else { 1 };
    let mut xx = x;
    while (xx - stem_x).abs() > slack && !cur.is_empty() {
        xx += step;
        let (lo, hi) = (cur[0] - 1, cur[cur.len() - 1] + 1);
        cur = (lo..=hi).filter(|&yy| ink.at(xx, yy) == INK && cur.iter().any(|&c| (c - yy).abs() <= 1)).collect();
    }
    let mid = |v: &[i64]| (v[0] + v[v.len() - 1]) as f64 / 2.0;
    !cur.is_empty() && (mid(&cur) - (a + b) as f64 / 2.0).abs() <= SLOPE_MAX * (xx - x).abs() as f64 + 0.5
}

/// 列 `x` 上含 `y` 的那段墨有几行。
fn run_thick<P: Probe + ?Sized>(ink: &P, x: i64, y: f64) -> i64 {
    let y = y.round() as i64;
    if ink.at(x, y) == BG {
        return 0;
    }
    let walk = |d: i64| (1..).take_while(|k| ink.at(x, y + d * k) != BG).count() as i64;
    1 + walk(-1) + walk(1)
}

/// 从 (xa, ya) 到 (xb, yb) 沿直线一路有墨。
fn connected<P: Probe + ?Sized>(ink: &P, (xa, ya): (i64, f64), (xb, yb): (i64, f64), sp: f64) -> bool {
    if xb <= xa || (yb - ya).abs() > SLOPE_MAX * (xb - xa) as f64 + SAME_LAYER * sp {
        return false;
    }
    let tol = (PATH_TOL * sp).round() as i64;
    (1..SAMPLES).all(|k| {
        let t = k as f64 / SAMPLES as f64;
        let (x, y) = (xa + ((xb - xa) as f64 * t).round() as i64, (ya + (yb - ya) * t).round() as i64);
        (-tol..=tol).any(|d| ink.at(x, y + d) != BG)
    })
}

/// 从 (xa, ya) 到 (xb, yb) 的直线上有墨的列占几成。
fn solid_share<P: Probe + ?Sized>(ink: &P, (xa, ya): (i64, f64), (xb, yb): (i64, f64)) -> f64 {
    let n = (xb - xa).max(1);
    let hit = (0..=n).filter(|&k| ink.at(xa + k, (ya + (yb - ya) * k as f64 / n as f64).round() as i64) != BG).count();
    hit as f64 / (n + 1) as f64
}

/// 一根干自由端一侧的厚墨段（从干端往头的方向排）。
fn probe_at<P: Probe + ?Sized>(ink: &P, c: &Chord, sp: f64, line: f64, d: i64, fat: f64) -> (i64, Vec<f64>) {
    let st = c.stem.unwrap();
    let x = st.x + d;
    let (beyond, reach, clear) = (((BEYOND + SLOPE_MAX * PROBE) * sp) as i64, (REACH * sp) as i64, (HEAD_CLEAR * sp) as i64);
    // 实心与空心混着时（干端符杠/尾围出的假空心头），看实心头的位置，免得假头把探杠区截断
    let mixed = c.heads.iter().any(|h| h.kind == super::heads::HeadKind::Filled) && c.heads.iter().any(|h| h.kind != super::heads::HeadKind::Filled);
    let ys = || c.heads.iter().filter(|h| !mixed || h.kind == super::heads::HeadKind::Filled).map(|h| h.y);
    let (y0, y1) = if st.up {
        let head = ys().fold(f64::MAX, f64::min) as i64;
        (st.top - beyond, (st.top + reach).min(head - clear))
    } else {
        let head = ys().fold(f64::MIN, f64::max) as i64;
        ((st.bottom - reach).max(head + clear), st.bottom + beyond)
    };
    // 从干端起一层挨一层
    let tip = if st.up { st.top } else { st.bottom } as f64;
    let mut runs = thick_runs(ink, x, y0, y1, sp, line, st.x, fat);
    runs.sort_by(|a, b| (a - tip).abs().total_cmp(&(b - tip).abs()));
    let mut prev = tip;
    let mut keep = 0;
    for (i, &y) in runs.iter().enumerate() {
        if (y - prev).abs() > if i == 0 { FIRST_AT } else { NEXT_AT } * sp {
            break;
        }
        prev = y;
        keep = i + 1;
    }
    runs.truncate(keep);
    (x, runs)
}

fn probe<P: Probe + ?Sized>(ink: &P, c: &Chord, sp: f64, line: f64, right: bool, fat: f64) -> (i64, Vec<f64>) {
    let d = (PROBE * sp).round() as i64;
    probe_at(ink, c, sp, line, if right { d } else { -d }, fat)
}

/// 自由端往外续过的干：歪着扫的谱面上干逐行横移，量干的那一列早早出了干身，断口又接不上，干端停在杠的这一边，
/// 探杠的窗口就够不着杠。从干端顺着左右一两列的实墨接着走（杠与杠之间的干也在里头），走到断开为止。
/// 续得到的不一定是杠（弧、歌词字、上一行的力度），所以这里只给候选，由 [`tails`] 看它是不是真与别的干连成了杠再定。
fn grown<P: Probe + ?Sized>(ink: &P, c: &Chord, sp: f64) -> Option<super::Stem> {
    let mut st = c.stem?;
    let side = ((GROW_SIDE * sp).round() as i64).max(2);
    let gap = (GROW_GAP * sp) as i64;
    let (dir, tip) = if st.up { (-1, st.top) } else { (1, st.bottom) };
    let (mut end, mut y, mut x) = (tip, tip, st.x);
    while (y - end).abs() <= gap && ((y - tip).abs() as f64) < GROW_MAX * sp {
        y += dir;
        if let Some(nx) = [0, -1, 1, -2, 2].into_iter().map(|d| x + d).find(|&nx| (nx - st.x).abs() <= side && ink.at(nx, y) == INK) {
            (end, x) = (y, nx);
        }
    }
    if (end - tip).abs() < 2 {
        return None;
    }
    *(if st.up { &mut st.top } else { &mut st.bottom }) = end;
    Some(st)
}

/// 各干两侧的厚墨段两两相连的结果（下标同按 x 排好的干）。
struct Links {
    /// 每根干连到别的干的层（中心 y）。
    full: Vec<Vec<f64>>,
    left_used: Vec<Vec<bool>>,
    right_used: Vec<Vec<bool>>,
    crossed: Vec<Joined>,
}

/// 每根干右侧的厚墨段往右找头一根左侧同一条直线上也有厚墨段的干，连上的是杠。
fn link<P: Probe + ?Sized>(ink: &P, stemmed: &[(usize, usize, f64)], left: &[(i64, Vec<f64>)], right: &[(i64, Vec<f64>)]) -> Links {
    let mut full: Vec<Vec<f64>> = vec![Vec::new(); stemmed.len()];
    let mut right_used: Vec<Vec<bool>> = right.iter().map(|r| vec![false; r.1.len()]).collect();
    let mut left_used: Vec<Vec<bool>> = left.iter().map(|l| vec![false; l.1.len()]).collect();
    let mut crossed: Vec<Joined> = Vec::new();
    for a in 0..stemmed.len() {
        let sp = stemmed[a].2;
        for (ia, &ya) in right[a].1.iter().enumerate() {
            // 往右由近及远，连上第一根就停
            for b in a + 1..stemmed.len() {
                if (left[b].0 - right[a].0) as f64 > SPAN_MAX * sp {
                    break;
                }
                // 那头这一层已有别的杠连着：这头又一层斜着摸过去（半截副杠的端头离那头的主杠不远）不算
                let to: Vec<usize> = (0..left[b].1.len()).filter(|&ib| !left_used[b][ib] && connected(ink, (right[a].0, ya), (left[b].0, left[b].1[ib]), sp)).collect();
                if to.is_empty() {
                    continue;
                }
                // 这头外层没探到时，里层斜着也摸得到那头的外层（只穿过两道杠之间一条窄白）：取沿途墨最满的那条
                let full_of = |ib: usize| solid_share(ink, (right[a].0, ya), (left[b].0, left[b].1[ib]));
                let best = to.iter().map(|&ib| full_of(ib)).fold(0.0, f64::max);
                let mut to = to.into_iter().filter(|&ib| full_of(ib) >= best - 0.05).peekable();
                let first = *to.peek().unwrap();
                // 连得上几段的，先要与这头差不多厚的：弧从那头的杠上方掠过，两段墨挨着，斜线从哪段都摸得到
                let ta = run_thick(ink, right[a].0, ya) as f64;
                let ib = to.find(|&ib| run_thick(ink, left[b].0, left[b].1[ib]) as f64 >= STUB_THICK * ta).unwrap_or(first);
                let yb = left[b].1[ib];
                full[a].push(ya);
                full[b].push(yb);
                right_used[a][ia] = true;
                left_used[b][ib] = true;
                crossed.push((a, b, (right[a].0, ya), (left[b].0, yb)));
                break;
            }
        }
    }
    Links { full, left_used, right_used, crossed }
}

/// 干端离杠还差一截（干印断、印淡，断口全白，[`grown`] 无墨可追）的干，照已连成的杠续到杠上：
/// - 杠从首干铺到末干，中间一根同行同向的干停在杠跟前（差不过 [`PULL_MAX`]；一层杠都没连上，或只到里面那层），干两旁那个高度都有杠的墨；
/// - 一头比另一头多一层更靠外的杠，那层从这头一路铺到那头干旁，那根干只到里面那层；
/// - 两头都只到里面那层，外面另有一条与它平行、一样厚的杠（[`beyond_both`]）：干掉墨成了虚线，两根都停在里层。
///
/// 干端到杠之间不能另有宽墨（隔着别的头的，杠是别的声部的）。回 (干, 续过的干)。
fn pulled_to<P: Probe + ?Sized>(ink: &P, rows: &[RowNotes], stemmed: &[(usize, usize, f64)], left: &[(i64, Vec<f64>)], right: &[(i64, Vec<f64>)], links: &Links) -> Vec<(usize, super::Stem)> {
    let mut out: Vec<(usize, super::Stem)> = Vec::new();
    let stem = |k: usize| rows[stemmed[k].0].chords[stemmed[k].1].stem.unwrap();
    let solid = |k: usize| rows[stemmed[k].0].chords[stemmed[k].1].heads.iter().all(|h| h.kind == super::heads::HeadKind::Filled);
    // 干 k 往外续到高度 y 的那层杠；够得着的回真。`sides`：那层杠该在干的哪几侧
    let mut pull = |k: usize, y: f64, sides: &[i64]| {
        let (sp, mut st) = (stemmed[k].2, stem(k));
        if let Some((_, o)) = out.iter().find(|(m, _)| *m == k) {
            st = *o;
        }
        let tip = if st.up { st.top } else { st.bottom };
        let short = if st.up { tip as f64 - y } else { y - tip as f64 };
        let tol = (PATH_TOL * sp).round() as i64;
        let d = (PROBE * sp).round() as i64;
        let y = y.round() as i64;
        if short <= 0.0 || short > PULL_MAX * sp || !sides.iter().all(|s| (-tol..=tol).any(|dy| ink.at(st.x + s * d, y + dy) == INK)) {
            return;
        }
        // 干端与杠之间（两头各让开半道杠）
        let half = (0.3 * sp) as i64;
        let (a, b) = (y.min(tip) + half, y.max(tip) - half);
        let cap = (0.8 * sp) as i64;
        if sides.len() > 1 && (a..=b).any(|yy| ink.at(st.x, yy) == INK && super::stems::width_at(ink, st.x, yy, cap) > cap) {
            return;
        }
        *(if st.up { &mut st.top } else { &mut st.bottom }) = y;
        match out.iter_mut().find(|(m, _)| *m == k) {
            Some((_, o)) => *o = st,
            None => out.push((k, st)),
        }
    };
    // 中间的干：由里到外一层层续，里面那层够着了，外面那层从里面那层量起
    let mut mid: Vec<(usize, f64)> = Vec::new();
    for &(a, b, (xa, ya), (xb, yb)) in &links.crossed {
        let up = stem(a).up;
        if stem(b).up != up {
            continue;
        }
        for m in a + 1..b {
            if stemmed[m].0 == stemmed[a].0 && stemmed[m].0 == stemmed[b].0 && solid(m) && stem(m).up == up {
                let y = ya + (yb - ya) * (stem(m).x - xa) as f64 / (xb - xa).max(1) as f64;
                // 已连上里层的，这一条得在最外那层之外、不过一个杠距
                let sp = stemmed[m].2;
                let gap = |&v: &f64| if up { v - y } else { y - v };
                if links.full[m].is_empty() || (SAME_LAYER * sp..=NEXT_AT * sp).contains(&links.full[m].iter().map(gap).fold(f64::MAX, f64::min)) {
                    mid.push((m, y));
                }
            }
        }
    }
    let out_y = |&(m, y): &(usize, f64)| if stem(m).up { -y } else { y };
    mid.sort_by(|a, b| a.0.cmp(&b.0).then(out_y(a).total_cmp(&out_y(b))));
    mid.iter().for_each(|&(m, y)| pull(m, y, &[-1, 1]));
    for &(a, b, (xa, ya), (xb, yb)) in &links.crossed {
        let up = stem(a).up;
        if stem(b).up != up {
            continue;
        }
        let sp = stemmed[a].2;
        let dir = if up { -1.0 } else { 1.0 };
        let outer = |y: f64, y0: f64| (SAME_LAYER * sp..=NEXT_AT * sp).contains(&((y - y0) * dir));
        // 斜率照连上的那层
        for (_, &y) in right[a].1.iter().enumerate().filter(|&(ia, &y)| !links.right_used[a][ia] && outer(y, ya)) {
            let to = y + yb - ya;
            if connected(ink, (xa, y), (xb, to), sp) {
                pull(b, to, &[-1]);
            }
        }
        for (_, &y) in left[b].1.iter().enumerate().filter(|&(ib, &y)| !links.left_used[b][ib] && outer(y, yb)) {
            let to = y + ya - yb;
            if connected(ink, (xa, to), (xb, y), sp) {
                pull(a, to, &[1]);
            }
        }
        // 两头都没有更外的一层
        let none = |ys: &[f64], y0: f64| !ys.iter().any(|&y| (y - y0) * dir > SAME_LAYER * sp);
        if solid(a) && solid(b) && none(&right[a].1, ya) && none(&left[b].1, yb) {
            if let Some(off) = beyond_both(ink, (xa, ya), (xb, yb), dir, sp) {
                pull(a, ya + off, &[1]);
                pull(b, yb + off, &[-1]);
            }
        }
    }
    out
}

/// 连上的那层杠（两端给定）往外（`dir`）一个杠距处，是否另有一条与它平行、差不多厚的杠；回两层中心差多少。
/// 弧是弯的、谱线薄、歌词与别的声部的头不会沿一条直线铺满，都过不了「逐列有实墨、沿途厚度与里层相当」。
fn beyond_both<P: Probe + ?Sized>(ink: &P, (xa, ya): (i64, f64), (xb, yb): (i64, f64), dir: f64, sp: f64) -> Option<f64> {
    let n = xb - xa;
    if (n as f64) < sp {
        return None;
    }
    let at = |x: i64| ya + (yb - ya) * (x - xa) as f64 / n as f64;
    let thick = |off: f64| {
        let mut t: Vec<i64> = (0..=SAMPLES as i64).map(|k| xa + n * k / SAMPLES as i64).map(|x| run_thick(ink, x, at(x) + off)).collect();
        t.sort();
        // 沿途最薄的也得够厚：取四分位，容一两处断墨、压着谱线
        (t[t.len() / 4] as f64, t[t.len() / 2] as f64)
    };
    let inner = thick(0.0).1;
    let cover = |off: f64| (xa..=xb).filter(|&x| ink.at(x, (at(x) + off).round() as i64) == INK).count() as f64 / (n + 1) as f64;
    let (lo, hi) = ((SAME_LAYER * sp).ceil() as i64, (NEXT_AT * sp) as i64);
    // 两层之间得有白缝，否则是同一条厚杠
    let gap = (lo.min(inner as i64 / 2)..=hi).find(|&k| cover(k as f64 * dir) < 0.5)?;
    (gap.max(lo)..=hi)
        .map(|k| k as f64 * dir)
        .map(|off| (cover(off), off))
        .filter(|&(c, off)| {
            let (q, m) = thick(off);
            c >= TWIN_COVER && q >= TWIN_THICK.0 * inner && m <= TWIN_THICK.1 * inner
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, off)| off)
}

/// 压在谱线上的单符尾没有单认：按「谱线中间一段特别厚的实墨、贴着干端」收，收进来的多半是干脚擦着的弧、邻头的边和淡印的厚谱线，净亏。
///
/// 给一页各行谱的和弦记符杠层数与符尾数。整页的干一起找：跨谱表的连桁，杠两头的干分属上下两行谱。
pub fn tails<P: Probe + ?Sized>(ink: &P, rows: &mut [RowNotes], staves: &[Staff], line: f64) {
    // (行, 行内下标, 线距)，按干的 x 排
    let mut stemmed: Vec<(usize, usize, f64)> = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        stemmed.extend((0..row.chords.len()).filter(|&i| row.chords[i].stem.is_some()).map(|i| (r, i, staves[r].space())));
    }
    stemmed.sort_by_key(|&(r, i, _)| rows[r].chords[i].stem.unwrap().x);
    // 两侧都探不到杠的实心头音，干端往外续一截再探（与别的干连不成杠的，后面退回原样）
    let mut short: Vec<Option<super::Stem>> = vec![None; stemmed.len()];
    for (k, &(r, i, sp)) in stemmed.iter().enumerate() {
        let c = &rows[r].chords[i];
        if c.heads.iter().any(|h| h.kind != super::heads::HeadKind::Filled) || [false, true].iter().any(|&s| !probe(ink, c, sp, line, s, f64::MAX).1.is_empty()) {
            continue;
        }
        if let Some(st) = grown(ink, c, sp) {
            short[k] = rows[r].chords[i].stem.replace(st);
        }
    }
    let fat = std::cell::Cell::new(f64::MAX);
    // 不拆的（[左, 右]）
    let whole = std::cell::RefCell::new(vec![[false; 2]; stemmed.len()]);
    let probe = |k: usize, right: bool, rows: &[RowNotes]| {
        let (r, i, sp) = stemmed[k];
        let (x, mut runs) = probe(ink, &rows[r].chords[i], sp, line, right, if fat.get() < f64::MAX && !whole.borrow()[k][right as usize] { fat.get() * sp } else { f64::MAX });
        if short[k].is_some() {
            runs.retain(|&y| run_thick(ink, x, y) as f64 >= GROW_THICK * sp);
        }
        (x, runs)
    };
    let mut left: Vec<(i64, Vec<f64>)> = (0..stemmed.len()).map(|k| probe(k, false, rows)).collect();
    let mut right: Vec<(i64, Vec<f64>)> = (0..stemmed.len()).map(|k| probe(k, true, rows)).collect();
    let mut links = link(ink, &stemmed, &left, &right);
    // 知道了本页单道杠有多厚，粘死的双杠拆成两层再连一遍
    fat.set(fat_from(ink, &stemmed, [(&left, &links.left_used), (&right, &links.right_used)]));
    if fat.get() < f64::MAX {
        for k in 0..stemmed.len() {
            (left[k], right[k]) = (probe(k, false, rows), probe(k, true, rows));
        }
        links = link(ink, &stemmed, &left, &right);
        // 双杠两头一样厚：拆出来的两层没有都连到别的干上的是单道杠压着谱线、擦着弧，退回一层；对面那一头跟着落单，再看一遍
        loop {
            let mut back: Vec<(usize, usize)> = Vec::new();
            for k in 0..stemmed.len() {
                for (s, (x, ys), used) in [(0, &left[k], &links.left_used[k]), (1, &right[k], &links.right_used[k])] {
                    let split = ys.iter().any(|&y| run_thick(ink, *x, y) as f64 >= fat.get() * stemmed[k].2);
                    if split && !whole.borrow()[k][s] && used.iter().any(|u| !u) {
                        back.push((k, s));
                    }
                }
            }
            if back.is_empty() {
                break;
            }
            for (k, s) in back {
                whole.borrow_mut()[k][s] = true;
                *(if s == 0 { &mut left[k] } else { &mut right[k] }) = probe(k, s == 1, rows);
            }
            links = link(ink, &stemmed, &left, &right);
        }
    }
    if std::env::var_os("OMR_BEAM_DEBUG").is_some() {
        for (k, &(r, i, sp)) in stemmed.iter().enumerate() {
            let c = &rows[r].chords[i];
            let st = c.stem.unwrap();
            let t = |x: i64, ys: &[f64]| ys.iter().map(|&y| format!("{y:.0}/{:.2}", run_thick(ink, x, y) as f64 / sp)).collect::<Vec<_>>();
            eprintln!("干 行{r} x{} {}..{} {} 左{:?} 右{:?} 连{:.0?} sp{sp:.1} fat{:.2}", st.x, st.top, st.bottom, if st.up { "上" } else { "下" }, t(left[k].0, &left[k].1), t(right[k].0, &right[k].1), links.full[k], fat.get());
        }
    }
    // 已连成的杠作证，停在杠跟前的干续到杠上，再连一遍（续过去仍没多连上一层的退回原样）；
    // 一根续上了，它的邻干又有了凭据，一趟趟传下去，到没有一根多连上为止
    let mut given_up: Vec<usize> = Vec::new();
    for _ in 0..PULL_ROUNDS {
        let pulled: Vec<_> = pulled_to(ink, rows, &stemmed, &left, &right, &links).into_iter().filter(|(k, _)| !given_up.contains(k)).collect();
        if pulled.is_empty() {
            break;
        }
        let before: Vec<(usize, super::Stem, usize)> = pulled
            .into_iter()
            .map(|(k, st)| {
                let (r, i, _) = stemmed[k];
                (k, rows[r].chords[i].stem.replace(st).unwrap(), links.full[k].len())
            })
            .collect();
        let tried = before.len();
        for &(k, _, _) in &before {
            (left[k], right[k]) = (probe(k, false, rows), probe(k, true, rows));
        }
        links = link(ink, &stemmed, &left, &right);
        let back: Vec<_> = before.into_iter().filter(|&(k, _, n)| links.full[k].len() <= n).collect();
        for &(k, st, _) in &back {
            let (r, i, _) = stemmed[k];
            rows[r].chords[i].stem = Some(st);
            (left[k], right[k]) = (probe(k, false, rows), probe(k, true, rows));
            given_up.push(k);
        }
        if !back.is_empty() {
            links = link(ink, &stemmed, &left, &right);
        }
        if back.len() == tried {
            break;
        }
    }
    let Links { mut full, mut left_used, mut right_used, crossed } = links;
    // 续过的干没连成杠：退回量到的干端
    for (k, st) in short.iter().enumerate().filter(|(k, _)| full[*k].is_empty()) {
        if st.is_some() {
            let (r, i, _) = stemmed[k];
            rows[r].chords[i].stem = *st;
            (left[k].1, right[k].1) = (Vec::new(), Vec::new());
            (left_used[k], right_used[k]) = (Vec::new(), Vec::new());
        }
    }
    let mut through: Vec<(usize, usize)> = Vec::new();
    // 一层都没连上的干；杠有几层就记几层
    let bare: Vec<bool> = full.iter().map(|f| f.is_empty()).collect();
    let tips: Vec<super::Stem> = stemmed.iter().map(|&(r, i, _)| rows[r].chords[i].stem.unwrap()).collect();
    // 杠从中间一根同行干的干身上穿过去（干端越过杠没多远、干端探不到杠：干顶粘着连音数字之类）：这根干也挂在这条杠上
    for &(a, b, (xa, ya), (xb, yb)) in &crossed {
        for m in a + 1..b {
            let (r, i, sp) = stemmed[m];
            if r != stemmed[a].0 || r != stemmed[b].0 || !bare[m] {
                continue;
            }
            let st = tips[m];
            let y = ya + (yb - ya) * (st.x - xa) as f64 / (xb - xa).max(1) as f64;
            let over = if st.up { y - st.top as f64 } else { st.bottom as f64 - y };
            // 干左右两侧紧挨着都有杠的墨（连通只是借这根干的墨连过去的不算）
            let d = (PROBE * sp).round() as i64;
            let tol = (PATH_TOL * sp).round() as i64;
            let beam_at = |x: i64| (-tol..=tol).any(|dy| ink.at(x, y.round() as i64 + dy) == INK);
            if over > 0.0 && over <= CROSS_OVER * sp && y > st.top as f64 && y < st.bottom as f64 && beam_at(st.x - d) && beam_at(st.x + d) {
                full[m].push(y);
                through.push((a, m));
                // 干停在杠上：越过去的那截是别的墨，截掉
                let s = rows[r].chords[i].stem.as_mut().unwrap();
                let first = full[m].len() == 1;
                let y = y.round() as i64;
                if s.up {
                    s.top = if first { y } else { s.top.min(y) };
                } else {
                    s.bottom = if first { y } else { s.bottom.max(y) };
                }
            }
        }
    }
    // 杠组：连上的两根干、杠穿过的干与杠的左端干同组（并查集，组号按最左一根干的次序从 1 起）
    let mut up: Vec<usize> = (0..stemmed.len()).collect();
    fn root(up: &mut [usize], mut k: usize) -> usize {
        while up[k] != k {
            up[k] = up[up[k]];
            k = up[k];
        }
        k
    }
    for (a, b) in crossed.iter().map(|&(a, b, _, _)| (a, b)).chain(through.iter().copied()) {
        let (ra, rb) = (root(&mut up, a), root(&mut up, b));
        up[ra.max(rb)] = ra.min(rb);
    }
    let mut group = vec![0u32; stemmed.len()];
    let mut next = 0u32;
    for k in 0..stemmed.len() {
        if full[k].is_empty() {
            continue;
        }
        let r = root(&mut up, k);
        if group[r] == 0 {
            next += 1;
            group[r] = next;
        }
        group[k] = group[r];
    }
    // 各干没连上的断杠朝哪边伸：(朝右, 朝左)
    let mut stub_side = vec![(false, false); stemmed.len()];
    for (k, &(r, i, sp)) in stemmed.iter().enumerate() {
        let c = &mut rows[r].chords[i];
        c.beam = group[k];
        c.hooked = 0;
        if full[k].is_empty() {
            // 没有符杠：右侧的厚墨段是符尾；PROBE 处变细漏掉时再贴近干根部探一次，并确认外侧仍有实墨
            // 符尾只往干右边伸；左侧探列同一高度也有墨的是横穿干端的一笔（干端插进歌词行碰着字的横画，欢然颂主「圣」），
            // 不算符尾。左侧只看有没有墨、不要求厚墨段：字的横画在干左边常连着竖笔，墨段长得过不了厚度上限
            // （符尾不拆层：没有同组的干作证，厚的多半是贴着干的别的墨）
            if fat.get() < f64::MAX {
                right[k].1 = self::probe(ink, c, sp, line, true, f64::MAX).1;
            }
            let tol = (PATH_TOL * sp).round() as i64;
            let crossed = |y: f64| (-tol..=tol).any(|dy| ink.at(left[k].0, y.round() as i64 + dy) == INK);
            let mut n = right[k].1.iter().filter(|&&y| !crossed(y)).count();
            if n == 0 && right[k].1.is_empty() {
                let d_near = (FLAG_PROBE * sp).round().max(2.0) as i64;
                let x_far = right[k].0;
                let tol = (0.3 * sp).round() as i64;
                let near = probe_at(ink, c, sp, line, d_near, f64::MAX).1;
                n = near.into_iter().filter(|&y| (-tol..=tol).any(|dy| ink.at(x_far, y.round() as i64 + dy) == crate::frame::ink::INK)).count();
            }
            c.tails = n.min(4) as u8;
            c.beamed = false;
            continue;
        }
        // 层：连上的，加没连上的断杠；左右两侧的同一条只算一层。
        // 断杠只朝组里伸（组末音的朝左、组首音的朝右）：朝组外那侧（那边没有同组的干）的「断杠」是从干端旁掠过的弧线之类
        let (has_right, has_left) = (stemmed.iter().enumerate().skip(k + 1).any(|(m, _)| group[m] == group[k]), (0..k).any(|m| group[m] == group[k]));
        let mut layers = full[k].clone();
        let r_open = right_used[k].iter().map(|u| !u && has_right);
        let l_open = left_used[k].iter().map(|u| !u && has_left);
        let stubs = right[k].1.iter().map(|&y| (right[k].0, y)).zip(r_open.clone()).chain(left[k].1.iter().map(|&y| (left[k].0, y)).zip(l_open.clone())).filter(|(_, u)| *u).map(|(p, _)| p);
        // 断杠是副杠，总在连上的那条主杠朝头的一侧；比主杠还靠外、又在干端以外的是擦着杠过去的弧
        let st = c.stem.unwrap();
        let outer = full[k].iter().copied().fold(if st.up { f64::MAX } else { f64::MIN }, |m, y| if st.up { m.min(y) } else { m.max(y) });
        // 弧的一端正顶着干梢时干量到弧上，弧就在干端以内：外侧的断杠还得和主杠差不多厚
        let main = full[k].iter().map(|&y| run_thick(ink, right[k].0, y).max(run_thick(ink, left[k].0, y))).max().unwrap_or(0) as f64;
        let stubs = stubs
            .filter(|&(x, y)| {
                let (inner, on_stem) = if st.up { (y >= outer, y >= st.top as f64) } else { (y <= outer, y <= st.bottom as f64) };
                inner || on_stem && run_thick(ink, x, y) as f64 >= STUB_THICK * main
            })
            .map(|(_, y)| y);
        stub_side[k] = (r_open.clone().any(|u| u), l_open.clone().any(|u| u));
        layers.extend(stubs);
        layers.sort_by(f64::total_cmp);
        layers.dedup_by(|a, b| (*a - *b).abs() < SAME_LAYER * sp);
        c.tails = layers.len().min(4) as u8;
        c.beamed = true;
    }
    // 断杠朝着同组的邻干伸、邻干层数少：记到邻干上（满拍裁决把它当「短一档」的证据，见 `Chord::hooked`）
    for (k, &(r, i, _)) in stemmed.iter().enumerate() {
        let (to_right, to_left) = stub_side[k];
        let g = group[k];
        if g == 0 {
            continue;
        }
        let n = rows[r].chords[i].tails;
        let next = (k + 1..stemmed.len()).find(|&m| group[m] == g);
        let prev = (0..k).rev().find(|&m| group[m] == g);
        for m in [to_right.then_some(next).flatten(), to_left.then_some(prev).flatten()].into_iter().flatten() {
            let (rm, im, _) = stemmed[m];
            let c = &mut rows[rm].chords[im];
            if c.tails < n {
                c.hooked = c.hooked.max(n);
            }
        }
    }
}

/// 落在杠里的头（[`in_beam`]）：两根干隔这么远以内、干长至少这么多，头离干端连线往外、往里不过这么多，
/// 沿途在头那个高度上下各这么多里墨
/// 够这么厚的列至少占这么多（相对线距；最后一个是比例）。要量厚度：加线上相邻两拍的真头由加线接成一道，
/// 有墨就算会把它们当杠摘掉（主！我要遇見祢 p7），加线只有一丝。
const IN_BEAM_SPAN: (f64, f64) = (0.8, 6.0);
const IN_BEAM_STEM: f64 = 2.2;
const IN_BEAM_AT: (f64, f64) = (0.4, 1.7);
const IN_BEAM_HALF: f64 = 0.3;
const IN_BEAM_THICK: f64 = 0.25;
const IN_BEAM_COVER: f64 = 0.9;

/// 干的自由端。
fn tip(s: &super::Stem) -> f64 {
    if s.up { s.top as f64 } else { s.bottom as f64 }
}

/// 根上有头的干（行，干），按行、x 排。
pub(super) fn rooted(all: &[(super::Head, Option<super::Stem>)], staves: &[Staff]) -> Vec<(usize, super::Stem)> {
    let mut stems: Vec<(usize, super::Stem)> = all
        .iter()
        .filter_map(|(h, st)| {
            let st = (*st)?;
            ((h.y - tip(&st)).abs() >= IN_BEAM_STEM * staves[h.staff].space()).then_some((h.staff, st))
        })
        .collect();
    stems.sort_by_key(|(si, s)| (*si, s.x));
    stems
}

/// 与两根干的干端连线平行、纵向差 `off` 的那条线上，有没有一条墨从这根干一路铺到那根干。
fn laid<P: Probe + ?Sized>(ink: &P, a: &super::Stem, b: &super::Stem, off: f64, sp: f64) -> bool {
    let half = (IN_BEAM_HALF * sp).round() as i64;
    let thick = ((IN_BEAM_THICK * sp).round() as usize).max(2);
    let slope = (tip(b) - tip(a)) / (b.x - a.x).max(1) as f64;
    let (x0, x1) = (a.x + 2, b.x - 2);
    let hit = (x0..=x1)
        .filter(|&x| {
            let y = (tip(a) + slope * (x - a.x) as f64 + off).round() as i64;
            (y - half..=y + half).filter(|&y| ink.at(x, y) == INK).count() >= thick
        })
        .count();
    hit as f64 >= IN_BEAM_COVER * (x1 - x0 + 1) as f64
}

/// 干整根没印出来的实心头，照杠补一根：同行左右各一根同向、根上有头的干，两根干的干端附近各有一段厚墨、沿直线一路铺满（杠），
/// 头的正经那一侧（朝上在右缘、朝下在左缘）落在两根干之间，头心离杠有一根干的长短，那一列上还留着几点墨。
/// 只有一侧有现成的干时，杠从那根干铺到头的干这一列也算：影印浅的本子一组杠常只剩一根干，或者这个头就是杠的尽头（破碎 p4）。
/// `clear`：头分够得上本页中位数的，干那一列一点墨不留也补（同上，干整根印没了）；分低的是糊图、网点里成团的杂墨，要看留墨（愛）。
/// 干端量得不准（印断的干），故杠的两头从干旁的厚墨段取，不拿干端连线当杠。`stems`：[`rooted`] 排好的。
#[allow(clippy::too_many_arguments)]
pub fn under_beam<P: Probe + ?Sized>(ink: &P, stems: &[(usize, super::Stem)], h: &super::Head, edges: (i64, i64), clear: bool, sp: f64, line: f64) -> Option<super::Stem> {
    let row: Vec<&super::Stem> = stems.iter().filter(|(si, _)| *si == h.staff).map(|(_, s)| s).collect();
    let d = (PROBE * sp).round() as i64;
    let runs = |s: &super::Stem, x: i64| {
        let (y, r) = (tip(s) as i64, (FIRST_AT * sp) as i64);
        thick_runs(ink, x, y - r, y + r, sp, line, s.x, f64::MAX)
    };
    [true, false].into_iter().find_map(|up| {
        let x = if up { edges.1 } else { edges.0 };
        let side = |s: &&&super::Stem| s.up == up && (s.x - x).abs() as f64 > IN_BEAM_SPAN.0 * sp;
        let a = row.iter().filter(side).filter(|s| s.x < x).next_back().map(|s| (s.x + d, runs(s, s.x + d)));
        let b = row.iter().filter(side).find(|s| s.x > x).map(|s| (s.x - d, runs(s, s.x - d)));
        // 头心离杠多远；几道杠取最外一道
        let long = |y: f64| if up { h.y - y } else { y - h.y };
        let outer = |ys: Vec<f64>| ys.into_iter().filter(|&y| (IN_BEAM_STEM * sp..=UNDER_FAR * sp).contains(&long(y))).max_by(|&p, &q| long(p).total_cmp(&long(q)));
        // 杠从一头 (xa, ya) 铺到另一头 (xb, yb)，在头的干那一列上的高度
        let laid = |xa: i64, ya: &[f64], xb: i64, yb: &[f64]| {
            let w = (xb - xa).max(1) as f64;
            if w > UNDER_SPAN * sp {
                return None;
            }
            let on = |(p, q): (f64, f64)| ((q - p).abs() <= SLOPE_MAX * w && solid_share(ink, (xa, p), (xb, q)) >= IN_BEAM_COVER).then(|| p + (q - p) * (x - xa) as f64 / w);
            outer(ya.iter().flat_map(|&p| yb.iter().map(move |&q| (p, q))).filter_map(on).collect())
        };
        // 只有一侧有现成的干：从那根干铺到头的干这一列
        let here = |(xs, ys): &(i64, Vec<f64>)| {
            let reach = SLOPE_MAX * (xs - x).abs() as f64 + d as f64;
            let xx = x + (xs - x).signum();
            let mut out: Vec<f64> = ys.iter().flat_map(|&y| thick_runs(ink, xx, (y - reach) as i64, (y + reach) as i64, sp, line, xx, f64::MAX)).collect();
            out.dedup();
            (xx, out)
        };
        let both = a.as_ref().zip(b.as_ref()).and_then(|((xa, ya), (xb, yb))| laid(*xa, ya, *xb, yb));
        let one = || {
            let left = a.as_ref().and_then(|e| {
                let (xx, ys) = here(e);
                laid(e.0, &e.1, xx, &ys)
            });
            left.or_else(|| {
                let e = b.as_ref()?;
                let (xx, ys) = here(e);
                laid(xx, &ys, e.0, &e.1)
            })
        };
        let y = both.or_else(one)?;
        let (y, cy) = (y.round() as i64, h.y.round() as i64);
        let (from, to) = (y.min(cy) + (0.5 * sp) as i64, y.max(cy) - (0.6 * sp) as i64);
        let trace = (from..=to).filter(|&yy| (-1..=1).any(|dx| ink.at(x + dx, yy) == INK)).count() as f64;
        (clear || trace >= UNDER_TRACE * (to - from + 1) as f64).then(|| super::Stem { x, top: if up { y } else { cy }, bottom: if up { cy } else { y }, up })
    })
}

/// [`under_beam`]：头心离杠最远这么多（相对线距）。
const UNDER_FAR: f64 = 6.0;
/// [`under_beam`]：左右两根干最远隔这么多。
const UNDER_SPAN: f64 = 9.0;
/// [`under_beam`]：干那一列上头与杠之间有墨的行至少占这么多（干多在与谱线相交处留着几点）；网点印的杂墨被认成的头那一列几乎全空。
/// 头分够高的不看这一条。
const UNDER_TRACE: f64 = 0.25;

/// 符杠的墨里认出的头摘掉。网点印的斜杠横纹深浅不匀，局部一团够得上实心头、网眼又像空心头的孔，
/// 干也现成（杠上每根干的梢都在那儿），头型模板分不开。看它在不在杠上：两根同向的干，头落在两个自由端的连线附近，
/// 过头心与这条连线平行的一条墨从这根干一路铺到那根干。真的符头两旁是空的，铺不满。
pub fn in_beam<P: Probe + ?Sized>(ink: &P, all: &mut Vec<(super::Head, Option<super::Stem>)>, staves: &[Staff]) {
    let stems = rooted(all, staves);
    all.retain(|(h, _)| {
        let sp = staves[h.staff].space();
        let on = |a: &super::Stem, b: &super::Stem| {
            let len = (b.x - a.x) as f64;
            let slope = (tip(b) - tip(a)) / len;
            if a.up != b.up || len < IN_BEAM_SPAN.0 * sp || len > IN_BEAM_SPAN.1 * sp || slope.abs() > SLOPE_MAX || h.x < a.x as f64 - 0.7 * sp || h.x > b.x as f64 + 0.7 * sp {
                return false;
            }
            // 往头的方向为正
            let off = h.y - tip(a) - slope * (h.x - a.x as f64);
            let inward = if a.up { off } else { -off };
            if inward < -IN_BEAM_AT.0 * sp || inward > IN_BEAM_AT.1 * sp {
                return false;
            }
            laid(ink, a, b, off, sp)
        };
        !stems.iter().enumerate().any(|(i, (si, a))| *si == h.staff && stems[i + 1..].iter().take_while(|(sj, b)| sj == si && (b.x - a.x) as f64 <= IN_BEAM_SPAN.1 * sp).any(|(_, b)| on(a, b)))
    });
}

/// 印花了的杠（[`faded`]）：墨带半高、干端往外最远找这么多、往头的方向最多退这么多（相对线距）、最陡的斜率。
const FADED_HALF: f64 = 0.35;
const FADED_FAR: f64 = 3.0;
const FADED_NEAR: f64 = 0.5;
const FADED_SLOPE: f64 = 0.35;
/// 墨带上有墨的列占比下限；有墨的列里同列上下两半都有墨的占比下限；中间最长的一段空白（相对线距）。
const FADED_COVER: f64 = 0.5;
const FADED_EDGE: f64 = 0.5;
const FADED_HOLE: f64 = 2.0;
/// 有墨的列里同列断成上下两截（两道边夹着白）的占比下限；不到这么多的要整条铺满（有墨的列占比下限）。
const FADED_SPLIT: f64 = 0.25;
const FADED_SOLID: f64 = 0.9;
/// 干端到墨带之间那截有墨的行占比下限；带的外侧、两端之外有墨的列占比上限。
const FADED_STEM: f64 = 0.3;
const FADED_CLEAR: f64 = 0.15;
/// 一组最多几根干。
const FADED_NOTES: usize = 8;

/// **印花了的杠**：影印本上有的杠只剩上下两道断续的细边、中间漏白，干也在谱表外断成一串点，照厚墨段一处都探不到，
/// 整行八分都读成四分（Lord, Tune Our Hearts 的钢琴行）。[`tails`] 之后对没连上杠的实心头再找一遍，认的是杠与干的位置关系：
/// - 一条直的稀疏墨带，左端齐在首干、右端齐在末干，两端之外那一截是空的（圆滑线的端点齐在头上，歌词、力度不跟干对齐）；
/// - 带的上半、下半**在同一列上**都有墨（单独一道细线是房子线、延长线之类；上下两半各算各的占比不行——圆滑线斜穿墨带时
///   前一段墨在上半、后一段在下半，两边都够数），朝外一侧干净（字的横画上下还有别的笔画）；
/// - 要么两道边夹着白（同列断成两截），要么整条实心、从首干铺满到末干：贴着干端的圆滑线是一整道墨，没有夹白，
///   弯出带外又铺不满；
/// - 首末两根干从干端断续地伸到带上，中间的干同向、干端都在带的里侧。
///
/// 长的组先认，认下的只记一层：花成这样分不出第二层。
///
/// 没解的：干端伸进歌词行时，几个字的横画凑巧连成一道夹白的带，会误当成杠（永恒的主）。试过要求带的里侧也干净，分不开——
/// 第二层杠、头本身就在里侧，真杠里侧有墨的列从零到九成都有。
pub fn faded<P: Probe + ?Sized>(ink: &P, rows: &mut [RowNotes], staves: &[Staff]) {
    let mut group = rows.iter().flat_map(|r| &r.chords).map(|c| c.beam).max().unwrap_or(0);
    for (row, staff) in rows.iter_mut().zip(staves) {
        let sp = staff.space();
        let mut order: Vec<usize> = (0..row.chords.len()).filter(|&i| row.chords[i].stem.is_some()).collect();
        order.sort_by_key(|&i| row.chords[i].stem.unwrap().x);
        for n in (2..=FADED_NOTES).rev() {
            for w in order.windows(n) {
                let stems: Vec<super::Stem> = w.iter().map(|&i| row.chords[i].stem.unwrap()).collect();
                let plain = |i: usize| !row.chords[i].beamed && row.chords[i].heads.iter().all(|h| h.kind == super::heads::HeadKind::Filled);
                if !w.iter().all(|&i| plain(i)) || stems.iter().any(|s| s.up != stems[0].up) || stems.windows(2).any(|p| (p[1].x - p[0].x) as f64 > SPAN_MAX * sp) {
                    continue;
                }
                let Some((ya, yb)) = faded_band(ink, &stems, sp) else { continue };
                group += 1;
                let (xa, xb) = (stems[0].x, stems[n - 1].x);
                for &i in w {
                    let c = &mut row.chords[i];
                    (c.tails, c.beamed, c.beam) = (1, true, group);
                    let st = c.stem.as_mut().unwrap();
                    let y = (ya + (yb - ya) * (st.x - xa) as f64 / (xb - xa) as f64).round() as i64;
                    if st.up { st.top = y } else { st.bottom = y }
                }
            }
        }
    }
}

/// 首末两根干之间的稀疏墨带（[`faded`]）：两端的中心 y。
fn faded_band<P: Probe + ?Sized>(ink: &P, stems: &[super::Stem], sp: f64) -> Option<(f64, f64)> {
    let (a, b) = (stems[0], stems[stems.len() - 1]);
    let out = if a.up { -1.0 } else { 1.0 };
    let tip = |s: &super::Stem| if s.up { s.top } else { s.bottom } as f64;
    let step = (0.12 * sp).max(1.0);
    let half = (FADED_HALF * sp).round() as i64;
    let len = b.x - a.x;
    if (len as f64) < sp {
        return None;
    }
    let has = |x: i64, y0: i64, y1: i64| (y0..=y1).any(|y| ink.at(x, y) == INK);
    let runs = |x: i64, y0: i64, y1: i64| (y0..=y1).filter(|&y| ink.at(x, y) == INK && (y == y0 || ink.at(x, y - 1) != INK)).count();
    // 干端断续伸到 `y`：那截有墨的行（容左右两列）
    let reaches = |s: &super::Stem, y: f64| {
        let (y0, y1) = (y.min(tip(s)) as i64 + half, y.max(tip(s)) as i64);
        let (y0, y1) = if s.up { (y0, y1) } else { (y0 - half, y1 - half) };
        let n = (y0..y1).filter(|&yy| (s.x - 2..=s.x + 2).any(|x| ink.at(x, yy) != BG)).count();
        y1 <= y0 || n as f64 >= FADED_STEM * (y1 - y0) as f64
    };
    let spots = |s: &super::Stem| -> Vec<f64> {
        let n = ((FADED_FAR + FADED_NEAR) * sp / step) as i64;
        (0..=n).map(|k| tip(s) + out * (k as f64 * step - FADED_NEAR * sp)).filter(|&y| reaches(s, y)).collect()
    };
    let (sa, sb) = (spots(&a), spots(&b));
    let share = |n: i64, d: i64| n as f64 / d.max(1) as f64;
    // 两端之外那一截（离干半格到一格半）
    let side = |x0: i64, x1: i64, y: i64| share((x0..=x1).filter(|&x| has(x, y - half, y + half)).count() as i64, x1 - x0 + 1);
    let (near, far) = ((0.4 * sp) as i64, (1.4 * sp) as i64);
    let mut best: Option<(f64, f64, f64)> = None;
    for &ya in &sa {
        if side(a.x - far, a.x - near, ya.round() as i64) > FADED_CLEAR {
            continue;
        }
        for &yb in &sb {
            if (yb - ya).abs() > FADED_SLOPE * len as f64 {
                continue;
            }
            let at = |x: i64| ya + (yb - ya) * (x - a.x) as f64 / len as f64;
            // 中间的干停在带的里侧
            if stems.iter().any(|s| (tip(s) - at(s.x)) * out > FADED_NEAR * sp || (at(s.x) - tip(s)) * out > FADED_FAR * sp) {
                continue;
            }
            if side(b.x + near, b.x + far, yb.round() as i64) > FADED_CLEAR {
                continue;
            }
            let (mut both, mut split, mut any, mut outer, mut hole, mut worst) = (0, 0, 0, 0, 0, 0);
            let (o0, o1) = ((half as f64 * 1.6) as i64, sp as i64);
            for x in a.x + 2..=b.x - 2 {
                let y = at(x).round() as i64;
                let (u, l) = (has(x, y - half, y - 1), has(x, y + 1, y + half));
                both += (u && l) as i64;
                split += (runs(x, y - half, y + half) > 1) as i64;
                let hit = u || l || has(x, y, y);
                any += hit as i64;
                hole = if hit { 0 } else { hole + 1 };
                worst = worst.max(hole);
                outer += if a.up { has(x, y - o1, y - o0) } else { has(x, y + o0, y + o1) } as i64;
            }
            let n = len - 3;
            if share(any, n) < FADED_COVER || share(outer, n) > FADED_CLEAR || worst as f64 > FADED_HOLE * sp {
                continue;
            }
            if share(both, any) < FADED_EDGE || (share(split, any) < FADED_SPLIT && share(any, n) < FADED_SOLID) {
                continue;
            }
            let score = share(any, n) + share(both, n) - share(outer, n);
            if best.is_none_or(|(s, _, _)| score > s) {
                best = Some((score, ya, yb));
            }
        }
    }
    best.map(|(_, ya, yb)| (ya, yb))
}

/// 单独一个和弦（点原图补认）的符杠 / 符尾层数：没有别的干可连，干端左右两侧的厚墨层都算——杠连向左边的（一组的末音）也认得出。
pub fn lone_tails<P: Probe + ?Sized>(ink: &P, c: &Chord, sp: f64, line: f64) -> u8 {
    if c.stem.is_none() {
        return 0;
    }
    let mut ys = probe(ink, c, sp, line, false, f64::MAX).1;
    ys.extend(probe(ink, c, sp, line, true, f64::MAX).1);
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < SAME_LAYER * sp);
    ys.len().min(4) as u8
}
