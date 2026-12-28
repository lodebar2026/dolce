//! 自成一块的记号：方框 / 圆圈里的排练号、上下叠排的分数和弦、𝄋 与 ⊕。
//!
//! 它们都不是一行字：方框的上下边把「16」切成三行、分数和弦的上下两半各落进一行（还常与旁边的力度、术语排成一行），
//! 𝄋、⊕ 读成 S、C、中。所以在切字行之前按形状先认，认出来的墨不再当文字（[`Signs::used`]）。
//! 都印在所管那行谱的上方，一律归下面那行谱。
use super::classify::{Mark, MARK_REACH, P_GAP};
use super::lines::read_seg;
use crate::attrs::DigitReader;
use crate::frame::ink::Blob;
use crate::notes::RowNotes;
use crate::page::PageFrame;
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::score::Dir;
use dolce_omr_core::source::raster::SourceImage;
use dolce_omr_core::text::{chars, chords, words};
use std::collections::HashSet;

/// 离下面那行谱不过这么多格（和弦上面还印着排练号、跳转文字）。
const REACH: f64 = 12.0;
/// 排练号的框：宽、高（格）。
const FRAME_W: (f64, f64) = (1.4, 6.0);
const FRAME_H: (f64, f64) = (1.4, 5.0);
/// 框的一边逐行（列）找得到墨的比例：扫描件的框线偶尔断一两处。
const FRAME_SIDE: f64 = 0.9;
/// 框线断成几截、或字碰着框时：合起来至少这么大（格），各截相距不过这么远（格）。
const FRAME_MIN: f64 = 2.0;
const FRAME_GAP: f64 = 0.3;
/// 框里的字至少这么高（格）：「©」「®」圈里的字更小。
const INNER_H: f64 = 0.7;
/// 分数线：宽（格）、厚（格）、宽至少是厚的几倍；上下两半离它不过这么远、字高的范围（格）。
const BAR_W: (f64, f64) = (0.9, 9.0);
const BAR_H: f64 = 0.6;
const BAR_FLAT: f64 = 4.0;
/// 升降号碰着分数线连成一块的：线那几行的墨横贯外框的比例。
const BAR_SPAN: f64 = 0.8;
const BAR_NEAR: f64 = 1.1;
const HALF_H: (f64, f64) = (0.8, 2.8);
/// 𝄋 / ⊕ 的宽高（格）；简线混排谱上印得小。
const SIGN: (f64, f64) = (1.2, 4.5);
/// 𝄋 的高至少是宽的几倍（印出来的都在 1.3 倍上下）。
const SEGNO_TALL: f64 = 1.15;
/// 𝄋 转半圈后与自己重合的比例下限（印得毛的也在九成五以上，「離」「意」一类的字、几个粘连的字母不到九成）；两颗点的大小（格）、关于中心对称容许的偏差（格）。
const TURN: f64 = 0.92;
const DOT: (f64, f64) = (0.12, 0.7);
const DOT_TOL: f64 = 0.35;

/// 搭在首线上的力度（[`dynamics`]）：尾巴伸过首线多少（格，负的是还差一点）、它自己的高、合起来的宽、身子最高到首线上几格、
/// 同伴字母的高与左右空当。
const TOUCH_DOWN: (f64, f64) = (-0.25, 1.3);
const TOUCH_H: (f64, f64) = (1.4, 3.8);
const TOUCH_W: (f64, f64) = (1.6, 6.0);
const TOUCH_UP: f64 = 3.6;
const TOUCH_LETTER: f64 = 0.6;
const TOUCH_GAP: f64 = 0.5;

/// 自成一处的力度字母（[`letters`]）：`f`、`p` 的高（格）与宽高比，`m` 至少多高，两个字母粘成一块的宽高比不过这么多。
/// 歌词里的 f、p 是正体，比力度窄得多。
const LETTER_F: ((f64, f64), (f64, f64)) = ((1.9, 3.5), (0.55, 1.2));
const LETTER_P: ((f64, f64), (f64, f64)) = ((1.2, 2.5), (0.75, 1.35));
const LETTER_M: f64 = 0.7;
const LETTER_WIDE: f64 = 2.4;
/// 一个记号里相邻两个字母的空当、记号的宽不过这么多格。
const LETTER_GAP: f64 = 0.4;
const LETTER_W: f64 = 6.0;
/// 斜体：上半截墨的重心比下半截的偏右，至少偏字宽的这么多。
const LETTER_SLANT: f64 = 0.12;
/// 送读前数笔画（[`lettered`]）。f、p、m 都是弯钩、横画、收笔上下至多三层，一列穿过四笔的只有零星几列；
/// 单个 f、p 一行也至多三笔（低分辨率页上毛边会多出一笔，占不到两成的行）。汉字横画多、竖画密，占比高得多。
/// 按单个字母数的只限比高还窄的块（`LETTER_LONE`）：f 的上钩高，「mf」的宽高比会低到 1.1，与宽的单个 f 分不开。
/// 两个字母并排的（mf、ff、pp）总有一段行穿过三笔以上，横着长的一截弧、松叶、连字杠几乎没有。
/// 并排的不能要求四笔：低分辨率页上 m 的几竖糊成一片（「mf」只剩三笔），真力度会被挡掉。
/// 只为少送读（候选九成是斜着的碎墨、汉字的一截），所以各档都留足余量，拿不准的照旧送读。
const LETTER_LONE: f64 = 0.9;
const LETTER_COLS: (usize, f64) = (4, 0.3);
const LETTER_ROWS: (usize, f64) = (4, 0.25);
const LETTER_PAIR_ROWS: (usize, f64) = (3, 0.1);

#[derive(Clone, Debug, Default)]
pub struct Signs {
    /// 用掉的墨块。
    pub used: HashSet<i32>,
    /// (谱行, 记号)
    pub marks: Vec<(usize, Mark)>,
}

pub fn find(f: &PageFrame, src: &SourceImage, ocr: &dyn DigitReader) -> Signs {
    let mut out = Signs::default();
    // 只看谱表外、下面不远处有谱行的墨块
    let free: Vec<(&Blob, usize)> = f.blobs.iter().filter_map(|b| staff_below(f, b).map(|s| (b, s))).collect();
    for (b, staff) in &free {
        let sp = f.staves[*staff].space();
        if out.used.contains(&(b.id as i32)) {
            continue;
        }
        let sized = [b.rect.w, b.rect.h].iter().all(|v| (SIGN.0 * sp..=SIGN.1 * sp).contains(v));
        let hit = if sized && is_coda(f, b) && !is_char(f, src, ocr, &b.rect) { Some((Dir::Coda, b.rect, vec![b.id as i32])) } else { sized.then(|| segno(f, b, &free, sp)).flatten() };
        let hit = hit.or_else(|| framed(f, src, ocr, b, &free, sp).filter(|(_, r, _)| !is_char(f, src, ocr, r)));
        let hit = hit.or_else(|| fraction(f, src, ocr, b, &free, sp));
        if let Some((dir, rect, ids)) = hit {
            out.used.extend(ids);
            out.marks.push((*staff, Mark { x: rect.x, rect, dir }));
        }
    }
    out
}

/// 下伸笔搭在首线上的力度（`mp`、`mf`）：排得挤的谱面上力度就压着下面那行谱的首线，切字行那边把碰着谱表的墨一律当音符、
/// 不送检，这样的力度整个漏掉。逐块看：身子在首线上方、只有尾巴碰着谱表、没认成符头的，连同左右紧挨着、与它齐高的字母
/// 一起读，读出来整个是两个字母以上的力度才算（单个 p 与挂短干的符头、临时号分不开；单个 f 有弯钩与横画，
/// 照 [`letters`] 的字形判据收）。
pub fn dynamics(f: &PageFrame, src: &SourceImage, notes: &[RowNotes], ocr: &dyn DigitReader, out: &mut Signs) {
    let label = |x: f64, y: f64| f.labels.get(y.max(0.0) as usize * f.ink.w + x.max(0.0) as usize).copied().unwrap_or(0);
    let headed: HashSet<i32> = notes.iter().flat_map(|r| &r.chords).flat_map(|c| &c.heads).map(|h| label(h.x, h.y)).collect();
    let braced = |k: usize| f.systems.iter().flat_map(|s| s.braces.iter().filter_map(|&u| s.staves.get(u).zip(s.staves.get(u + 1)))).find(|(_, z)| **z == k).map(|(a, _)| *a);
    for (k, s) in f.staves.iter().enumerate() {
        let sp = s.space();
        let top = |b: &Blob| s.top(b.cx.clamp(s.left, s.right));
        let free = |b: &Blob| !headed.contains(&(b.id as i32)) && b.cx > s.left && b.cx < s.right && b.rect.h <= TOUCH_H.1 * sp && b.rect.w <= TOUCH_W.1 * sp;
        // 身子在首线上方的墨，由左到右
        let mut near: Vec<&Blob> = f.blobs.iter().filter(|b| free(b) && b.rect.y > top(b) - TOUCH_UP * sp && b.cy < top(b) && b.rect.h >= TOUCH_LETTER * sp).collect();
        near.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
        for b in &near {
            let down = (b.rect.bottom() - top(b)) / sp;
            if !(TOUCH_DOWN.0..=TOUCH_DOWN.1).contains(&down) || b.rect.h < TOUCH_H.0 * sp || out.used.contains(&(b.id as i32)) {
                continue;
            }
            let mut group = vec![*b];
            let mut u = b.rect;
            while let Some(d) = near.iter().find(|d| {
                let over = u.bottom().min(d.rect.bottom()) - u.y.max(d.rect.y);
                !group.iter().any(|g| g.id == d.id) && !out.used.contains(&(d.id as i32)) && over >= 0.5 * d.rect.h.min(u.h) && d.rect.x <= u.right() + TOUCH_GAP * sp && d.rect.right() >= u.x - TOUCH_GAP * sp
            }) {
                group.push(d);
                u = union(&group).unwrap_or(u);
            }
            if u.w < TOUCH_W.0 * sp || u.w > TOUCH_W.1 * sp {
                continue;
            }
            // 首线横穿字母的下半截会读花（「mpp」「m」）：再只读首线以上那一截
            let clear = Rect::new(u.x, u.y, u.w, (top(b) - s.thick[0] - u.y).max(1.0));
            // 单独一个 f 另看字形：粗斜体、有 f 那么高，读出来是小写。首线、加线上的空心头带干也长这样，
            // 头心没有墨、`headed` 挡不住，另看认出的头落没落在里面
            let lone_f = group.len() == 1 && !notes.iter().flat_map(|r| &r.chords).flat_map(|c| &c.heads).any(|h| (u.x..=u.right()).contains(&h.x) && (u.y..=u.bottom()).contains(&h.y)) && (LETTER_F.0 .0 * sp..=LETTER_F.0 .1 * sp).contains(&u.h) && slanted(f, b, sp) && lettered(&Shape::of(f, &u, &group));
            let long = |r: Rect| read(f, src, ocr, &group, r).and_then(|t| dynamic(&t).filter(|d| d.len() >= 2 || (lone_f && t == "f")));
            let Some(d) = long(u).or_else(|| long(clear)) else { continue };
            out.used.extend(group.iter().map(|b| b.id as i32));
            // 大谱表两行之间的归上面那行，与切字行那边同
            out.marks.push((braced(k).unwrap_or(k), Mark { x: u.cx(), rect: u, dir: Dir::Dynamics(d.to_string()) }));
        }
    }
}

/// 自成一处的力度（`f`、`p`、`mp`、`ff`）：按墨块认，不等切成字行再读——同一高度上写着简谱数字（「p 6 1 2 7」「f 3 3 4」）、
/// 歌词或散着碎墨时，一行字的高低就由它们定了，力度不是连成一段读花、就是被切成几截。
///
/// 先看形状（[`slanted`]：粗斜体的 f、p），像的再连同紧挨着的字母单独读一遍，整个是力度才算；大写的 F 是和弦名。
/// 归哪行同切字行那边：大谱表两行之间的归上面那行，其余归近的那行。
pub fn letters(f: &PageFrame, src: &SourceImage, notes: &[RowNotes], ocr: &dyn DigitReader, out: &mut Signs) {
    let label = |x: f64, y: f64| f.labels.get(y.max(0.0) as usize * f.ink.w + x.max(0.0) as usize).copied().unwrap_or(0);
    let headed: HashSet<i32> = notes.iter().flat_map(|r| &r.chords).flat_map(|c| &c.heads).map(|h| label(h.x, h.y)).collect();
    let sp = f.unit.space;
    let mut near: Vec<(&Blob, usize)> = f
        .blobs
        .iter()
        .filter(|b| !headed.contains(&(b.id as i32)) && b.rect.h >= LETTER_M * sp && b.rect.h <= LETTER_F.0 .1 * sp && b.rect.w <= LETTER_W * sp)
        .filter_map(|b| owner(f, b).map(|k| (b, k)))
        .collect();
    near.sort_by(|a, b| a.0.rect.x.total_cmp(&b.0.rect.x));
    for (b, staff) in &near {
        if out.used.contains(&(b.id as i32)) || !slanted(f, b, sp) {
            continue;
        }
        let mut group = vec![*b];
        let mut u = b.rect;
        let beside = |u: &Rect, group: &[&Blob], d: &Blob| {
            let over = u.bottom().min(d.rect.bottom()) - u.y.max(d.rect.y);
            !group.iter().any(|g| g.id == d.id) && over >= 0.5 * d.rect.h.min(u.h) && d.rect.x <= u.right() + LETTER_GAP * sp && d.rect.right() >= u.x - LETTER_GAP * sp
        };
        while let Some((d, _)) = near.iter().find(|(d, _)| beside(&u, &group, d)) {
            group.push(d);
            u = union(&group).unwrap_or(u);
            if group.len() > 3 || u.w > LETTER_W * sp {
                break;
            }
        }
        if group.len() > 3 || u.w > LETTER_W * sp || group.iter().any(|b| out.used.contains(&(b.id as i32))) {
            continue;
        }
        // 紧挨着还有别的字母、笔画的不是自成一处：斜体歌词里的 f、p（「Lift」「power」）与汉字的一截。
        // 要在全部墨块里找——矮的字母离谱行比 f 远，过不了 [`owner`]，不在 `near` 里
        if f.blobs.iter().any(|d| (LETTER_M * sp..=2.0 * LETTER_F.0 .1 * sp).contains(&d.rect.h) && d.rect.w <= LETTER_W * sp && beside(&u, &group, d)) {
            continue;
        }
        if !lettered(&Shape::of(f, &u, &group)) {
            continue;
        }
        let Some(t) = read(f, src, ocr, &group, u) else { continue };
        let Some(d) = dynamic(&t).filter(|_| t != "F") else { continue };
        if d.len() < group.len() {
            continue;
        }
        // 单独一个 p：高矮要是 p 的（连着干的空心头高一截），贴着谱表下边的是第二声部的空心头
        let lone_p = d == "p" && (u.h > LETTER_P.0 .1 * sp || f.staves.iter().any(|s| (0.0..P_GAP * s.space()).contains(&(u.y - s.bottom(u.cx())))));
        // 单独一个 f 也要有 f 那么高：照 p 的高矮进来却读成 f 的，是笔画连成一块的汉字（「擔」）
        let short_f = d == "f" && u.h < LETTER_F.0 .0 * sp;
        if lone_p || short_f {
            continue;
        }
        if std::env::var("OMR_TEXT_DEBUG").is_ok() {
            eprintln!("力度块 行{staff} {:.0},{:.0} 宽{:.2} 高{:.2} {d}", u.x, u.y, u.w / sp, u.h / sp);
        }
        out.used.extend(group.iter().map(|b| b.id as i32));
        out.marks.push((*staff, Mark { x: u.cx(), rect: u, dir: Dir::Dynamics(d.to_string()) }));
    }
}

/// 单独读的一处力度。低分辨率页上 m 的几竖糊成一片，读成 e、n、r 之类（「ep」「nf」）：
/// 两个字母的力度以 f、p 收尾而头一个又不是 f、p、s 的只有 `mf`、`mp`，头一个字母读成这几个的也照 m 收
/// （不收元音 a、i、o、u：斜体歌词里有「if」「of」「up」）。
fn dynamic(t: &str) -> Option<&'static str> {
    let blurred = |last: char| t.len() == 2 && t.ends_with(last) && t.starts_with(['e', 'n', 'r', 'w', 'x']);
    words::dynamic(t).or_else(|| blurred('f').then_some("mf")).or_else(|| blurred('p').then_some("mp"))
}

/// 墨块归哪一行谱（[`letters`]）：谱行左右两端之间、不碰着谱表的；太远的没有。
fn owner(f: &PageFrame, b: &Blob) -> Option<usize> {
    let (mut above, mut below): (Option<(f64, usize)>, Option<(f64, usize)>) = (None, None);
    for (i, s) in f.staves.iter().enumerate() {
        if b.cx < s.left || b.cx > s.right {
            continue;
        }
        let (up, down) = ((s.top(b.cx) - b.rect.bottom()) / s.space(), (b.rect.y - s.bottom(b.cx)) / s.space());
        if up <= 0.0 && down <= 0.0 {
            return None;
        }
        let side = if up > 0.0 { (&mut below, up) } else { (&mut above, down) };
        if side.0.is_none_or(|(d, _)| side.1 < d) {
            *side.0 = Some((side.1, i));
        }
    }
    let hands = |a: usize, z: usize| f.systems.iter().any(|s| s.braces.iter().any(|&u| s.staves.get(u) == Some(&a) && s.staves.get(u + 1) == Some(&z)));
    let (d, k) = match (above, below) {
        (Some(a), Some(z)) => if hands(a.1, z.1) || a.0 <= z.0 { a } else { z },
        (a, z) => a.or(z)?,
    };
    (d <= MARK_REACH).then_some(k)
}

/// 像粗斜体的 f 或 p：高矮宽窄对，上半截的墨偏右。两个字母粘成一块的只看高矮与宽。
fn slanted(f: &PageFrame, b: &Blob, sp: f64) -> bool {
    let (h, ratio) = (b.rect.h / sp, b.rect.w / b.rect.h);
    let is = |l: ((f64, f64), (f64, f64))| (l.0 .0..=l.0 .1).contains(&h) && (l.1 .0..=l.1 .1).contains(&ratio);
    let (as_f, as_p) = (is(LETTER_F), is(LETTER_P));
    if !as_f && !as_p {
        return (LETTER_P.0 .0..=LETTER_F.0 .1).contains(&h) && ratio > 1.0 && ratio <= LETTER_WIDE;
    }
    let s = Shape::of(f, &b.rect, &[b]);
    let mid = |ys: std::ops::Range<usize>| {
        let on = ys.flat_map(|y| (0..s.w).map(move |x| (x, y))).filter(|&(x, y)| s.at(x, y));
        let (n, sum) = on.fold((0, 0), |(n, sum), (x, _)| (n + 1, sum + x));
        sum as f64 / n.max(1) as f64
    };
    mid(0..s.h / 2) - mid(s.h / 2..s.h) >= LETTER_SLANT * s.w as f64
}

/// 笔画多少像力度字母（判据见 [`LETTER_COLS`]）：比高还窄的按单个字母、宽过一个 p 的按两个以上字母，介于其间的两样都可能，只看列。
fn lettered(s: &Shape) -> bool {
    // `n` 行（列）里穿过至少 `least` 笔的占比
    let busy = |n: usize, m: usize, least: usize, on: &dyn Fn(usize, usize) -> bool| {
        let strokes = |i: usize| (0..m).filter(|&j| on(i, j) && (j == 0 || !on(i, j - 1))).count();
        (0..n).filter(|&i| strokes(i) >= least).count() as f64 / n.max(1) as f64
    };
    let rows = |least| busy(s.h, s.w, least, &|y, x| s.at(x, y));
    let ratio = s.w as f64 / s.h.max(1) as f64;
    busy(s.w, s.h, LETTER_COLS.0, &|x, y| s.at(x, y)) <= LETTER_COLS.1
        && (ratio >= LETTER_LONE || rows(LETTER_ROWS.0) <= LETTER_ROWS.1)
        && (ratio <= LETTER_P.1 .1 || rows(LETTER_PAIR_ROWS.0) >= LETTER_PAIR_ROWS.1)
}

/// 墨块所在处下面最近的谱行；压着谱表的、下面太远的没有。
fn staff_below(f: &PageFrame, b: &Blob) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (i, s) in f.staves.iter().enumerate() {
        let x = b.cx.clamp(s.left, s.right);
        let (top, bottom) = (s.top(x), s.bottom(x));
        if b.rect.bottom() > top && b.rect.y < bottom {
            return None;
        }
        let d = (top - b.rect.bottom()) / s.space();
        if (0.0..=REACH).contains(&d) && best.is_none_or(|(e, _)| d < e) {
            best = Some((d, i));
        }
    }
    best.map(|(_, i)| i)
}

/// 整块（连框带里面的墨）读出来是一个汉字：歌词里「因」「但」「贖」「麗」的方框会混进来。
/// 带框的排练号这样读出来还是那几个数字；「回」就是框里套着一位数字的样子、
/// 「中」「申」就是 ⊕ 的样子，不算。
fn is_char(f: &PageFrame, src: &SourceImage, ocr: &dyn DigitReader, r: &Rect) -> bool {
    let bs: Vec<&Blob> = f.blobs.iter().filter(|b| b.cx > r.x && b.cx < r.right() && b.cy > r.y && b.cy < r.bottom()).collect();
    let t = read(f, src, ocr, &bs, *r);
    t.is_some_and(|t| !["回", "中", "申"].contains(&t.as_str()) && chars::han_count(&t) > 0)
}

type Hit = (Dir, Rect, Vec<i32>);

/// 墨块外框里的一张小图：这一块的墨。
struct Shape {
    w: usize,
    h: usize,
    on: Vec<bool>,
}

impl Shape {
    fn of(f: &PageFrame, r: &Rect, bs: &[&Blob]) -> Shape {
        let (x0, y0) = (r.x as usize, r.y as usize);
        let (w, h) = (r.w as usize, r.h as usize);
        let on = (0..w * h).map(|i| f.labels[(y0 + i / w) * f.ink.w + x0 + i % w]).map(|l| l != 0 && bs.iter().any(|b| b.id as i32 == l)).collect();
        Shape { w, h, on }
    }
    fn at(&self, x: usize, y: usize) -> bool {
        self.on[y * self.w + x]
    }
}

/// 一圈框（方框或圆圈）：中间六成的每一行左右两头的七分之一里都有墨、每一列上下同此（圆圈在那六成的边上比外框缩进一成）。
fn ringed(s: &Shape) -> bool {
    let side = |n: usize, m: usize, on: &dyn Fn(usize, usize) -> bool| {
        let (a, z) = (n / 5, n - n / 5);
        let ok = (a..z).filter(|&i| (0..=m / 7).any(|j| on(i, j)) && (m - 1 - m / 7..m).any(|j| on(i, j))).count();
        ok as f64 >= FRAME_SIDE * (z - a) as f64
    };
    side(s.h, s.w, &|y, x| s.at(x, y)) && side(s.w, s.h, &|x, y| s.at(x, y))
}

/// 几个墨块的外框。
fn union(bs: &[&Blob]) -> Option<Rect> {
    let x0 = bs.iter().map(|b| b.rect.x).reduce(f64::min)?;
    let y0 = bs.iter().map(|b| b.rect.y).reduce(f64::min)?;
    let x1 = bs.iter().map(|b| b.rect.right()).reduce(f64::max)?;
    let y1 = bs.iter().map(|b| b.rect.bottom()).reduce(f64::max)?;
    Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// 读 `r` 这一框，只留这几块墨（别的墨抹白）。
fn read(f: &PageFrame, src: &SourceImage, ocr: &dyn DigitReader, bs: &[&Blob], r: Rect) -> Option<String> {
    let keep: HashSet<u32> = bs.iter().map(|b| b.id).collect();
    let drop: HashSet<i32> = f.blobs.iter().filter(|b| !keep.contains(&b.id) && b.rect.x < r.right() + r.h && b.rect.right() > r.x - r.h && b.rect.y < r.bottom() + r.h && b.rect.bottom() > r.y - r.h).map(|b| b.id as i32).collect();
    let t: Option<String> = read_seg(f, src, r, &drop, ocr).map(|s| s.text().chars().filter(|c| !c.is_whitespace()).collect());
    if std::env::var("OMR_TEXT_DEBUG").is_ok() {
        eprintln!("记号 {:.0},{:.0} {:.0}×{:.0} 读出 {t:?}", r.x, r.y, r.w, r.h);
    }
    t
}

/// 框里是三位以内的数字，或一两个大写字母（字母后可接一位数字）的是排练号。
///
/// 框与字各成一块的只读框里那几块；照相、扫描的页上框线断成几截、或字碰着框，就把挨着的几块合起来看是不是一圈，
/// 读框线以内的那一块（合起来的块小的不看：「口」「日」一类的字也是一圈）。
fn framed(f: &PageFrame, src: &SourceImage, ocr: &dyn DigitReader, b: &Blob, free: &[(&Blob, usize)], sp: f64) -> Option<Hit> {
    let r = &b.rect;
    let sized = |r: &Rect, lo: f64| r.w >= lo.max(FRAME_W.0) * sp && r.w <= FRAME_W.1 * sp && r.h >= lo.max(FRAME_H.0) * sp && r.h <= FRAME_H.1 * sp;
    let inside = |r: &Rect, d: &Blob| d.rect.x >= r.x && d.rect.right() <= r.right() && d.rect.y >= r.y && d.rect.bottom() <= r.bottom();
    let own = Shape::of(f, r, &[b]);
    // 框里没有它自己的墨（碰着框的那个字连在这一块上，只读剩下的会把「16」读成「1」）
    let hollow = (own.h * 11 / 50..own.h * 39 / 50).all(|y| (own.w * 11 / 50..own.w * 39 / 50).all(|x| !own.at(x, y)));
    if sized(r, 0.0) && hollow && ringed(&own) {
        let inner: Vec<&Blob> = free.iter().map(|x| x.0).filter(|d| d.id != b.id && inside(r, d)).collect();
        if union(&inner).is_some_and(|u| u.h >= INNER_H * sp) {
            if let Some(t) = union(&inner).and_then(|u| read(f, src, ocr, &inner, u)).and_then(|t| number(&t)) {
                return Some((Dir::Rehearsal(t), *r, inner.iter().map(|d| d.id as i32).chain([b.id as i32]).collect()));
            }
        }
    }
    // 从够高或够宽的一截起，把挨着的并进来
    if r.h.max(r.w) < FRAME_MIN * sp || r.w > FRAME_W.1 * sp || r.h > FRAME_H.1 * sp {
        return None;
    }
    let mut group = vec![b];
    let mut u = *r;
    loop {
        let g = FRAME_GAP * sp;
        let more: Vec<&Blob> = free.iter().map(|x| x.0).filter(|d| !group.iter().any(|k| k.id == d.id) && d.rect.x <= u.right() + g && d.rect.right() >= u.x - g && d.rect.y <= u.bottom() + g && d.rect.bottom() >= u.y - g).collect();
        if more.is_empty() {
            break;
        }
        group.extend(more);
        u = union(&group)?;
        if u.w > FRAME_W.1 * sp || u.h > FRAME_H.1 * sp {
            return None;
        }
    }
    let s = Shape::of(f, &u, &group);
    if !sized(&u, FRAME_MIN) || !ringed(&s) {
        return None;
    }
    // 框线的厚度：正中那几行、几列从边上数进来第一截墨的末尾，取中位数
    let depth = |n: usize, on: &dyn Fn(usize) -> bool| (0..n / 3).skip_while(|&i| !on(i)).take_while(|&i| on(i)).last().map(|i| i + 1);
    let mut ds: Vec<usize> = (s.h * 2 / 5..s.h * 3 / 5).filter_map(|y| depth(s.w, &|i| s.at(i, y))).chain((s.w * 2 / 5..s.w * 3 / 5).filter_map(|x| depth(s.h, &|i| s.at(x, i)))).collect();
    ds.sort();
    let d = *ds.get(ds.len() / 2)? as f64 + 1.0;
    let inner = Rect::new(u.x + d, u.y + d, u.w - 2.0 * d, u.h - 2.0 * d);
    if inner.h < INNER_H * sp || inner.w < INNER_H * sp {
        return None;
    }
    let t = number(&read(f, src, ocr, &group, inner)?)?;
    Some((Dir::Rehearsal(t), u, group.iter().map(|d| d.id as i32).collect()))
}

/// 读出来的字是不是排练号；圈线的残边读成的括号、点先去掉。
fn number(t: &str) -> Option<String> {
    let t = t.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let n = t.chars().count();
    let digits = (1..=3).contains(&n) && !t.starts_with('0') && t.chars().all(|c| c.is_ascii_digit());
    let letter = (1..=2).contains(&n) && t.starts_with(|c: char| c.is_ascii_uppercase()) && t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    (digits || letter).then_some(t)
}

/// 墨块里的分数线：自己就是一条短横线，或线上挂着碰到它的升降号（「C♯」「B♭」的记号脚踩着线）——
/// 有几行的墨横贯外框的多半，这几行合起来不厚。回这条线的框。
fn bar_of(f: &PageFrame, b: &Blob, sp: f64) -> Option<Rect> {
    let r = &b.rect;
    let flat = |r: &Rect| r.h <= BAR_H * sp && r.w >= BAR_FLAT * r.h && r.w >= BAR_W.0 * sp && r.w <= BAR_W.1 * sp;
    if flat(r) {
        return Some(*r);
    }
    if r.w < BAR_W.0 * sp || r.w > BAR_W.1 * sp || r.h > HALF_H.1 * sp {
        return None;
    }
    let s = Shape::of(f, r, &[b]);
    let long: Vec<usize> = (0..s.h).filter(|&y| (0..s.w).filter(|&x| s.at(x, y)).count() as f64 >= BAR_SPAN * s.w as f64).collect();
    let (a, z) = (*long.first()?, *long.last()?);
    let line = Rect::new(r.x, r.y + a as f64, r.w, (z - a + 1) as f64);
    flat(&line).then_some(line)
}

/// 分数和弦：一条短横线，紧挨着上面是一个和弦、下面是一个音名。
fn fraction(f: &PageFrame, src: &SourceImage, ocr: &dyn DigitReader, b: &Blob, free: &[(&Blob, usize)], sp: f64) -> Option<Hit> {
    let r = bar_of(f, b, sp)?;
    let mid = r.cy();
    let near: Vec<&Blob> = free.iter().map(|x| x.0).filter(|d| d.id != b.id && d.cx >= r.x - 0.3 * sp && d.cx <= r.right() + 0.3 * sp && d.rect.h <= HALF_H.1 * sp).collect();
    // 紧挨着线的那一排，连同与它同高的（升降号、七和弦的数字、点）；与线连成一块的升降号伸到哪边算哪边的
    let row = |above: bool| -> Option<(Vec<&Blob>, Rect)> {
        let gap = |d: &Blob| if above { mid - d.rect.bottom() } else { d.rect.y - mid };
        let edge = near.iter().filter(|d| d.rect.h >= HALF_H.0 * sp && gap(d) >= 0.0).map(|d| gap(d)).reduce(f64::min).filter(|g| *g <= BAR_NEAR * sp)?;
        let core: Vec<&Blob> = near.iter().copied().filter(|d| d.rect.h >= HALF_H.0 * sp && gap(d) >= 0.0 && gap(d) <= edge + 0.6 * sp).collect();
        let u = union(&core)?;
        let mut v: Vec<&Blob> = near.iter().copied().filter(|d| gap(d) >= 0.0 && d.cy >= u.y - 0.3 * sp && d.cy <= u.bottom() + 0.3 * sp).collect();
        // 伸出线外的升降号、数字：紧接着往右数
        let mut u = union(&v)?;
        while let Some(d) = free.iter().map(|x| x.0).find(|d| d.id != b.id && d.rect.h >= 0.4 * sp && d.rect.h <= HALF_H.1 * sp && d.rect.x >= u.right() - 1.0 && d.rect.x <= u.right() + 0.35 * sp && d.cy >= u.y && d.cy <= u.bottom() && !v.iter().any(|k| k.id == d.id)) {
            v.push(d);
            u = union(&v)?;
        }
        let (y0, y1) = if above { (b.rect.y, r.y - 1.0) } else { (r.bottom() + 1.0, b.rect.bottom()) };
        if y1 - y0 >= 0.4 * sp {
            v.push(b);
            let (x0, x1) = (u.x.min(b.rect.x), u.right().max(b.rect.right()));
            let (t, z) = (u.y.min(y0), u.bottom().max(y1));
            u = Rect::new(x0, t, x1 - x0, z - t);
        }
        (u.h <= HALF_H.1 * sp).then_some((v, u))
    };
    let (up, down) = (row(true)?, row(false)?);
    // 上面不是和弦的，下面就不必送读
    let a = chords::normalize(&read(f, src, ocr, &up.0, up.1)?);
    if !chords::is_whole_chord(&a) || a.contains('/') {
        return None;
    }
    let bass = chords::normalize(&read(f, src, ocr, &down.0, down.1)?);
    let ok = bass.starts_with(|c: char| ('A'..='G').contains(&c)) && matches!(&bass[1..], "" | "#" | "b");
    if !ok {
        return None;
    }
    let all: Vec<&Blob> = up.0.iter().chain(&down.0).copied().chain([b]).collect();
    Some((Dir::Harmony(format!("{a}/{bass}")), union(&all)?, all.iter().map(|d| d.id as i32).collect()))
}

/// ⊕：一个圈套着十字，十字四头伸出圈外——正中一横贯到两边、一竖贯到上下，外框的四角没有墨，四头只有一笔宽，
/// 十字与圈之间的四块是空的。十字的笔画常断一两处，不数围出来的空白。
fn is_coda(f: &PageFrame, b: &Blob) -> bool {
    let s = Shape::of(f, &b.rect, &[b]);
    let (w, h) = (s.w, s.h);
    let row = |y: usize| (0..w).filter(|&x| s.at(x, y)).count() as f64 / w as f64;
    let col = |x: usize| (0..h).filter(|&y| s.at(x, y)).count() as f64 / h as f64;
    let (dx, dy) = (w / 10 + 1, h / 10 + 1);
    let cross = (h / 2 - dy..=h / 2 + dy).map(row).fold(0.0, f64::max) >= 0.9 && (w / 2 - dx..=w / 2 + dx).map(col).fold(0.0, f64::max) >= 0.6;
    if !cross {
        return false;
    }
    let ink = |x0: usize, x1: usize, y0: usize, y1: usize| (y0..y1).map(|y| (x0..x1).filter(|&x| s.at(x, y)).count()).sum::<usize>() as f64 / ((x1 - x0) * (y1 - y0)).max(1) as f64;
    let (cw, ch) = (w / 7 + 1, h / 7 + 1);
    let corners = [(0, 0), (w - cw, 0), (0, h - ch), (w - cw, h - ch)].iter().all(|&(x, y)| ink(x, x + cw, y, y + ch) == 0.0);
    let (tx, ty) = (w / 20 + 1, h / 20 + 1);
    let tips = (0..ty).chain(h - ty..h).all(|y| row(y) <= 0.3) && (0..tx).chain(w - tx..w).all(|x| col(x) <= 0.3);
    // 十字与圈之间是空的：正中偏上、偏下的行里，墨依次是圈、竖、圈
    let strokes = |y: usize| (0..w).filter(|&x| s.at(x, y) && (x == 0 || !s.at(x - 1, y))).count();
    let three = |a: usize, z: usize| (a..z).filter(|&y| strokes(y) == 3).count() * 2 >= z - a;
    corners && tips && three(h * 30 / 100, h * 42 / 100) && three(h * 58 / 100, h * 70 / 100)
}

/// 𝄋：带斜杠的 S，左右各一颗点——转半圈与自己重合，两颗点也关于中心对称。S 是竖长的；
/// 两点夹着的方块（「※」「米」这类字形、糊住的符头）转半圈也重合，照高宽分开。
fn segno(f: &PageFrame, b: &Blob, free: &[(&Blob, usize)], sp: f64) -> Option<Hit> {
    let r = &b.rect;
    if r.h < SEGNO_TALL * r.w {
        return None;
    }
    let (mx, my) = (r.cx(), r.cy());
    let dots: Vec<&Blob> = free
        .iter()
        .map(|x| x.0)
        .filter(|d| {
            let s = (d.rect.w / sp, d.rect.h / sp);
            d.id != b.id && (DOT.0..=DOT.1).contains(&s.0) && (DOT.0..=DOT.1).contains(&s.1) && d.cx > r.x - 0.6 * sp && d.cx < r.right() + 0.6 * sp && d.cy > r.y && d.cy < r.bottom()
        })
        .collect();
    let left = dots.iter().filter(|d| d.cx < mx - 0.2 * sp);
    let pair = left.flat_map(|a| dots.iter().filter(|z| z.cx > mx + 0.2 * sp).map(move |z| (*a, *z))).find(|(a, z)| ((a.cx + z.cx) / 2.0 - mx).abs() <= DOT_TOL * sp && ((a.cy + z.cy) / 2.0 - my).abs() <= DOT_TOL * sp)?;
    let s = Shape::of(f, r, &[b]);
    let near = |x: usize, y: usize| (y.saturating_sub(1)..(y + 2).min(s.h)).any(|j| (x.saturating_sub(1)..(x + 2).min(s.w)).any(|i| s.at(i, j)));
    let all = s.on.iter().filter(|v| **v).count();
    let same = (0..s.w * s.h).filter(|&i| s.on[i] && near(s.w - 1 - i % s.w, s.h - 1 - i / s.w)).count();
    if std::env::var("OMR_TEXT_DEBUG").is_ok() {
        eprintln!("像 𝄋 {r:?} 转半圈重合 {:.2}", same as f64 / all.max(1) as f64);
    }
    (same as f64 >= TURN * all as f64).then(|| (Dir::Segno, *r, vec![b.id as i32, pair.0.id as i32, pair.1.id as i32]))
}
