//! **连音候选**：和弦组上方或下方、正对着这一组中间的数字。只出候选，收不收由满拍裁决定（[`super::meter`]）——
//! 指法数字、段号也是数字，光看位置分不开；折算后本小节正好满拍的才是连音。
//!
//! 现只认三连音（三个时值相同、挨着的和弦，中间不隔小节线）；认得出括线的，休止也可以是组员。二连五连、只有括号没有数字的还没做。
use super::RowNotes;
use crate::attrs::lead::{cell, digits_of};
use crate::attrs::DigitReader;
use crate::page::PageFrame;
use dolce_omr_core::image::Rect;
use serde::{Deserialize, Serialize};

/// 数字的宽、高范围（相对线距）。
///
/// 下限按小号数字定：有的谱把「3」印得比一格还矮（0.7 格上下）；像不像数字由读数裁，这里只滤掉碎屑。
const DIGIT_W: (f64, f64) = (0.35, 1.5);
const DIGIT_H: (f64, f64) = (0.6, 2.3);
/// 括线的一半：离数字最远这么多、至少这么长、最高这么多（带竖钩，页斜时再高一点），都相对线距。
const BRACKET_GAP: f64 = 1.2;
const BRACKET_W: f64 = 0.6;
const BRACKET_H: f64 = 1.1;
/// 数字离这一组和弦外沿（头缘或干端）最远这么多、数字心与这一组正中横向最多差这么多（相对线距）。
const NEAR: f64 = 2.6;
const CENTER_DX: f64 = 0.8;
/// 一组里相邻两个和弦最远隔这么多（相对线距）。
const STEP_MAX: f64 = 6.0;

/// 一处连音候选：行内这几个和弦与休止（下标，各按 x 排）`actual` 个占 `normal` 个的时值。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TupletCand {
    pub chords: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rests: Vec<usize>,
    pub actual: u8,
    pub normal: u8,
}

/// 给一页各行找连音候选（记在 [`RowNotes::tuplets`]）。没有读数字的就不找。
pub fn tuplets(f: &PageFrame, rows: &mut [RowNotes], ocr: Option<&dyn DigitReader>) {
    let Some(ocr) = ocr else { return };
    for (si, row) in rows.iter_mut().enumerate() {
        row.tuplets = Vec::new();
        add_by_blobs(f, si, row, ocr);
    }
}

/// 按页框墨块找第 `si` 行的连音候选，追加到 `row.tuplets`（已有候选占着的和弦不重复收）。位图页用。
pub fn add_by_blobs(f: &PageFrame, si: usize, row: &mut RowNotes, ocr: &dyn DigitReader) {
    let rects: Vec<Rect> = f.blobs.iter().map(|b| b.rect).collect();
    add_by_rects(&f.layout, si, row, &rects, &|r: &Rect| {
        let g = cell(f, r.x as i64, r.right() as i64, r.y as i64, r.bottom() as i64);
        ocr.read_digit(&g).and_then(|alts| digits_of(&alts, |d| d == 3)) == Some(3)
    });
}

/// 给定的候选外框里找第 `si` 行的连音候选，追加到 `row.tuplets`：数字大小、不含着头、正对着一组和弦、`is3` 读出 3 的收下。
/// 位图页的外框是墨块（[`add_by_blobs`]）；转曲矢量页的「3」是一个路径对象，外框取对象的块，读数只画这一个对象（不与谱线、干粘连）。
pub fn add_by_rects(f: &crate::page::Layout, si: usize, row: &mut RowNotes, rects: &[Rect], is3: &dyn Fn(&Rect) -> bool) {
    let s = &f.staves[si];
    let sp = s.space();
    for r in rects {
        let (w, h) = (r.w / sp, r.h / sp);
        if r.cx() < s.left || r.cx() > s.right || w < DIGIT_W.0 || w > DIGIT_W.1 || h < DIGIT_H.0 || h > DIGIT_H.1 || h < w {
            continue;
        }
        // 含着头的墨块是音符自己
        if row.chords.iter().any(|c| c.heads.iter().any(|hd| hd.x >= r.x && hd.x <= r.right() && hd.y >= r.y && hd.y <= r.bottom())) {
            continue;
        }
        let span = bracket_of(rects, r, sp);
        // 有括线的先照括线找；括线认歪了（罩的不是整三个）再照数字正对着的三个
        let Some((w, rests)) = span.and_then(|b| group_at(f, si, row, *r, Some(b))).or_else(|| group_at(f, si, row, *r, None)) else { continue };
        if row.tuplets.iter().any(|t| t.chords.iter().any(|i| w.contains(i))) {
            continue;
        }
        let ok = is3(r);
        if std::env::var_os("OMR_TUP_DEBUG").is_some() {
            eprintln!("连音 行 {si} 数字 ({:.0}, {:.0}) {:.0}×{:.0} 括线 {span:.0?} 和弦 {w:?} 休止 {rests:?} 读成 3：{ok}", r.x, r.y, r.w, r.h);
        }
        if ok {
            row.tuplets.push(TupletCand { chords: w, rests, actual: 3, normal: 2 });
        }
    }
}

/// 数字两边的括线：左右各一个扁长的墨块，挨着数字、与数字竖向相交。两半都有才算，回（左端, 右端）。
fn bracket_of(rects: &[Rect], r: &Rect, sp: f64) -> Option<(f64, f64)> {
    let half = |q: &&Rect| q.w >= BRACKET_W * sp && q.h <= BRACKET_H * sp && q.w > q.h && q.y < r.bottom() && q.bottom() > r.y;
    let near = |d: f64| (-0.2 * sp..=BRACKET_GAP * sp).contains(&d);
    let left = rects.iter().filter(half).find(|q| near(r.x - q.right()))?;
    let right = rects.iter().filter(half).find(|q| near(q.x - r.right()))?;
    Some((left.x, right.right()))
}

/// 数字（外框 `r`）上方 / 下方挨着的和弦里，挨着的三个、时值相同、不隔小节线、正中对着数字的那一组。两种证据共用。
///
/// 三个都得在数字同一侧，三个各自的外沿都离数字 [`NEAR`] 格以内。
///
/// `span`：数字两边括线的横向范围（左端、右端），认得出括线时给。有括线就以它定这一组的横向范围（三个和弦都在括线下），
/// 不再卡相邻两和弦的间距 [`STEP_MAX`]——带歌词的宽小节里三连音的步距能到六七格；远近也改按**整组**外沿量（三个里离数字最近的那个）：
/// 括号统一印在谱表外一个高度上，组里干朝向不一时（干朝上的外沿是干端、朝下的是头缘），朝外那几个的头缘离数字三四格，逐个量会把整组漏掉。
/// 有括线时休止也可以是组员（「四分、四分休止、四分」这样的三连音；至少有一个和弦），时值照休止的印的类型比。
/// 没括线时不放：位图页把每个像数字的小块都拿来试，只按最近那个量，歌词、页码底下的和弦也凑得成组。
/// 回（和弦下标, 休止下标），各按 x 排。
pub fn group_at(f: &crate::page::Layout, si: usize, row: &RowNotes, r: Rect, span: Option<(f64, f64)>) -> Option<(Vec<usize>, Vec<usize>)> {
    use dolce_omr_core::sheet::score::NoteType;
    let sp = f.staves[si].space();
    let (cx, cy) = (r.cx(), r.y + r.h / 2.0);
    let bar_between = |a: f64, b: f64| f.bars.get(si).is_some_and(|bs| bs.iter().any(|l| l.x > a && l.x < b));
    // 数字在组员上方为 Some(true)、下方 Some(false)，与组员竖向重叠为 None；连同数字到组员外沿的距离
    let side = |top: f64, bot: f64| -> Option<(bool, f64)> {
        if cy < top {
            Some((true, top - r.bottom()))
        } else if cy > bot {
            Some((false, r.y - bot))
        } else {
            None
        }
    };
    let inside = |x: f64| match span {
        Some((a, b)) => x >= a - 0.5 * sp && x <= b + 0.5 * sp,
        None => (x - cx).abs() <= STEP_MAX * sp,
    };
    // 组员：(是不是休止, 下标, x, 在上方, 距离, 时值类型, 附点)
    let mut near: Vec<(bool, usize, f64, bool, f64, NoteType, u8)> = (0..row.chords.len())
        .filter(|&i| inside(row.chords[i].x))
        .filter_map(|i| {
            let c = &row.chords[i];
            let top = (c.heads[0].y - 0.5 * sp).min(c.stem.map_or(f64::MAX, |st| st.top as f64));
            let bot = (c.heads.last().unwrap().y + 0.5 * sp).max(c.stem.map_or(f64::MIN, |st| st.bottom as f64));
            side(top, bot).map(|(up, g)| (false, i, c.x, up, g, c.ntype(), c.dots))
        })
        .collect();
    if span.is_some() {
        near.extend(row.rests.iter().enumerate().filter(|(_, q)| q.measures == 0 && inside(q.x)).filter_map(|(i, q)| side(q.rect.1, q.rect.1 + q.rect.3).map(|(up, g)| (true, i, q.x, up, g, q.ntype, q.dots))));
        near.sort_by(|a, b| a.2.total_cmp(&b.2));
    }
    let equal = near.windows(3)
        .filter(|w| {
            w.iter().all(|e| e.3 == w[0].3)
                && w.iter().any(|e| !e.0)
                && match span {
                    Some(_) => w.iter().map(|e| e.4).fold(f64::MAX, f64::min) <= NEAR * sp,
                    None => w.iter().all(|e| e.4 <= NEAR * sp),
                }
                && w.iter().all(|e| e.5 == w[0].5 && e.6 == 0)
                && (span.is_some() || (w[1].2 - w[0].2 <= STEP_MAX * sp && w[2].2 - w[1].2 <= STEP_MAX * sp))
                && !bar_between(w[0].2, w[2].2)
        })
        .map(|w| (((w[0].2 + w[2].2) / 2.0 - cx).abs(), w))
        .filter(|(d, _)| *d <= CENTER_DX * sp)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, w)| w.to_vec());
    // 括线底下时值不一的一组（「二分 + 四分」占一个二分的三连音）：括线罩着的全算组员，合起来是三个同样的时值
    let mixed = || {
        span?;
        let n = near.len();
        let total: u32 = near.iter().map(|e| e.5.dotted(e.6)).sum();
        let unit = total / 3;
        let whole = NoteType::Whole.divisions();
        ((2..=5).contains(&n)
            && total % 3 == 0
            && unit > 0
            && whole % unit == 0
            && (whole / unit).is_power_of_two()
            && near.iter().all(|e| e.3 == near[0].3 && e.5.divisions() <= 2 * unit)
            && near.iter().any(|e| !e.0)
            && near.iter().map(|e| e.4).fold(f64::MAX, f64::min) <= NEAR * sp
            && !bar_between(near[0].2, near[n - 1].2))
        .then(|| near.clone())
    };
    let w = equal.or_else(mixed)?;
    Some((w.iter().filter(|e| !e.0).map(|e| e.1).collect(), w.iter().filter(|e| e.0).map(|e| e.1).collect()))
}
