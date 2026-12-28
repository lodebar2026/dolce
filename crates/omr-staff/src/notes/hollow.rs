//! **空心头与全音符**（墨块性质这一路）：从符号墨里的「孔」（封闭的白团）找。
//!
//! 墨层里孤零零的谱线是存疑、不算符号墨，所以谱线之间的空白不是孔；空心头压在线上时，孔里那截谱线也是存疑，
//! 孔照样是完整的一个（头的环与谱线交叉处纵向墨段长，是墨，环不断）。
//! 孔落在音级格点上、外圈（孔加上下左右的环壁）像符头那么大的才要：升降还原号的孔外圈窄，字母的孔在谱表外没有加线作证。
//! 有干的是二分音符；没干、所在墨块就是孤立一个环的是全音符。
//! 孔认不出的两路补：环有缺口、内腔漏出去的按「四向碰墨」的白认（[`open_cavity_heads`]）；
//! 挂着空心头的干上别的头照参照头的墨比（[`along_stem_heads`]）。
use super::heads::{band, Head, HeadKind, POS_MAX, POS_MIN};
use super::ledgers::{ledger_ok, ledger_walk};
use super::resolve::Claims;
use super::stems::{find_stem, Stem};
use crate::frame::ink::{Probe, BG, LINE};
use crate::page::PageFrame;
use dolce_omr_core::image::Binary;
use dolce_omr_core::pixel::contour::find_holes_area;

/// 孔的宽高范围（相对线距）。
const HOLE_W: (f64, f64) = (0.3, 1.25);
const HOLE_H: (f64, f64) = (0.2, 1.1);
/// 比最小的孔还小的白块（面积，相对线距的平方）不是头的内腔：实心头找候选时当墨（[`super::page_notes`]）。
pub const SLIT_AREA: f64 = HOLE_W.0 * HOLE_H.0;
/// 孔心离音级格点最远多少（半格为 1）。
const GRID_TOL: f64 = 0.35;
/// 外圈高、宽的范围（相对线距）。
const OUTER_H: (f64, f64) = (0.75, 1.3);
const OUTER_W: (f64, f64) = (0.95, 2.2);
/// 环壁最厚（相对线距）：全音符两侧的壁有半格多，实心头有一格多。
const WALL_MAX: f64 = 0.8;
const WALL_V: f64 = 0.3;
/// 空心头的孔宽至少是高的这么多倍（斜放的椭圆）。只用在借旁边的墨推外圈的两处（二度错开、上下壁对称重量）：
/// 那里一侧的壁不可靠，琶音波线与和弦之间的竖长空当、谱号卷里近方的孔会混进来，孔形是剩下的凭据
const FLAT: f64 = 1.2;
/// 二度错开并排的空心头自成一个声部，干是单头的干（三格半上下，连杠也长不了多少），最长这么多格。
/// 琶音波线贴着实心和弦时，波线与和弦之间的间也是一侧薄一侧厚，波线本身被当成干，一量十几二十格
const SECOND_STEM: f64 = 7.0;
/// 原图上的孔占包围盒的比例过这个数的是方格子。
const BOX_FULL: f64 = 0.88;
/// 全音符：外圈至少这么宽、所在墨块不超过这么大（相对线距）。
const WHOLE_W: f64 = 1.25;
const WHOLE_BLOB: (f64, f64) = (2.3, 1.4);
/// 全音符外圈不比本页实心头窄多少（相对实心头宽）：粗体字的页上全音符与实心头差不多宽（098 奇妙十架歌实心头 1.44 格、全音符 1.42 格）。
const WHOLE_VS_BLACK: f64 = 0.95;

/// 全音符外圈宽下限（相对线距）：不窄于 [`WHOLE_W`]，也不窄于本页实心头宽（`scale` 倍常见头宽）的 [`WHOLE_VS_BLACK`] 倍。
fn whole_min(scale: f64) -> f64 {
    (WHOLE_W * scale.min(1.0)).max(WHOLE_VS_BLACK * super::HEAD_W * scale)
}

/// 和弦里二度错开的两个全音符（[`isolated_ring`]）：两孔心横距、纵距范围（相对线距）。左右错开一个全音符宽（约一格半），上下差一级（半格）。
const WHOLE_SECOND_DX: (f64, f64) = (1.0, 2.0);
const WHOLE_SECOND_DY: (f64, f64) = (0.25, 0.8);

/// 叠着的全音符（三度「8」字、几个摞着）连成的墨块最高（相对线距）。
const WHOLE_STACK_H: f64 = 3.2;

/// 两声部同音一实一空并排（上声部四分、下声部二分，同一音级错开一个头）：两头中心横向相距的范围（相对线距）。
/// 两头的干在同一列上一上一下（贴着的两缘），实心头把空心头那一侧的壁撑到顶。
const BESIDE_DX: (f64, f64) = (0.6, 1.6);

/// 同一根干上二度错开的两个空心头：干立在两头之间，离（厚的一侧）孔缘不过这么多格——中间只隔一道环壁与半根干
const CHORD_STEM_GAP: f64 = 0.5;

/// 全音符紧挨在同音实心头右边时两头中心横距（相对线距）：全音符比实心头宽，两个半宽合起来近一格半，再容一点空隙。
pub(super) const WHOLE_BESIDE_DX: (f64, f64) = (1.0, 1.8);

/// 与实心头并排的全音符，外侧的边在孔顶、孔底比孔心处至少缩进几格（相对线距）：椭圆环的边是鼓的。
const BULGE: f64 = 0.15;

/// 空心头那段反向的干至少多长（相对线距，自头心量）。
const BESIDE_STEM: f64 = 2.0;
/// 二度错开时让出实心头的干再找到的干，头这一端最多越过头心几格（头半高约半格，干端贴着头边起笔）。
const ALT_OVERSHOOT: f64 = 0.75;
/// 同上，那根干离头心朝它该在的一侧至少几格（头半宽约 0.65 格，干贴缘）。
const ALT_SIDE: f64 = 0.3;

/// 孔旁紧挨着的大孔（[`hollow_heads_traced`]）：孔心横距、纵距（相对线距）与面积倍数。
/// 二度错开的两头孔心横距约一个头宽（1.2 格以上），三度叠着的纵距一格；楔形白离邻头孔心横竖都只半格上下
const NEIGHBOR_DX: f64 = 0.6;
const NEIGHBOR_DY: f64 = 0.75;
const NEIGHBOR_AREA: f64 = 2.5;

/// 紧挨大孔的楔形白至多多大（包围盒面积，平方线距）：量到的楔形白不过 0.4 格²上下，真头的内腔 0.55 格²以上。
const WEDGE_AREA: f64 = 0.45;

/// 楔形白对侧的壁至少多厚（相对线距）：邻头斜着的整片墨。
const WEDGE_FAR: f64 = 0.4;

/// 「8」字高孔的腰（[`split_waist`]）至多是上下两半最宽处的几成：两环只断开一个小口，腰不到半个内腔宽。
const WAIST: f64 = 0.5;

/// 加线那样的细横线：纵向不比谱线厚多少、横向连着至少这么长（相对线距）。找孔前先抹掉（只在找孔用的副本里），
/// 不然压在加线上的空心头，孔被加线劈成上下两半。头的环壁与它交叉处纵向墨段长，抹不到，环不断。
const LEDGER_RUN: f64 = 1.2;

/// 一页的孔，连同找孔用的两张图。
pub struct Holes {
    /// 0：符号墨抹掉加线样的细横线（压在线上的头：孔里那截线不算墨）；1：原图（间里的头：环的上下沿并在谱线里，谱线当环壁）；
    /// 2：原图逐行补窄白缝；3：同 0 但谱线边上的存疑像素不还墨；
    /// 4：原图逐列补窄白缝（环的侧边竖着断了一两行的间里头）。
    pub imgs: [Binary; 5],
    /// `(x, y, w, h)`（像素）、面积、出自哪张图。原图上的孔与第一张图的孔交叠的不重复收（压线的头在原图上被线劈成两半）。
    pub list: Vec<Hole>,
}

/// 一个孔：`(x, y, w, h)`、面积、出自哪张图
pub type Hole = ((i64, i64, i64, i64), i64, usize);

pub fn page_holes(f: &PageFrame) -> Holes {
    let raw = f.ink.symbol_ink();
    let mut ink = raw.clone();
    // 墨层标存疑时容线带比线宽厚出一点（线边毛糙）；间里的空心头，环的上下沿只有一两像素厚、正贴着谱线，
    // 会被一并当成线。找孔时把存疑像素里落在线宽以外的那一圈还给符号墨，环才是闭的。
    for s in &f.staves {
        let lines: &[usize] = if s.one_line { &[2] } else { &[0, 1, 2, 3, 4] };
        let (x0, x1) = (s.left.floor().max(0.0) as usize, (s.right.ceil() as usize).min(raw.w - 1));
        for &k in lines {
            let t = s.thick[k];
            let reach = (t / 2.0 + f.unit.thick).ceil() as i64 + 1;
            for x in x0..=x1 {
                let yc = s.line_y(k, x as f64);
                let c = yc.round() as i64;
                for y in (c - reach).max(0)..=(c + reach).min(raw.h as i64 - 1) {
                    if f.ink.at(x as i64, y) == LINE && (y as f64 - yc).abs() > t / 2.0 {
                        ink.data[y as usize * raw.w + x] = 1;
                    }
                }
            }
        }
    }
    let ink = erase_thin_rows(ink, f);
    let bare = erase_thin_rows(raw, f);
    let (w, h) = (ink.w, ink.h);
    let min_area = (f.unit.space * f.unit.space * 0.06).max(4.0) as u32;
    let rects = |img: &Binary| -> Vec<((i64, i64, i64, i64), i64)> { find_holes_area(&img.data, w, h, min_area).as_chunks::<5>().0.iter().map(|c| ((c[0] as i64, c[1] as i64, c[2] as i64, c[3] as i64), c[4] as i64)).collect() };
    let mut first = split_waist(join_split(rects(&ink), f), &ink, f.unit.space);
    // 压在谱线上、墨重的空心头：线的上下边毛在孔里，落在线宽以外，被上面还了墨，孔被劈成上下两截、各自外圈都不像。
    // 不还墨的那张图上同一处是完整一个孔：它吞下第一张图两个以上的孔、本身又不比头的内腔大（宽高不过外圈下限）时换成它
    // （间里的头在那张图上环漏了口，不成孔，不受影响）
    let inside = |a: &(i64, i64, i64, i64), b: &(i64, i64, i64, i64)| a.0 >= b.0 && a.1 >= b.1 && a.0 + a.2 <= b.0 + b.2 && a.1 + a.3 <= b.1 + b.3;
    let sp = f.unit.space;
    let small = |r: &(i64, i64, i64, i64)| (r.2 as f64) <= OUTER_W.0 * sp && (r.3 as f64) <= OUTER_H.0 * sp;
    let whole: Vec<_> = rects(&bare).into_iter().filter(|r| small(&r.0) && first.iter().filter(|a| inside(&a.0, &r.0)).count() >= 2).collect();
    first.retain(|a| !whole.iter().any(|r| inside(&a.0, &r.0)));
    let cross = |a: &(i64, i64, i64, i64), b: &(i64, i64, i64, i64)| a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
    let second: Vec<_> = split_waist(join_split(rects(&f.bin), f), &f.bin, f.unit.space).into_iter().filter(|r| !first.iter().chain(whole.iter()).any(|a| cross(&a.0, &r.0))).collect();
    // 原图逐行补上窄白缝（横向一维闭运算）：扫描件环的下沿（上沿）印断一小截，内腔从缺口漏进谱间的空白，
    // 前两张图都找不到孔；叠成「8」字的和弦全音符，一个环开口，另一个也因找不到叠着的同伴被当成不孤立。
    // 只收与前两张图的孔都不交叠的
    let closed = close_rows(&f.bin, (GAP_CLOSE * f.unit.space).round() as usize);
    // 补上的缝得只是孔沿上的一小截（不过孔宽的 [`GAP_SHARE`]）：整条底边都是补出来的，是字母、符尾两笔间敞口的空当
    // 上下至少一侧贴着一条横出孔外的线（谱线或加线）：断环在谱表上、加线上都是靠线封住另一边的；
    // 字母、符尾、休止与干之间的空当，对侧多是一笔弯或一个尖，横不出多远
    let (reach, out) = ((GAP_LINE_REACH * sp).ceil() as i64, (GAP_LINE_OUT * sp).round() as i64);
    let line_at = |x: i64, w: i64, (a, b): (i64, i64)| (a..=b).any(|yy| (x - out..x + w + out).all(|xx| f.bin.ink(xx, yy)));
    let patched = |&((x, y, w, h), _): &((i64, i64, i64, i64), i64)| {
        let n = |yy: i64| (x..x + w).filter(|&xx| closed.ink(xx, yy) && !f.bin.ink(xx, yy)).count();
        n(y - 1).max(n(y + h)) as f64 <= GAP_SHARE * w as f64 && (line_at(x, w, (y - 1 - reach, y - 1)) || line_at(x, w, (y + h, y + h + reach)))
    };
    let third: Vec<_> = rects(&closed).into_iter().filter(|r| patched(r) && !first.iter().chain(second.iter()).chain(whole.iter()).any(|a| cross(&a.0, &r.0))).collect();
    // 原图逐列补上窄白缝（纵向一维闭运算）：间里的空心头，环的侧边竖着断开一两行，上下沿靠谱线封着，内腔从那一小截漏出去
    let side_gap = (SIDE_GAP * sp).round() as usize;
    let tall = close_cols(&f.bin, side_gap);
    let mended = |&((x, y, w, h), _): &((i64, i64, i64, i64), i64)| {
        let n = |xx: i64| (y..y + h).filter(|&yy| tall.ink(xx, yy) && !f.bin.ink(xx, yy)).count();
        let (l, r) = ((x - 2..x).map(n).max().unwrap_or(0), (x + w..x + w + 2).map(n).max().unwrap_or(0));
        l.max(r) <= side_gap && slanted(&tall, (x, y, w, h), sp)
    };
    // 与已有的孔交叠的不收——只跟头那么大的比：内腔漏出去连成的长条空白，包围盒盖着半行，不算盖住
    let head_size = |r: &(i64, i64, i64, i64)| r.2 as f64 <= HOLE_W.1 * sp && r.3 as f64 <= HOLE_H.1 * sp;
    let fourth: Vec<_> = rects(&tall).into_iter().filter(|r| mended(r) && !first.iter().chain(second.iter()).chain(whole.iter()).chain(third.iter()).any(|a| head_size(&a.0) && cross(&a.0, &r.0))).collect();
    let list = first.into_iter().map(|(r, a)| (r, a, 0)).chain(whole.into_iter().map(|(r, a)| (r, a, 3))).chain(second.into_iter().map(|(r, a)| (r, a, 1))).chain(third.into_iter().map(|(r, a)| (r, a, 2))).chain(fourth.into_iter().map(|(r, a)| (r, a, 4))).collect();
    Holes { imgs: [ink, f.bin.clone(), closed, bare, tall], list }
}

/// 被一条横线劈成上下两半的孔并回一个：压在线上的空心头，线没被当谱线抹掉（墨重的头里那截线与环连成一片），
/// 或在原图上，孔被线隔成上下两截，每截的孔心都偏开格点半格上下、外圈也只有半个头高。
/// 两截左右相接或交叠（头是斜的，线斜着劈，两截常左右错开；二度和弦两头的孔左右隔着大半个头宽）、上下只隔一条线那么厚，隔着的那几行里至少一行在原图上是盖住两截、总长比孔宽多出两个 [`GAP_LINE_OUT`] 格的线（线的上下沿毛糙，不要求每行；
/// 不要求左右各横出那么多：斜头的孔贴着头的一侧，加线在那一侧只横出孔外不到 0.4 格，新编 016 一类），
/// 并起来不比孔的上限大（[`HOLE_W`]、[`HOLE_H`]；淡印本环壁只一两像素，压线头的孔高近一格）。
fn join_split(mut rs: Vec<((i64, i64, i64, i64), i64)>, f: &PageFrame) -> Vec<((i64, i64, i64, i64), i64)> {
    let sp = f.unit.space;
    let thick = f.staves.iter().flat_map(|s| s.thick.iter().copied()).fold(f.unit.thick, f64::max);
    let max_gap = (thick + 2.0 * f.unit.thick).ceil() as i64;
    let out = (GAP_LINE_OUT * sp).round() as i64;
    rs.sort_by_key(|r| (r.0 .1, r.0 .0));
    let mut gone = vec![false; rs.len()];
    let mut add = Vec::new();
    for i in 0..rs.len() {
        if gone[i] {
            continue;
        }
        let ((ax, ay, aw, ah), aa) = rs[i];
        let bottom = ay + ah;
        let pair = (i + 1..rs.len()).filter(|&j| !gone[j]).take_while(|&j| rs[j].0 .1 <= bottom + max_gap).find(|&j| {
            let (bx, by, bw, _) = rs[j].0;
            let over = (ax + aw).min(bx + bw) - ax.max(bx);
            let gap = by - bottom;
            let (x0, x1) = (ax.min(bx), (ax + aw).max(bx + bw));
            let at_ledger = on_ledger(f, (x0 + x1) as f64 / 2.0, (bottom + by) as f64 / 2.0);
            gap >= 1 && over >= 0 && (bottom..by).any(|yy| (x0..x1).all(|xx| f.bin.ink(xx, yy)) && (at_ledger || {
                let (mut l, mut r) = (x0, x1);
                while l - x0 > -(x1 - x0) - 2 * out && f.bin.ink(l - 1, yy) { l -= 1; }
                while r - x1 < (x1 - x0) + 2 * out && f.bin.ink(r, yy) { r += 1; }
                r - l >= x1 - x0 + 2 * out
            }))
        });
        let Some(j) = pair else { continue };
        let ((bx, by, bw, bh), ba) = rs[j];
        let (x0, x1) = (ax.min(bx), (ax + aw).max(bx + bw));
        let r = (x0, ay, x1 - x0, by + bh - ay);
        if r.2 as f64 > HOLE_W.1 * sp || r.3 as f64 > HOLE_H.1 * sp {
            continue;
        }
        let over = (ax + aw).min(bx + bw) - ax.max(bx);
        gone[i] = true;
        gone[j] = true;
        add.push((r, aa + ba + over.max(1) * (by - bottom)));
    }
    rs.into_iter().zip(gone).filter(|(_, g)| !g).map(|(r, _)| r).chain(add).collect()
}

/// 三度叠着的两个空心头（「8」字），环在相接处断开，两个内腔从那里连通，成了束着腰的一个高孔：从腰上切回两个。
/// 高过一个孔的上限、不过两倍，正中三分之一里最窄的一行不到上下两半各自最宽处的 [`WAIST`]，两半各自像头的孔才切；
/// 竖长的空当（干与干、波线与和弦之间）上下一样宽，没有腰。
fn split_waist(rs: Vec<((i64, i64, i64, i64), i64)>, img: &Binary, sp: f64) -> Vec<((i64, i64, i64, i64), i64)> {
    // 一行里框内最宽的一段白 (左, 宽)
    let run = |x: i64, w: i64, y: i64| {
        let (mut best, mut from) = ((x, 0), x);
        for xx in x..=x + w {
            if xx == x + w || img.ink(xx, y) {
                if xx - from > best.1 {
                    best = (from, xx - from);
                }
                from = xx + 1;
            }
        }
        best
    };
    let fits = |w: i64, h: i64| (HOLE_W.0 * sp..=HOLE_W.1 * sp).contains(&(w as f64)) && (HOLE_H.0 * sp..=HOLE_H.1 * sp).contains(&(h as f64));
    let mut out = Vec::with_capacity(rs.len());
    for (r, area) in rs {
        let (x, y, w, h) = r;
        if h as f64 <= HOLE_H.1 * sp || h as f64 > 2.0 * HOLE_H.1 * sp || w as f64 > HOLE_W.1 * sp {
            out.push((r, area));
            continue;
        }
        let rows: Vec<(i64, i64)> = (y..y + h).map(|yy| run(x, w, yy)).collect();
        let (a, b) = ((h / 3) as usize, (h - h / 3) as usize);
        let narrow = rows[a..b].iter().map(|v| v.1).min().unwrap_or(0);
        // 最窄的几行取中间一行
        let at: Vec<usize> = (a..b).filter(|&i| rows[i].1 == narrow).collect();
        let cut = at[at.len() / 2];
        let part = |i0: usize, i1: usize| {
            let (l, r) = rows[i0..i1].iter().filter(|v| v.1 > 0).fold((i64::MAX, i64::MIN), |m, v| (m.0.min(v.0), m.1.max(v.0 + v.1)));
            let widest = rows[i0..i1].iter().map(|v| v.1).max().unwrap_or(0);
            ((l, y + i0 as i64, r - l, (i1 - i0) as i64), rows[i0..i1].iter().map(|v| v.1).sum::<i64>(), widest)
        };
        let (up, down) = (part(0, cut), part(cut + 1, rows.len()));
        if [&up, &down].iter().all(|p| p.2 > 0 && fits(p.0 .2, p.0 .3) && narrow as f64 <= WAIST * p.2 as f64) {
            out.push((up.0, up.1));
            out.push((down.0, down.1));
        } else {
            out.push((r, area));
        }
    }
    out
}

/// `(x, y)` 正落在离它最近那行谱表外的加线位置上（偶数音级、离格点不过 [`GRID_TOL`]）：[`join_split`] 里劈开孔的那条线是加线，
/// 不必再量它比孔宽出多少。加线只比头宽一点，两个压着加线的二分头上下摞着（三度和弦）时，两条加线各自只横出孔外半格上下
///（破碎 m82 钢琴右手 C♯4、A3），量横出多少分不出线与别的横笔。
fn on_ledger(f: &PageFrame, x: f64, y: f64) -> bool {
    let Some(s) = f.staves.iter().min_by(|a, b| (a.y_of(x, 4.0) - y).abs().total_cmp(&(b.y_of(x, 4.0) - y).abs())) else { return false };
    let at = s.pos(x, y);
    let pos = (at / 2.0).round() * 2.0;
    (at - pos).abs() <= GRID_TOL && !(-1.0..=9.0).contains(&pos)
}

/// 加线那样的细横线抹掉：所在纵向墨段不厚、所在横向墨段够长（[`LEDGER_RUN`]）的像素
fn erase_thin_rows(mut ink: Binary, f: &PageFrame) -> Binary {
    let (w, h) = (ink.w, ink.h);
    let max_t = (f.unit.thick * 1.5).ceil() as usize + 1;
    let min_run = (f.unit.space * LEDGER_RUN) as usize;
    // 逐像素：所在纵向墨段不厚过 max_t 的记 1
    let mut thin = vec![0u8; w * h];
    for x in 0..w {
        let mut y = 0;
        while y < h {
            if ink.data[y * w + x] == 0 {
                y += 1;
                continue;
            }
            let a = y;
            while y < h && ink.data[y * w + x] != 0 {
                y += 1;
            }
            if y - a <= max_t {
                for yy in a..y {
                    thin[yy * w + x] = 1;
                }
            }
        }
    }
    // 一行里连着的墨够长、其中细的像素抹掉
    for y in 0..h {
        let mut x = 0;
        while x < w {
            if ink.data[y * w + x] == 0 {
                x += 1;
                continue;
            }
            let a = x;
            while x < w && ink.data[y * w + x] != 0 {
                x += 1;
            }
            if x - a >= min_run {
                for xx in a..x {
                    if thin[y * w + xx] != 0 {
                        ink.data[y * w + xx] = 0;
                    }
                }
            }
        }
    }
    ink
}

/// [`page_holes`] 第三张图补白缝的宽度上限（格）：环上印断的缺口多半不过三分之一格
const GAP_CLOSE: f64 = 0.35;
/// 同上，孔的上沿或下沿补上的像素最多占孔宽几成（环底印断的缺口量到过五成多；字母两笔间敞口的底八成多）
const GAP_SHARE: f64 = 0.65;
/// 同上，缺口对侧的线离孔沿最多几格（环壁的厚度）
const GAP_LINE_REACH: f64 = 0.4;
/// 同上，那条线在孔的左右两边各至少横出几格（加线比头宽，谱线更长）
const GAP_LINE_OUT: f64 = 0.4;

/// [`page_holes`] 第五张图竖着补白缝的高度上限（格）
const SIDE_GAP: f64 = 0.25;

/// 竖着补缝补出的孔至少多宽（格）、宽至少是高的几倍、上三分之一比下三分之一的白偏右多少（相对孔宽）：
/// 二分头的内腔是往右上斜的扁椭圆；降号的肚子、谱号的卷竖长，拍号数字围出的白不斜
const SIDE_W: f64 = 0.6;
const SIDE_FLAT: f64 = 1.05;
const SIDE_LEAN: f64 = 0.1;

/// 和弦里叠着的二分：两头中心至多横差多少（格）——同列的头对得齐，差一级错到干另一侧的差一格多；
/// 孔外到干的自由端至少还剩多长（格）——二分的干从头伸出三格上下，和弦里靠自由端的那个头也剩两格多，符尾贴着自由端
const STACKED_DX: f64 = 0.25;
const STACKED_REST: f64 = 1.75;

/// 孔是不是往右上斜的扁白（见 [`SIDE_W`]）
fn slanted(img: &Binary, (x, y, w, h): (i64, i64, i64, i64), sp: f64) -> bool {
    if (w as f64) < SIDE_W * sp || (w as f64) < SIDE_FLAT * h as f64 {
        return false;
    }
    let third = (h / 3).max(1);
    let mid = |a: i64, b: i64| {
        let (n, m) = (a..b).flat_map(|yy| (x..x + w).map(move |xx| (xx, yy))).filter(|&(xx, yy)| !img.ink(xx, yy)).fold((0i64, 0i64), |(n, m), (xx, _)| (n + 1, m + xx - x));
        m as f64 / n.max(1) as f64
    };
    mid(y, y + third) - mid(y + h - third, y + h) >= SIDE_LEAN * w as f64
}

/// 干贴着头该在的那侧，且头这端越过头心不过 [`ALT_OVERSHOOT`] 格、或越过的那截里有同列别的头（孔或实心头）
fn stem_fits(holes: &Holes, beside: &[(Head, Option<Stem>)], hole: (i64, i64, i64, i64), head: &Head, st: &Stem, sp: f64, scale: f64) -> bool {
    let side = if st.up { st.x as f64 - head.x } else { head.x - st.x as f64 };
    let over = if st.up { st.bottom as f64 - head.y } else { head.y - st.top as f64 };
    if side <= 0.0 {
        return false;
    }
    if over <= ALT_OVERSHOOT * sp {
        return true;
    }
    let in_tail = |x: f64, y: f64| {
        let d = if st.up { y - head.y } else { head.y - y };
        (x - head.x).abs() <= 0.5 * sp && d >= 0.5 * sp && d <= over + 0.5 * sp
    };
    let head_like = |r: &(i64, i64, i64, i64)| r.2 as f64 >= HOLE_W.0 * sp * scale.min(1.0) && r.2 as f64 <= HOLE_W.1 * scale * sp && r.3 as f64 >= HOLE_H.0 * sp * scale.min(1.0) && r.3 as f64 <= HOLE_H.1 * scale * sp;
    holes.list.iter().any(|(r, _, _)| *r != hole && head_like(r) && in_tail(r.0 as f64 + r.2 as f64 / 2.0, r.1 as f64 + r.3 as f64 / 2.0)) || beside.iter().any(|(b, _)| in_tail(b.x, b.y))
}

/// 逐列把上下都是墨、高不过 `gap` 的白段涂黑
fn close_cols(img: &Binary, gap: usize) -> Binary {
    let mut out = img.clone();
    let (w, h) = (img.w, img.h);
    let mut last = vec![usize::MAX; w];
    for y in 0..h {
        for x in 0..w {
            if img.data[y * w + x] != 0 {
                let l = last[x];
                if l != usize::MAX && y - l > 1 && y - l - 1 <= gap {
                    for yy in l + 1..y {
                        out.data[yy * w + x] = 1;
                    }
                }
                last[x] = y;
            }
        }
    }
    out
}

/// 逐行把两侧都是墨、宽不过 `gap` 的白段涂黑
fn close_rows(img: &Binary, gap: usize) -> Binary {
    let mut out = img.clone();
    let w = img.w;
    for y in 0..img.h {
        let row = &mut out.data[y * w..(y + 1) * w];
        let mut last: Option<usize> = None;
        for x in 0..w {
            if row[x] != 0 {
                if let Some(l) = last {
                    if x - l > 1 && x - l - 1 <= gap {
                        row[l + 1..x].fill(1);
                    }
                }
                last = Some(x);
            }
        }
    }
    out
}

/// 孔的一侧的环壁：在包围盒那条边中点两侧各 `half` 像素的那些行（列）上，先从边往里退到孔里（斜椭圆的孔，边上那一格多半还是壁），
/// 再往外 (dx, dy) 数连着的墨。回 (最厚的壁厚, 壁伸出包围盒最远多少)。`depth`：往里最多退多少；数到 `cap` 为止。
///
/// `lean`：孔是斜扁的椭圆。环也是斜的，靠孔顶、孔底的一两行顺着环的长边数过去，会数到上限，
/// 正中那些行仍是薄薄一道壁。数到上限的行不到一半时不算它们，取其余的行。
/// 两个实心头叠着夹出的楔形白是多数行都数到上限，照旧。试过不要求斜：印得粗的几首冒出大批假二分，净亏；
/// 试过再要求数到上限的行都在环厚的那一头：孔底那行外圈也常数到上限，真头又丢回去。
#[allow(clippy::too_many_arguments)]
fn wall(img: &Binary, x: i64, y: i64, dx: i64, dy: i64, half: i64, depth: i64, cap: i64, lean: bool, on_line: &dyn Fn(i64) -> bool) -> (i64, i64) {
    let widest = |a: (i64, i64), t: i64, back: i64| (a.0.max(t), a.1.max(t - back));
    // 没数到上限的、数到上限的、压着线又数到上限的，三类行各自最厚的
    let (mut thin, mut full, mut lined) = ((0, 0), (0, 0), (0, 0));
    let (mut n, mut n_full) = (0, 0);
    for k in -half..=half {
        let (sx, sy) = (x + k * dy.abs(), y + k * dx.abs());
        let Some(back) = (0..depth).find(|&d| !img.ink(sx - dx * d, sy - dy * d)) else { continue };
        let (hx, hy) = (sx - dx * back, sy - dy * back);
        let t = (0..cap).take_while(|&t| img.ink(hx + dx * (t + 1), hy + dy * (t + 1))).count() as i64;
        if t >= cap && dy == 0 && on_line(sy) {
            lined = widest(lined, t, back);
            continue;
        }
        n += 1;
        if t >= cap {
            n_full += 1;
            full = widest(full, t, back);
        } else {
            thin = widest(thin, t, back);
        }
    }
    if n == 0 || (thin == (0, 0) && full == (0, 0)) {
        lined
    } else if lean && n_full * 2 < n {
        thin
    } else {
        (thin.0.max(full.0), thin.1.max(full.1))
    }
}

/// 只剩半个的孔，孔心离它压着的那条线多远以内归线（音级）。
const HALF_HOLE: f64 = 0.62;
/// 孔矮过多少格算只剩半个：整孔高约 0.7~0.9 格，劈开后一半不过 0.4~0.5。
const HALF_HOLE_H: f64 = 0.6;
/// 查加线时按孔宽估头缘用的壁厚（相对线距）：与 [`super::ledgers::ledger_pos`] 量加线的起点一致。
const LEDGER_WALL: f64 = 0.2;

/// 一行谱的空心头与全音符（各带找到的干；全音符没有）。`scale`：本页符头比常见的大多少（[`super::head_scale`]），
/// 孔、外圈、环壁、全音符墨块的尺寸上限照它放大——上限是照常见字体定的，头大的字体整页的孔都会超。
/// `beside`：已认出的实心头（与干），两声部同音一实一空并排时认空心头用（见 [`BESIDE_DX`]）；不需要时给空。
pub fn hollow_heads(f: &PageFrame, holes: &Holes, claims: &Claims, si: usize, x_from: f64, scale: f64, beside: &[(Head, Option<Stem>)]) -> Vec<(Head, Option<Stem>)> {
    hollow_heads_traced(f, holes, claims, si, x_from, scale, beside, &mut |_, _| {})
}

/// 同 [`hollow_heads`]，每个落在本行范围里的孔在哪一关被丢（或留下）报给 `trace(孔, 说明)`：排查用。
#[allow(clippy::too_many_arguments)]
pub fn hollow_heads_traced(f: &PageFrame, holes: &Holes, claims: &Claims, si: usize, x_from: f64, scale: f64, beside: &[(Head, Option<Stem>)], trace: &mut dyn FnMut((i64, i64, i64, i64), String)) -> Vec<(Head, Option<Stem>)> {
    let s = &f.staves[si];
    let sp = s.space();
    let (lo, hi) = band(f, si);
    let wall_max = (WALL_MAX * scale * sp) as i64;
    // 尺寸下限只跟着缩、不跟着放：小号行（倍数小于 1）的头整个小一圈
    let small_k = scale.min(1.0);
    let mut out = Vec::new();
    for &((hx, hy, hw, hh), area, which) in &holes.list {
        let img = &holes.imgs[which];
        let (cx, cy) = (hx as f64 + hw as f64 / 2.0, hy as f64 + hh as f64 / 2.0);
        if cx < x_from || cx > s.right || cy < lo || cy > hi {
            continue;
        }
        let (w, h) = (hw as f64 / sp, hh as f64 / sp);
        let hole = (hx, hy, hw, hh);
        if w < HOLE_W.0 * small_k || w > HOLE_W.1 * scale || h < HOLE_H.0 * small_k || h > HOLE_H.1 * scale {
            trace(hole, format!("孔的大小 {w:.2} × {h:.2} 格不像"));
            continue;
        }
        // 原图上的孔：两根符干（或干与小节线）夹在上下两条谱线之间的方格子也是「孔」。头的孔是斜椭圆被线截出来的，
        // 占不满包围盒；方格子占满
        let full = area as f64 / (hw * hh) as f64;
        if matches!(which, 1 | 4) && full > BOX_FULL {
            trace(hole, format!("原图上的孔占满包围盒（{full:.2}）：是线与竖笔围出的格子"));
            continue;
        }
        // 紧挨着一个大得多的头样孔（孔心横距不到 [`NEIGHBOR_DX`]、纵距不到 [`NEIGHBOR_DY`] 格）：同一列上差一级的两个头排不出来
        // （二度总错到干的两边，孔心横距一个头宽），这是三度叠着的两个空心环与干之间夹出的小楔形白，不是另一个头。
        // 楔形白本身小（包围盒不过 [`WEDGE_AREA`] 格²），真头的内腔约 0.8×0.7 格：旁边的大孔若是干、谱线与头围出的格子，这个是真头
        let small = w * h <= WEDGE_AREA;
        if let Some(&((ox, oy, ow, oh), _, _)) = holes.list.iter().find(|&&((ox, oy, ow, oh), oa, _)| {
            let head_like = (ow as f64 / sp) >= HOLE_W.0 * small_k && (ow as f64 / sp) <= HOLE_W.1 * scale && (oh as f64 / sp) >= HOLE_H.0 * small_k && (oh as f64 / sp) <= HOLE_H.1 * scale;
            let (ocx, ocy) = (ox as f64 + ow as f64 / 2.0, oy as f64 + oh as f64 / 2.0);
            small && head_like && oa as f64 >= NEIGHBOR_AREA * area as f64 && (ocx - cx).abs() < NEIGHBOR_DX * sp && (ocy - cy).abs() < NEIGHBOR_DY * sp
        }) {
            trace(hole, format!("紧贴大得多的孔 {ox},{oy} {ow}×{oh}：是环与干夹出的楔形白"));
            continue;
        }
        let raw = s.pos(cx, cy);
        // 谱表外的：按实际量到的加线重算（扫描件加线常比外推的远或近）。偏离格点的才改音级；
        // 量到的加线位置（与外推之差 `shift`）还给下面判左右壁的行压不压线用
        let measured = super::ledgers::ledger_pos(f, si, hole, raw);
        let shift = measured.map_or(0.0, |m| m - raw);
        let mut at = raw;
        if (at - at.round()).abs() > GRID_TOL {
            at = measured.unwrap_or(at);
        }
        let mut pos = at.round() as i32;
        // 加线印得比线距疏的字体，外推的格点对不上：照实际印着的加线数（壁厚先按常见的四分之一格估）
        let walk = |x: f64, half_w: f64| ledger_walk(f, &Head { staff: si, x, y: cy, pos: raw.round() as i32, kind: HeadKind::Half, fill: 0.0, score: 0.0, acc: None, cross: false, rid: None }, half_w, true);
        let mut walked = false;
        if (at - pos as f64).abs() > GRID_TOL {
            if let Some(p) = walk(cx, hw as f64 / 2.0 + 0.25 * sp) {
                (pos, at, walked) = (p, p as f64, true);
            }
        }
        let off_grid = (at - pos as f64).abs() > GRID_TOL;
        if off_grid {
            // 压线的头，孔被线劈成两半、漏开的那半没成孔：剩下的是个矮孔，孔心偏到线的一侧半级上下，归线。
            // 高的是整孔，只是印偏了，归近的一级。是不是头留给下面的环壁、外圈去判
            let line = (at / 2.0).round() * 2.0;
            pos = if h < HALF_HOLE_H && (at - line).abs() <= HALF_HOLE { line } else { at.round() } as i32;
            at = pos as f64;
        }
        if (at - pos as f64).abs() > GRID_TOL || !(POS_MIN..=POS_MAX).contains(&pos) {
            trace(hole, format!("孔心音级 {at:.2} 不在格点上（图{which}）"));
            continue;
        }
        // 外圈：孔的包围盒加四面的环壁（各面在中点附近几行 / 列上取最厚的）
        let (x, y) = (cx.round() as i64, cy.round() as i64);
        let half = ((0.22 * sp).round() as i64).max(1);
        let (up, down) = (wall(img, x, hy, 0, -1, half, hh, wall_max, false, &|_| false), wall(img, x, hy + hh - 1, 0, 1, half, hh, wall_max, false, &|_| false));
        // 左右壁：正压着线（谱线、加线所在的整音级）的行撞到上限的不算——压在线上的头，线被干截成短段、没被当加线抹掉，顺着线数到顶；
        // 别的行都撞顶（旁边真是实心的墨）才按撞顶算。不压线的行撞顶照算：两个实心头叠成三度夹出的楔形白，壁里只有一两行差一点没撞顶
        let line_px = f.unit.thick.max(1.0);
        // （谱表外按量到的加线平移：扫描件的加线偏开外推位置一两个像素又印得粗，压线的行就数不全）
        let on_line = |row: i64| {
            let at = s.pos(cx, row as f64) + shift;
            let r = (at / 2.0).round() * 2.0;
            (at - r).abs() * sp / 2.0 <= line_px
        };
        let lean = slanted(img, hole, sp);
        let (mut left, mut right) = (wall(img, hx, y, -1, 0, half, hw, wall_max, lean, &on_line), wall(img, hx + hw - 1, y, 1, 0, half, hw, wall_max, lean, &on_line));
        if up.1 <= 0 || down.1 <= 0 || left.1 <= 0 || right.1 <= 0 {
            trace(hole, "有一侧没有环壁".into());
            continue;
        }
        // 一侧的壁只是一根竖笔（不比谱线厚）、上下都穿出孔外半格：孔直接贴着干，中间没有自己的环壁。
        // 空心头的环夹在孔与干之间，壁至少是环加干两层；这是三度叠着的两个头（内腔漏开、找不出孔）与干之间夹出的楔形白，
        // 对侧的「壁」是邻头的整片墨（至少 [`WEDGE_FAR`] 格厚）。两侧都薄的是细环的真头（贴着干或小节线），照收
        let bare = (f.unit.thick.ceil() as i64).max(1);
        let pierce = (0.5 * sp).round() as i64;
        let through_col = |c: i64| ((hy - pierce)..(hy + hh + pierce)).filter(|&r| img.ink(c, r)).count() as i64 * 10 >= (hh + 2 * pierce) * 9;
        let thick_side = (WEDGE_FAR * sp).round() as i64;
        if (left.1 <= bare && right.1 >= thick_side && through_col(hx - 1)) || (right.1 <= bare && left.1 >= thick_side && through_col(hx + hw)) {
            trace(hole, format!("一侧的壁只是一根穿过的竖笔（左{} 右{}）", left.1, right.1));
            continue;
        }
        // 一侧的壁是旁边已认出的实心头挂的干、上下都穿出孔外半格：那是别的音的干与斜笔（弧、杠头）、谱线围出的空当，
        // 不是环——空心头的壁最多往一头接自己的干。望十架第 2 页：上加线的实心头朝下的干、斜弧与第二线夹出的楔形白认成过假二分。
        // 那个实心头若与孔同高、横向紧贴孔（一格内），不算：要么是和弦里叠着的空心头外圈本身被种子当成了实心（同一根干上下挂两个二分，
        // 干自然穿出各自的孔外），要么是两声部同音一实一空并排、干立在两头之间（交给下面的并排判据）。
        // 楔形白的实心头总在竖向远处（干从头上伸过来）；只比左右不够，朝下的干在头左边、干右的楔形白正在那头的左右范围里。
        // 试过不比横向、同高就放：新编净亏（隔着别的音、同高的实心头旁的楔形白又放回来了）。
        // 试过左右两壁都薄（不过 0.3 格）的当整环放过：新编、望十架都净亏。
        // 同一根干上叠着的两个二分音，邻音的内腔糊死、被种子当成了实心，它的干穿过这个孔也是「别人的干」，但孔是真的：
        // 两头同列、干立在按朝向该在的一侧、孔是斜的扁椭圆的放过（[`STACKED_DX`]）。空当的实心头多半在干的另一侧（横距一格多），
        // 孔是方的、直边的；八分音的尾与谱线夹的空当也同列也扁，但就在干的自由端跟前，按干端露出多长分开（[`STACKED_REST`]）
        let slant = matches!(which, 0 | 1) && hw as f64 >= FLAT * hh as f64 && h >= HALF_HOLE_H * small_k && slanted(img, hole, sp);
        let stacked = |b: &Head, st: &Stem| {
            let free = if st.up { hy - st.top } else { st.bottom - hy - hh };
            slant && (b.x - cx).abs() <= STACKED_DX * sp && st.up != ((st.x as f64) < cx) && free as f64 >= STACKED_REST * sp
        };
        let reach = (0.5 * sp).round() as i64;
        let tol = (f.unit.thick.ceil() as i64).max(1);
        if let Some((b, _)) = beside.iter().find(|(b, st)| {
            st.is_some_and(|st| {
                let wall_col = (hx - left.1 - tol..hx + tol).contains(&st.x) || (hx + hw - tol..hx + hw + right.1 + tol).contains(&st.x);
                let level = (b.y - (hy as f64 + hh as f64 / 2.0)).abs() < hh as f64 / 2.0 + 0.5 * sp;
                let near = b.x >= (hx - left.1) as f64 - sp && b.x <= (hx + hw + right.1) as f64 + sp;
                b.staff == si && b.kind == HeadKind::Filled && !(level && near) && wall_col && st.top <= hy - reach && st.bottom >= hy + hh + reach && !stacked(b, &st)
            })
        }) {
            trace(hole, format!("一侧的壁是位 {} 实心头的干、上下都穿出孔外", b.pos));
            continue;
        }
        // 左右的壁厚到顶的不是环：那是一个实心头与旁边的竖笔、上下两条谱线围出的空当。
        // 只有一侧厚、那一侧贴着同音级的实心头且它的干立在两头之间的，是两声部同音一实一空并排：
        // 厚的那侧按另一侧的壁量外圈，空心头挂同一列上朝反方向的那段干
        let mut paired: Option<Stem> = None;
        // 两声部二度错开（下声部实心头在左、上声部空心头在右，或反过来）：厚的一侧贴着的是差一个音级的实心头，
        // 按另一侧的壁量外圈，干照常找（得找到，不走全音符）。孔得横着扁（[`FLAT`]）：空心头的孔是斜放的椭圆，
        // 琶音波线与实心和弦之间夹出的竖长空当也是一侧薄一侧厚、旁边有差一级的实心头
        let flat = hw as f64 >= FLAT * hh as f64;
        let mut second = false;
        // 同一根干上二度错开的两个空心头（和弦里差一级的两个音左右分在干两边）：厚的一侧是干连着另一个头的环，
        // 那个头的孔就在厚的一侧、差一个音级。照样按另一侧的壁量外圈；它们共干，干长不限，但得找到干（同 `second`），
        // 且干立在厚的一侧、紧贴孔缘外（[`CHORD_STEM_GAP`]）。记下厚的是不是左侧
        let mut chord_second: Option<bool> = None;
        if (left.0 >= wall_max) != (right.0 >= wall_max) {
            let on_left = left.0 >= wall_max;
            // 薄的那侧得是弯的环壁：壁里有一列竖着贯通孔高、上下各穿出半格的，是小节线、别的干（或琶音波线）
            // 与实心头夹出的空当——空心头的壁最多往一头接一根干，不会两头都穿出去
            let reach = (0.5 * sp).round() as i64;
            let cols = if on_left { (hx + hw)..(hx + hw + right.1) } else { (hx - left.1)..hx };
            let through = cols.into_iter().any(|c| {
                let span = (hy - reach)..(hy + hh + reach);
                let n = hh + 2 * reach;
                span.filter(|&r| img.ink(c, r)).count() as i64 * 10 >= n * 9
            });
            if flat && !through {
                second = beside_second(beside, si, pos, cx, on_left, sp);
                if !second && hole_second(holes, hole, |x, y| s.pos(x, y), pos, on_left, BESIDE_DX.1 * sp, sp, scale) {
                    chord_second = Some(on_left);
                }
                if second || chord_second.is_some() {
                    if on_left {
                        left = right;
                    } else {
                        right = left;
                    }
                }
            }
        }
        // 两声部同音并排：左边是实心头（干朝上），右边紧挨着一个全音符。实心头的墨、干、符尾挨着环的左壁，左壁量不准，
        // 旁边那根干或符尾也会被当成它的干。按外侧那道壁对称着量，环有全音符那么宽、孔是竖的（二分头的孔是扁的斜椭圆）、
        // 外侧的边是鼓的（孔心以上、以下都有一行比孔心那行缩进 [`BULGE`] 格以上；实心头与竖笔、断线夹出的空当，外侧是直的或斜的）就是全音符
        // 旁边差一级的（和弦里二度错开）左右都可能，另一个头是实是空都一样：一侧撑到顶、另一侧是鼓的薄壁，
        // 比孔还窄（还原号的方孔贴着差一级的实心头，外侧的「壁」是另一个头，比孔宽）
        let thick_left = left.0 >= wall_max;
        let (out_x, out_dir, thin_side) = if right.0 < wall_max { (hx + hw - 1, 1, right) } else { (hx, -1, left) };
        let edge = |y: i64| (1..=wall_max).take_while(|&d| d <= 2 || img.ink(out_x + out_dir * d, y)).last().unwrap_or(0);
        let bulge = (BULGE * sp).floor().max(1.0) as i64;
        // 取上半、下半各行里缩得最多的那行：孔顶、孔底常压着谱线，那一行顺着线数出去，看着反而不缩
        // 最鼓的地方取孔心上下各四分之一孔高里最宽的（孔心行按孔的外接框算，框被谱线截歪了就不在正中）
        let peak = (y - hh / 4..=y + hh / 4).filter(|&r| !on_line(r)).map(edge).max().unwrap_or(0);
        let shrunk = |mut rows: std::ops::Range<i64>| rows.any(|r| peak - edge(r) >= bulge);
        let ring = hh >= hw && thin_side.0 < wall_max && shrunk(hy..y) && shrunk(y + 1..hy + hh) && (hw + 2 * thin_side.1) as f64 / sp >= whole_min(scale);
        // 环比常见的宽（字大、墨厚）的，两头中心也离得远些：实心头半宽加环的半宽，再容四分之一格空隙
        let beside_max = (WHOLE_BESIDE_DX.1 * sp).max((hw + 2 * thin_side.1) as f64 / 2.0 + 0.9 * sp);
        let whole_beside = ring
            && ((out_dir > 0 && beside.iter().any(|(b, st)| b.staff == si && b.kind == HeadKind::Filled && b.pos == pos && st.is_some_and(|st| st.up) && (WHOLE_BESIDE_DX.0 * sp..=beside_max).contains(&(cx - b.x))))
                || (thick_left != (right.0 >= wall_max) && thin_side.1 < hw && (beside_second(beside, si, pos, cx, thick_left, sp) || hole_second(holes, hole, |x, y| s.pos(x, y), pos, thick_left, (hw + 2 * thin_side.1) as f64, sp, scale))));
        if whole_beside {
            if out_dir > 0 {
                left = right;
            } else {
                right = left;
            }
        }
        if left.0 >= wall_max || right.0 >= wall_max {
            let on_left = left.0 >= wall_max;
            let partner = (on_left != (right.0 >= wall_max)).then(|| beside_partner(beside, si, pos, cx, on_left, sp)).flatten();
            let stem = partner.and_then(|st| {
                let cyi = cy.round() as i64;
                let reach = (BESIDE_STEM * sp) as i64;
                // 实心头干朝上，空心头的干就是这一列在头心以下的那段（反之亦然）
                let own = |x: i64, end: i64| if st.up { Stem { x, top: cyi + 1, bottom: end, up: false } } else { Stem { x, top: end, bottom: cyi - 1, up: true } };
                let end = if st.up { st.bottom } else { st.top };
                if (end - cyi) * (if st.up { 1 } else { -1 }) >= reach {
                    return Some(own(st.x, end));
                }
                // 两根干错开一两列的（各贴各的头缘，矢量导出的细干常不落在同一列）：实心头的干到头心为止，
                // 旁边那一列从头缘起另有一根朝反方向的
                let (d, ink) = (if st.up { 1 } else { -1 }, f.stem_ink());
                let from = cyi + d * (0.5 * sp).round() as i64;
                let slack = f.unit.thick.ceil() as i64 + 1;
                let (len, x) = (st.x - slack..=st.x + slack).map(|x| ((0..).take_while(|k| ink.at(x, from + d * k) != BG).count() as i64, x)).max()?;
                let end = from + d * (len - 1);
                (len > 0 && (end - cyi).abs() >= reach).then_some(own(x, end))
            });
            match stem {
                Some(st) => {
                    if on_left {
                        left = right;
                    } else {
                        right = left;
                    }
                    paired = Some(st);
                }
                None => {
                    trace(hole, format!("左右的壁太厚（左{} 右{}）：旁边是实心的墨", left.0, right.0));
                    continue;
                }
            }
        }
        // 上下的壁只算到 `WALL_V` 格：和弦里上下相邻的头共用一道壁，间里的头上下是整条谱线。
        // 正上 / 正下另有一个头那么大的孔（三度叠着的两个空心头）：中间那道壁两家共用，这一侧只算两孔间距的一半
        let wall_v = (WALL_V * sp).ceil() as i64;
        let shared = |below: bool| -> Option<i64> {
            holes
                .list
                .iter()
                .filter(|&&((ox, oy, ow, oh), _, _)| {
                    let head_like = (ow as f64 / sp) <= HOLE_W.1 * scale && (oh as f64 / sp) <= HOLE_H.1 * scale && (ow as f64 / sp) >= HOLE_W.0 * small_k;
                    head_like && (ox, oy, ow, oh) != hole && ox.max(hx) < (ox + ow).min(hx + hw) && ((ox + ow).min(hx + hw) - ox.max(hx)) * 2 >= ow.min(hw)
                })
                .map(|&((_, oy, _, oh), _, _)| if below { oy - (hy + hh) } else { hy - (oy + oh) })
                .filter(|&g| g >= 0 && g <= wall_v)
                .min()
                .map(|g| (g + 1) / 2)
        };
        let (up_v, down_v) = (up.1.min(wall_v).min(shared(false).unwrap_or(i64::MAX)), down.1.min(wall_v).min(shared(true).unwrap_or(i64::MAX)));
        let mut outer_h = (hh + up_v + down_v) as f64 / sp;
        // 超高、一侧的壁数到上限而另一侧是薄壁：那一侧贴着别的墨（二度贴着的另一声部实心头），环本是上下对称的，按薄的一侧重量。
        // 只在超高时重量：不超高的照原样（试过一律按薄的一侧算，间里的头上沿并在谱线里、量成厚壁，外圈矮过下限，丢头）。
        // 孔得横着扁（[`FLAT`]）：谱号卷里夹出的近方的孔也是一侧挨着谱线变厚
        if outer_h > OUTER_H.1 * scale && flat && up_v.max(down_v) >= wall_v && up_v.min(down_v) < wall_v {
            outer_h = (hh + 2 * up_v.min(down_v)) as f64 / sp;
        }
        let (xl, xr) = (hx - left.1, hx + hw - 1 + right.1);
        // 原图上小节线（已被框架层认下）与旁边的竖笔 / 琶音线在谱线间夹出的空当不是空心头
        if matches!(which, 1 | 4) && ((xl..hx).any(|x| claims.bar_col(si, x)) || (hx + hw..=xr).any(|x| claims.bar_col(si, x))) {
            trace(hole, "原图上的孔一侧贴着小节线".into());
            continue;
        }
        let outer_w = (xr - xl + 1) as f64 / sp;
        if outer_h < OUTER_H.0 * small_k || outer_h > OUTER_H.1 * scale || outer_w < OUTER_W.0 * small_k || outer_w > OUTER_W.1 * scale {
            trace(hole, format!("外圈 {outer_w:.2} × {outer_h:.2} 格不像（壁 上{} 下{} 左{} 右{}）", up.1, down.1, left.1, right.1));
            continue;
        }
        let half_w = (xr - xl + 1) as f64 / 2.0;
        let mut head = Head { staff: si, x: (xl + xr) as f64 / 2.0, y: cy, pos, kind: HeadKind::Half, fill: 0.0, score: 0.0, acc: None, cross: false, rid: None };
        if !walked && !ledger_ok(f, &head, half_w) {
            if let Some(p) = walk(head.x, half_w) {
                (head.pos, pos) = (p, p);
                walked = true;
            }
        }
        // 左右壁量的是正中几行，压在线上的头正中就是加线，伸出头外的那截被数进了壁里，头显得宽、外面再没有加线。
        // 两侧都量到了细横墨（`measured`）的，按孔宽加常见的壁厚估头缘再查一遍
        let snug = half_w.min(hw as f64 / 2.0 + LEDGER_WALL * sp);
        if !walked && !ledger_ok(f, &head, half_w) && !(measured.is_some() && ledger_ok(f, &head, snug)) {
            trace(hole, format!("位 {pos}（孔心 {raw:.2}，量到加线后 {measured:.2?}）在谱表外、没有加线（壁 左{} 右{}）", left.1, right.1));
            continue;
        }
        if whole_beside {
            trace(hole, format!("全音符，位 {pos}，与同音实心头并排"));
            head.kind = HeadKind::Whole;
            out.push((head, None));
            continue;
        }
        if let Some(st) = paired {
            trace(hole, format!("二分，位 {pos}，与同音实心头并排，干 {st:?}"));
            out.push((head, Some(st)));
            continue;
        }
        let mut found = find_stem(&f.stem_ink(), &head, sp, f.unit.thick, Some((xl, xr)), &|x| claims.bar_col(si, x));
        // 找到的干正是旁边差一级以内的实心头已挂的那根：实心头与空心头不共干，那是二度错开的两个声部，
        // 实心头的干贴着它朝上的右缘、空心头的干贴着左缘朝下（反之亦然），两根只差一两个干宽，长的那根先被找到。
        // 让出那根的列再找一次；找不到照旧。再找到的干得与让出的那根反向（同向的多半是同一根粗干的另一边），
        // 从头边起笔（头这一端越过头心不过 [`ALT_OVERSHOOT`] 格），贴着该挂的那侧缘（朝上在右、朝下在左，
        // 离头心至少 [`ALT_SIDE`] 格）。从头另一侧穿过去的、立在头正中或反侧的，是旁边和弦、琶音或别的声部的竖笔，
        // 改挂上去冒出过假二分
        if let Some(st) = found {
            if let Some(own) = filled_stem_at(beside, si, pos, head.x, &st, sp, f.unit.thick) {
                let gap = (f.unit.thick.ceil() as i64).max(1);
                if let Some(alt) = find_stem(&f.stem_ink(), &head, sp, f.unit.thick, Some((xl, xr)), &|x| claims.bar_col(si, x) || (x - own).abs() <= gap) {
                    let over = if alt.up { alt.bottom as f64 - head.y } else { head.y - alt.top as f64 };
                    let side = if alt.up { alt.x as f64 - head.x } else { head.x - alt.x as f64 };
                    if alt.up != st.up && over <= ALT_OVERSHOOT * sp && side >= ALT_SIDE * sp {
                        found = Some(alt);
                    }
                }
            }
        }
        match found {
            // 补缝补出的孔只认全音符：带干的那些多是扫描件上干与休止、符尾间被谱线夹住的空当
            Some(_) if which == 2 => trace(hole, format!("位 {pos} 补缝补出的孔挂上了干")),
            Some(st) if second && (st.bottom - st.top) as f64 > SECOND_STEM * sp => {
                trace(hole, format!("位 {pos} 与二度错开的实心头相贴，干长 {:.1} 格不像单个声部的干", (st.bottom - st.top) as f64 / sp))
            }
            // 调号里并排的两个升号，格子也是一侧厚一侧薄、差一级的两个孔，竖笔从格子上下穿出、立在孔的正中
            Some(st) if chord_second.is_some_and(|on_left| {
                let gap = if on_left { hx - st.x } else { st.x - (hx + hw - 1) } as f64;
                !(0.0..=CHORD_STEM_GAP * sp).contains(&gap)
            }) => trace(hole, format!("位 {pos} 与二度错开的空心头相贴，干 {} 不贴厚的一侧孔缘", st.x)),
            // 竖着补缝补出的孔：干得贴着该在的那侧（朝上在右、朝下在左），头这端越过头心的那截里得有同列别的头（和弦）。
            // 弧线与谱线、竖笔围出的小白，竖笔立在反侧，或从上下两头都穿过去
            // 孔心偏开格点的同样严：弧、临时号与干围出的小白孔心落在哪都有
            Some(st) if (which == 4 || off_grid) && !stem_fits(holes, beside, hole, &head, &st, sp, scale) => trace(hole, format!("位 {pos} 竖补的或偏开格点的孔，干 {st:?} 不在该在的一侧或两头穿出")),
            // 孔心偏开格点、又落在某个实心头那根干的尾端：干与符尾、谱线之间夹出的空当。
            // （试过再按头框里墨的占比剔磨花的实心头：小字号的真空心头占 0.72~0.88，磨花的占 0.78~0.91，分不开）
            Some(st) if off_grid && at_filled_tail(beside, &head, &st, sp, f.unit.thick) => trace(hole, format!("位 {pos} 偏开格点的孔，在实心头的干 {} 的尾端", st.x)),
            Some(st) => {
                trace(hole, format!("二分，位 {pos}，图{which}，干 {st:?}{}", if off_grid { format!("，孔心偏在 {raw:.2}") } else { String::new() }));
                out.push((head, Some(st)))
            }
            // 竖着补缝补出的孔只认带干的
            None if which == 4 => trace(hole, format!("位 {pos} 竖补的孔没有干")),
            None if second => trace(hole, format!("位 {pos} 与二度错开的实心头相贴，没有干")),
            None if chord_second.is_some() => trace(hole, format!("位 {pos} 与二度错开的空心头相贴，没有干")),
            // 偏开格点又没有干：弧与谱线夹出的小白也凑得成孤立的环
            None if off_grid => trace(hole, format!("位 {pos} 偏开格点的孔没有干")),
            // 加线照实际印着的数出来的（外推落空）、又没有干：两样证据都缺，字和记号的圈旁边也凑得出细横墨
            None if walked => trace(hole, format!("位 {pos} 加线外推落空，没有干")),
            None => {
                // 全音符：够宽、所在墨块就是孤立的一个环
                let (alone, union) = isolated_ring(f, si, holes, hole, y, (left.1, right.1), half, scale, sp);
                // 孔不扁（高不小于宽）的照 [`WHOLE_W`] 认、不比本页实心头：全音符的孔竖着或斜竖，二分头的孔是扁的斜椭圆
                // （新编 045 一类：全音符外圈 1.29 格，比本页实心头窄一成）
                let upright = hh >= hw;
                if alone && (outer_w >= whole_min(scale) || (upright && outer_w >= WHOLE_W * small_k)) {
                    trace(hole, format!("全音符，位 {pos}"));
                    head.kind = HeadKind::Whole;
                    out.push((head, None));
                } else {
                    let r = union.map(|u| ((u.2 - u.0) / sp, (u.3 - u.1) / sp));
                    trace(hole, format!("位 {pos} 没有干，外圈宽 {outer_w:.2} 格、独立成块 {alone}（块 {r:.1?}）：不是全音符"));
                }
            }
        }
    }
    out
}

/// 孔心 `cx` 的 `on_left` 一侧贴着的同音级实心头（中心相距在 [`BESIDE_DX`] 内）且它的干立在两头之间：回那根干。
fn beside_partner(beside: &[(Head, Option<Stem>)], si: usize, pos: i32, cx: f64, on_left: bool, sp: f64) -> Option<Stem> {
    beside.iter().find_map(|(b, st)| {
        let st = (*st)?;
        let dx = if on_left { cx - b.x } else { b.x - cx };
        let between = (st.x as f64 - b.x) * (cx - b.x) > 0.0 && (st.x as f64 - cx) * (b.x - cx) > 0.0;
        // 朝上的干贴头右缘、朝下的贴左缘：实心头在左的干得朝上（在右的朝下），干才是它自己的、立在两头之间。
        // 实心头在左而干朝下的，那根干是空心头的（左缘朝下），实心头自己没印干，不是这种并排
        (b.staff == si && b.kind == HeadKind::Filled && b.pos == pos && dx >= BESIDE_DX.0 * sp && dx <= BESIDE_DX.1 * sp && between && st.up == on_left).then_some(st)
    })
}

/// 干 `st` 是不是旁边（中心横向相距在 [`BESIDE_DX`] 内、音级差不过一）某个实心头已挂的干：回那根干的列。
/// 横向得错开：同一列上的实心头是叠着的和弦，孔挂它的干是和弦里的头，让开去找会挂到别的声部的干上。
fn filled_stem_at(beside: &[(Head, Option<Stem>)], si: usize, pos: i32, cx: f64, st: &Stem, sp: f64, thick: f64) -> Option<i64> {
    let tol = (thick.ceil() as i64).max(1);
    beside.iter().find_map(|(b, bst)| {
        let bst = (*bst)?;
        let near = b.staff == si && b.kind == HeadKind::Filled && (b.pos - pos).abs() <= 1 && (BESIDE_DX.0 * sp..=BESIDE_DX.1 * sp).contains(&(b.x - cx).abs());
        (near && bst.up == st.up && (bst.x - st.x).abs() <= tol).then_some(bst.x)
    })
}

/// 孔 `head` 是不是落在某个实心头的干或符尾上。两种样子：
/// `st` 就是那个实心头已挂的干而朝向相反（孔在尾端）；或 `st` 的一头正落在同列一个实心头里、那个头自己挂的是另一根
/// （两声部同音各出一干，孔是其中一根干与它的符尾夹出来的）。
/// 与实心头同挂一根同向干的不剔——和弦里别的空心头读成了实心头的时候多，剔了丢真头。
fn at_filled_tail(beside: &[(Head, Option<Stem>)], head: &Head, st: &Stem, sp: f64, thick: f64) -> bool {
    let tol = (thick.ceil() as i64).max(1);
    beside.iter().any(|(b, bst)| {
        let Some(o) = bst else { return false };
        if b.staff != head.staff || b.kind != HeadKind::Filled {
            return false;
        }
        let same = (o.x - st.x).abs() <= tol && o.top < st.bottom && st.top < o.bottom;
        let ends_in = [st.top, st.bottom].iter().any(|&y| (y as f64 - b.y).abs() <= 0.6 * sp);
        if same { o.up != st.up } else { (b.x - head.x).abs() <= 0.6 * sp && ends_in }
    })
}

/// 孔心 `cx` 的 `on_left` 一侧贴着差一个音级的实心头（中心横向相距在 [`BESIDE_DX`] 内）：两声部二度错开并排。
fn beside_second(beside: &[(Head, Option<Stem>)], si: usize, pos: i32, cx: f64, on_left: bool, sp: f64) -> bool {
    beside.iter().any(|(b, _)| {
        let dx = if on_left { cx - b.x } else { b.x - cx };
        b.staff == si && b.kind == HeadKind::Filled && (b.pos - pos).abs() == 1 && dx >= BESIDE_DX.0 * sp && dx <= BESIDE_DX.1 * sp
    })
}

/// 孔 `hole` 的 `on_left` 一侧另有一个头那么大的孔、差一个音级、孔心横向相距 [`BESIDE_DX`] 下限到 `far` 像素：同一根干上二度错开的两个空心头。
/// 两个全音符错开的，相距一个环宽（比符头宽，过 [`BESIDE_DX`] 上限），`far` 给量到的环宽。
#[allow(clippy::too_many_arguments)]
fn hole_second(holes: &Holes, hole: (i64, i64, i64, i64), pos_at: impl Fn(f64, f64) -> f64, pos: i32, on_left: bool, far: f64, sp: f64, scale: f64) -> bool {
    let cx = hole.0 as f64 + hole.2 as f64 / 2.0;
    holes.list.iter().any(|&((ox, oy, ow, oh), _, _)| {
        let (w, h) = (ow as f64 / sp, oh as f64 / sp);
        let head_like = (HOLE_W.0..=HOLE_W.1 * scale).contains(&w) && (HOLE_H.0..=HOLE_H.1 * scale).contains(&h);
        let (ocx, ocy) = (ox as f64 + ow as f64 / 2.0, oy as f64 + oh as f64 / 2.0);
        let dx = if on_left { cx - ocx } else { ocx - cx };
        let at = pos_at(ocx, ocy);
        head_like && (ox, oy, ow, oh) != hole && (at - at.round()).abs() <= GRID_TOL && (at.round() as i32 - pos).abs() == 1 && dx >= BESIDE_DX.0 * sp && dx <= far
    })
}

/// 孔所在的是不是孤立的一个环（全音符）：孔左右两壁所在墨块的合框不过 [`WHOLE_BLOB`]（孔框贴着壁的那一列在符号墨里可能是白，往外找到壁）；
/// 叠成「8」字的全音符去线后常劈成左右两半，两块合起来量。合框里上下另有头那么大的孔（叠着的全音符）高可到 [`WHOLE_STACK_H`] 格。
/// `reach`：左右壁伸出孔框多远（像素）。回 (孤立, 合框 (x0, y0, x1, y1))。
#[allow(clippy::too_many_arguments)]
fn isolated_ring(f: &PageFrame, si: usize, holes: &Holes, hole: (i64, i64, i64, i64), y: i64, reach: (i64, i64), half: i64, scale: f64, sp: f64) -> (bool, Option<(f64, f64, f64, f64)>) {
    let (hx, _, hw, _) = hole;
    let side = |x0: i64, dir: i64, reach: i64| -> i32 {
        (1..=reach.max(1) + 1)
            .flat_map(|dx| (0..=half).flat_map(move |k| [(dx, k), (dx, -k)]))
            .map(|(dx, k)| (x0 + dir * dx, y + k))
            .filter(|&(xx, yy)| xx >= 0 && (xx as usize) < f.ink.w && yy >= 0 && (yy as usize) < f.ink.h)
            .map(|(xx, yy)| f.labels[yy as usize * f.ink.w + xx as usize])
            .find(|&v| v != 0)
            .unwrap_or(0)
    };
    let ids = [side(hx, -1, reach.0), side(hx + hw - 1, 1, reach.1)];
    let union = f.blobs.iter().filter(|b| b.id as i32 != 0 && ids.contains(&(b.id as i32))).fold(None::<(f64, f64, f64, f64)>, |u, b| {
        let r = b.rect;
        // 上声部休止的尾巴粘在环口上的，休止那一截不算
        let top = super::rests::rest_on_ring(f, b, sp).map_or(r.y, |(_, u)| u.bottom());
        let (x0, y0, x1, y1) = (r.x, top, (r.x + r.w), (r.y + r.h));
        Some(u.map_or((x0, y0, x1, y1), |u| (u.0.min(x0), u.1.min(y0), u.2.max(x1), u.3.max(y1))))
    });
    let stacked = union.is_some_and(|u| {
        holes.list.iter().any(|&((ox, oy, ow, oh), _, _)| {
            (ox, oy, ow, oh) != hole
                && (ow as f64) <= HOLE_W.1 * scale * sp
                && (oh as f64) <= HOLE_H.1 * scale * sp
                && (ow as f64) >= HOLE_W.0 * scale.min(1.0) * sp
                && ox.max(hx) < (ox + ow).min(hx + hw)
                && (ox as f64) >= u.0
                && ((ox + ow) as f64) <= u.2
                && (oy as f64) >= u.1
                && ((oy + oh) as f64) <= u.3
        })
    });
    // 左右挨着另一个头那么大的孔、两孔心差一级（半格上下）：和弦里二度错开的两个全音符摆成左右两个环、连成一块
    // （再挂上记号），宽与高各多出一个头 / 一级。另一个环不一定并进合框（去线后两环可能断开、只连着一截），只看孔的位置
    let (hcx, hcy) = (hx as f64 + hw as f64 / 2.0, hole.1 as f64 + hole.3 as f64 / 2.0);
    let second = union.is_some() && {
        holes.list.iter().any(|&((ox, oy, ow, oh), _, _)| {
            let (ocx, ocy) = (ox as f64 + ow as f64 / 2.0, oy as f64 + oh as f64 / 2.0);
            let dy = (ocy - hcy).abs() / sp;
            (ox, oy, ow, oh) != hole
                && (ow as f64) <= HOLE_W.1 * scale * sp
                && (oh as f64) <= HOLE_H.1 * scale * sp
                && (ow as f64) >= HOLE_W.0 * scale.min(1.0) * sp
                && (ox >= hx + hw || ox + ow <= hx)
                && (WHOLE_SECOND_DX.0..=WHOLE_SECOND_DX.1).contains(&((ocx - hcx).abs() / sp))
                && (WHOLE_SECOND_DY.0..=WHOLE_SECOND_DY.1).contains(&dy)
        })
    };
    let max_h = if stacked { WHOLE_STACK_H } else if second { WHOLE_BLOB.1 + 0.5 } else { WHOLE_BLOB.1 };
    let max_w = if second { WHOLE_BLOB.0 + whole_min(scale) } else { WHOLE_BLOB.0 };
    (union.is_some_and(|u| ring_width(f, si, &ids, u) <= max_w * scale * sp && u.3 - u.1 <= max_h * scale * sp), union)
}

/// 合框 `u` 里墨块 `ids` 的横向跨度（像素），加线不算：加线上下的全音符与穿过 / 贴着它的加线连成一块，
/// 加线两头各伸出头外小半格，整块宽过 [`WHOLE_BLOB`]，全音符就被当成粘着别的东西（二分有干、不过这一关，所以只有全音符漏）。
/// 只扣落在谱表外加线位置上（偶数音级、离线心不过一点）的细横墨；粘着弧、渐强号等别的细线照旧算进宽里。
fn ring_width(f: &PageFrame, si: usize, ids: &[i32; 2], u: (f64, f64, f64, f64)) -> f64 {
    let s = &f.staves[si];
    let sp = s.space();
    let max_t = (f.unit.thick * 1.5).ceil() as i64 + 1;
    let slack = (0.15 * sp).max(1.0) + f.unit.thick / 2.0;
    let w = f.ink.w as i64;
    let (x0, x1) = (u.0.floor().max(0.0) as i64, (u.2.ceil() as i64).min(w));
    let (y0, y1) = (u.1.floor().max(0.0) as i64, (u.3.ceil() as i64).min(f.ink.h as i64));
    let mine = |x: i64, y: i64| {
        let v = f.labels[(y * w + x) as usize];
        v != 0 && ids.contains(&v)
    };
    let ledger = |x: i64, ya: i64, yb: i64| {
        let c = (ya + yb - 1) as f64 / 2.0;
        let p = (s.pos(x as f64, c) / 2.0).round() as i32 * 2;
        yb - ya <= max_t && !(0..=8).contains(&p) && (s.y_of(x as f64, p as f64) - c).abs() <= slack
    };
    // 每列：有一段不是加线的纵向墨段就算这一列
    let solid = |x: i64| {
        let mut y = y0;
        while y < y1 {
            if !mine(x, y) {
                y += 1;
                continue;
            }
            let a = y;
            while y < y1 && mine(x, y) {
                y += 1;
            }
            if !ledger(x, a, y) {
                return true;
            }
        }
        false
    };
    match ((x0..x1).find(|&x| solid(x)), (x0..x1).rev().find(|&x| solid(x))) {
        (Some(a), Some(b)) => (b - a + 1) as f64,
        _ => u.2 - u.0,
    }
}

/// 开口内腔离谱表上下至多几格：歌词里的字母 o 也围得出一个。
const OPEN_BAND: f64 = 2.0;
/// 开口内腔的宽、高下限（相对线距）：比封闭的孔严，开口的白不论形状，太小的是笔画间的缝。
const OPEN_HOLE: (f64, f64) = (0.45, 0.3);
/// 封闭的孔盖住开口内腔外框这么多就归封闭孔那一路。
const OPEN_COVERED: f64 = 0.6;
/// 开口内腔挂上的干比本行干宽中位宽出这么多倍的不收。
const STEM_WIDE: f64 = 1.5;
/// 开口内腔收出的头盒里的墨占比范围（环）：实心头满、空当几乎没墨。
const OPEN_FILL: (f64, f64) = (0.3, 0.75);
/// 开口内腔收出的头盒（相对线距，照本页头的放大倍数放大）。
const OPEN_HEAD: (f64, f64) = (1.25, 1.0);
/// 上下隔着这么多格以内（且多于一格）有实心头、横向又相交、内腔落在它那根干的上下范围里的：内腔是弯回符干的八分符尾围出来的。
const FLAG_REACH: f64 = 7.0;

/// 干在头外那一截的墨宽中位（像素）：从头心起 0.8 格往干梢量到梢前 0.3 格。
fn stem_width(f: &PageFrame, h: &Head, st: &Stem, sp: f64) -> f64 {
    let cy = h.y.round() as i64;
    let (a, b) = if st.up { (st.top + (0.3 * sp) as i64, cy - (0.8 * sp) as i64) } else { (cy + (0.8 * sp) as i64, st.bottom - (0.3 * sp) as i64) };
    let mut v: Vec<i64> = (a..=b).filter(|&y| f.ink.at(st.x, y) == crate::frame::ink::INK).map(|y| super::stems::width_at(&f.ink, st.x, y, sp as i64)).collect();
    if v.is_empty() {
        return 0.0;
    }
    v.sort();
    v[v.len() / 2] as f64
}

/// **开口内腔** → 二分头：扫描件上头的环有缺口（一笔印淡、二值化断开），内腔从缺口漏到谱线间的空白里，
/// [`page_holes`] 找不到孔。改认「四向都碰得到墨」的白像素：从它往左右、上下各走不过一个内腔那么远都碰到符号墨
/// （谱线不算墨，漏进谱间的白往上下走不到墨），按四连通拼成块，内腔大小的块、以它的中心定头。
/// 内腔不论形状（缺口那一侧常连着头与干之间的一截），改按头盒里的墨像环、要挂得上干、不是符尾围出来的收。
/// `taken`：已认出的头，盖住的不再收。
pub fn open_cavity_heads(f: &PageFrame, holes: &Holes, claims: &Claims, si: usize, x_from: f64, scale: f64, taken: &[(Head, Option<Stem>)]) -> Vec<(Head, Option<Stem>)> {
    open_cavity_heads_traced(f, holes, claims, si, x_from, scale, taken, &mut |_, _| {})
}

/// 同 [`open_cavity_heads`]，够大小的每个开口内腔在哪一关被丢（或留下）报给 `trace(内腔, 说明)`：排查用。
#[allow(clippy::too_many_arguments)]
pub fn open_cavity_heads_traced(f: &PageFrame, holes: &Holes, claims: &Claims, si: usize, x_from: f64, scale: f64, taken: &[(Head, Option<Stem>)], trace: &mut dyn FnMut((i64, i64, i64, i64), String)) -> Vec<(Head, Option<Stem>)> {
    let s = &f.staves[si];
    let sp = s.space();
    let img = &holes.imgs[0];
    let (bw, bh) = (img.w as i64, img.h as i64);
    let (lo, hi) = band(f, si);
    let xm = (s.left + s.right) / 2.0;
    let y0 = (s.top(xm) - OPEN_BAND * sp).max(lo).max(0.0) as i64;
    let y1 = ((s.bottom(xm) + OPEN_BAND * sp).min(hi).ceil() as i64).min(bh - 1);
    let x0 = x_from.max(0.0) as i64;
    let x1 = (s.right.ceil() as i64).min(bw - 1);
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    let (rw, rh) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let reach_h = (HOLE_W.1 * scale * sp).ceil() as i64;
    let reach_v = (HOLE_H.1 * scale * sp).ceil() as i64;
    let ink = |x: i64, y: i64| img.ink(x, y);
    // 各白像素往四向到墨的距离是否都在 reach 内：逐行、逐列各扫两遍
    let mut ok = vec![0u8; rw * rh];
    for y in 0..rh {
        let yy = y0 + y as i64;
        let mut last: Option<i64> = (x0 - reach_h..x0).rev().find(|&x| ink(x, yy));
        for x in 0..rw {
            let xx = x0 + x as i64;
            if ink(xx, yy) {
                last = Some(xx);
            } else if last.is_some_and(|l| xx - l <= reach_h) {
                ok[y * rw + x] = 1;
            }
        }
        let mut next: Option<i64> = (x1 + 1..=x1 + reach_h).find(|&x| ink(x, yy));
        for x in (0..rw).rev() {
            let xx = x0 + x as i64;
            if ink(xx, yy) {
                next = Some(xx);
            } else if ok[y * rw + x] == 1 && next.is_some_and(|n| n - xx <= reach_h) {
                ok[y * rw + x] = 2;
            }
        }
    }
    for x in 0..rw {
        let xx = x0 + x as i64;
        let mut last: Option<i64> = (y0 - reach_v..y0).rev().find(|&y| ink(xx, y));
        for y in 0..rh {
            let yy = y0 + y as i64;
            if ink(xx, yy) {
                last = Some(yy);
            } else if ok[y * rw + x] == 2 && last.is_some_and(|l| yy - l <= reach_v) {
                ok[y * rw + x] = 3;
            }
        }
        let mut next: Option<i64> = (y1 + 1..=y1 + reach_v).find(|&y| ink(xx, y));
        for y in (0..rh).rev() {
            let yy = y0 + y as i64;
            if ink(xx, yy) {
                next = Some(yy);
            } else if ok[y * rw + x] == 3 && next.is_some_and(|n| n - yy <= reach_v) {
                ok[y * rw + x] = 4;
            }
        }
    }
    // 下限只跟着小号行缩
    let small_k = scale.min(1.0);
    let min_area = (sp * sp * 0.06 * small_k * small_k).max(4.0) as usize;
    // 本页没认出封闭的空心头就不找：头盒照本页二分头定
    if !taken.iter().any(|(h, _)| h.kind == HeadKind::Half) {
        return Vec::new();
    }
    // 本行已认出的头的干宽中位：开口内腔挂上的「干」照它比（粗笔记号的竖笔被当成干）
    let mut sw: Vec<f64> = taken.iter().filter(|(h, _)| h.staff == si).filter_map(|(h, st)| st.as_ref().map(|st| stem_width(f, h, st, sp))).filter(|&w| w > 0.0).collect();
    sw.sort_by(f64::total_cmp);
    let stem_med = sw.get(sw.len() / 2).copied().unwrap_or(f.unit.thick);
    let (hw, hh) = ((OPEN_HEAD.0 * scale * sp).round() as i64, (OPEN_HEAD.1 * scale * sp).round() as i64);
    let mut out: Vec<(Head, Option<Stem>)> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for i in 0..ok.len() {
        if ok[i] != 4 {
            continue;
        }
        ok[i] = 5;
        stack.push(i);
        let (mut n, mut ax, mut ay, mut bx, mut by) = (0usize, rw, rh, 0usize, 0usize);
        while let Some(k) = stack.pop() {
            let (x, y) = (k % rw, k / rw);
            n += 1;
            (ax, ay, bx, by) = (ax.min(x), ay.min(y), bx.max(x), by.max(y));
            let nb = [(x > 0).then(|| k - 1), (x + 1 < rw).then(|| k + 1), (y > 0).then(|| k - rw), (y + 1 < rh).then(|| k + rw)];
            for q in nb.into_iter().flatten() {
                if ok[q] == 4 {
                    ok[q] = 5;
                    stack.push(q);
                }
            }
        }
        let (cw, ch) = ((bx - ax + 1) as f64 / sp, (by - ay + 1) as f64 / sp);
        let cav = (x0 + ax as i64, y0 + ay as i64, (bx - ax + 1) as i64, (by - ay + 1) as i64);
        if n < min_area || cw < OPEN_HOLE.0 * small_k || cw > HOLE_W.1 * scale || ch < OPEN_HOLE.1 * small_k || ch > HOLE_H.1 * scale {
            if n >= min_area {
                trace(cav, format!("大小 {cw:.2} × {ch:.2} 格"));
            }
            continue;
        }
        // 封闭的孔归 [`hollow_heads`] 管：它那里丢了的（升降号、实心墨夹出的空当）这里不再捡
        // （盖住内腔大半的才算：压线的头，原图上被线切出的半截孔也是头那么大，内腔却从缺口漏了出去）
        let inter = |a: &(i64, i64, i64, i64), b: &(i64, i64, i64, i64)| ((a.0 + a.2).min(b.0 + b.2) - a.0.max(b.0)).max(0) * ((a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1)).max(0);
        // （补缝补出的孔不算：它只认全音符，带干的头还得这里收）
        if holes.list.iter().any(|(r, _, which)| !matches!(*which, 2 | 4) && (r.2 as f64) <= HOLE_W.1 * scale * sp && (r.3 as f64) <= HOLE_H.1 * scale * sp && inter(r, &cav) as f64 >= OPEN_COVERED * (cav.2 * cav.3) as f64) {
            trace(cav, "封闭的孔盖住".into());
            continue;
        }
        let (cx, cy) = (cav.0 as f64 + cav.2 as f64 / 2.0, cav.1 as f64 + cav.3 as f64 / 2.0);
        let mut pos = s.pos(cx, cy).round() as i32;
        if !(POS_MIN..=POS_MAX).contains(&pos) {
            trace(cav, format!("位 {pos} 出界"));
            continue;
        }
        // 已认出的头盖着的不收；上下隔一格多有实心头、横向相交的，这「内腔」是弯回干的符尾
        // （符尾贴着干弯回：内腔在那根干上下的范围以外的，是另一声部背着干的头旁边的白，不排）
        let toward = |_: &Head, st: &Option<Stem>| st.as_ref().is_none_or(|st| cy >= st.top as f64 - 0.5 * sp && cy <= st.bottom as f64 + 0.5 * sp);
        let clash = taken.iter().chain(out.iter()).find(|(h, st)| {
            if h.staff != si {
                return false;
            }
            let (dx, dy) = ((h.x - cx).abs(), (h.y - cy).abs());
            (dx < hw as f64 * 0.8 && dy < sp * 0.6) || (h.kind == HeadKind::Filled && dx < hw as f64 && dy >= sp && dy <= FLAG_REACH * sp && toward(h, st))
        });
        if let Some((h, _)) = clash {
            trace(cav, format!("撞已认出的头（{:?} 位 {}，dy {:.1} 格）", h.kind, h.pos, (h.y - cy) / sp));
            continue;
        }
        let (bx0, by0) = ((cx - hw as f64 / 2.0).round() as i64, (cy - hh as f64 / 2.0).round() as i64);
        let mut n_ink = 0;
        for y in by0..by0 + hh {
            for x in bx0..bx0 + hw {
                n_ink += img.ink(x, y) as i64;
            }
        }
        let fill = n_ink as f64 / (hw * hh).max(1) as f64;
        if fill < OPEN_FILL.0 || fill > OPEN_FILL.1 {
            trace(cav, format!("头盒墨 {fill:.2}"));
            continue;
        }
        let mut head = Head { staff: si, x: cx, y: cy, pos, kind: HeadKind::Half, fill: 0.0, score: 0.0, acc: None, cross: false, rid: None };
        let walked = !ledger_ok(f, &head, hw as f64 / 2.0);
        if walked {
            let Some(p) = ledger_walk(f, &head, hw as f64 / 2.0, true) else {
                trace(cav, format!("位 {pos} 加线不成"));
                continue;
            };
            (head.pos, pos) = (p, p);
        }
        let Some(st) = find_stem(&f.stem_ink(), &head, sp, f.unit.thick, Some((bx0, bx0 + hw - 1)), &|x| claims.bar_col(si, x)) else {
            // 加线外推落空又没有干的不认（同 [`hollow_heads`]）
            if walked {
                trace(cav, format!("位 {pos} 加线外推落空，没有干"));
                continue;
            }
            // 没干：全音符（够宽、孤立的一个环）。左右壁从内腔中心那一行往外数
            let (y, half) = (cy.round() as i64, ((0.22 * sp).round() as i64).max(1));
            let run = |x0: i64, dir: i64| (0..(WALL_MAX * scale * sp) as i64).take_while(|&t| img.ink(x0 + dir * (t + 1), y)).count() as i64;
            let (l, r) = (run(cav.0, -1), run(cav.0 + cav.2 - 1, 1));
            let outer_w = (cav.2 + l + r) as f64 / sp;
            if l == 0 || r == 0 || outer_w < whole_min(scale) || outer_w > OUTER_W.1 * scale {
                trace(cav, format!("无干，壁 {l}/{r} 外圈宽 {outer_w:.2}"));
                continue;
            }
            let (alone, _) = isolated_ring(f, si, holes, cav, y, (l, r), half, scale, sp);
            if !alone {
                trace(cav, "无干，不孤立".into());
                continue;
            }
            trace(cav, format!("收：全音符 位 {pos}"));
            out.push((Head { kind: HeadKind::Whole, ..head }, None));
            continue;
        };
        // 挂上的干要像本行的干那么细：粗笔记号（花括号、大号字）两笔夹出的白，「干」是它自己的粗笔
        let stw = stem_width(f, &head, &st, sp);
        if stw > (STEM_WIDE * stem_med).max(stem_med + 1.0) {
            trace(cav, format!("干宽 {stw} / {stem_med}"));
            continue;
        }
        trace(cav, format!("收：位 {pos}"));
        out.push((head, Some(st)));
    }
    out
}

/// **沿干找空心头**：一根干上挂着认出的空心头，这根干上别的头也只能是空心（一根干不会一半空一半实）。
/// 孔、开口内腔两路都认不出的（环缺一段、内腔被加线劈开、两个圈连成「8」字），在干的上下范围里、参照头那一侧，
/// 逐个音级拿参照头的墨（抹掉细横线的那张图，干那几列不算）比交并比，像的收。
pub fn along_stem_heads(f: &PageFrame, holes: &Holes, scale_of: &dyn Fn(usize) -> f64, taken: &[(Head, Option<Stem>)]) -> Vec<(Head, Option<Stem>)> {
    along_stem_heads_traced(f, holes, scale_of, taken, &mut |_, _| {})
}

/// 同 [`along_stem_heads`]，每个比过的位置报给 `trace(头盒, 说明)`：排查用。
pub fn along_stem_heads_traced(f: &PageFrame, holes: &Holes, scale_of: &dyn Fn(usize) -> f64, taken: &[(Head, Option<Stem>)], trace: &mut dyn FnMut((i64, i64, i64, i64), String)) -> Vec<(Head, Option<Stem>)> {
    let img = &holes.imgs[0];
    let mut out: Vec<(Head, Option<Stem>)> = Vec::new();
    for (h, st) in taken {
        let Some(st) = st else { continue };
        if h.kind != HeadKind::Half {
            continue;
        }
        let s = &f.staves[h.staff];
        let sp = s.space();
        // 越出本行谱上下带、伸进邻行的是跨谱表的竖线（连谱号、小节线），不是干
        let (lo, hi) = band(f, h.staff);
        if (st.top as f64) < lo || (st.bottom as f64) > hi {
            continue;
        }
        let scale = scale_of(h.staff);
        let (hw, hh) = ((OPEN_HEAD.0 * scale * sp).round() as i64, (0.9 * scale.min(1.0) * sp).round() as i64);
        let skip = (f.unit.thick.ceil() as i64) + 1;
        let jit = ((0.15 * sp).round() as i64).max(1);
        // 参照头的墨（干那几列不算）
        let patch = |cx: i64, cy: i64| -> Vec<bool> {
            let mut v = Vec::with_capacity((hw * hh) as usize);
            for y in cy - hh / 2..cy - hh / 2 + hh {
                for x in cx - hw / 2..cx - hw / 2 + hw {
                    v.push((x - st.x).abs() > skip && img.ink(x, y));
                }
            }
            v
        };
        let r = patch(h.x.round() as i64, h.y.round() as i64);
        let nr = r.iter().filter(|&&b| b).count();
        if nr == 0 {
            continue;
        }
        let p0 = s.pos(h.x, st.top as f64 - 0.6 * sp).ceil() as i32;
        let p1 = s.pos(h.x, st.bottom as f64 + 0.6 * sp).floor() as i32;
        for pos in p0.max(POS_MIN)..=p1.min(POS_MAX) {
            // 本和弦（同一根干）与别的已认出的头差一级以内的不找
            if (pos - h.pos).abs() <= 1 {
                continue;
            }
            let yc = s.y_of(h.x, pos as f64);
            let near = |g: &Head| g.staff == h.staff && (g.x - h.x).abs() < hw as f64 * 0.8 && (g.y - yc).abs() < 0.6 * sp;
            if taken.iter().chain(out.iter()).any(|(g, _)| near(g)) {
                continue;
            }
            let (mut best, mut bx, mut by) = (0.0f64, 0i64, 0i64);
            for dy in -jit..=jit {
                for dx in -jit..=jit {
                    let (cx, cy) = (h.x.round() as i64 + dx, yc.round() as i64 + dy);
                    let c = patch(cx, cy);
                    let (mut i, mut u) = (0usize, 0usize);
                    for (a, b) in r.iter().zip(&c) {
                        i += (*a && *b) as usize;
                        u += (*a || *b) as usize;
                    }
                    let iou = i as f64 / u.max(1) as f64;
                    if iou > best {
                        (best, bx, by) = (iou, cx, cy);
                    }
                }
            }
            let bbox = (bx - hw / 2, by - hh / 2, hw, hh);
            if best < ALONG_IOU {
                trace(bbox, format!("像 {best:.2}"));
                continue;
            }
            let head = Head { staff: h.staff, x: bx as f64, y: yc, pos, kind: HeadKind::Half, fill: 0.0, score: 0.0, acc: None, cross: false, rid: None };
            if !ledger_ok(f, &head, hw as f64 / 2.0) {
                trace(bbox, format!("像 {best:.2}，加线不成"));
                continue;
            }
            trace(bbox, format!("收：像 {best:.2}"));
            out.push((head, Some(*st)));
        }
    }
    out
}

/// 沿干找空心头的交并比门槛：与参照头比，环缺一段、被细横线劈开的真头多在门槛以上，空着的干段只有干旁零星的墨。
const ALONG_IOU: f64 = 0.5;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waist_splits_stacked_holes() {
        // 上下两个 14×16 的内腔，中间 5 宽的口连通；另一张是上下一样宽的竖长空当
        let make = |neck: usize| {
            let mut b = Binary { w: 40, h: 50, data: vec![1; 40 * 50] };
            for y in 5..40 {
                let w = if (21..24).contains(&y) { neck } else { 14 };
                for x in 0..w {
                    b.data[y * 40 + 10 + (14 - w) / 2 + x] = 0;
                }
            }
            b
        };
        let hole = vec![((10, 5, 14, 35), 460)];
        let got = split_waist(hole.clone(), &make(5), 18.0);
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(got[0].0 .1 + got[0].0 .3 <= got[1].0 .1);
        assert_eq!(split_waist(hole.clone(), &make(14), 18.0), hole);
    }
}
