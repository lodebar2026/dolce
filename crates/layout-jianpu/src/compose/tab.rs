//! 画简谱声部下方的六线谱行（定位见 `place/tab.rs`）：弦线、小节线、品位与技巧记号。
//! 品位与技巧走 `dolce_engrave::tab` 的共用画法（tenths 口径），画完用 `bake_scale` 把 `PlacedTab.scale` 乘进图元
//! （不挂缩放矩阵，理由见 `bake_scale`），再平移到行的位置。
//!
//! 六线谱上的和弦组不挂 `note` 身份：同一个音在简谱数字上已经挂了，再挂一份会让点选、播放线认出两个落点。

use dolce_engrave::prims::line_item;
use dolce_engrave::scene::Node;
use dolce_engrave::tab::{bake_scale, draw_frame, draw_tab_chord, draw_tab_spans, fret_label, SpanHead, TabFonts, TabHead, TAB_GAP};
use dolce_model::base::geom::Matrix33;
use dolce_model::base::js;

use super::ctx::Ctx;
use dolce_engrave::text::Font;

use crate::model::{PlacedFrame, PlacedTab};
use crate::place::tab::frame_scale;

/// SMuFL 字号（tenths，同五线谱的四格线距一个 em）
const SMUFL_SIZE: f64 = 40.0;
/// 指法图上起始品位、指法数字的字号（tenths）
const FRAME_FONT_SIZE: f64 = 12.0;

pub fn paint_tab(c: &Ctx, root: &mut Node, t: &PlacedTab) {
    let m = c.m;
    let env = c.env;
    let s = t.scale;
    let mut g = Node::group();
    // 线宽按本引擎的小节线定，换回 tenths
    let bar_w = m.style.stroke.barline / s;
    let string_w = bar_w * 0.6;
    let bottom = (t.lines.saturating_sub(1)) as f64 * TAB_GAP;
    let x1 = t.x1 / s;
    for i in 0..t.lines {
        let y = i as f64 * TAB_GAP;
        g.push(line_item(0.0, y, x1, y, string_w, c.ink));
    }
    g.push(line_item(0.0, 0.0, 0.0, bottom, bar_w, c.ink));
    for &b in &t.bars {
        g.push(line_item(b / s, 0.0, b / s, bottom, bar_w, c.ink));
    }
    let fonts = TabFonts::new(&m.style.font.text.family, SMUFL_SIZE);
    let lw = string_w;
    let cy = |string: f64| (string - 1.0) * TAB_GAP;
    let mut spans: Vec<SpanHead> = vec![];
    for (k, ch) in t.chords.iter().enumerate() {
        let cx = ch.x / s;
        let heads: Vec<TabHead> = ch.notes.iter().map(|(tab, tie_stop)| TabHead { cx, cy: cy(tab.string), tab, tie_stop: *tie_stop }).collect();
        draw_tab_chord(&mut g, &heads, &fonts, lw, env);
        for (tab, tie_stop) in &ch.notes {
            let w = fonts.fret.measure_text(env.mc, &fret_label(tab, *tie_stop));
            spans.push(SpanHead { at: k as f64, voice: ch.voice, string: tab.string, fret: tab.fret, x: cx, w, cy: cy(tab.string), tab });
        }
    }
    js::sort_by(&mut spans, |a, b| a.at - b.at);
    draw_tab_spans(&mut g, &spans, x1, &fonts, lw, env);
    bake_scale(&mut g, s);
    g.m = Matrix33::from_affine([1.0, 0.0, 0.0, 1.0, m.page.margin.left, t.y]);
    root.push(g);
}

/// 和弦名上方的指法图（`place/tab.rs::place_frames` 排定的位置），`baseline` 是声部基线的页坐标
pub fn paint_frames(c: &Ctx, root: &mut Node, frames: &[PlacedFrame], baseline: f64) {
    let m = c.m;
    let s = frame_scale(m);
    let font = Font::new(&m.style.font.text.family, FRAME_FONT_SIZE);
    let lw = m.style.stroke.barline / s * 0.8;
    for f in frames {
        let mut g = Node::group();
        draw_frame(&mut g, &f.frame, 0.0, 0.0, &font, lw, c.env);
        bake_scale(&mut g, s);
        g.m = Matrix33::from_affine([1.0, 0.0, 0.0, 1.0, m.page.margin.left + f.cx, baseline + f.bottom]);
        root.push(g);
    }
}
