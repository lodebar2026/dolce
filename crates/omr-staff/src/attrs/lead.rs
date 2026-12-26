//! **行首区**：每行谱开头按次序认谱号 → 调号 → 拍号。
//!
//! - 谱号按单元上下沿在谱表上的位置分（高音谱号上下都探出谱表、低音谱号从第五线挂到第二线一带且右边有两点、
//!   中音谱号正好撑满谱表且左边两根竖笔），不比模板。
//! - 调号按**位置自证**：谱号定了，第 i 个升号 / 降号该在哪条线、哪个间是定的；单元挨个往右接，位置对得上、形状不矛盾的才算。
//! - 拍号：上下两个数字正好各占半个谱表，数字交给 OCR；C / ¢ 骑在中线上。
use super::units::{carve_after_line, clip_rows, crop_bottom, crop_top, ink_in, merged, single, split_at, stems, stems_leaning, strokes, units_in, Unit};
use super::{DigitReader, RowAttrs, TimeCol};
use crate::page::PageFrame;
use dolce_omr_core::image::Rect;
use dolce_omr_core::ocr::surface::Gray;
use dolce_omr_core::sheet::music::{Clef, ClefSign, Key, Time, TimeSymbol};
use dolce_omr_core::sheet::Staff;

/// 行首区找单元的范围（相对谱行左端，格）。
const LEAD_FROM: f64 = -0.5;
const LEAD_TO: f64 = 18.0;
/// 谱号要在左端这么多格以内起头。
const CLEF_WITHIN: f64 = 4.0;
/// 调号第一个记号离谱号、后面每个离前一个的最大空隙（格）。低音谱号的两点之后到第一个记号实测近 1.8 格。
pub(crate) const KEY_GAP_FIRST: f64 = 2.2;
pub(crate) const KEY_GAP: f64 = 1.5;
/// 调号记号的位置容差（音级位置，半格为 1）。
pub(crate) const KEY_POS_TOL: f64 = 0.85;
/// 拍号离前一个单元的最大空隙（格）。
const TIME_GAP: f64 = 3.0;

/// 升降号的形状。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acc {
    Sharp,
    Flat,
    Natural,
}

impl Acc {
    /// 升 1 / 降 −1 / 还原 0。
    pub fn alter(self) -> i8 {
        match self {
            Acc::Sharp => 1,
            Acc::Flat => -1,
            Acc::Natural => 0,
        }
    }
}

/// 单元像不像一个升降还原号（按尺寸）。
pub fn acc_sized(u: &Unit, sp: f64) -> bool {
    let (w, h) = (u.w(sp), u.h(sp));
    (1.6..=3.7).contains(&h) && (0.35..=1.45).contains(&w) && w <= h * 0.7
}

/// 记号的竖笔往一边斜、起毛，每列连左右各这么多（相对线距，不足一像素的不看）一起看：升号两根竖笔的间隔有半格上下，合不到一起。
const STROKE_LEAN: f64 = 0.06;

/// 按竖笔认升降还原号：两根近乎通高的竖笔是升号；两根错开（左边那根顶着上沿、右边那根踩着下沿）是还原号；
/// 只有左边一根通高竖笔、右下挂着肚子是降号。看不出回 None。
pub fn acc_kind(f: &PageFrame, u: &Unit, sp: f64) -> Option<Acc> {
    if !acc_sized(u, sp) {
        return None;
    }
    // 直着看不出的，再容竖笔斜着看一次：扫描件上细竖笔歪一两列、在谱线上断开，没有一列够长
    acc_by(f, u, sp, |frac| stems(f, u, frac)).or_else(|| {
        let side = (sp * STROKE_LEAN) as i64;
        // 还看不出的，竖笔中间磨断的空行也接上再看。一上来就接，干净页上叠着的碎墨会凑出升号
        (side > 0).then(|| [false, true].into_iter().find_map(|worn| acc_by(f, u, sp, |frac| stems_leaning(f, u, frac, side, worn)))).flatten()
    })
}

fn acc_by(f: &PageFrame, u: &Unit, sp: f64, stems: impl Fn(f64) -> Vec<(i64, i64, i64, i64)>) -> Option<Acc> {
    let (x0, x1) = (u.rect.x, u.rect.right());
    let (y0, y1, h) = (u.rect.y, u.rect.bottom(), u.rect.h);
    // 近乎通高的竖笔：升号两根（各占高的八成多），降号一根（顶天立地）；降号肚子、还原号的竖笔都不到七成
    let tall = stems(0.72);
    if tall.len() >= 2 && ((tall[tall.len() - 1].0 - tall[0].1) as f64) >= sp * 0.15 {
        // 还原号的两笔长的也过七成：它是错开的——左笔顶着上沿、够不着下沿，右笔踩着下沿、够不着上沿（升号反过来：左笔低、右笔高，且差得少）
        let (a, b) = (tall[0], tall[tall.len() - 1]);
        let staggered = (a.2 as f64 - y0) < h * 0.12 && (y1 - a.3 as f64) > h * 0.15 && (y1 - b.3 as f64) < h * 0.12 && (b.2 as f64 - y0) > h * 0.15;
        return Some(if staggered { Acc::Natural } else { Acc::Sharp });
    }
    if tall.len() == 1 {
        let s = tall[0];
        // 竖笔在左边、顶天立地；右下有墨、右上没有。竖笔不到通高的往下按还原号看（还原号左笔长的到近八成、右笔不到七成）
        let left = (s.0 as f64 + s.1 as f64) / 2.0 < x0 + u.rect.w * 0.4;
        if left && ((s.3 - s.2 + 1) as f64) >= h * 0.85 {
            let (xa, xb) = (s.1 + 1, x1.ceil() as i64 - 1);
            if xb < xa {
                return None;
            }
            let ym = (y0 + h * 0.35) as i64;
            let up = ink_in(f, xa, xb, y0 as i64, ym);
            let down = ink_in(f, xa, xb, ym + 1, y1 as i64);
            return (down > up * 2 && down as f64 >= sp * sp * 0.08).then_some(Acc::Flat);
        }
    }
    // 还原号：两根错开的竖笔，左笔顶着上沿、下端离下沿远，右笔相反；两边没有探出去的横杠
    let st = stems(0.5);
    if st.len() < 2 {
        return None;
    }
    let (a, b) = (st[0], st[st.len() - 1]);
    if ((b.0 - a.1) as f64) < sp * 0.15 {
        return None;
    }
    let a_short = (y1 - a.3 as f64) > h * 0.2 && (a.2 as f64 - y0) < h * 0.12;
    let b_short = (b.2 as f64 - y0) > h * 0.2 && (y1 - b.3 as f64) < h * 0.12;
    // 外侧从竖笔再让出一笔宽起量：竖笔两三像素宽时只有一列够长，旁边那列是它自己
    let m = ((sp * 0.12).round() as i64).max(1);
    let out = ink_in(f, x0 as i64, a.0 - 1 - m, y0 as i64, y1 as i64) + ink_in(f, b.1 + 1 + m, x1 as i64, y0 as i64, y1 as i64);
    (a_short && b_short && (out as f64) < sp * sp * 0.06).then_some(Acc::Natural)
}

/// 升降号在谱表上「指着」的音级位置：升号、还原号是中心，降号是肚子的中心（下沿往上半格）。调号里的降号另用 `flat_pos` 量。
pub fn acc_pos(u: &Unit, kind: Acc) -> f64 {
    match kind {
        Acc::Flat => u.bottom - 1.0,
        _ => u.mid(),
    }
}

/// 调号里降号指着的音级位置：有竖笔时量竖笔右侧肚子的上下沿中点（竖笔与肚子并回的单元下沿不一定是肚子下沿），否则同 [`acc_pos`]。
/// 肚子取竖笔右侧最下面那段连着的有墨行（容一像素断口）：上方穿过外框的谱线、上细下粗竖笔（转曲字体）贴在右边的墨与肚子之间隔着空白，
/// 不连进来——取外框里右侧全部有墨行的上下沿会把上沿量到谱线或竖笔顶。
fn flat_pos(f: &PageFrame, s: &Staff, u: &Unit) -> f64 {
    let st = stems(f, u, 0.72);
    if let Some(stem) = st.first() {
        let xa = stem.1 + 2;
        let xb = u.rect.right().ceil() as i64 - 1;
        if xb >= xa {
            let (y0, y1) = (u.rect.y.floor() as i64, u.rect.bottom().ceil() as i64);
            let has = |y: i64| (xa..=xb).any(|x| f.ink.at(x, y) == crate::frame::ink::INK);
            if let Some(bot) = (y0..=y1).rev().find(|&y| has(y)) {
                let mut top = bot;
                let mut y = bot - 1;
                while y >= y0 && (has(y) || (y > y0 && has(y - 1))) {
                    if has(y) {
                        top = y;
                    }
                    y -= 1;
                }
                return s.pos(u.rect.cx(), (top + bot) as f64 / 2.0);
            }
        }
    }
    u.bottom - 1.0
}

/// 单元在第 `y` 行上自己的墨分成几段（横穿的笔画数）。
fn crossings(f: &PageFrame, u: &Unit, y: f64) -> usize {
    let y = y.round() as i64;
    if y < 0 || y as usize >= f.ink.h {
        return 0;
    }
    let (x0, x1) = (u.rect.x.floor().max(0.0) as usize, (u.rect.right().ceil() as usize).min(f.ink.w - 1));
    let mut n = 0;
    let mut prev = false;
    for x in x0..=x1 {
        let on = u.ids.contains(&f.labels[y as usize * f.ink.w + x]);
        if on && !prev {
            n += 1;
        }
        prev = on;
    }
    n
}

/// **行中换谱号**：小节线前后缩小了的谱号（约行首的七成）。按单元上下沿与笔画认，`clef_shape` 照常尺寸的也收：
/// - 高音：上端在首线上下、下端在末线下方一格上下，腰上（第二线上下半格）横穿三笔以上——螺旋与竖笔；带符尾的单音只穿两笔；
///   （螺旋糊住一半的，有一处穿得出四笔也算：和弦穿不出四笔）；
///   上半截（首线到第三线之间）也得有一处横穿两笔（顶上的圈）——带干的空心和弦腰上同样穿三笔，往上却只剩一根干；
/// - 低音：上端贴首线、下端在第三四间到第五线下，右边第四线上下各一点。
/// 回 (谱号, 用到的墨的外框)。
pub fn mid_clef(f: &PageFrame, s: &Staff, us: &[Unit], i: usize) -> Option<(Clef, Rect)> {
    let sp = s.space();
    let u = &us[i];
    let (w, h) = (u.w(sp), u.h(sp));
    let waist = |p: f64| crossings(f, u, s.y_of(u.rect.cx(), p));
    if (4.0..=6.6).contains(&h) && (1.4..=3.0).contains(&w) && (-3.2..=0.8).contains(&u.top) && (8.6..=11.6).contains(&u.bottom) && (waist(5.5).min(waist(6.5)) >= 3 || waist(5.5).max(waist(6.5)) >= 4) && [0.5, 1.5, 2.5].iter().any(|&p| waist(p) >= 2) {
        return Some((Clef::TREBLE, u.rect));
    }
    if (1.9..=3.6).contains(&h) && (1.2..=2.8).contains(&w) && (-1.0..=1.0).contains(&u.top) && (3.8..=7.0).contains(&u.bottom) {
        let dot = |p: f64| us.iter().find(|d| d.rect.x >= u.rect.x + u.rect.w * 0.6 && d.rect.x <= u.rect.right() + sp * 0.8 && d.w(sp) <= 0.7 && d.h(sp) <= 0.7 && (d.mid() - p).abs() <= 0.7);
        if let (Some(a), Some(b)) = (dot(1.0), dot(3.0)) {
            let right = a.rect.right().max(b.rect.right());
            return Some((Clef::BASS, Rect::new(u.rect.x, u.rect.y, right - u.rect.x, u.rect.h)));
        }
        if let Some(right) = bass_dots(f, s, u) {
            return Some((Clef::BASS, Rect::new(u.rect.x, u.rect.y, right - u.rect.x, u.rect.h)));
        }
    }
    None
}

/// 低音谱号右边的两点，单看墨块认不出的（粘着谱号身子，或去线后剩得太碎）逐行看像素：第四线上下各有一行，
/// 最右一段墨窄、与身子断开，两段左右对齐，那一列在两点之外再没有墨（不是干、小节线）。回两点的右缘。
fn bass_dots(f: &PageFrame, s: &Staff, u: &Unit) -> Option<f64> {
    let sp = s.space();
    let (x0, x1) = (u.rect.x as i64, (u.rect.right() + sp * 0.8) as i64);
    let ink = |x: i64, y: i64| f.ink.at(x, y) == crate::frame::ink::INK;
    let dot = |p: f64| {
        let yc = s.y_of(u.rect.right(), p);
        let r = sp * 0.2;
        ((yc - r).round() as i64..=(yc + r).round() as i64).find_map(|y| {
            let b = (x0..=x1).rev().find(|&x| ink(x, y))?;
            let a = (x0..=b).rev().find(|&x| !ink(x, y))? + 1;
            let w = (b - a + 1) as f64;
            (w >= sp * 0.2 && w <= sp * 0.65 && a as f64 >= u.rect.x + u.rect.w * 0.6 && (x0..a).any(|x| ink(x, y))).then_some((a, b))
        })
    };
    let (a, b) = (dot(1.0)?, dot(3.0)?);
    if (a.0 + a.1 - b.0 - b.1).abs() as f64 > sp * 0.6 {
        return None;
    }
    let mid = (a.0 + a.1 + b.0 + b.1) / 4;
    let clear = |p0: f64, p1: f64| (s.y_of(mid as f64, p0) as i64..=s.y_of(mid as f64, p1) as i64).all(|y| !ink(mid, y));
    (clear(-1.6, -0.3) && clear(4.3, 5.7)).then_some(a.1.max(b.1) as f64)
}

/// 认出的谱号。
pub struct ClefHit {
    pub clef: Clef,
    pub sure: bool,
    pub rect: Rect,
    /// 谱号（连低音谱号的两点）右缘。
    pub right: f64,
    /// 用掉了前几个单元。
    pub used: usize,
}

/// 高音谱号下面的小 8 离谱号下端不过这么远（音级位置）。
const EIGHT_GAP: f64 = 1.2;

/// 高音谱号、低音谱号都是两格半上下宽：比这宽的一块在这个范围（相对线距）里墨最少的那一列切断，留左边。
const CLEF_CUT: (f64, f64) = (2.0, 3.2);

fn cut_clef(f: &PageFrame, s: &Staff, c: &Unit) -> Option<Unit> {
    let sp = s.space();
    if c.w(sp) <= CLEF_CUT.1 {
        return None;
    }
    let ink = |x: i64| (c.rect.y as i64..c.rect.bottom() as i64).filter(|&y| f.ink.at(x, y) == crate::frame::ink::INK).count();
    let cut = ((c.rect.x + CLEF_CUT.0 * sp) as i64..=(c.rect.x + CLEF_CUT.1 * sp) as i64).min_by_key(|&x| ink(x))?;
    split_at(f, s, c, cut as f64).map(|(l, _)| l)
}

/// 不带 8 的高音谱号下端最低到这个音级位置。
const TREBLE_BOTTOM_MAX: f64 = 12.0;

/// 谱号下面挂的 8，下端落在这两个音级位置之间。谱号自己的尾巴印得低的也探得到 12.6 上下，8 有一格多高，不会只露这么一点。
const EIGHT_BOTTOM: f64 = 13.2;
const EIGHT_BOTTOM_MAX: f64 = 15.4;

/// 粘块里刻出来的一块，下沿探过不带 8 的高音谱号该有的，要看是不是真带 8。先要求腰（第二线上下半格）横穿三笔以上，
/// 那是螺旋的两边夹着竖笔，没有就不是高音谱号，回 None。8 的那一段（谱号尾端以下）居中的半个宽度里有墨的原样留着；
/// 没有墨的是没断干净的系统线（贴着左缘）把下沿拖低了，裁回谱号自己的下端。
fn settle_tail(f: &PageFrame, s: &Staff, c: Unit) -> Option<Unit> {
    if c.bottom <= TREBLE_BOTTOM_MAX {
        return Some(c);
    }
    if [5.5, 6.5].iter().all(|&p| crossings(f, &c, s.y_of(c.rect.cx(), p)) < 3) {
        return None;
    }
    let (xa, xb) = ((c.rect.x + c.rect.w * 0.25) as i64, (c.rect.right() - c.rect.w * 0.25) as i64);
    let (ya, yb) = (s.y_of(c.rect.cx(), 12.6) as i64, (c.rect.bottom() as i64).min(f.ink.h as i64));
    // 谱号底下的歌词、别的墨顺着连下去，过了 8 该有的下端还不断：不是 8
    let yc = s.y_of(c.rect.cx(), EIGHT_BOTTOM_MAX) as i64;
    let on = yc < f.ink.h as i64 && (xa..xb).any(|x| c.ids.contains(&f.labels[yc as usize * f.ink.w + x as usize]));
    let inked = |y: i64| (xa..xb).any(|x| c.ids.contains(&f.labels[y as usize * f.ink.w + x as usize]));
    // 8 紧挨着谱号的尾端；中间空得比 [`EIGHT_GAP`] 还多的是下面的歌词（经系统线连成一块的）
    let (mut gap, mut widest) = (0, 0);
    for y in s.y_of(c.rect.cx(), 9.5) as i64..yb {
        gap = if inked(y) { 0 } else { gap + 1 };
        widest = widest.max(if (y + 1..yb).any(inked) { gap } else { 0 });
    }
    let apart = widest as f64 > EIGHT_GAP * s.space() / 2.0;
    if !on && !apart && (ya..yb).any(inked) {
        return Some(c);
    }
    crop_bottom(f, s, &c, TREBLE_BOTTOM_MAX)
}

/// 高音谱号的上端最高到这个音级位置；探得更高的是上面粘着别的东西。
const CLEF_TOP_MAX: f64 = -5.3;
/// 高音谱号上端通常在这个音级位置（首线上方一格半）。
const TREBLE_TOP: f64 = -3.2;

/// 单元按上下沿位置判谱号种类。回 (谱号, 把握大)。
pub fn clef_shape(f: &PageFrame, u: &Unit, sp: f64) -> Option<(Clef, bool)> {
    let (w, h) = (u.w(sp), u.h(sp));
    if !(1.8..=10.5).contains(&h) || !(0.8..=4.0).contains(&w) {
        return None;
    }
    // 高音谱号：上端在首线上方一格半到两格多、下端在末线下方一格上下（挂着 8 的再低两格）；探得更远的是连着别的东西
    if u.top <= -1.0 && u.top >= CLEF_TOP_MAX && u.bottom >= 8.8 && u.bottom <= 15.6 && h >= 5.0 {
        let sure = (1.9..=3.5).contains(&w) && u.top <= -1.8 && u.bottom >= 9.6;
        // 下面挂着 8（连成一块的）
        let clef = if u.bottom >= EIGHT_BOTTOM { Clef::TREBLE_8VB } else { Clef::TREBLE };
        return Some((clef, sure));
    }
    if (-1.2..=1.2).contains(&u.top) && (4.6..=7.8).contains(&u.bottom) && w >= 1.3 {
        return Some((Clef::BASS, (2.8..=3.8).contains(&h) && (1.8..=2.9).contains(&w)));
    }
    // 中音 / 次中音谱号：高四格、左边一粗一细两根通高竖笔
    if (3.6..=4.5).contains(&h) && (1.8..=3.4).contains(&w) {
        let st = stems(f, u, 0.85);
        let left2 = st.len() >= 2 && (st[1].1 as f64) < u.rect.x + u.rect.w * 0.5;
        if left2 {
            if (u.top - 0.0).abs() <= 0.8 {
                return Some((Clef::ALTO, true));
            }
            if (u.top + 2.0).abs() <= 0.8 {
                return Some((Clef::TENOR, true));
            }
        }
    }
    None
}

/// 行首谱号。`us`：行首区的单元（按左缘排）。
pub fn read_clef(f: &PageFrame, s: &Staff, us: &[Unit]) -> Option<ClefHit> {
    let sp = s.space();
    for (i, u) in us.iter().enumerate() {
        if u.rect.x > s.left + sp * CLEF_WITHIN {
            break;
        }
        // 谱号与系统线、括号连成一大块：把系统线之后的那部分刻出来当谱号的单元
        let carved;
        let mut used = i + 1;
        let u = if u.h(sp) > 10.5 && u.rect.right() > s.left + sp * 1.0 {
            // 先在整条谱表带里刻；判不出再只在谱表以内刻（括号下端的弯钩伸在末线下面，会把低音谱号的下沿拉低）
            let full = carve_after_line(f, s, u, sp * 3.4, -6.0, 14.0).filter(|c| c.rect.x >= s.left - sp * 1.5);
            // 刻出来的下沿不可靠（括号钩、花括号都在这一带）：下沿探过不带 8 的高音谱号的，要腰上横穿得到三笔（螺旋夹着竖笔）才收
            // 也不收太窄的（高音谱号宽约是高的 0.38）：末行括号的下钩连着下面的墨，刻出来 0.9 格宽、7 格高，按位置像高音谱号（新编 236、164 末行低音谱表读成 G）
            let treble = |c: &Unit| clef_shape(f, c, sp).is_some_and(|k| k.0.sign == ClefSign::G) && c.w(sp) >= c.h(sp) * 0.25;
            let bass = |c: &Unit| clef_shape(f, c, sp).is_some_and(|k| k.0 == Clef::BASS);
            // 整条谱表带里下沿正停在末线的下边缘：那是没去净的末线，不是谱号的下端，刻到末线上方为止
            let floor = if full.as_ref().is_some_and(|c| (7.8..=8.6).contains(&c.bottom)) { 7.5 } else { 7.85 };
            let within = carve_after_line(f, s, u, sp * 3.4, -1.5, floor).filter(|c| c.rect.x >= s.left - sp * 1.5);
            let hit = full.clone().and_then(|c| settle_tail(f, s, c)).filter(treble).or_else(|| within.clone().filter(bass)).map(|c| (c, i + 1));
            // 刻出来的带着粘在谱号右边的调号：在谱号右缘切断；太窄的是低音谱号的卷被括号吞了，紧跟着的后半截并回来
            let hit = hit
                .or_else(|| full.as_ref().and_then(|c| cut_clef(f, s, c)).and_then(|c| if c.top < CLEF_TOP_MAX { crop_top(f, s, &c, TREBLE_TOP) } else { Some(c) }).and_then(|c| settle_tail(f, s, c)).filter(treble).or_else(|| within.as_ref().and_then(|c| cut_clef(f, s, c)).filter(bass)).map(|c| (c, i + 1)))
                .or_else(|| {
                    let (c, (j, v)) = (within.as_ref()?, us.iter().enumerate().skip(i + 1).find(|(_, v)| v.h(sp) >= 2.0)?);
                    let near = c.w(sp) < 1.9 && v.rect.x - c.rect.right() <= sp * 0.4 && v.rect.y < c.rect.bottom() && v.rect.bottom() > c.rect.y;
                    Some((merged(s, c, v), j + 1)).filter(|(m, _)| near && m.w(sp) <= 3.3 && bass(m))
                });
            match hit {
                Some((c, n)) => {
                    carved = c;
                    used = n;
                    &carved
                }
                None => continue,
            }
        } else {
            // 系统线、括号：贴着左端的细长竖笔，或整个在左端以左
            if u.rect.right() < s.left + sp * 0.5 || u.rect.x < s.left - sp * 0.3 || (u.w(sp) < 0.5 && u.h(sp) >= 3.0) {
                continue;
            }
            u
        };
        // 断成几截的谱号（压在谱线上的细弧只剩存疑像素，上半截与下半截分了家）：横向挨着、纵向交叠的碎块并进来再判。
        // 低音谱号的两点、隔着空隙的第一个调号记号不并
        let mut whole = u.clone();
        if u.h(sp) >= 1.2 {
            for (j, v) in us.iter().enumerate().skip(used) {
                let tiny = v.h(sp) < 0.8 && v.w(sp) < 0.8;
                let near = v.rect.x <= whole.rect.right() + sp * 0.12;
                let lap = v.rect.y < whole.rect.bottom() && v.rect.bottom() > whole.rect.y;
                if tiny || !near || !lap || v.rect.right().max(whole.rect.right()) - whole.rect.x > sp * 3.3 || v.h(sp) > 10.5 {
                    continue;
                }
                whole = merged(s, &whole, v);
                used = used.max(j + 1);
            }
        }
        // 并进了不相干的东西（谱号正上方的小节号、排练号）而判不出的：以里面最高的那一块为主，
        // 只并回与它竖向真交叠的碎块（谱号被谱线切下的尾巴与主体上下错开却有交叠；小节号整个在主体上方）。
        // 只取最高那一块不够：断成两截的谱号单剩主体，下沿够不到末线下方（望十架第 2 页第二系统，小节号「16」贴着谱号顶）
        let alone;
        let u = if clef_shape(f, &whole, sp).is_none() && whole.ids.len() > 1 {
            let blobs: Vec<_> = whole.ids.iter().filter_map(|&id| f.blobs.iter().find(|b| b.id as i32 == id)).collect();
            match blobs.iter().max_by(|a, b| a.rect.h.total_cmp(&b.rect.h)) {
                Some(t) => {
                    let mut m = single(s, t.rect, t.id as i32, t.area as f64);
                    for b in blobs.iter().filter(|b| b.id != t.id && b.rect.y < t.rect.bottom() && b.rect.bottom() > t.rect.y) {
                        m = merged(s, &m, &single(s, b.rect, b.id as i32, b.area as f64));
                    }
                    alone = m;
                    &alone
                }
                None => &whole,
            }
        } else {
            &whole
        };
        // 上面粘着框号（小节号框的下边压在谱号顶上）的高音谱号：下沿对、上端探得过高，从谱号该有的上端裁开再判
        let clipped;
        let u = if u.top < CLEF_TOP_MAX && (9.6..=12.0).contains(&u.bottom) && clef_shape(f, u, sp).is_none() {
            match crop_top(f, s, u, TREBLE_TOP).filter(|c| clef_shape(f, c, sp).is_some_and(|k| k.0 == Clef::TREBLE)) {
                Some(c) => {
                    clipped = c;
                    &clipped
                }
                None => u,
            }
        } else {
            u
        };
        let Some((mut clef, mut sure)) = clef_shape(f, u, sp) else { continue };
        let mut right = u.rect.right();
        if clef == Clef::BASS {
            // 右边两点：第四线（位置 2）上下各一
            let dots: Vec<(usize, &Unit)> = us.iter().enumerate().skip(i + 1).filter(|(_, d)| d.rect.x >= u.rect.x + u.rect.w * 0.6 && d.rect.x <= right + sp * 1.0 && d.w(sp) <= 0.8 && d.h(sp) <= 0.8).collect();
            let up = dots.iter().find(|(_, d)| (d.mid() - 1.0).abs() <= 0.8);
            let down = dots.iter().find(|(_, d)| (d.mid() - 3.0).abs() <= 0.8);
            sure |= up.is_some() && down.is_some();
            for (j, d) in [up, down].into_iter().flatten() {
                right = right.max(d.rect.right());
                used = used.max(j + 1);
            }
        } else if clef == Clef::TREBLE {
            // 下面另有一个小 8，贴着谱号的下端；离开半格以上的是小节号（奇妙的祝福每行的小节号印在谱号正下方）
            let eight = us.iter().any(|d| d.top - u.bottom <= EIGHT_GAP && d.rect.cx() >= u.rect.x && d.rect.cx() <= u.rect.right() && d.top >= 10.3 && d.top <= 13.5 && d.bottom <= 15.6 && (0.7..=2.0).contains(&d.h(sp)) && d.w(sp) <= 1.4);
            if eight {
                clef = Clef::TREBLE_8VB;
            }
        }
        // 高音谱号比它该有的宽（宽约为高的 0.38）：右边粘着第一个调号记号，调号从谱号本身的右缘起找
        if clef.sign == ClefSign::G && u.rect.w > u.rect.h.min(sp * 7.6) * 0.43 {
            right = u.rect.x + u.rect.h.min(sp * 7.6) * 0.38;
        }
        return Some(ClefHit { clef, sure, rect: u.rect, right, used });
    }
    bass_by_dots(s, us)
}

/// 断成左右几截的低音谱号（左边的圆头与右边的弧隔着三分之一格，哪一截单看都不够宽）：凭两点作证。
/// 第四线上下各一个小点、竖直对齐是低音谱号独有的；它们左边谱表以内的碎块合起来是低音谱号的上下沿与宽度，就收。
fn bass_by_dots(s: &Staff, us: &[Unit]) -> Option<ClefHit> {
    let sp = s.space();
    let near = |u: &Unit| u.rect.x <= s.left + sp * (CLEF_WITHIN + 3.0);
    let dot = |u: &Unit, pos: f64| (0.2..=0.8).contains(&u.w(sp)) && (0.2..=0.8).contains(&u.h(sp)) && (u.mid() - pos).abs() <= 0.7;
    for (i, a) in us.iter().enumerate().filter(|(_, u)| near(u) && dot(u, 1.0)) {
        let Some((j, b)) = us.iter().enumerate().find(|(_, b)| dot(b, 3.0) && (b.rect.cx() - a.rect.cx()).abs() <= sp * 0.5) else { continue };
        let x1 = a.rect.right().min(b.rect.right());
        let parts = us.iter().enumerate().filter(|&(k, u)| {
            k != i && k != j && u.rect.x >= (x1 - sp * 4.2).max(s.left + sp * 0.3) && u.rect.right() <= x1 && u.top >= -1.2 && u.bottom <= 7.8 && !(u.w(sp) < 0.5 && u.h(sp) >= 3.0)
        });
        let Some(m) = parts.map(|(_, u)| u.clone()).reduce(|a, b| merged(s, &a, &b)) else { continue };
        if (1.6..=3.3).contains(&m.w(sp)) && (-1.2..=1.2).contains(&m.top) && (4.6..=7.8).contains(&m.bottom) {
            return Some(ClefHit { clef: Clef::BASS, sure: true, rect: m.rect, right: a.rect.right().max(b.rect.right()), used: i.max(j) + 1 });
        }
    }
    None
}

/// 读出的调号。
pub struct KeyHit {
    pub fifths: i8,
    /// 串收得干净（后面紧跟的不是又一个像升降号却对不上位置的单元）。
    pub sure: bool,
    pub right: f64,
    /// 从 `from` 起用掉了几个单元。
    pub used: usize,
}

/// 调号：从 `us[from..]` 起挨个接。`start`：谱号右缘。
pub fn read_key(f: &PageFrame, s: &Staff, clef: Clef, us: &[Unit], from: usize, start: f64) -> KeyHit {
    let sp = s.space();
    // 降号的竖笔与肚子分了家（肚子只在谱线上连着竖笔，线上那几像素是存疑的）：细竖笔右边紧挨着一个下沿对齐的小块，并回一个
    // 纵向不沾谱表的（谱表上方的和弦字、下方的字）不在调号串里，先跳过以免夹在竖笔与肚子之间挡住合并
    let on_staff = |u: &Unit| u.bottom >= -3.0 && u.top <= 9.5;
    let mut joined: Vec<Unit> = Vec::new();
    for u in &us[from.min(us.len())..] {
        if !on_staff(u) || (u.w(sp) < 0.4 && u.h(sp) < 0.7) {
            continue;
        }
        if let Some(a) = joined.last() {
            let stem = a.w(sp) < 0.45 && (1.5..=3.3).contains(&a.h(sp));
            let bowl = (0.6..=1.7).contains(&u.h(sp)) && (0.3..=1.0).contains(&u.w(sp));
            if stem && bowl && u.rect.x - a.rect.right() <= sp * 0.4 && u.rect.x >= a.rect.x && (u.rect.bottom() - a.rect.bottom()).abs() <= sp * 0.4 {
                let m = merged(s, a, u);
                *joined.last_mut().unwrap() = m;
                continue;
            }
        }
        joined.push(u.clone());
    }
    let (us, from) = (&joined[..], 0usize);
    let mut best = KeyHit { fifths: 0, sure: true, right: start, used: 0 };
    let dbg = std::env::var("OMR_KEY_DEBUG").is_ok();
    let mut why: Vec<String> = Vec::new();
    for sharp in [true, false] {
        let (mut n, mut right, mut used, mut sure) = (0usize, start, 0usize, true);
        let mut j = from;
        let mut brk = String::from("到头");
        while j < us.len() && n < 7 {
            let u = &us[j];
            // 不沾谱表的、碎点（低音谱号的两点、污点）跳过
            if !on_staff(u) || (u.h(sp) < 1.2 && u.w(sp) < 1.0) {
                // 比点大、像降号肚子的小块（竖笔印淡断没了）跳过归跳过，「没印调号」就不敢说死
                sure &= n > 0 || u.h(sp) < 0.95 || u.w(sp) < 0.5;
                j += 1;
                continue;
            }
            let gap = if n == 0 { KEY_GAP_FIRST } else { KEY_GAP };
            if u.rect.x - right > sp * gap {
                brk = format!("间隔 {:.1} 格", (u.rect.x - right) / sp);
                break;
            }
            // 并排粘成一块的几个：按一个记号一格宽切开
            let parts: Vec<Unit> = if u.w(sp) > 1.5 && u.w(sp) <= 4.5 && (1.6..=6.5).contains(&u.h(sp)) {
                let k = (u.w(sp) / 1.0).round().max(2.0) as usize;
                let mut v = vec![u.clone()];
                for c in 1..k {
                    let last = v.pop().unwrap();
                    match split_at(f, s, &last, u.rect.x + u.rect.w * c as f64 / k as f64) {
                        Some((a, b)) => v.extend([a, b]),
                        None => v.push(last),
                    }
                }
                v
            } else {
                vec![u.clone()]
            };
            let mut ok = true;
            for p in &parts {
                let want = clef.key_pos(sharp, n);
                let kind = acc_kind(f, p, sp);
                let pos = if sharp { p.mid() } else { flat_pos(f, s, p) };
                let fits = acc_sized(p, sp)
                    && n < 7
                    && want.is_some_and(|w| (pos - w as f64).abs() <= KEY_POS_TOL)
                    && match kind {
                        Some(Acc::Sharp) => sharp,
                        Some(Acc::Flat) => !sharp,
                        Some(Acc::Natural) => false,
                        None => true,
                    };
                if !fits {
                    if dbg {
                        let r = if !acc_sized(p, sp) { "尺寸" } else if want.is_none_or(|w| (pos - w as f64).abs() > KEY_POS_TOL) { "位置" } else { "种类" };
                        brk = format!("{r}（宽{:.2} 高{:.2} 位{:.1}..{:.1} 指{:.1} 要{:?} 认{:?} 粘{}）", p.w(sp), p.h(sp), p.top, p.bottom, pos, want, kind.map(|k| format!("{k:?}")), parts.len());
                    }
                    ok = false;
                    // 串断在一个紧跟着的单元上：除非它是拍号的模样（撑满谱表，或骑中线的 C），这一串可能没读全
                    let timeish = ((-0.7..=0.9).contains(&u.top) && (7.1..=8.7).contains(&u.bottom) && u.w(sp) <= 2.6) || ((u.mid() - 4.0).abs() <= 0.8 && (1.6..=2.9).contains(&u.h(sp)) && u.top >= 0.6);
                    if !timeish {
                        sure = false;
                    }
                    break;
                }
                if kind.is_none() {
                    sure = false;
                }
                n += 1;
            }
            if !ok {
                break;
            }
            right = u.rect.right();
            j += 1;
            used = j - from;
        }
        if dbg {
            why.push(format!("{}{n} 断:{brk}", if sharp { "升" } else { "降" }));
        }
        if n > best.fifths.unsigned_abs() as usize {
            best = KeyHit { fifths: if sharp { n as i8 } else { -(n as i8) }, sure, right, used };
        } else if n == 0 && best.fifths == 0 {
            best.sure &= sure;
        }
    }
    if dbg {
        eprintln!("调号单元读 {}", why.join(" | "));
    }
    best
}

/// 跳过对不上的竖笔之后，下一个降号的竖笔离上一个降号的不过这么远（相对线距）：降号之间一格一二，松的到一格半，
/// 越过拍号、落到第一个音上的在两格上下。长短不能比：竖笔上下端粘着邻号的肚子，同一串里差一倍的都有。
const FLAT_STEP: f64 = 1.75;

/// 调号按**竖笔**读：降号一根竖笔、肚子挂在右下（指着的位置是竖笔下端往上半格）；升号两根并排的竖笔（中心是指着的位置）。
/// 几个记号的墨连成一片、肚子与下一个的竖笔粘着时，按单元读不出来，竖笔照样数得清。回 (升降数, 左缘, 右缘)。
pub fn read_key_strokes(f: &PageFrame, s: &Staff, clef: Clef, start: f64) -> (i8, f64, f64) {
    let sp = s.space();
    let (x0, x1) = (start.round() as i64, (start + sp * 10.0).round() as i64);
    let xm = (start + sp * 5.0).min(s.right);
    let (y0, y1) = (s.y_of(xm, -5.0).round() as i64, s.y_of(xm, 13.0).round() as i64);
    let st = strokes(f, x0, x1, y0, y1, (sp * 1.5) as i64, (sp * 3.3) as i64, (sp * 0.5).ceil() as i64);
    let mut best = (0i8, f64::MAX, start);
    // 降号
    {
        let (mut n, mut left_x, mut right) = (0usize, f64::MAX, start);
        // 串里上一根竖笔；它之后有没有跳过对不上的
        let (mut last, mut skipped): (Option<f64>, bool) = (None, false);
        // 上一个降号的肚子占的范围 (右缘, 上, 下)
        let mut bowl: Option<(i64, i64, i64)> = None;
        for k in &st {
            let gap = if n == 0 { KEY_GAP_FIRST + 0.4 } else { KEY_GAP + 0.2 };
            if k.x0 as f64 - right > sp * gap || n >= 7 {
                break;
            }
            let Some(want) = clef.key_pos(false, n) else { break };
            // 肚子中心：竖笔右下方的墨块重心，比固定 bottom - 1 格更准
            let (mut sy, mut sn) = (0.0, 0usize);
            for y in k.bottom - (sp * 1.3) as i64..=k.bottom {
                for x in k.x1 + 1..=k.x1 + (sp * 0.7) as i64 {
                    if f.ink.at(x, y) == crate::frame::ink::INK {
                        sy += y as f64;
                        sn += 1;
                    }
                }
            }
            let cy = if sn > 0 { sy / sn as f64 } else { k.bottom as f64 - sp * 0.5 };
            let p = s.pos(k.cx(), cy);
            // 肚子：竖笔下半截右边有墨，上端右边没有
            let down = ink_in(f, k.x1 + 1, k.x1 + (sp * 0.6) as i64, k.bottom - (sp * 0.9) as i64, k.bottom);
            let up = ink_in(f, k.x1 + 1, k.x1 + (sp * 0.3) as i64, k.top, k.top + (sp * 0.5) as i64);
            // 左边没有东西挂着（符头在干的左下、数字 4 的斜笔在竖笔左边）
            let (la, lb) = (k.x0 - (sp * 0.5) as i64, k.x0 - 2);
            let (ta, tb) = (k.top + (sp * 0.3) as i64, k.bottom - (sp * 0.2) as i64);
            // 上一个降号的肚子不算挂着的：排得密时它就贴着这一根竖笔的左上（荣耀进城四个降号，第三个的竖笔挨着第二个的肚子）
            let prev = bowl.map_or(0, |(x, y0, y1)| ink_in(f, la, lb.min(x), ta.max(y0), tb.min(y1)));
            let left = ink_in(f, la, lb, ta, tb) - prev;
            // 对不上的跳过，断不断只看间隔：略斜的竖笔常拆成挨着的两截，肚子的外缘、粘着的谱号尾巴也数成一根。
            // 只跳紧挨着上一根的试过，不如一律跳。跳过之后接上的要离得近（[`FLAT_STEP`]）：拍号「4」的竖笔、第一个音的干也对得上位置
            if (p - want as f64).abs() > KEY_POS_TOL || (down as f64) < sp * sp * 0.08 || up >= down || (left as f64) > sp * sp * 0.05 {
                skipped = true;
                continue;
            }
            if skipped && last.is_some_and(|x| k.cx() - x > sp * FLAT_STEP) {
                break;
            }
            (last, skipped) = (Some(k.cx()), false);
            bowl = Some((k.x1 + sp as i64, k.bottom - (sp * 1.6) as i64, k.bottom + (sp * 0.2) as i64));
            n += 1;
            left_x = left_x.min(k.x0 as f64);
            right = k.x1 as f64 + sp * 0.8;
        }
        if n > 0 {
            best = (-(n as i8), left_x, right);
        }
    }
    // 升号：两根一对
    {
        let (mut n, mut left_x, mut right) = (0usize, f64::MAX, start);
        let mut i = 0;
        while i + 1 < st.len() && n < 7 {
            let (a, b) = (st[i], st[i + 1]);
            let gap = if n == 0 { KEY_GAP_FIRST + 0.4 } else { KEY_GAP + 0.2 };
            if a.x0 as f64 - right > sp * gap {
                break;
            }
            let dx = (b.x0 - a.x1) as f64;
            let ov = (a.bottom.min(b.bottom) - a.top.max(b.top)) as f64;
            let Some(want) = clef.key_pos(true, n) else { break };
            let mid = (s.pos(a.cx(), a.top.min(b.top) as f64) + s.pos(b.cx(), a.bottom.max(b.bottom) as f64)) / 2.0;
            // 两根竖笔之间有横杠连着（两个并排降号的竖笔之间是肚子，只在下半）
            let (ym, q) = ((a.top.max(b.top) + a.bottom.min(b.bottom)) / 2, (sp * 0.25) as i64);
            let bar_up = ink_in(f, a.x1 + 1, b.x0 - 1, a.top.max(b.top), ym - q);
            let bar_down = ink_in(f, a.x1 + 1, b.x0 - 1, ym + q, a.bottom.min(b.bottom));
            let barred = bar_up > 0 && bar_down > 0;
            if !(sp * 0.15..=sp * 0.8).contains(&dx) || ov < a.len().min(b.len()) as f64 * 0.6 || (mid - want as f64).abs() > KEY_POS_TOL || a.len().min(b.len()) as f64 <= sp * 1.7 || !barred {
                break;
            }
            n += 1;
            left_x = left_x.min(a.x0 as f64);
            right = b.x1 as f64 + sp * 0.3;
            i += 2;
        }
        if n > best.0.unsigned_abs() as usize {
            best = (n as i8, left_x, right);
        }
        if std::env::var("OMR_KEY_DEBUG").is_ok() {
            eprintln!("调号竖笔读 降{} 升{} 竖笔{}", if best.0 < 0 { -best.0 } else { 0 }, n, st.len());
        }
    }
    best
}

/// 读出的拍号。
pub struct TimeHit {
    pub time: Option<Time>,
    pub right: f64,
    /// 这一列的左缘与上下沿（音级位置）。
    pub left: f64,
    pub span: (f64, f64),
}

/// 把一块符号墨裁成白底黑字的小图（谱线存疑像素当底），四周垫白。
pub(crate) fn cell(f: &PageFrame, x0: i64, x1: i64, y0: i64, y1: i64) -> Gray {
    let pad = ((y1 - y0 + 1) / 5).max(2) as usize;
    let (w, h) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let mut g = Gray::new(w + 2 * pad, h + 2 * pad, 255);
    for y in 0..h {
        for x in 0..w {
            if f.ink.at(x0 + x as i64, y0 + y as i64) == crate::frame::ink::INK {
                g.data[(y + pad) * g.w + x + pad] = 0;
            }
        }
    }
    g
}

/// OCR 逐字候选 → 数：每个字取候选里排最前的数字（压着谱线、糊了孔的数字常被读成汉字，数字排在后几名）。
/// 一个字读一位，两个字读两位（十位只认头名、且后面接得出合法的数）；`ok` 限定合法的数。
pub(crate) fn digits_of(alts: &[Vec<String>], ok: impl Fn(u32) -> bool) -> Option<u32> {
    // 一位数：候选前几名里排最前的合法数字；两位数（拍号 12、16，品位 10–24）只认两个字都是头名的
    let digit = |a: &Vec<String>, top: usize, ok1: &dyn Fn(u32) -> bool| a.iter().take(top).filter_map(|s| s.parse::<u32>().ok().filter(|_| s.len() == 1)).find(|d| ok1(*d));
    match alts.len() {
        1 => digit(&alts[0], 4, &|d| ok(d)),
        2 => {
            let a = digit(&alts[0], 1, &|d| d >= 1 && (0..10).any(|e| ok(d * 10 + e)))?;
            let b = digit(&alts[1], 1, &|d| ok(a * 10 + d))?;
            Some(a * 10 + b)
        }
        _ => None,
    }
}

/// 上下两个数字 → 拍号。先验：分子读成 8 按 3；分母只能是 2 的幂。
pub fn time_from(top: Option<u32>, bottom: Option<u32>) -> Option<Time> {
    let beats = match top? {
        8 => 3,
        n @ (2..=7 | 9 | 12) => n,
        _ => return None,
    };
    let beat_type = match bottom? {
        n @ (2 | 4 | 8 | 16) => n,
        _ => return None,
    };
    Some(Time { beats: beats as u8, beat_type: beat_type as u8, symbol: TimeSymbol::Normal })
}

/// 一列墨（[x0, x1]）是不是拍号：上下各一个数字、正好各占半个谱表；或骑中线的 C / ¢。
/// `us`：这一列的单元（一个撑满谱表的，或上下两个）。
pub fn read_time_at(f: &PageFrame, s: &Staff, us: &[&Unit], ocr: Option<&dyn DigitReader>) -> Option<TimeHit> {
    let sp = s.space();
    let x0 = us.iter().map(|u| u.rect.x).fold(f64::MAX, f64::min);
    let x1 = us.iter().map(|u| u.rect.right()).fold(f64::MIN, f64::max);
    let top = us.iter().map(|u| u.top).fold(f64::MAX, f64::min);
    let bottom = us.iter().map(|u| u.bottom).fold(f64::MIN, f64::max);
    let w = (x1 - x0) / sp;
    let xc = (x0 + x1) / 2.0;
    if !(0.8..=2.8).contains(&w) {
        return None;
    }
    // C：骑在中线上，高两格出头，不探出谱表
    if (bottom - top) >= 3.2 && (bottom - top) <= 5.6 && ((top + bottom) / 2.0 - 4.0).abs() <= 0.8 && w >= 1.1 && top >= 0.6 {
        // 右边开口：中线下面那半格里，右半几乎没有墨、左半是那道粗弧（上端的圆头常垂到中线，开口在中线以下）
        let (ya, yb) = (s.y_of(xc, 4.25).round() as i64, s.y_of(xc, 5.0).round() as i64);
        let open = ink_in(f, (xc + (x1 - xc) * 0.2) as i64, x1 as i64, ya, yb);
        let closed = ink_in(f, x0 as i64, xc as i64, ya, yb);
        if open * 3 <= closed && closed as f64 >= sp * 0.15 * (yb - ya + 1) as f64 {
            return Some(TimeHit { time: Some(Time { beats: 4, beat_type: 4, symbol: TimeSymbol::Common }), right: x1, left: x0, span: (top, bottom) });
        }
        return None;
    }
    // 撑满谱表：上沿在首线、下沿在末线（各容一点），中线处一分为二
    if !((-0.7..=0.9).contains(&top) && (7.1..=8.7).contains(&bottom)) {
        return None;
    }
    let ym = s.y_of(xc, 4.0);
    let (ya, yb) = (s.y_of(xc, top).floor() as i64, s.y_of(xc, bottom).ceil() as i64);
    // 上下两半各自都要有像样的墨（一根竖笔撑满谱表的是小节线、符干）
    let half = sp * 0.5;
    let up_ink = ink_in(f, x0 as i64, x1 as i64, ya, (ym - half * 0.3) as i64);
    let down_ink = ink_in(f, x0 as i64, x1 as i64, (ym + half * 0.3) as i64, yb);
    let need = (sp * sp * 0.35) as usize;
    if up_ink < need || down_ink < need {
        return None;
    }
    // 上下两半都得是「一个字」的模样：各自的墨横向铺开过半个列宽（一根竖笔带一个头的不是）
    let spread = |ya: i64, yb: i64| (x0 as i64..=x1 as i64).filter(|&x| (ya..=yb).any(|y| f.ink.at(x, y) == crate::frame::ink::INK)).count() as f64;
    if spread(ya, (ym - half * 0.3) as i64) < (x1 - x0) * 0.6 || spread((ym + half * 0.3) as i64, yb) < (x1 - x0) * 0.6 {
        return None;
    }
    // ¢：中线一带有一根竖笔穿过、且整体是一块（数字之间隔着中线，中线上只有存疑的线）
    let mid_ink = ink_in(f, x0 as i64, x1 as i64, (ym - sp * 0.12) as i64, (ym + sp * 0.12) as i64);
    // 中线上左右两缘各有一道壁、中间是白：一个空心头骑在中线上，这一列是和弦（三个全音符摞着，上下沿正好撑满谱表），
    // 不是拍号（OCR 也能把环读成「8」）——当成拍号，行首区就把第一个和弦吃了进去。上下两个数字以中线为界，墨不会在那里围成环
    if straddled(f, x0, x1, ym, sp) {
        return None;
    }
    let Some(ocr) = ocr else { return Some(TimeHit { time: None, right: x1, left: x0, span: (top, bottom) }) };
    let a = ocr.read_digit(&cell(f, x0 as i64 - 1, x1 as i64 + 1, ya, ym.round() as i64 - 1));
    let b = ocr.read_digit(&cell(f, x0 as i64 - 1, x1 as i64 + 1, ym.round() as i64 + 1, yb));
    let num = a.as_deref().and_then(|v| digits_of(v, |d| matches!(d, 2..=9 | 12)));
    let den = b.as_deref().and_then(|v| digits_of(v, |d| matches!(d, 2 | 4 | 8 | 16)));
    let t = time_from(num, den);
    if std::env::var("OMR_DBG").is_ok() {
        eprintln!("拍号列 x {:.0}..{:.0} 位 {:.1}..{:.1}：上「{}」下「{}」→ {:?}", x0, x1, top, bottom, a.as_ref().map_or("?".into(), |v| v.iter().map(|c| c.iter().take(4).cloned().collect::<String>()).collect::<Vec<_>>().join("|")), b.as_ref().map_or("?".into(), |v| v.iter().map(|c| c.iter().take(4).cloned().collect::<String>()).collect::<Vec<_>>().join("|")), t);
        if std::env::var("OMR_DBG").as_deref() == Ok("2") {
            for g in [cell(f, x0 as i64 - 1, x1 as i64 + 1, ya, ym.round() as i64 - 1), cell(f, x0 as i64 - 1, x1 as i64 + 1, ym.round() as i64 + 1, yb)] {
                for y in (0..g.h).step_by(2) {
                    eprintln!("  {}", (0..g.w).map(|x| if g.data[y * g.w + x] == 0 { '#' } else { '.' }).collect::<String>());
                }
            }
        }
    }
    if t.is_none() && us.len() == 1 && mid_ink as f64 > sp * 0.24 * sp * 0.15 && top >= -1.6 {
        // 读不成两个数字、中线上又有墨连着：当 ¢（骑中线的 C 加一根竖笔）
        let st = stems(f, us[0], 0.8);
        if st.len() == 1 && w >= 1.1 {
            return Some(TimeHit { time: Some(Time { beats: 2, beat_type: 2, symbol: TimeSymbol::Cut }), right: x1, left: x0, span: (top, bottom) });
        }
    }
    Some(TimeHit { time: t, right: x1, left: x0, span: (top, bottom) })
}

/// 中线 `ym` 那一行（上下各容小半格都得如此，线本身是存疑墨不算）是不是「墨—白—墨」、两道墨各贴着列的一缘：空心头的左右壁。
fn straddled(f: &PageFrame, x0: f64, x1: f64, ym: f64, sp: f64) -> bool {
    let (a, b) = (x0.round() as i64, x1.round() as i64 - 1);
    let w = b - a + 1;
    let ring = |y: i64| {
        let ink = |x: i64| f.ink.at(x, y) == crate::frame::ink::INK;
        let left = (a..=b).find(|&x| ink(x));
        let right = (a..=b).rev().find(|&x| ink(x));
        let (Some(l), Some(r)) = (left, right) else { return false };
        let white = (l..=r).filter(|&x| !ink(x)).count() as i64;
        (l - a) * 8 <= w && (b - r) * 8 <= w && white * 5 >= w && ink(l) && ink(r)
    };
    let d = (sp * 0.2).round() as i64;
    let y = ym.round() as i64;
    (y - d..=y + d).all(ring)
}

/// 行首拍号：`start`（谱号 / 调号右缘）之后、`end`（第一条小节线）之前，自左而右逐列试，第一列读得出拍号的算。
/// 调号没读全时拍号前面还隔着几个没认出的记号，所以不只看紧跟着的那一列。
pub fn read_time(f: &PageFrame, s: &Staff, us: &[Unit], start: f64, end: f64, ocr: Option<&dyn DigitReader>) -> Option<TimeHit> {
    let sp = s.space();
    let near = |u: &Unit| u.bottom >= -1.5 && u.top <= 9.5 && u.rect.cx() > start && u.rect.right() < end;
    let on_staff = |u: &Unit| near(u) && !(u.h(sp) < 1.2 && u.w(sp) < 1.0);
    let mut first = true;
    for u in us.iter().filter(|u| on_staff(u)) {
        // 同一列的其余单元：上下两个数字没并成一个的、C 断成左右两截的（横向挨着不过 0.4 格、合起来不宽过 2.4 格）。
        // 小块不当起点、但并得进来：C 右上的圆头贴着谱线，存疑像素一剥就同那道弧断开，自己只有半格见方（破碎 p1 行首）
        let mut col: Vec<&Unit> = vec![u];
        let (mut xa, mut xb) = (u.rect.x, u.rect.right());
        for v in us.iter().filter(|v| near(v) && !std::ptr::eq(*v, u)) {
            if v.rect.x <= xb + sp * 0.4 && v.rect.right() >= xa - sp * 0.4 && v.rect.right().max(xb) - v.rect.x.min(xa) <= sp * 2.4 {
                xa = xa.min(v.rect.x);
                xb = xb.max(v.rect.right());
                col.push(v);
            }
        }
        match read_time_at(f, s, &col, ocr) {
            Some(t) if t.time.is_some() => return Some(t),
            // 紧跟着的那一列是拍号的模样却读不出：行首区照样算到它为止
            Some(t) if first && u.rect.x - start <= sp * TIME_GAP => return Some(t),
            _ => {}
        }
        first = false;
    }
    None
}

/// 行中 `[start, end]` 之间的拍号（小节线后换拍）：同行首拍号一份读法，读不出数回 None。
pub fn read_time_between(f: &PageFrame, row: usize, start: f64, end: f64, ocr: Option<&dyn DigitReader>) -> Option<Time> {
    read_time_hit_between(f, row, start, end, ocr).map(|t| t.0)
}

/// 同 [`read_time_between`]，连拍号列的右缘一起回。
pub fn read_time_hit_between(f: &PageFrame, row: usize, start: f64, end: f64, ocr: Option<&dyn DigitReader>) -> Option<(Time, f64)> {
    let s = &f.staves[row];
    let sp = s.space();
    let mut us = units_in(f, s, start - sp * 0.5, end + sp, -6.0, 16.0);
    let hit = |us: &[Unit], from: f64| read_time(f, s, us, from, end, ocr).and_then(|t| Some((t.time?, t.right)));
    // 先照原样读，读不出才切：小节线立错在数字中间的（6/8 左缘连成一竖），先切就把数字劈了（榮耀之主 p7）
    if let Some(t) = hit(&us, start) {
        return Some(t);
    }
    // 小节线自成一个单元的直接去掉：紧挨着数字，并列时会并进数字列
    us.retain(|u| !(u.w(sp) < 0.6 && u.h(sp) >= 3.7 && (u.rect.x - start).abs() <= sp * 0.6));
    let mut from = start;
    for u in &mut us {
        if let Some(r) = past_bar(f, s, u, start) {
            from = from.min(r.rect.x);
            *u = r;
        }
    }
    hit(&us, from)
}

/// 数字粘着小节线的单元（左缘在小节线上、右边还有一个数字宽）切掉小节线那一笔：连着小节线一起送去读，上下都读成「1」加真数字，
/// 读不成一个数；那一笔又会被当成 ¢ 的竖笔。`start`：小节线附近。
fn past_bar(f: &PageFrame, s: &Staff, u: &Unit, start: f64) -> Option<Unit> {
    let sp = s.space();
    // 数字的竖笔（「4」）与小节线并成一根时，`start` 偏到数字右缘去，左边放宽到一个数字宽
    if !(start - sp * 1.6..=start + sp * 0.6).contains(&u.rect.x) || !(1.0..=3.2).contains(&u.w(sp)) || u.h(sp) < 3.7 {
        return None;
    }
    // 竖段是跟着歪斜走的；按列量不行，歪一点每列都只剩半截
    let bar = f.segs.iter().filter(|v| (v.x0 as f64 - u.rect.x).abs() <= sp * 0.4 && v.len() as f64 >= sp * 3.5 && v.y0 as f64 <= s.y_of(u.rect.x, 1.0) && v.y1 as f64 >= s.y_of(u.rect.x, 7.0)).min_by_key(|v| v.x0)?;
    // 多让一列：量字格时左右各多取一列
    let (_, r) = split_at(f, s, u, (bar.x1 + 2) as f64)?;
    // 大谱表的小节线贯通两行，两行的数字都挂在它上头：只留本行谱上那一截
    clip_rows(f, s, &r, s.y_of(r.rect.cx(), 4.0), sp as i64)
}

/// 调号按单元读、按竖笔读，取数出来多的那份（墨连成片时单元读不全，竖笔照样数得清）。回 (升降数, 串收得干净, 右缘)。
fn key_units_or_strokes(f: &PageFrame, s: &Staff, clef: Clef, us: &[Unit], from: usize, start: f64) -> (i8, bool, f64) {
    let k = read_key(f, s, clef, us, from, start);
    let (n2, _, r2) = read_key_strokes(f, s, clef, start);
    // 按竖笔数成降号的，那一段里有整个认得出的升号：是第一个音的临时升号，左竖笔加右下的横笔像一根带肚子的竖笔
    let sharp = |u: &Unit| u.rect.x >= start && u.rect.x < r2 && acc_kind(f, u, s.space()) == Some(Acc::Sharp);
    if n2.unsigned_abs() > k.fifths.unsigned_abs() && !(n2 < 0 && us[from.min(us.len())..].iter().any(sharp)) {
        (n2, true, r2)
    } else if let Some((stem, r)) = (k.fifths == 0).then(|| lone_bowl(s, clef, us, from, start)).flatten() {
        (-1, stem, r)
    } else {
        (k.fifths, k.sure, k.right)
    }
}

/// 只有一个降号的调号，竖笔印断了、单剩肚子：紧跟着谱号的第一块（碎点不算）是肚子的大小，又正好压在第一个降号的位置上。
/// 按单元读它够不上一个记号的高，按竖笔读没有竖笔，两样都读成没有调号。
/// 回 (肚子左缘正上方还剩着竖笔的墨, 右缘)：剩着的才作准，不剩的只算存疑的一票，由同系统别的行定。
fn lone_bowl(s: &Staff, clef: Clef, us: &[Unit], from: usize, start: f64) -> Option<(bool, f64)> {
    let sp = s.space();
    let want = clef.key_pos(false, 0)? as f64;
    let u = us[from.min(us.len())..].iter().find(|u| u.bottom >= -1.0 && u.top <= 9.0 && u.rect.x >= start && !(u.w(sp) < 0.5 && u.h(sp) < 0.7))?;
    let gap = (u.rect.x - start) / sp;
    if !(0.5..=1.0).contains(&u.w(sp)) || !(0.8..=1.5).contains(&u.h(sp)) || (u.mid() - want).abs() > 0.6 || !(0.2..=KEY_GAP_FIRST).contains(&gap) {
        return None;
    }
    // 右边紧接着还有墨块的，是降号更多的调号里残了的一个，不能当成只有一个
    let more = |v: &Unit| v.rect.x > u.rect.cx() && v.rect.x < u.rect.right() + sp && v.bottom >= -1.0 && v.top <= 9.0 && (v.h(sp) >= 0.7 || v.w(sp) >= 0.5);
    if us.iter().any(more) {
        return None;
    }
    let near = |v: &&Unit| (v.rect.cx() - u.rect.x).abs() <= sp * 0.3 && v.w(sp) < 0.45 && v.rect.bottom() <= u.rect.y && v.rect.y >= u.rect.y - sp * 2.2;
    Some((us.iter().any(|v| near(&v)), u.rect.right()))
}

/// 行中 `start`（小节线后还原号串的右缘）起的调号串：同行首调号一份读法。回 (升降数, 右缘)。
pub fn read_key_after(f: &PageFrame, row: usize, clef: Clef, start: f64) -> (i8, f64) {
    let k = read_mid_key(f, row, clef, start, f64::MAX);
    (k.fifths, k.right)
}

/// 小节线（右缘 `x`）后面 `gap` 格以内打头的是不是一个升降号或还原号（只看打头这一个，不管成不成调号串：
/// 预告区里新调号与还原号谁先谁后各家不同，串不一定读得通）。
pub fn sign_after(f: &PageFrame, row: usize, x: f64, gap: f64) -> bool {
    let s = &f.staves[row];
    let sp = s.space();
    let us = units_in(f, s, x + 0.5, x + sp * 10.0, -6.0, 16.0);
    us.iter().filter(|u| u.h(sp) >= 1.0 && u.bottom >= -1.0 && u.top <= 9.0).min_by(|a, b| a.rect.x.total_cmp(&b.rect.x)).is_some_and(|u| u.rect.x - x <= gap && acc_sized(u, sp) && acc_kind(f, u, sp).is_some())
}

/// 小节线一笔最宽这么多格（扫描件的粗细起伏算在内；终止线的粗笔也在这以下）。
const BAR_STROKE_W: f64 = 0.7;

/// 行中小节线后的调号串。
pub struct MidKey {
    /// 打头的还原号个数（清掉旧调）。
    pub naturals: usize,
    /// 小节线右缘（双纵线取右一笔的）。
    pub start: f64,
    /// 串里第一个像升降还原号的单元的左缘（没有是 `f64::MAX`）。
    pub left: f64,
    pub fifths: i8,
    pub right: f64,
}

/// 行中 `start` 起的还原号串 + 调号串：调号同行首一份读法。`stop`：后面第一个音的左缘——按竖笔数的那份不看音，
/// 竖笔数到 `stop` 以外的（把符干也数成了升降号）不取。
pub fn read_mid_key(f: &PageFrame, row: usize, clef: Clef, start: f64, stop: f64) -> MidKey {
    let s = &f.staves[row];
    let sp = s.space();
    let mut us = units_in(f, s, start - sp * 0.3, start + sp * 10.0, -6.0, 16.0);
    // 窗口左边伸进小节线一点，双纵线的右一笔、从前一小节探过来的杠也被取进来，排在还原号前头，串就从它们上断了；
    // 不沾谱表的（上一行谱的歌词、力度）夹在串中间的同理（同 [`read_key`]）
    us.retain(|u| u.rect.x >= start - sp * 0.5 && u.bottom >= -3.0 && u.top <= 9.5);
    // 双纵线的右一笔：细而通贯谱表上下（升降还原号没有这么高的），串与离小节线的距离都从它右缘起算
    let line = |u: &Unit| u.w(sp) < BAR_STROKE_W && u.top <= 0.6 && u.bottom >= 7.4;
    let start = us.iter().take_while(|u| line(u)).map(|u| u.rect.right()).fold(start, f64::max);
    us.retain(|u| !line(u));
    // 像素里还原号的墨比给的起点宽一点，开头的还原号单元先跳过
    let from = us.iter().take_while(|u| acc_kind(f, u, sp) == Some(Acc::Natural)).count();
    let left = us.iter().find(|u| acc_sized(u, sp)).map_or(f64::MAX, |u| u.rect.x);
    let bar = start;
    let start = us[..from].iter().map(|u| u.rect.right()).fold(start, f64::max);
    let k = read_key(f, s, clef, &us, from, start);
    let (n2, l2, r2) = read_key_strokes(f, s, clef, start);
    let (fifths, right) = if n2.unsigned_abs() > k.fifths.unsigned_abs() && r2 < stop { (n2, r2) } else { (k.fifths, k.right) };
    // 记号的竖笔粘着弧、断成碎块的，没有一个单元像升降号，左缘照竖笔的；只有一根的不算（音的干、拍号的竖笔也对得上）
    let left = if n2.unsigned_abs() >= 2 && fifths == n2 { left.min(l2) } else { left };
    MidKey { naturals: from, start: bar, left, fifths, right }
}

/// x 落在一个撑满谱表、拍号宽的单元里：上下两个数字竖笔对齐连成一笔的拍号（4/4 两个「4」的竖笔），
/// 竖笔撑满谱表被当成小节线，系统各行同一 x 又互相作证（榮耀之主 p5 第二系统）。
fn in_time_col(sp: f64, us: &[Unit], x: f64) -> bool {
    us.iter().any(|u| (-0.7..=0.9).contains(&u.top) && (7.1..=8.7).contains(&u.bottom) && (0.8..=2.8).contains(&u.w(sp)) && x >= u.rect.x && x <= u.rect.right())
}

/// 一行谱的行首区。
pub fn read_lead(f: &PageFrame, row: usize, ocr: Option<&dyn DigitReader>) -> RowAttrs {
    let s = &f.staves[row];
    let sp = s.space();
    let us = units_in(f, s, s.left + sp * LEAD_FROM, s.left + sp * LEAD_TO, -6.0, 16.0);
    let mut out = RowAttrs { lead_end: s.left, ..Default::default() };
    let (clef, from, mut right) = match read_clef(f, s, &us) {
        Some(c) => {
            out.clef = Some(c.clef);
            out.clef_sure = c.sure;
            out.clef_box = Some(c.rect);
            (c.clef, c.used, c.right)
        }
        None if s.one_line => (Clef::PERCUSSION, 0, s.left),
        None => return out,
    };
    if s.one_line {
        out.clef = Some(Clef::PERCUSSION);
        out.clef_sure = true;
    }
    if clef != Clef::PERCUSSION {
        let (n, sure, r) = key_units_or_strokes(f, s, clef, &us, from, right);
        out.key = Some(Key { fifths: n });
        out.key_sure = sure && out.clef_sure;
        right = r;
    }
    // 行首区的右界：左端十四格以内、第一条小节线之前。落在一个拍号模样的单元里的「小节线」不算（`in_time_col`）
    let end = f.bars[row].iter().filter(|b| !in_time_col(sp, &us, b.x)).map(|b| b.x0).find(|&x| x > right + sp).unwrap_or(f64::MAX).min(s.left + sp * 14.0);
    if let Some(t) = read_time(f, s, &us, right - sp * 0.2, end, ocr) {
        out.time = t.time;
        out.time_col = Some(TimeCol { left: t.left, right: t.right, top: t.span.0, bottom: t.span.1, before: right });
        right = t.right;
    }
    out.lead_end = right;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_digit_reads() {
        let a = |s: &str| vec![s.to_string()];
        // 品位 10–24：十位不只 1
        assert_eq!(digits_of(&[a("2"), a("2")], |d| d <= 30), Some(22));
        assert_eq!(digits_of(&[a("1"), a("2")], |d| d <= 30), Some(12));
        // 拍号分子不认 22
        assert_eq!(digits_of(&[a("2"), a("2")], |d| [12, 16].contains(&d)), None);
    }
}
