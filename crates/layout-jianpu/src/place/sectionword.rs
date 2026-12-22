//! 段落词（音符注释）的横向落点：判据在 `dolce_engrave::sectionword::place_section_word`，
//! 这里只把一行里的符号换算成它要的几何——横向撑开（spacing）与真正摆（band）用同一个换算。

use dolce_engrave::sectionword::{place_section_word, section_word_hang_left, SectionChord, SectionWordGeom, SectionWordSlot};
use dolce_model::base::geom::Rect;
use dolce_model::view::ast::MusicElement;

use crate::grid::JianpuGrid;
use crate::model::PlacedItem;
use crate::util::max;

/// 挂得住段落词的符号（音符、增时线）上的那条注释
pub fn section_word_of(el: &MusicElement) -> Option<&str> {
    match el {
        MusicElement::Note(n) => n.annotation.as_deref(),
        MusicElement::Sustain(s) => s.annotation.as_deref(),
        _ => None,
    }
}

/// 一个音上的几条段落词（按换行隔开、先写的在上）
pub fn section_word_lines(text: &str) -> Vec<String> {
    text.split('\n').filter(|l| !l.is_empty()).map(str::to_string).collect()
}

/// 几行里最宽那一行的墨迹（`reduce`：更宽才换）
pub fn widest_line(lines: &[String], measure: impl Fn(&str) -> Rect) -> Rect {
    let mut best = measure(&lines[0]);
    for l in &lines[1..] {
        let b = measure(l);
        if b.right - b.left > best.right - best.left {
            best = b;
        }
    }
    best
}

/// 一行里第一个音符/增时线的下标（没有为 −1）
pub fn line_start_index(items: &[PlacedItem]) -> i64 {
    items.iter().position(|it| matches!(it.element, MusicElement::Note(_) | MusicElement::Sustain(_))).map_or(-1, |i| i as i64)
}

/// 和弦在行里的横向范围（按墨迹）；`at` = 挂在第几个符号上
#[derive(Clone, Copy, Debug)]
pub struct ChordSpan {
    pub x0: f64,
    pub x1: f64,
    pub at: usize,
}

/// 第 `i` 个符号上那条段落词落在哪儿：返回 (落笔点 x 的那一份 slot, anchorX)
pub fn section_word_slot(
    items: &[PlacedItem],
    i: usize,
    x_of: &dyn Fn(usize) -> f64,
    chords: &[ChordSpan],
    word: Rect,
    m: &JianpuGrid,
    line_right: f64,
) -> (SectionWordSlot, f64) {
    let anchor_x = x_of(i) - m.ink.note_height * 0.35;
    let mut bars: Vec<f64> = items.iter().enumerate().filter(|(_, o)| matches!(o.element, MusicElement::Barline(_))).map(|(k, _)| x_of(k)).collect();
    dolce_model::base::js::sort_num(&mut bars);
    let bar_left_at = bars.iter().rev().find(|&&bx| bx <= anchor_x).copied();
    let mut own: Option<f64> = None;
    for c in chords {
        if c.at == i {
            own = Some(max(own.unwrap_or(f64::NEG_INFINITY), c.x1));
        }
    }
    let slot = place_section_word(&SectionWordGeom {
        anchor_x,
        width: word.right - word.left,
        size: m.style.size.section_word,
        gap: Some(m.style.size.chord * 0.28),
        base_y: 0.0,
        chords: chords.iter().map(|c| SectionChord { x0: c.x0, x1: c.x1, y: 0.0 }).collect(),
        bar_left: bar_left_at.unwrap_or(0.0),
        bar_right: bars.iter().find(|&&bx| bx > anchor_x).copied().unwrap_or(line_right),
        hang_left: section_word_hang_left(bar_left_at),
        right_limit: line_right,
        at_line_start: line_start_index(items) == i as i64,
        straddle: false,
        own_chord_right: own,
    });
    (SectionWordSlot { x: slot.x - word.left, ..slot }, anchor_x)
}

/// 音下方的注记（`NoteElement.annotation_below`，如休止下方的「(拍手)」）：摆在本行墨迹底 `top` 之下、歌词之上。
/// 横向以音的锚点居中；同一行里前一条的右缘挤着后一条时整条往右推，再顶不过版心右缘就往左收回。
/// 几条按换行隔开的上下叠，先写的在上。返回各行文字与最低墨迹（没有为 `None`），
/// 调用方把这个底当进行墨迹底，歌词据此下移——不另占横向（与上方段落词不同，横排撑开不看它）
pub fn place_words_below(items: &[PlacedItem], m: &JianpuGrid, ink: &crate::ink::Ink, width: f64, top: f64) -> (Vec<crate::model::PlacedText>, Option<f64>) {
    use crate::model::{Face, PlacedText, TextKind};
    let size = m.style.size.section_word;
    let mut out: Vec<PlacedText> = vec![];
    if size <= 0.0 {
        return (out, None);
    }
    // 与上方段落词离和弦的空一样，按段落词字号的两成
    let gap = max(m.style.vertical.slur_gap, size * 0.2);
    let line_gap = size * 0.2;
    let right_edge = if width > 0.0 && width.is_finite() { width } else { f64::INFINITY };
    let mut pen = f64::NEG_INFINITY;
    let mut bottom: Option<f64> = None;
    for (i, it) in items.iter().enumerate() {
        let MusicElement::Note(n) = &it.element else { continue };
        let Some(text) = n.annotation_below.as_deref() else { continue };
        let lines = section_word_lines(text);
        if lines.is_empty() {
            continue;
        }
        let rs: Vec<_> = lines.iter().map(|l| ink.section_word(l)).collect();
        let wide = rs.iter().map(|r| r.2.right - r.2.left).fold(0.0, f64::max);
        let mut left = it.x - wide / 2.0;
        left = max(left, pen + size * 0.5);
        if left + wide > right_edge {
            left = right_edge - wide;
        }
        let mut cur = top + gap;
        for (l, r) in lines.iter().zip(&rs) {
            let w = r.2.right - r.2.left;
            let x = left + (wide - w) / 2.0 - r.2.left;
            let base = cur - r.2.top;
            let t = PlacedText { kind: TextKind::AnnotationBelow, at: i, text: l.clone(), face: Face::Lyric, size, x, y: base, ink: r.2.offset(x, base), xs: r.1.clone(), boxed: false, bold: false };
            cur = t.ink.bottom + line_gap;
            bottom = Some(bottom.map_or(t.ink.bottom, |b| max(b, t.ink.bottom)));
            out.push(t);
        }
        pen = left + wide;
    }
    (out, bottom)
}
