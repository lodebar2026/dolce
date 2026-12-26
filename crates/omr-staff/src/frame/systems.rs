//! **系统**：哪几行谱同时演奏。两行谱之间左端那条系统线（或方括号、花括号）的墨连着，就是同一个系统。
//!
//! 不按连通块认括号：方括号的粗竖笔、上下衬线、细系统线连成一块又太宽，拆开又各只罩两行；而「墨连不连着」不受碎块影响——
//! 直接在两行之间的缝里逐行数左端那一小条窗口里有没有墨。窗口只开在谱行左缘（往外几格、往里半格）：歌词、力度都在更右边，
//! 页边框在更左边，都进不来。淡得断成虚线的系统线再看松阈值图里贴着左端的那一根。左端标记没印出来的单行按间距并回去。
use dolce_omr_core::image::Binary;
use dolce_omr_core::sheet::element::{Probe, BG};
use dolce_omr_core::sheet::{Staff, Unit};
use serde::{Deserialize, Serialize};

/// 左端窗口：谱行左缘往外几格（谱线在谱号处断开时左端会量到谱号右边，系统线离它近三格）、往里几格。
const LEFT_OUT: f64 = 3.5;
const LEFT_IN: f64 = 0.5;
/// 缝里窗口有墨的行占这几成算连着。
const LINK_FRAC: f64 = 0.9;
/// 挨着单线谱、两行左端对齐（不过 `ONE_ALIGN` 格）时只要这几成（单线谱上沿按补出的第一线算，系统线在这段常断）。
const LINK_FRAC_ONE: f64 = 0.6;
const ONE_ALIGN: f64 = 1.0;
/// 松阈值图上看贴着左端的那一根：左端往外几格起找最强的一列；够 `LINK_FRAC` 照算，只到 `SOFT_FRAC` 的要比标准图多出 `SOFT_GAIN`。
/// 窗口要窄：两个系统之间页边的竖线（离左端三格多）松图上也成列。
const SOFT_OUT: f64 = 1.0;
const SOFT_FRAC: f64 = 0.6;
const SOFT_GAIN: f64 = 0.3;
/// 系统线淡成虚线：两行左端之间最满的一列（左右各宽一列），有墨的行过这几成、且最长一段空白不到 `DASH_GAP` 格（括号钩之间的白有一格半）。
const DASH_INK: f64 = 0.5;
const DASH_GAP: f64 = 0.8;
/// 顺着虚线走时每行允许的平均横漂（扫描错切的竖线几十分之一）。
const DASH_DRIFT: f64 = 0.06;
/// 两行左端差在这么多格以内，才在两个左端之间整段找那条线（差得远的是缩进不同的两个系统，只看上面那行的）。
const DASH_DX: f64 = 6.0;
/// 左端标记断开的单行：与相邻组的空白小于本页多行系统之间最小空白的这么多倍，并过去。
const BREAK_GAP: f64 = 0.8;

/// 一个系统：几行谱（`staves` 的下标，自上而下）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct System {
    pub staves: Vec<usize>,
    /// 由左端标记连起来的（否则是单行，或按间距并的）。
    pub linked: bool,
    /// 花括号括着的两行：上面那行在 `staves` 里的下标（下面那行是它的下一个）。
    #[serde(default)]
    pub braces: Vec<usize>,
    /// 行首方括号括着的谱行（页内谱行下标）：人声组、乐器组。只有矢量路线认，位图路线恒空（＝没有这项证据）。
    #[serde(default)]
    pub bracketed: Vec<usize>,
}

/// 左端那一处的首末线 y。
fn edge(s: &Staff) -> (f64, f64) {
    (s.top(s.left), s.bottom(s.left))
}

/// 把一页的谱行分成系统（`staves` 自上而下）。`soft`：松阈值图（与 `bin` 同尺寸才用）。
pub fn find_systems<P: Probe + ?Sized>(bin: &P, soft: Option<&Binary>, staves: &[Staff], unit: &Unit) -> Vec<System> {
    if staves.is_empty() {
        return vec![];
    }
    let sp = unit.space;
    let soft = soft.filter(|s| s.w == bin.width() && s.h == bin.height());
    let mut lefts: Vec<f64> = staves.iter().map(|s| s.left).collect();
    lefts.sort_by(f64::total_cmp);
    let med_left = lefts[lefts.len() / 2];
    let mut groups: Vec<Vec<usize>> = vec![vec![0]];
    for i in 1..staves.len() {
        let (a, b) = (&staves[i - 1], &staves[i]);
        let y0 = edge(a).1.round() as i64 + 1;
        let y1 = edge(b).0.round() as i64 - 1;
        let left = a.left.min(b.left);
        let x0 = ((left.min(med_left) - sp * LEFT_OUT).round() as i64).max(0);
        let x1 = ((left + sp * LEFT_IN).round() as i64).min(bin.width() as i64 - 1);
        let rows = (y0..=y1).filter(|&y| y >= 0 && (y as usize) < bin.height()).count();
        let frac = if (a.one_line || b.one_line) && (a.left - b.left).abs() <= sp * ONE_ALIGN { LINK_FRAC_ONE } else { LINK_FRAC };
        let std = if rows == 0 { 1.0 } else { (y0..=y1).filter(|&y| (x0..=x1).any(|x| bin.at(x, y) != BG)).count() as f64 / rows as f64 };
        // 窗口落在复印黑边的网点里（一行上碎成好多段；干净的窗里只有括号、系统线两三段）：处处有墨不说明什么，要有一根直的实线
        let speckled = rows > 0 && speckled(bin, (x0, x1), (y0, y1));
        let mut linked = if speckled { solid(bin, a, b, (x0, x1), (y0, y1)) } else { std >= frac };
        if speckled {
            // 松图、虚线两条退路在网点上同样处处成立，不用
        } else if !linked && rows > 0 {
            if let Some(sf) = soft {
                // 松图上贴着左端最强的一列（左右各宽一列）逐行有墨的成数
                let c0 = ((left - sp * SOFT_OUT).round() as i64).max(1);
                let best = (c0..=x1.min(sf.w as i64 - 2)).map(|x| (y0..=y1).filter(|&y| sf.ink(x, y) || sf.ink(x - 1, y) || sf.ink(x + 1, y)).count()).max().unwrap_or(0);
                let f = best as f64 / rows as f64;
                linked = f >= frac || (f >= frac.min(SOFT_FRAC) && f - std >= SOFT_GAIN);
            }
        }
        if !linked && !speckled {
            linked = dashed(bin, a, b, sp);
        }
        if std::env::var("OMR_SYS_DEBUG").is_ok() {
            eprintln!("行 {} / {}：左 {:.0} / {:.0}，窗 x{x0}~{x1} y{y0}~{y1}，标准图 {std:.2} → {linked}", i - 1, i, a.left, b.left);
        }
        if linked {
            groups.last_mut().unwrap().push(i);
        } else {
            groups.push(vec![i]);
        }
    }
    let mut out = join_by_gap(groups.into_iter().map(|g| System { linked: g.len() > 1, staves: g, braces: Vec::new(), bracketed: Vec::new() }).collect(), staves);
    for sys in out.iter_mut().filter(|s| s.linked) {
        let found: Vec<Option<f64>> = (0..sys.staves.len() - 1).map(|k| brace_cover(bin, &staves[sys.staves[k]], &staves[sys.staves[k + 1]])).collect();
        // 一行谱只在一个花括号里：紧挨着的两对都像（人声方括号的下钩与花括号的上臂接成一条），留墨满的那对，一样满的留靠下的
        let beats = |k: usize, other: Option<&Option<f64>>, tie: bool| other.copied().flatten().is_none_or(|o| found[k].is_some_and(|c| c > o || tie && c == o));
        sys.braces = (0..found.len()).filter(|&k| found[k].is_some() && beats(k, found.get(k + 1), false) && beats(k, k.checked_sub(1).and_then(|j| found.get(j)), true)).collect();
    }
    out
}

/// 窗里一行上的墨段数，逐行取中位过这个数就是落在网点里。
const SPECKLE_RUNS: usize = 4;

fn speckled<P: Probe + ?Sized>(bin: &P, (x0, x1): (i64, i64), (y0, y1): (i64, i64)) -> bool {
    let mut runs: Vec<usize> = (y0..=y1).map(|y| (x0..=x1).filter(|&x| bin.at(x, y) != BG && (x == x0 || bin.at(x - 1, y) == BG)).count()).collect();
    runs.sort_unstable();
    runs.get(runs.len() / 2).is_some_and(|&n| n > SPECKLE_RUNS)
}

/// 窗里有没有一根直的实线从上一行走到下一行：歪斜照两行左端的连线，单列逐行有墨过 `LINK_FRAC`（网点的列过不了）。
fn solid<P: Probe + ?Sized>(bin: &P, a: &Staff, b: &Staff, (x0, x1): (i64, i64), (y0, y1): (i64, i64)) -> bool {
    let k = (b.left - a.left) / (b.ys[2] - a.ys[2]).max(1.0);
    let rows = (y1 - y0 + 1).max(1) as f64;
    (x0..=x1).any(|x| (y0..=y1).filter(|&y| bin.at((x as f64 + k * (y - y0) as f64).round() as i64, y) != BG).count() as f64 / rows >= LINK_FRAC)
}

/// 括号的墨从系统线往左这么远起找（跳过系统线本身）、最远找到几格。
const MARK_NEAR: f64 = 0.35;
const MARK_FAR: f64 = 4.0;
/// 两行之间那一段有括号墨的行至少占这几成。
const MARK_COVER: f64 = 0.7;
/// 花括号的尖（两行之间）那一笔比两条臂（两行谱身中段）的横向中心至少近系统线这么多格。
/// 尖比臂还靠外的不是花括号：是声乐行方括号旁边的声部名、杂墨（合唱谱里真花括号一律靠里，靠外的都是误认）。
/// 合唱谱全部相邻两行量下来是两堆：直的在 0 上下、弯的在 0.4 上下，中间 0.1～0.14 最稀，切在那里。
const BRACE_BULGE: f64 = 0.14;

/// 上下相邻、左端连着的两行是不是花括号括着（钢琴大谱表）：逐行取紧贴系统线左边的那段墨的横向中心，
/// 花括号是弯的，两行之间那一段（尖）与两行谱身中段（臂）的中心差出一截（实测合唱谱：臂离系统线 1.2 格、尖 0.8 格，
/// 尖处紧贴系统线的是括号内侧那一笔）；方括号是一根直的粗竖笔，三处中心一样；只有系统线的，左边没墨。
/// 是的话回括号墨占的行数比例。
fn brace_cover<P: Probe + ?Sized>(bin: &P, a: &Staff, b: &Staff) -> Option<f64> {
    let m = marks(bin, a, b)?;
    (m.da >= BRACE_BULGE && m.db >= BRACE_BULGE).then_some(m.cover)
}

/// 两行左边的括号墨：占的行数比例，尖比上、下两条臂各靠里多少格。
struct Marks {
    cover: f64,
    da: f64,
    db: f64,
}

impl Marks {
    /// 直的：方括号那根粗竖笔。
    fn straight(&self) -> bool {
        self.da < BRACE_BULGE && self.db < BRACE_BULGE
    }
}

/// 量两行左边的括号墨，墨不到 `MARK_COVER` 或三处有一处没墨的回 `None`。
fn marks<P: Probe + ?Sized>(bin: &P, a: &Staff, b: &Staff) -> Option<Marks> {
    let sp = (a.space() + b.space()) / 2.0;
    // 系统线在 y 处的横坐标：过两行左端的直线。扫描件整页歪斜时上下两行左端能差出半格以上，拿一个横坐标当系统线，
    // 一头的臂量到系统线自己身上、另一头又量远了，弯与直就分不出来
    let ((ya, _), (_, yb)) = (edge(a), edge(b));
    let line_at = |y: f64| a.left + (b.left - a.left) * (y - ya) / (yb - ya).max(1.0);
    // 这一行紧贴系统线左边那段墨的中心（相对系统线）
    let center = |y: i64| -> Option<f64> {
        let line = line_at(y as f64);
        let (x_near, x_far) = ((line - sp * MARK_NEAR).round() as i64, ((line - sp * MARK_FAR).round() as i64).max(0));
        let mut x = x_near;
        while x >= x_far && bin.at(x, y) == BG {
            x -= 1;
        }
        if x < x_far {
            return None;
        }
        let r = x;
        while x >= x_far && bin.at(x, y) != BG {
            x -= 1;
        }
        Some((r + x + 1) as f64 / 2.0 - line)
    };
    let band = |y0: f64, y1: f64| -> (Vec<f64>, usize) {
        let ys: Vec<i64> = (y0.round() as i64..=y1.round() as i64).filter(|&y| y >= 0 && (y as usize) < bin.height()).collect();
        let cs: Vec<f64> = ys.iter().filter_map(|&y| center(y)).collect();
        (cs, ys.len())
    };
    let (at, ab) = edge(a);
    let (bt, bb) = edge(b);
    // 两行谱身的中段（上下各去掉四分之一）、两行之间的缝（中间一半）
    let (arm_a, na) = band(at + (ab - at) * 0.25, ab - (ab - at) * 0.25);
    let (arm_b, nb) = band(bt + (bb - bt) * 0.25, bb - (bb - bt) * 0.25);
    let (tip, nt) = band(ab + (bt - ab) * 0.25, bt - (bt - ab) * 0.25);
    let cover = (arm_a.len() + arm_b.len() + tip.len()) as f64 / (na + nb + nt).max(1) as f64;
    let med = |v: &[f64]| dolce_omr_core::geom::median(v, f64::NAN);
    let (ma, mb, mt) = (med(&arm_a), med(&arm_b), med(&tip));
    let m = Marks { cover, da: (mt - ma) / sp, db: (mt - mb) / sp };
    if std::env::var("OMR_BRACE_DEBUG").is_ok() {
        eprintln!("括号 y{:.0}~{:.0}：墨 {:.2}，臂 {:.2} / {:.2}、尖 {:.2}（格，相对系统线）", at, bb, cover, ma / sp, mb / sp, mt / sp);
    }
    (cover >= MARK_COVER && m.da.is_finite() && m.db.is_finite()).then_some(m)
}

/// 两行之间的系统线断成虚线（扫描件上人声方括号与钢琴大谱表之间那一截细线）：左端附近找墨最满的一列，
/// 墨过 `DASH_INK`、且最长一段空白不到 `DASH_GAP` 格——真正的系统间隔那一列是白的，两个系统挨得近时上一个括号的下钩、
/// 下一个括号的上钩把间隔两头填满，墨量过半、中间却隔着一格半的白。
fn dashed<P: Probe + ?Sized>(bin: &P, a: &Staff, b: &Staff, sp: f64) -> bool {
    let y0 = (edge(a).1 + sp * 0.5).round() as i64;
    let y1 = (edge(b).0 - sp * 0.5).round() as i64;
    if ((y1 - y0) as f64) < sp * 2.0 {
        return false;
    }
    let near = (a.left - b.left).abs() <= sp * DASH_DX;
    let (xa, xb) = if near { (a.left.min(b.left), a.left.max(b.left)) } else { (a.left, a.left) };
    let rows = (y1 - y0 + 1) as f64;
    // 竖线可能歪（扫描错切）：顺着墨走，每行可挪一列，总漂移不过 `DASH_DRIFT` × 行数
    let drift = (rows * DASH_DRIFT).max(2.0);
    ((xa - sp).round() as i64..=(xb + sp).round() as i64).any(|x0| {
        let (mut x, mut n, mut gap, mut worst) = (x0, 0usize, 0usize, 0usize);
        for y in y0..=y1 {
            let hit = [x, x - 1, x + 1].into_iter().find(|&xx| bin.at(xx, y) != BG);
            match hit {
                Some(xx) => {
                    x = xx;
                    n += 1;
                    gap = 0;
                    if ((x - x0).abs() as f64) > drift {
                        return false;
                    }
                }
                None => {
                    gap += 1;
                    worst = worst.max(gap);
                }
            }
        }
        n as f64 / rows >= DASH_INK && (worst as f64) < sp * DASH_GAP
    })
}


/// 左端标记断开的系统按间距并回去：系统间距取本页两个相邻多行系统之间最小的空白；单行与上下组的空白小于它的 `BREAK_GAP` 倍就并。
/// 不拿系统内最大空白当上限：人声行下面带歌词，系统内空白常比系统之间还大。
fn join_by_gap(gs: Vec<System>, staves: &[Staff]) -> Vec<System> {
    let gap = |a: &System, b: &System| {
        let (sa, sb) = (&staves[*a.staves.last().unwrap()], &staves[b.staves[0]]);
        edge(sb).0 - edge(sa).1
    };
    let inter = gs.windows(2).filter(|w| w[0].staves.len() > 1 && w[1].staves.len() > 1).map(|w| gap(&w[0], &w[1])).fold(f64::INFINITY, f64::min);
    if !inter.is_finite() {
        return gs;
    }
    let mut out: Vec<System> = Vec::new();
    for g in gs {
        if let Some(prev) = out.last_mut() {
            if (prev.staves.len() == 1 || g.staves.len() == 1) && gap(prev, &g) < inter * BREAK_GAP {
                prev.staves.extend(g.staves);
                continue;
            }
        }
        out.push(g);
    }
    out
}

/// 花括号没认出来的系统照本页的借：扫描件上那一笔常磨断、淡掉，而同一首曲子行数一样的系统编制也一样。
/// 同行数的系统里认出来的都括着同一对才借，本处的括号墨是直的（方括号）不借；只有两行的不借——
/// 前奏是钢琴、后面是女声男声各一行的谱，两种系统都是两行。
pub fn lend_braces<P: Probe + ?Sized>(bin: &P, systems: &mut [System], staves: &[Staff]) {
    for k in 0..systems.len() {
        let s = &systems[k];
        if !s.linked || !s.braces.is_empty() || s.staves.len() < 3 {
            continue;
        }
        let mut like = systems.iter().filter(|o| o.staves.len() == s.staves.len() && !o.braces.is_empty()).map(|o| &o.braces);
        let Some(first) = like.next().filter(|b| like.all(|o| o == *b)) else { continue };
        if first.iter().all(|&u| !marks(bin, &staves[s.staves[u]], &staves[s.staves[u + 1]]).is_some_and(|m| m.straight())) {
            systems[k].braces = first.clone();
        }
    }
}

/// 两组小节线算「逐根对得上」：至少这么多根。
const TWIN_BARS: usize = 2;
/// 折正歪斜后同一根小节线上下两行最多差这么多格。
const TWIN_TOL: f64 = 0.6;
/// 接缝的空白至多是足行系统同一处的这么多倍。
const SEAM_TOL: f64 = 1.25;

/// 两个系统并成一个（花括号各自留着，跨两个系统的那一处不算）。
pub fn merge_systems(a: &System, b: &System) -> System {
    let n = a.staves.len();
    System { staves: a.staves.iter().chain(&b.staves).copied().collect(), linked: true, braces: a.braces.iter().copied().chain(b.braces.iter().map(|k| k + n)).collect(), bracketed: a.bracketed.iter().chain(&b.bracketed).copied().collect() }
}

/// 系统线断了的系统按小节线并回去：上下相邻两组谱，行末以内的小节线至少 `TWIN_BARS` 根、
/// 折正歪斜后一根不差地同 x（一边漏认的回原图验墨）——一个系统的小节线是对着排的，两个系统各排各的，几根全撞上多半是同一个系统。
/// 一小节一样宽的谱两个系统也撞得上，再加两条：并完的行数不超过本页别的系统里最大的；
/// 两组里不能都有花括号，也不能上下都像钢琴（前奏、间奏一页连着几个只有大谱表的系统，它们的花括号扫描件上常认不全，
/// 改看接缝：与本页那些足行的系统同一处的行距差不多才并，系统之间的空白总比那里宽）。上面那组是方括号括着的人声、
/// 下面那组不是的，不会是接连的钢琴系统，不看接缝：人声下行底下带不带歌词，这处的行距能差一半。
/// `bars` 是按现在的分组量的，并了回真，调用方要重量一遍。
pub fn join_by_bars<P: Probe + ?Sized>(ink: &P, systems: &mut Vec<System>, bars: &[Vec<super::bars::Barline>], staves: &[Staff], unit: &Unit) -> bool {
    let sp = unit.space;
    // 一组谱行首末两行的小节线（行末那一条不算：各行右端本来就对着）
    let inner = |i: usize| -> Vec<f64> { bars[i].iter().map(|b| b.x).filter(|&x| x < staves[i].right - sp * 2.0).collect() };
    let mut joined = false;
    let mut k = 0;
    while k + 1 < systems.len() {
        let (a, b) = (&systems[k], &systems[k + 1]);
        let most = systems.iter().enumerate().filter(|(j, _)| *j != k && *j != k + 1).map(|(_, s)| s.staves.len()).max().unwrap_or(0);
        let (i, j) = (*a.staves.last().unwrap(), b.staves[0]);
        let (xa, xb) = (inner(i), inner(j));
        let (sa, sb) = (&staves[i], &staves[j]);
        // 歪斜照谱行左端连线或谱线斜率，哪个对得上都行
        let dy = sb.ys[2] - sa.ys[2];
        let tilt = -(sa.top(sa.right) - sa.top(sa.left)) / (sa.right - sa.left).max(1.0) * dy;
        // 两边的小节线并在一起，每一根另一边都要有：认出来的，或回原图验得到贯穿谱行的竖墨（一边漏认了几根）；至少一边全认出来
        let tol = sp * TWIN_TOL;
        // 验墨先看挨着接缝的那一行；那一行的小节线被笔迹、符干盖着时，同组别的行上验得到也算（一组的小节线本来就对着）
        let covers = |from: &[f64], to: &[f64], at: &Staff, group: &[usize], st: &Staff, dx: f64| {
            let slope = dx / (st.ys[2] - at.ys[2]);
            from.iter().all(|x| {
                to.iter().any(|y| (y - dx - x).abs() <= tol)
                    || super::bars::bar_at(ink, st, x + dx, tol.round() as i64, true).is_some()
                    || group.iter().map(|&g| &staves[g]).any(|g| super::bars::bar_at(ink, g, x + slope * (g.ys[2] - at.ys[2]), tol.round() as i64, true).is_some())
            })
        };
        let within = |from: &[f64], to: &[f64], dx: f64| from.iter().all(|x| to.iter().any(|y| (y - dx - x).abs() <= tol));
        let twin = |dx: f64| (within(&xa, &xb, dx) && covers(&xb, &xa, sb, &a.staves, sa, -dx)) || (within(&xb, &xa, -dx) && covers(&xa, &xb, sa, &b.staves, sb, dx));
        let same = xa.len().max(xb.len()) >= TWIN_BARS && (twin(tilt) || twin(sb.left - sa.left));
        // 接缝在并完的系统里是第几处；足行系统同一处的行距
        let (seam, n) = (a.staves.len(), a.staves.len() + b.staves.len());
        let gap = |i: usize, j: usize| edge(&staves[j]).0 - edge(&staves[i]).1;
        let like: Vec<f64> = systems.iter().filter(|s| s.staves.len() == n).map(|s| gap(s.staves[seam - 1], s.staves[seam])).collect();
        let bracket = |s: &System| s.staves.len() > 1 && s.staves.windows(2).all(|w| marks(ink, &staves[w[0]], &staves[w[1]]).is_some_and(|m| m.straight()));
        let tight = like.iter().any(|&g| gap(i, j) <= g * SEAM_TOL) || bracket(a) && !bracket(b);
        if std::env::var("OMR_SYS_DEBUG").is_ok() {
            let r = |v: &[f64]| v.iter().map(|x| x.round()).collect::<Vec<_>>();
            eprintln!("并系统 行{i} / {j}：小节线 {:?} | {:?} 挪 {tilt:.0} 或 {:.0}；行数 {n}/{most}，接缝 {:.0} 比 {:?}，花括号 {} {} → {same}", r(&xa), r(&xb), sb.left - sa.left, gap(i, j), r(&like), a.braces.len(), b.braces.len());
        }
        if same && n <= most && tight && (a.braces.is_empty() || b.braces.is_empty()) {
            let b = systems.remove(k + 1);
            systems[k] = merge_systems(&systems[k], &b);
            joined = true;
        } else {
            k += 1;
        }
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::staves::find_staves;

    /// 四行谱：前两行左端一根系统线连着，后两行不连、间距大。
    #[test]
    fn left_line_links() {
        let (w, h) = (400, 400);
        let mut b = Binary::new(w, h);
        let tops = [30usize, 110, 220, 300];
        for &t in &tops {
            for k in 0..5 {
                for x in 40..380 {
                    b.data[(t + k * 10) * w + x] = 1;
                }
            }
        }
        for y in 30..=150 {
            b.data[y * w + 40] = 1;
            b.data[y * w + 41] = 1;
        }
        let (unit, staves) = find_staves(&b).unwrap();
        assert_eq!(staves.len(), 4);
        let sys = find_systems(&b, None, &staves, &unit);
        assert_eq!(sys.iter().map(|s| s.staves.clone()).collect::<Vec<_>>(), vec![vec![0, 1], vec![2], vec![3]]);
    }

    /// 两行之间的系统线断成虚线、还有点歪：顺着墨走接得上。
    #[test]
    fn dashed_slanted_line() {
        let (w, h) = (400, 300);
        let mut b = Binary::new(w, h);
        for &t in &[30usize, 200] {
            for k in 0..5 {
                for x in 60..380 {
                    b.data[(t + k * 10) * w + x] = 1;
                }
            }
        }
        // 第一行底线 70 到第二行顶线 200：每 12 行断 4 行，往下每 25 行左移一列
        for y in 70..200 {
            if y % 12 < 8 {
                b.data[y * w + 60 - (y - 70) / 25] = 1;
            }
        }
        let (unit, staves) = find_staves(&b).unwrap();
        assert_eq!(staves.len(), 2);
        let sys = find_systems(&b, None, &staves, &unit);
        assert_eq!(sys.len(), 1, "{sys:?}");
    }

    /// 系统线断了、拆成 1+1 的两行：小节线逐根对得上的并回去；对不上的、并完比别的系统行数还多的不并。
    #[test]
    fn joins_split_system_by_bars() {
        use crate::frame::{bars::page_barlines, ink::InkLayers};
        let run = |low: [usize; 2], whole: bool| {
            let (w, h) = (600, 500);
            let mut b = Binary::new(w, h);
            let mut rule = |x: usize, a: usize, z: usize| (a..=z).for_each(|y| b.data[y * w + x..y * w + x + 2].fill(1));
            for (top, xs) in [(30, [250, 420]), (110, low), (270, [200, 380]), (350, [200, 380])] {
                xs.iter().for_each(|&x| rule(x, top, top + 40));
            }
            if whole {
                rule(40, 270, 390);
            }
            for top in [30, 110, 270, 350] {
                for k in 0..5 {
                    b.data[(top + k * 10) * w + 40..(top + k * 10) * w + 570].fill(1);
                }
            }
            let (unit, staves) = find_staves(&b).unwrap();
            let mut sys = find_systems(&b, None, &staves, &unit);
            let ink = InkLayers::new(&b, &staves, &unit);
            let segs = ink.vsegs((unit.space * 3.0) as usize, 2);
            let bars = page_barlines(&ink, &segs, &staves, &sys, &unit);
            join_by_bars(&ink, &mut sys, &bars, &staves, &unit);
            sys.iter().map(|s| s.staves.len()).collect::<Vec<_>>()
        };
        assert_eq!(run([250, 420], true), [2, 2]);
        assert_eq!(run([300, 470], true), [1, 1, 2]);
        assert_eq!(run([250, 420], false), [1, 1, 1, 1]);
    }
}
