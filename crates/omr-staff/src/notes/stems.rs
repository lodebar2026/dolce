//! **符干与挂头**：从头两侧贴着的墨里找一根竖笔——纵向连着够长、其中有一段是细的（头叠成的墨柱没有细段）。
//! 同一根竖笔上的头成一个和弦。竖笔直接在原图上量（谱线上的存疑像素算连着：竖笔过线处本来是墨，这里只为不在线上断开）。
use super::heads::Head;
use crate::frame::ink::{Probe, BG, INK};
use serde::{Deserialize, Serialize};

/// 量头左右缘的两行离中心多远（相对线距）：避开中心那一行可能压着的加线。
const EDGE_ROW: f64 = 0.22;
/// 头的左右缘最远离中心多远（相对线距）。
const EDGE_CAP: f64 = 1.0;
/// 符干从头中心起至少伸出这么长（相对线距）。
pub(crate) const MIN_LEN: f64 = 2.0;
/// 同音共头的第二根干从头中心起至少这么长（相对线距）。有的本子把共头那根朝上的干印短（只伸出一格七八），
/// 照 [`MIN_LEN`] 就找不到、少出一个声部的音。已挂上一根干、只在对侧缘找反方向的，放短也夹不进别的竖笔：
/// 升号、还原号的竖笔上下都越过头，过不了「不越过头」；降号的竖笔朝上、在头左边，而朝上的第二根干只在右缘找。
/// 短到 [`MIN_LEN`] 以下的要远端悬空两旁空白；空心头上的还要那一侧离头一格上下没有别的孔（见 `notes::page_notes` 找共头处）：
/// 空心头的外圈接着和弦里差三度那个头的外圈，在缘上也连成一格半的竖墨。
const UNISON_MIN_LEN: f64 = 1.5;
/// 其中细的一段至少这么长（相对线距）；细 = 横向墨宽不过 `THIN_W`。
const MIN_THIN: f64 = 0.8;
const THIN_W: f64 = 0.35;
/// 干的断口最宽（相对线距）与断口那头细墨至少连着多长（相对线距），见 [`run_end`]。
const STEM_BREAK: f64 = 0.4;
const STEM_RESUME: f64 = 0.3;
/// 断口宽过 `STEM_BREAK`、不过 `STEM_BREAK_LONG` 格的，这头连着 `STEM_RESUME` 格以上的细墨、那头同一列连着 `STEM_LONG_SIDE` 格以上的细墨才接
/// （新编 265 细干在头上方一格不到处断 10 像素；全局放到 0.6 格独唱、合唱都退）。
/// 再放到 0.75 格（新编 236 淡印本干在线间断 0.64 格）：新编略好、合唱净涨，不放；和弦里叠头之间的断干改由同列邻头借干救。
const STEM_BREAK_LONG: f64 = 0.6;
const STEM_LONG_SIDE: f64 = 0.5;
/// 断口近头的最宽（相对线距）与断口两头细墨合起来至少多长：淡印本干在头上方一两格内印断
/// （新编 236、238 一类，断 0.6~0.65 格；干在线间那段印淡，贴着头的那段最先断；236 m3 头与断口之间还隔着一条线和三分之一格干，
/// 干顶离断口只 1.2 格，单看哪一头都不够长）。
const STEM_BREAK_HEAD: f64 = 0.75;
const STEM_HEAD_FAR: f64 = 1.5;
/// 松阈值图上整段有墨的断口最宽（相对线距）：扫描件干靠头那段印得淡（新编 263 断 12~14 像素）。
const STEM_BREAK_SOFT: f64 = 1.0;
/// 干的列可以在量到的头缘之外这么多（相对线距）：斜着印的头，干接在头的下角 / 上角，量缘的那两行够不着它。
const EDGE_OUT: f64 = 0.15;

/// 印成一串短截的干（[`broken_stem`]）：相邻两截之间最多断多宽、各截里的墨合起来至少占全长多少（相对线距 / 比例）。
const DASH_GAP: f64 = 0.75;
const DASH_INK: f64 = 0.35;
/// 干磨成一串小点（[`dotted_stem`]）：相邻两点最多隔多宽；点至少几个；点两旁各多宽要空白；贴着谱线加宽的那一处离线多远以内（相对线距）。
const DOT_GAP: f64 = 0.75;
const DOT_MIN: usize = 3;
const DOT_CLEAR: f64 = 0.4;
const DOT_ON_LINE: f64 = 0.2;

/// 一根符干。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stem {
    pub x: i64,
    /// 这一列连着的墨的上下端（含头里的一段）。
    pub top: i64,
    pub bottom: i64,
    /// 干朝上（细的一段在头上方）。
    pub up: bool,
}

/// (x, y) 处横向墨宽（只数符号墨；超过 `cap` 就不再数）。
pub(crate) fn width_at<P: Probe + ?Sized>(ink: &P, x: i64, y: i64, cap: i64) -> i64 {
    let (mut a, mut b) = (x, x);
    while x - a <= cap && ink.at(a - 1, y) == INK {
        a -= 1;
    }
    while b - x <= cap && ink.at(b + 1, y) == INK {
        b += 1;
    }
    b - a + 1
}

/// 从 (x, y) 沿列往 `dir` 方向走到墨断开（不过 `gap` 像素的白缝接上），回 `(最后一个墨像素的 y, 离开 cy ± half 后的细墨行数)`。
/// 扫描件有轻微倾斜时竖干会逐行横向偏移一像素，允许在 `x ± max_drift` 内顺着细墨跟过去。
/// `wide`：扫描件的干常断成几截（头与干之间、干中段），断口宽过 `gap`、不过 `wide.0` 像素时，
/// 断口这头是细墨（顺着干走过来的）就接；这头是头的，那头接着的要是细墨（横向墨宽不过 `wide.1`；看 `wide.2` 行，那截先断了的要有两行以上）才接上——接着的是另一个头（上下贴着的两个头之间的缝）不接。
#[allow(clippy::too_many_arguments)]
fn run_end<P: Probe + ?Sized>(ink: &P, x0: i64, y: i64, dir: i64, cy: i64, half: i64, gap: i64, max_drift: i64, wide: (i64, i64, i64), long: (i64, i64, i64, i64, i64)) -> (i64, i64) {
    let mut end = y;
    let mut cur = y;
    let mut x = x0;
    let mut last_shift_y = y;
    let mut thin_n = 0i64;
    let h = ink.height() as i64;
    // 从 y0 往 d 方向连着的细墨有几行（谱线上的存疑像素算连着、不计数；不过 `gap` 像素的白缝接上）
    let thin_run = |cx: i64, y0: i64, d: i64| {
        let (mut k, mut n) = (0, 0);
        loop {
            if ink.at(cx, y0 + d * k) == BG {
                match (1..=gap).find(|&j| ink.at(cx, y0 + d * (k + j)) != BG) {
                    Some(j) => k += j,
                    None => break,
                }
            }
            if ink.at(cx, y0 + d * k) == INK {
                if width_at(ink, cx, y0 + d * k, wide.1) > wide.1 {
                    break;
                }
                n += 1;
            }
            k += 1;
        }
        n
    };
    loop {
        let mut next = (1..=gap + 1).map(|d| cur + dir * d).find(|&yy| ink.at(x, yy) != BG);
        // 扫描件歪斜时竖干横向移了一像素：当前列断成白/线，而邻列连着两行以上细墨就跟过去（限斜率不超过 1:5，不追斜弧/符杠）
        if max_drift > 0 && (cur - last_shift_y).abs() >= 5 && ink.at(x, cur + dir) != INK {
            if let Some(nx) = [-1, 1].into_iter().map(|dx| x + dx).find(|&nx| {
                (nx - x0).abs() <= max_drift
                    && ink.at(nx, cur + dir) == INK
                    && width_at(ink, nx, cur + dir, wide.1) <= wide.1
                    && ink.at(nx, cur + 2 * dir) == INK
                    && width_at(ink, nx, cur + 2 * dir, wide.1) <= wide.1
            }) {
                x = nx;
                last_shift_y = cur + dir;
                next = Some(cur + dir);
            }
        }
        // 扫描件印淡的干：断口不过一格、松阈值图上同一列（容左右一列）整段有墨的接上
        let soft = next.is_none().then(|| (gap + 2..=long.2 + 1).map(|d| cur + dir * d).find(|&yy| ink.at(x, yy) != BG)).flatten().filter(|&yy| {
            let mut y = cur + dir;
            while y != yy {
                if !(x - 1..=x + 1).any(|xx| ink.faint(xx, y)) {
                    return false;
                }
                y += dir;
            }
            true
        });
        let next = next.or(soft).or_else(|| {
            if (gap + 2..=wide.0 + 1).map(|d| cur + dir * d).all(|yy| ink.at(x, yy) == BG) {
                // 长断口：两头都是长的细墨
                let yy = (wide.0 + 2..=long.0.max(long.3) + 1).map(|d| cur + dir * d).find(|&yy| ink.at(x, yy) != BG)?;
                let d = (yy - cur) * dir - 1;
                if d <= long.0 && thin_run(x, cur, -dir) >= wide.2 && thin_run(x, yy, dir) >= long.1 {
                    return Some(yy);
                }
                // 断口近头（这头细墨不到 `long.1` 行，只有头、压着的谱线和一小截干）：两头细墨合起来要有 `long.4` 行以上、那头至少 `long.1` 行；
                // 这头细墨已长的不收（那是 0.6~0.75 格的普通长断口，合唱净涨）
                let (near, far) = (thin_run(x, cur, -dir), thin_run(x, yy, dir));
                return (d <= long.3 && near < long.1 && far >= long.1 && near + far >= long.4).then_some(yy);
            }
            let yy = (gap + 2..=wide.0 + 1).map(|d| cur + dir * d).find(|&yy| ink.at(x, yy) != BG)?;
            // 断口这头是细墨（顺着干走过来）：那头接着什么都接（干断开后接着和弦的另一个头）
            // （谱线上的存疑像素横向连不成墨宽，量出来都细，不算）。
            // 细墨要连着 `wide.2` 行：斜杠在干端的尖角只两三行细，再往回就宽了，那是杠不是干，隔着白缝接上去会把杠上方擦过的弧算成又一层杠
            if (0..2).all(|k| ink.at(x, cur - dir * k) == INK && width_at(ink, x, cur - dir * k, wide.1) <= wide.1) && thin_run(x, cur, -dir) >= wide.2 {
                return Some(yy);
            }
            // 细墨连着 wide.2 行；先断了也行（干断成几小截），只要那截有两行以上、都细
            let (mut k, mut n) = (0, 0);
            while k < wide.2 && ink.at(x, yy + dir * k) != BG {
                if ink.at(x, yy + dir * k) == INK {
                    if width_at(ink, x, yy + dir * k, wide.1) > wide.1 {
                        return None;
                    }
                    n += 1;
                }
                k += 1;
            }
            (n >= 2).then_some(yy)
        });
        match next {
            Some(yy) if yy >= 0 && yy < h => {
                if (yy - cy) * dir > half && ink.at(x, yy) == INK && width_at(ink, x, yy, wide.1) <= wide.1 {
                    thin_n += 1;
                }
                end = yy;
                cur = yy;
            }
            _ => return (end, thin_n),
        }
    }
}

/// 给一个头找符干。`sp`：所在行的线距；`thick`：谱线线宽；`edges`：头的左右缘（空心头由外圈量得；实心头给 None，在这里按两行墨量）；
/// `taken(x)`：这一列的竖笔已经归了别的元素（定下的小节线，见 [`super::resolve::Claims`]），不当符干。
pub fn find_stem<P: Probe + ?Sized>(ink: &P, h: &Head, sp: f64, thick: f64, edges: Option<(i64, i64)>, taken: &dyn Fn(i64) -> bool) -> Option<Stem> {
    let cy = h.y.round() as i64;
    let (xl, xr) = edges.unwrap_or_else(|| head_edges(ink, h, sp));
    let drift = (0.35 * sp).round().max(3.0) as i64;
    scan_stem(ink, cy, sp, thick, xl, xr, None, 0, MIN_LEN, taken)
        .or_else(|| scan_stem(ink, cy, sp, thick, xl, xr, None, drift, MIN_LEN, taken))
}

/// 干印成一串短截（断口一处接一处，每一截都不够 [`run_end`] 单看断口两头的长度）：在正经那一侧的头缘（朝上在右、朝下在左）
/// 顺着一列往外走，收细的短截，断口不过 [`DASH_GAP`] 格，走到宽墨（符杠、符尾、别的头）或断开为止。
/// 证据比 [`find_stem`] 弱，只给模板分够、别的几路都没挂上干的实心头用。
pub fn broken_stem<P: Probe + ?Sized>(ink: &P, h: &Head, sp: f64, thick: f64, edges: (i64, i64), taken: &dyn Fn(i64) -> bool) -> Option<Stem> {
    let cy = h.y.round() as i64;
    let thin_w = ((THIN_W * sp) as i64).max((thick * 2.5) as i64);
    let gap = (DASH_GAP * sp) as i64;
    let out = ((EDGE_OUT * sp).round() as i64).max(1);
    let half = (0.4 * sp).round() as i64;
    let mut best: Option<(i64, Stem)> = None;
    for (dir, edge) in [(-1i64, edges.1), (1, edges.0)] {
        for x0 in edge - out..=edge + out {
            if taken(x0) {
                continue;
            }
            let (mut x, mut y, mut end, mut n, mut from) = (x0, cy + dir * half, cy + dir * half, 0i64, 0i64);
            while (y - end).abs() <= gap {
                y += dir;
                if y < 0 || y >= ink.height() as i64 {
                    break;
                }
                let Some(nx) = [x, x - 1, x + 1].into_iter().find(|&nx| (nx - x0).abs() <= out && ink.at(nx, y) == INK) else { continue };
                if width_at(ink, nx, y, thin_w) > thin_w {
                    // 还没离开头：头缘上的墨不算；走出去之后碰到宽墨就到头了
                    if (y - cy).abs() as f64 > 0.75 * sp {
                        if n > 0 {
                            end = y;
                        }
                        break;
                    }
                    end = y;
                    from = (y - cy).abs();
                    n = 0;
                    continue;
                }
                x = nx;
                end = y;
                n += 1;
            }
            let len = (end - cy).abs();
            if (len as f64) < MIN_LEN * sp || (n as f64) < DASH_INK * (len - from.max(half)) as f64 {
                continue;
            }
            if best.is_none_or(|(bn, _)| n > bn) {
                let st = if dir < 0 { Stem { x: x0, top: end, bottom: cy, up: true } } else { Stem { x: x0, top: cy, bottom: end, up: false } };
                best = Some((n, st));
            }
        }
    }
    best.map(|b| b.1)
}

/// 干磨成一串小点：影印件上一笔竖线只剩零星几点墨，点比 [`broken_stem`] 的短截还短，墨合起来不够比例，过谱线处又被线的残墨撑宽。
/// 凭的是形状：头缘那一侧同一列上（容斜着走一两像素）一点接一点，每一点都窄、两旁空白，过线处的宽墨不算点也不算到头；
/// 一直接到符杠、符尾，或自己够 [`MIN_LEN`] 长。散落的斑点排不成这样等着间隔的一列。
/// `on_line(x, y)`：这一处离最近的谱线多远（像素）。
pub fn dotted_stem<P: Probe + ?Sized>(ink: &P, h: &Head, sp: f64, thick: f64, edges: (i64, i64), taken: &dyn Fn(i64) -> bool, on_line: &dyn Fn(f64, f64) -> f64) -> Option<Stem> {
    let cy = h.y.round() as i64;
    let thin_w = ((THIN_W * sp) as i64).max((thick * 2.5) as i64);
    let (gap, clear) = ((DOT_GAP * sp) as i64, (DOT_CLEAR * sp).round() as i64);
    let out = ((EDGE_OUT * sp).round() as i64).max(1);
    let from = (0.6 * sp).round() as i64;
    let mut best: Option<(usize, Stem)> = None;
    for (dir, edge) in [(-1i64, edges.1), (1, edges.0)] {
        for x0 in edge - out..=edge + out {
            if taken(x0) {
                continue;
            }
            let (mut y, mut end, mut dots, mut inked) = (cy + dir * from, cy + dir * from, 0usize, false);
            while (y - end).abs() <= gap {
                y += dir;
                if y < 0 || y >= ink.height() as i64 {
                    break;
                }
                let near = on_line(x0 as f64, y as f64) <= DOT_ON_LINE * sp;
                let Some(x) = [x0, x0 - 1, x0 + 1].into_iter().find(|&x| ink.at(x, y) == INK) else {
                    if !near {
                        inked = false;
                    } else if ink.at(x0, y) != BG {
                        end = y;
                    }
                    continue;
                };
                if near {
                    end = y;
                    continue;
                }
                let w = width_at(ink, x, y, thin_w);
                if w > thin_w {
                    // 到了杠、旗或别的头
                    if dots > 0 {
                        end = y;
                    }
                    break;
                }
                // 点两旁空白
                let (mut a, mut b) = (x, x);
                while ink.at(a - 1, y) == INK {
                    a -= 1;
                }
                while ink.at(b + 1, y) == INK {
                    b += 1;
                }
                if (1..=clear).any(|d| ink.at(a - d, y) == INK || ink.at(b + d, y) == INK) {
                    dots = 0;
                    break;
                }
                dots += usize::from(!inked);
                inked = true;
                end = y;
            }
            if dots < DOT_MIN || ((end - cy).abs() as f64) < MIN_LEN * sp {
                continue;
            }
            if best.is_none_or(|(n, _)| dots > n) {
                best = Some((dots, if dir < 0 { Stem { x: x0, top: end, bottom: cy, up: true } } else { Stem { x: x0, top: cy, bottom: end, up: false } }));
            }
        }
    }
    best.map(|b| b.1)
}

/// 头的左右缘：在中心上下各 [`EDGE_ROW`] 格的两行上数连着的墨。
pub(crate) fn head_edges<P: Probe + ?Sized>(ink: &P, h: &Head, sp: f64) -> (i64, i64) {
    let (cx, cy) = (h.x.round() as i64, h.y.round() as i64);
    let off = ((EDGE_ROW * sp).round() as i64).max(1);
    let rows = [cy - off, cy + off];
    let cap = (EDGE_CAP * sp) as i64;
    let (mut xl, mut xr) = (cx, cx);
    for &r in &rows {
        let (mut a, mut b) = (cx, cx);
        while cx - a < cap && ink.at(a - 1, r) == INK {
            a -= 1;
        }
        while b - cx < cap && ink.at(b + 1, r) == INK {
            b += 1;
        }
        xl = xl.min(a);
        xr = xr.max(b);
    }
    (xl, xr)
}

/// 两声部同音共用一个头：头已挂上干 `st`（朝上的贴右缘、朝下的贴左缘），对侧的缘上另有一根朝反方向的干
///（细段在反方向、不越过头往 `st` 那一边伸）。回那根干；不是共头回 None。
pub fn unison_stem<P: Probe + ?Sized>(ink: &P, h: &Head, sp: f64, thick: f64, edges: Option<(i64, i64)>, st: &Stem, taken: &dyn Fn(i64) -> bool) -> Option<Stem> {
    let cy = h.y.round() as i64;
    let (xl, xr) = edges.unwrap_or_else(|| head_edges(ink, h, sp));
    let tol = (sp / 4.0).round() as i64;
    // 已挂的干贴在正经那一侧
    if (st.x - if st.up { xr } else { xl }).abs() > tol {
        return None;
    }
    let (a, b) = if st.up { (xl - tol, xl + tol) } else { (xr - tol, xr + tol) };
    let other = scan_stem(ink, cy, sp, thick, a, b, Some(!st.up), 0, UNISON_MIN_LEN, taken)?;
    let half = (0.5 * sp).round() as i64;
    // 反方向那根不越过头：朝下的上端、朝上的下端都在头里
    let ok = if other.up { other.bottom <= cy + half } else { other.top >= cy - half };
    // 还得贴着头：头高以内至少一行从干那一列到头缘全是实墨（谱线上的存疑墨不算）。下面一个头的升号、还原号，竖笔上端
    // 只够到这个头的下沿，在头外一点立着，「不越过头」挡不住（破碎 m101 钢琴右手 C♯4 的升号右竖笔，给上面三度的 F4 另配成一个声部）
    let edge = if other.up { xr } else { xl };
    let (ya, yb) = if other.up { (cy - half, other.bottom.min(cy + half)) } else { (other.top.max(cy - half), cy + half) };
    let touch = (ya..=yb).any(|yy| (other.x.min(edge)..=other.x.max(edge)).all(|xx| ink.at(xx, yy) == INK));
    (ok && touch && (other.x - st.x).abs() > tol).then_some(other)
}

/// 两声部差二度、上声部朝上的干与下声部朝下的干印在同一列（上头的右缘 = 下头的左缘）：邻头已挂上干 `st`，
/// 这个头在 `st` 那一列找反方向、往远离邻头那边伸的干，长度放到 [`UNISON_MIN_LEN`]——这种干常被上一行的词挤短，
/// 而往邻头那边又被两头之间的斜白缝截断，照 [`MIN_LEN`] 两头都不够。回那根干；不是这种排法回 None。
pub fn second_stem<P: Probe + ?Sized>(ink: &P, h: &Head, sp: f64, thick: f64, st: &Stem, taken: &dyn Fn(i64) -> bool) -> Option<Stem> {
    let cy = h.y.round() as i64;
    let tol = (sp / 4.0).round() as i64;
    let other = scan_stem(ink, cy, sp, thick, st.x - tol, st.x + tol, Some(!st.up), 0, UNISON_MIN_LEN, taken)?;
    let half = (0.5 * sp).round() as i64;
    // 只往远离邻头那边伸：朝上的下端、朝下的上端都在头里
    let ok = if other.up { other.bottom <= cy + half } else { other.top >= cy - half };
    ok.then_some(other)
}

/// 在 `[xl, xr]`（外扩 [`EDGE_OUT`]）的列里找干；`want`：只要这个朝向的（细段在头的那一侧）。
#[allow(clippy::too_many_arguments)]
fn scan_stem<P: Probe + ?Sized>(ink: &P, cy: i64, sp: f64, thick: f64, xl: i64, xr: i64, want: Option<bool>, max_drift: i64, min_len: f64, taken: &dyn Fn(i64) -> bool) -> Option<Stem> {
    let off = ((EDGE_ROW * sp).round() as i64).max(1);
    let rows = [cy - off, cy + off];
    let gap = (thick.ceil() as i64).max(1);
    let thin_w = ((THIN_W * sp) as i64).max((thick * 2.5) as i64);
    let half = (0.5 * sp).round() as i64;
    let wide = ((STEM_BREAK * sp) as i64, thin_w, ((STEM_RESUME * sp).round() as i64).max(2));
    let long = ((STEM_BREAK_LONG * sp) as i64, ((STEM_LONG_SIDE * sp).round() as i64).max(3), (STEM_BREAK_SOFT * sp) as i64, (STEM_BREAK_HEAD * sp) as i64, (STEM_HEAD_FAR * sp).round() as i64);
    // (细段长, 干)
    let mut best: Option<(i64, Stem)> = None;
    let mut wrong: Option<(i64, Stem)> = None;
    let out = ((EDGE_OUT * sp).round() as i64).max(1);
    for x in xl - out..=xr + out {
        if taken(x) {
            continue;
        }
        // 这一列从头里的哪一行起：量缘的两行上有墨的优先；缘外的列看头高以内离中心最近的墨，细墨优先——
        // 加线上的头（Guitar Pro 两音和弦，朝上的干下端停在头心上方几行、没压到加线）从加线那行起量，往上隔着几行空白，
        // 断口这头是宽墨接不上干
        let inside = (xl..=xr).contains(&x);
        let near = || (0..=half).flat_map(|d| [cy - d, cy + d]);
        let r0 = rows
            .iter()
            .copied()
            .find(|&r| inside && ink.at(x, r) == INK)
            .or_else(|| near().find(|&r| ink.at(x, r) == INK && width_at(ink, x, r, thin_w) <= thin_w))
            .or_else(|| near().find(|&r| ink.at(x, r) == INK));
        let Some(r0) = r0 else { continue };
        let (top, tu) = run_end(ink, x, r0, -1, cy, half, gap, max_drift, wide, long);
        let (bottom, td) = run_end(ink, x, r0, 1, cy, half, gap, max_drift, wide, long);
        if std::env::var("OMR_STEM_DEBUG").is_ok() {
            eprintln!("干 列 {x} 起 {r0}：上 {top} 下 {bottom}（宽口 {:?} 长口 {:?}）", wide, long);
        }
        if ((cy - top).max(bottom - cy) as f64) < min_len * sp {
            continue;
        }
        let t = match want {
            Some(true) => tu,
            Some(false) => td,
            None => tu.max(td),
        };
        if (t as f64) < MIN_THIN * sp {
            continue;
        }
        let up = want.unwrap_or(tu >= td);
        // 朝上的干贴头右缘、朝下的贴左缘；贴错一侧的（多半是左右紧挨着的邻音的干：密排十六分里右邻头的左缘贴着左邻音朝上的干）
        // 只在正经那一侧找不到干时才用（二度错开挂在干另一侧的头，正经一侧本来就没有干）。
        // 两侧的列连成一笔时（扫描件粗干跨着量不准的头心中线）取最长的那列，试过：救了糊成团的传真件，新编与别的扫描件净亏。
        // 只管不定朝向找的（[`find_stem`]，`[xl, xr]` 是头的左右缘）；定了朝向的（共头、二度同列找第二根干）窗只贴着头一侧的缘，分不出两侧
        let side = want.is_some() || if up { 2 * x >= xl + xr } else { 2 * x <= xl + xr };
        let slot = if side { &mut best } else { &mut wrong };
        if slot.is_none_or(|(bt, _)| t > bt) {
            *slot = Some((t, Stem { x, top, bottom, up }));
        }
    }
    best.or(wrong).map(|b| b.1)
}
