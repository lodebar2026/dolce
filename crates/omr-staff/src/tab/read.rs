//! **读品位**：TAB 一带的墨先抹掉弦线（线心那一截竖向墨段不长过线宽的），剩下的连通块就是品位数字、技巧字样、谱号「TAB」与拍号。
//! 骑在某条弦线上（块心离线不过 `ON_LINE` 格）、高在一个数字的范围里的才算品位；左右紧挨着的并成多位数，整块交 OCR 读数。
//! 拍号的两个数字各骑在两条线之间、「TAB」三个字母读不出数，都自然落选。
use super::TabStaff;
use crate::attrs::lead::digits_of;
use crate::attrs::DigitReader;
use dolce_omr_core::image::{Binary, Rect};
use dolce_omr_core::ocr::surface::Gray;
use dolce_omr_core::pixel::ccl::connected_components;
use dolce_omr_core::source::vector::{GlyphPiece, VecPage};

/// 一个品位（工作坐标）。
#[derive(Clone, Debug, PartialEq)]
pub struct Fret {
    /// 数字（多位数整组）中心 x。
    pub x: f64,
    /// 第几弦（1 = 最上面那条线，高音弦）。
    pub string: u8,
    /// 品位（死音为 0）。
    pub fret: u8,
    /// 死音（品位处印「X」：闷音，有弦无品）。
    pub dead: bool,
    pub rect: Rect,
}

/// 块心离弦线至多这么多个 TAB 线距才算骑在线上。
const ON_LINE: f64 = 0.3;
/// 一个数字的高、宽（相对 TAB 线距）。
const DIGIT_H: (f64, f64) = (0.35, 1.3);
const DIGIT_W: f64 = 1.2;
/// 同一条线上左右挨着不过这么多（相对 TAB 线距）的并成一个多位数。
const JOIN: f64 = 0.3;
/// 品位上限（再大是读错）。
const MAX_FRET: u32 = 30;

/// 读一条 TAB 上的品位，自左而右。
pub fn frets(bin: &Binary, tab: &TabStaff, ocr: &dyn DigitReader) -> Vec<Fret> {
    let sp = tab.space;
    let pad = sp * super::PAD;
    let x0 = tab.left.max(0.0) as i64;
    let x1 = (tab.right as i64).min(bin.w as i64 - 1);
    let y0 = ((tab.ys.iter().cloned().fold(f64::MAX, f64::min) + tab.curve.as_ref().map_or(0.0, |c| c.d.iter().cloned().fold(f32::MAX, f32::min) as f64)) - pad).floor().max(0.0) as i64;
    let y1 = ((tab.ys.iter().cloned().fold(f64::MIN, f64::max) + tab.curve.as_ref().map_or(0.0, |c| c.d.iter().cloned().fold(f32::MIN, f32::max) as f64)) + pad).ceil().min(bin.h as f64 - 1.0) as i64;
    if x1 <= x0 || y1 <= y0 {
        return vec![];
    }
    let (w, h) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let mut data = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            if bin.ink(x0 + x as i64, y0 + y as i64) {
                data[y * w + x] = 1;
            }
        }
    }
    let orig = data.clone();
    // 抹弦线：线心所在的竖向墨段不长过线宽的（数字的笔画压在线上、竖向连得长，留着）
    let max_run = (tab.thick * 1.8).max(tab.thick + 2.0).round() as usize;
    for x in 0..w {
        let xf = (x0 + x as i64) as f64;
        for k in 0..tab.ys.len() {
            let yc = (tab.line_y(k, xf) - y0 as f64).round() as i64;
            let Some(yy) = (yc - 1..=yc + 1).find(|&y| y >= 0 && (y as usize) < h && data[y as usize * w + x] == 1) else { continue };
            let (mut a, mut b) = (yy as usize, yy as usize);
            while a > 0 && data[(a - 1) * w + x] == 1 {
                a -= 1;
            }
            while b + 1 < h && data[(b + 1) * w + x] == 1 {
                b += 1;
            }
            if b - a < max_run {
                for y in a..=b {
                    data[y * w + x] = 0;
                }
            }
        }
    }
    let mut labels = vec![0i32; w * h];
    let cc = connected_components(&data, w, h, 3.0, &mut labels);
    // 抹线把压在线上的斜笔、横笔也抹断了（「2」的斜笔、「4」的横笔）：横向重叠、纵向隔着一条线的几块先并回一个
    let mut boxes: Vec<Rect> = cc.chunks(8).map(|c| Rect::new(c[1] + x0 as f64, c[2] + y0 as f64, c[3], c[4])).filter(|r| r.w <= sp * DIGIT_W && r.h <= sp * DIGIT_H.1).collect();
    boxes.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut merged = true;
    while merged {
        merged = false;
        'outer: for i in 0..boxes.len() {
            for j in i + 1..boxes.len() {
                let (a, b) = (boxes[i], boxes[j]);
                let ov = a.right().min(b.right()) - a.x.max(b.x);
                let gap = b.y.max(a.y) - a.bottom().min(b.bottom());
                let u = a.union(&b);
                if ov > 0.5 * a.w.min(b.w) && gap <= tab.thick * 2.0 + 2.0 && u.h <= sp * DIGIT_H.1 && u.w <= sp * DIGIT_W {
                    boxes[i] = u;
                    boxes.remove(j);
                    merged = true;
                    break 'outer;
                }
            }
        }
    }
    // 骑在弦线上的数字块：(弦下标, 框)
    let mut cands: Vec<(usize, Rect)> = boxes.into_iter().filter_map(|r| slot(tab, &r).map(|k| (k, r))).collect();
    cands.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.x.total_cmp(&b.1.x)));
    // 同一条线上紧挨着的并成多位数
    let mut groups: Vec<(usize, Rect)> = Vec::new();
    for (k, r) in cands {
        match groups.last_mut() {
            Some((gk, g)) if *gk == k && r.x - g.right() <= sp * JOIN => *g = g.union(&r),
            _ => groups.push((k, r)),
        }
    }
    let mut out: Vec<Fret> = Vec::new();
    for (k, r) in groups {
        let cell = cell_of(&orig, &data, w, (r.x - x0 as f64) as usize, (r.y - y0 as f64) as usize, r.w as usize, r.h as usize);
        let Some(alts) = ocr.read_digit(&cell) else { continue };
        let Some(fret) = digits_of(&alts, |d| d <= MAX_FRET) else { continue };
        out.push(Fret { x: r.cx(), string: k as u8 + 1, fret: fret as u8, dead: false, rect: r });
    }
    out.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.string.cmp(&b.string)));
    out
}

/// 数字大小、骑在某条弦线上的块：第几条线（0 起）。
fn slot(tab: &TabStaff, r: &Rect) -> Option<usize> {
    let sp = tab.space;
    if r.h < sp * DIGIT_H.0 || r.h > sp * DIGIT_H.1 || r.w > sp * DIGIT_W {
        return None;
    }
    let pos = tab.pos(r.cx(), r.cy());
    let k = pos.round();
    (k >= 0.0 && (k as usize) < tab.ys.len() && (pos - k).abs() <= ON_LINE).then_some(k as usize)
}

/// 矢量页读品位：文字层里骑在弦线上的数字字直接取；这条 TAB 上一个都没有的（转曲页，字都是路径）取路径块逐个画成小图交 OCR。
/// 同一条线上左右紧挨着的并成多位数（同位图）。骑在线上的「X」（文字层的字，或形状是「×」的路径块）是死音，单独成一个、不与旁边的并。
pub fn vector_frets(vp: &VecPage, tab: &TabStaff, pieces: &[GlyphPiece], ocr: Option<&dyn DigitReader>) -> Vec<Fret> {
    let sp = tab.space;
    let mut items: Vec<(usize, Rect, char)> = vp
        .chars
        .iter()
        .filter(|c| !c.generated && char::from_u32(c.unicode).is_some_and(|ch| ch.is_ascii_digit() || ch == 'X' || ch == 'x'))
        .filter_map(|c| {
            let r = vp.rect_of(&c.bbox);
            slot(tab, &r).map(|k| (k, r, char::from_u32(c.unicode).unwrap().to_ascii_uppercase()))
        })
        .collect();
    if items.is_empty() {
        if let Some(o) = ocr {
            for p in pieces.iter().filter(|p| p.rect.cx() >= tab.left && p.rect.cx() <= tab.right) {
                let Some(k) = slot(tab, &p.rect) else { continue };
                if p.rings.len() == 1 && crate::vector::glyphs::cross_shape(&p.rings, &p.rect) {
                    items.push((k, p.rect, 'X'));
                    continue;
                }
                let g = crate::vector::piece_cell(vp, &vp.objs[p.obj as usize], &p.rect);
                let Some(d) = o.read_digit(&g).and_then(|alts| digits_of(&alts, |d| d <= 9)) else { continue };
                items.push((k, p.rect, char::from_digit(d, 10).unwrap()));
            }
        }
    }
    items.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.x.total_cmp(&b.1.x)));
    let mut groups: Vec<(usize, Rect, String)> = Vec::new();
    for (k, r, ch) in items {
        match groups.last_mut() {
            Some((gk, g, t)) if *gk == k && r.x - g.right() <= sp * JOIN && ch != 'X' && !t.contains('X') => {
                *g = g.union(&r);
                t.push(ch);
            }
            _ => groups.push((k, r, ch.to_string())),
        }
    }
    let mut out: Vec<Fret> = groups
        .into_iter()
        .filter_map(|(k, r, t)| {
            if t == "X" {
                return Some(Fret { x: r.cx(), string: k as u8 + 1, fret: 0, dead: true, rect: r });
            }
            t.parse::<u32>().ok().filter(|&f| f <= MAX_FRET).map(|f| Fret { x: r.cx(), string: k as u8 + 1, fret: f as u8, dead: false, rect: r })
        })
        .collect();
    out.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.string.cmp(&b.string)));
    out
}

/// 裁一格交 OCR（四周留白，墨黑底白）：取**没抹线**的墨（数字压线的笔画都在）；只有弦线那一截的列（数字左右两边露出的线头）抹掉。
fn cell_of(orig: &[u8], data: &[u8], w: usize, x: usize, y: usize, cw: usize, ch: usize) -> Gray {
    let pad = (ch / 4).max(2);
    let mut g = Gray::new(cw + 2 * pad, ch + 2 * pad, 255);
    for xx in 0..cw {
        let bare = (0..ch).all(|yy| data[(y + yy) * w + x + xx] == 0);
        for yy in 0..ch {
            if orig[(y + yy) * w + x + xx] == 1 && !bare {
                g.data[(yy + pad) * g.w + xx + pad] = 0;
            }
        }
    }
    g
}
