//! 简谱 + 六线谱：吉他谱声部（`Part.strings` 显示不是 `standard`）在声部行下方（歌词之下）多出一条六线谱行。
//!
//! 六线谱不另占横向：品位数字落在同一个音的简谱数字正下方（同一个 `PlacedItem.x`），小节线跟简谱的小节线同 x。
//! 音只有一份（模型的 `Note.tab`），这里只按行视图的 `refs` 找回模型和弦取弦品；增时线、休止不画东西
//! （简谱已经表达了节奏，六线谱行不画符干）。
//!
//! 纵向尺寸按五线谱 TAB 的 tenths 口径（`dolce_engrave::tab::TAB_GAP` 一格弦距）算好，再整体缩放到本引擎的弦距
//! （`vertical.tab-gap`，0 = 音符字号 × [`AUTO_GAP_EM`]）：两个引擎的品位、技巧画法是同一套。
//!
//! 还没做：内联层（`{dsb}` 并排块、`{bz}`）里的音不进六线谱行；行首不画「TAB」谱号（简谱行左边没有留它的位置）。

use dolce_engrave::tab::{above_extent, frame_size, rows_above, TAB_GAP};
use dolce_model as dm;
use dolce_model::view::ast::MusicElement;

use crate::grid::JianpuGrid;
use std::collections::HashMap;

use crate::model::{PlacedFrame, PlacedItem, PlacedTab, PlacedText, TabChordAt, TextKind};
use crate::view::LRow;

/// 自动弦距 ÷ 音符字号：品位数字（弦距的 14/15）比简谱数字略小，读得清又不抢简谱
pub const AUTO_GAP_EM: f64 = 0.55;

/// 本引擎的弦距
pub fn tab_gap(m: &JianpuGrid) -> f64 {
    if m.style.vertical.tab_gap > 0.0 {
        m.style.vertical.tab_gap
    } else {
        m.style.size.note * AUTO_GAP_EM
    }
}

/// 这个声部要不要六线谱行：有调弦，且显示不是只要五线谱
pub fn shows_tab(song: &dm::Song, part: usize) -> Option<&dm::StringedInstrument> {
    song.parts.get(part)?.strings.as_ref().filter(|s| !s.tuning.is_empty() && s.display != dm::TabDisplay::Standard)
}

/// 符号对应的模型和弦（行视图 `refs` 指回去）
fn chord_of_item<'s>(part: &'s dm::Part, row: &LRow, it: &PlacedItem) -> Option<&'s dm::Chord> {
    let r = usize::try_from(it.src_index).ok().and_then(|i| row.refs.get(i))?;
    match part.measures.get(r.m)?.elements.get(r.e?)? {
        dm::Element::Chord(c) => Some(c),
        _ => None,
    }
}

/// 一行的六线谱（纵向位置 `y` 留给调用方定）；这一声部不显示六线谱时为 None
pub fn place_tab_row(song: &dm::Song, row: &LRow, items: &[PlacedItem], m: &JianpuGrid, width: f64) -> Option<PlacedTab> {
    let inst = shows_tab(song, row.part)?;
    let part = &song.parts[row.part];
    let lines = inst.tuning.len();
    let scale = tab_gap(m) / TAB_GAP;
    let mut chords: Vec<TabChordAt> = vec![];
    let mut bars: Vec<f64> = vec![];
    let mut right: f64 = 0.0;
    for it in items {
        right = right.max(it.x);
        match &it.element {
            MusicElement::Barline(_) => {
                if !it.no_barline && it.dy.is_none() {
                    bars.push(it.x);
                }
            }
            MusicElement::Note(_) => {
                let Some(ch) = chord_of_item(part, row, it) else { continue };
                if ch.rest.is_some() {
                    continue;
                }
                let notes: Vec<(dm::TabNote, bool)> = ch
                    .notes
                    .iter()
                    .filter_map(|n| n.tab.clone().map(|t| (t, n.tie.as_ref().is_some_and(|t| t.stop == Some(true)))))
                    .collect();
                if !notes.is_empty() {
                    chords.push(TabChordAt { x: it.x, id: it.id, voice: ch.voice, notes });
                }
            }
            _ => {}
        }
    }
    let rows = rows_above(chords.iter().flat_map(|c| c.notes.iter().map(|(t, _)| t)));
    // 行尾没有小节线（行在小节中间断开）时，弦线画满版心
    let x1 = match bars.last() {
        Some(&b) if b >= right - 0.5 => b,
        _ => width,
    };
    Some(PlacedTab { y: 0.0, lines, scale, x1, bars, chords, above: -above_extent(rows) * scale })
}

/// 六线谱行从顶线往上（技巧记号）与从顶线往下（弦线 + 半个品位数字）各占多高
pub fn tab_extent(t: &PlacedTab) -> (f64, f64) {
    let half_digit = dolce_engrave::tab::FRET_SIZE * 0.35 * t.scale;
    (t.above + half_digit, (t.lines.saturating_sub(1)) as f64 * TAB_GAP * t.scale + half_digit)
}

/// 排版前给显示六线谱的声部补齐弦品（123 等来源的音没有弦品，改过音高的要重算）；没有这种声部回 None，不复制文档
pub fn fingered(doc: &dm::ScoreDoc) -> Option<dm::ScoreDoc> {
    if !doc.songs.iter().any(|s| (0..s.parts.len()).any(|p| shows_tab(s, p).is_some())) {
        return None;
    }
    let mut out = doc.clone();
    for song in &mut out.songs {
        for part in &mut song.parts {
            if part.strings.as_ref().is_some_and(|s| s.display != dm::TabDisplay::Standard) {
                dm::fingering::assign_part(part);
            }
        }
    }
    Some(out)
}

// ───────────────────────── 和弦指法图 ─────────────────────────
//
// 和弦带指法数据（`Harmony.frame`）且开着 `chord-frame` 时，图画在和弦名正上方，横向对齐和弦名中心。
// 图的尺寸同五线谱（tenths 口径），按六线谱行的同一个比例缩放。投影档不画。

/// 和弦名墨迹顶到指法图底（含空弦 / 不弹标记那一排）的空
pub fn frame_gap(m: &JianpuGrid) -> f64 {
    m.style.size.chord * 0.25
}

/// 指法图的缩放（本引擎长度 ÷ tenths）：跟六线谱行同一个比例
pub fn frame_scale(m: &JianpuGrid) -> f64 {
    tab_gap(m) / TAB_GAP
}

/// 一行里各符号上的指法图：符号下标 → 图
pub fn chord_frames(song: &dm::Song, row: &LRow, items: &[PlacedItem], m: &JianpuGrid) -> HashMap<usize, dm::ChordFrame> {
    let mut out = HashMap::new();
    if !m.style.look.chord_frame {
        return out;
    }
    let Some(part) = song.parts.get(row.part) else { return out };
    for (i, it) in items.iter().enumerate() {
        if !matches!(it.element, MusicElement::Note(_)) {
            continue;
        }
        if let Some(f) = chord_of_item(part, row, it).and_then(|c| c.harmony.as_ref()).and_then(|h| h.frame.clone()) {
            out.insert(i, f);
        }
    }
    out
}

/// 图的宽高（本引擎长度），给上方带留位
pub fn frame_boxes(frames: &HashMap<usize, dm::ChordFrame>, m: &JianpuGrid) -> HashMap<usize, (f64, f64)> {
    let s = frame_scale(m);
    frames.iter().map(|(&i, f)| {
        let (w, h) = frame_size(f);
        (i, (w * s, h * s))
    }).collect()
}

/// 上方带排定后，按和弦名的位置放图
pub fn place_frames(frames: HashMap<usize, dm::ChordFrame>, texts: &[PlacedText], m: &JianpuGrid) -> Vec<PlacedFrame> {
    let mut out: Vec<PlacedFrame> = frames
        .into_iter()
        .filter_map(|(at, frame)| {
            let t = texts.iter().find(|t| t.kind == TextKind::Chord && t.at == at)?;
            Some(PlacedFrame { cx: (t.ink.left + t.ink.right) / 2.0, bottom: t.ink.top - frame_gap(m), frame })
        })
        .collect();
    dolce_model::base::js::sort_by(&mut out, |a, b| a.cx - b.cx);
    out
}
