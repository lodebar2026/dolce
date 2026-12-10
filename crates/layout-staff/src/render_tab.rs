//! 六线谱谱表的画法（`render` 在谱表是 TAB 时转到这里）：品位、纯六线谱的节奏、技巧记号。
//! 落笔的共用部分（品位白底、推弦、揉弦、击勾弦弧、滑音、扫弦）在 `dolce_engrave::tab`，简谱引擎的 TAB 行同用。
//!
//! 六线谱上不画符头、加线、附点、临时记号（读入与 `entry_layout` 已跳过），也不画调号、延音线弧（后音的品位加括号代替）。
//! 两者显示（五线谱 + 六线谱）时节奏看五线谱，六线谱不画符干；纯六线谱按声部 `tab_rhythm` 在谱下画符干、符尾、符杠。
//! 跨音的击勾弦与滑音在一行谱里找同声部、同一根弦的下一个音配对（[`draw_tab_spans`]）；这一行找不到（跨行）就画到行尾。

use crate::model::*;
use crate::prims::{add_line, add_smufl, chord_group, translated, TAB_CHORD};
use crate::render::{build_beam_items, f4};
use dolce_engrave::scene::build::Env;
use dolce_engrave::scene::Node;
use dolce_engrave::tab::{above_extent, draw_tab_chord, draw_tab_spans as draw_spans, fret_label, rows_above, SpanHead, TabFonts, TabHead};
use dolce_model::base::js;

/// 纯六线谱节奏的符杠厚与层距
const BEAM_THICK: f64 = 4.0;
const BEAM_STEP: f64 = 7.0;

fn tab_fonts(score: &StaffLayout) -> TabFonts {
    TabFonts::new(score.options.word_font.as_str(), score.options.music_font.size)
}

/// 谱表上方要占几排（0 / 1 / 2）：轮廓（`sys_staff_skyline`）与这里画的同一套
pub fn tab_rows_above(score: &StaffLayout, c: ChordId) -> f64 {
    rows_above(score[c].notes.iter().filter_map(|&n| score.note_tab(n)))
}
/// 谱表上方占的高（cy 口径，负数朝上）
pub fn tab_above_extent(rows: f64) -> f64 {
    above_extent(rows)
}

/// 一个声部小节里落在六线谱 `sub_staff` 上的和弦
pub fn draw_tab_notes(score: &StaffLayout, container: &mut Node, md: PmId, sub_staff: usize, tab: &TabStaff, env: &Env) {
    let eng = &score.options;
    let fs = eng.music_font.size;
    let lw = eng.line_widths.stem;
    let fonts = tab_fonts(score);
    let pm = &score[md];
    for &c in &pm.chords {
        let ch = &score[c];
        if ch.notes.first().map(|&n| score.note_staff(n)) != Some(sub_staff) {
            continue;
        }
        let mut g = chord_group(ch.src.src_id.unwrap_or(ch.src.id));
        g.add_class(TAB_CHORD);
        if ch.rest() {
            if tab.rhythm && !ch.measure_rest {
                let n = ch.notes[0];
                let mut y = score.note_cy(n);
                let code = ch.sym();
                if is_glyph(&code, "restWhole") {
                    y -= 10.0;
                }
                add_smufl(&mut g, &code, score[n].x, y, fs, env);
                container.push(g);
            }
            continue;
        }
        let heads: Vec<TabHead> = ch
            .notes
            .iter()
            .filter(|&&n| score.note_visible(n))
            .filter_map(|&n| score.note_tab(n).map(|t| TabHead { cx: score.note_cx(n), cy: score.note_cy(n), tab: t, tie_stop: score[n].tie_end }))
            .collect();
        let Some(cx) = heads.first().map(|h| h.cx) else { continue };
        draw_tab_chord(&mut g, &heads, &fonts, lw, env);
        if tab.rhythm {
            draw_rhythm_stem(score, &mut g, c, cx, tab, env);
        }
        container.push(g);
    }
    if tab.rhythm {
        for &b in &pm.beams {
            let grp = &score[b];
            if grp.chords.iter().any(|&c| score[c].notes.first().map(|&n| score.note_staff(n)) == Some(sub_staff)) {
                draw_rhythm_beams(score, container, &grp.chords, tab);
            }
        }
    }
}

/// 节奏符干的 x：首个有弦品的音的中心
fn rhythm_x(score: &StaffLayout, c: ChordId) -> Option<f64> {
    score[c].notes.iter().find(|&&n| score.note_tab(n).is_some()).map(|&n| score.note_cx(n))
}

/// 纯六线谱的节奏符干与（没连杠时的）符尾：全音符不画，二分音符只画半截
fn draw_rhythm_stem(score: &StaffLayout, g: &mut Node, c: ChordId, x: f64, tab: &TabStaff, env: &Env) {
    let ch = &score[c];
    let nt = ch.note_type();
    if nt.compare_to(&f4()) >= 0 {
        return;
    }
    let [y0, y1] = StaffLayout::tab_stem_span(tab);
    let half = nt.compare_to(&dolce_model::base::fraction::Fraction::int(2.0)) >= 0;
    let top = if half { (y0 + y1) / 2.0 } else { y0 };
    add_line(g, x, top, x, y1, score.options.line_widths.stem);
    if ch.beams.is_empty() {
        let flag = ch.tail_sym(false);
        if !flag.is_empty() {
            add_smufl(g, &flag, x - score.options.line_widths.stem / 2.0, y1, score.options.music_font.size, env);
        }
    }
}

/// 纯六线谱的符杠：平杠，压在符干下端，层往上叠
fn draw_rhythm_beams(score: &StaffLayout, container: &mut Node, chords: &[ChordId], tab: &TabStaff) {
    let y1 = StaffLayout::tab_stem_span(tab)[1];
    let hook = 6.0;
    for it in build_beam_items(score, chords) {
        let lx = it.start.and_then(|c| rhythm_x(score, c));
        let rx = it.end.and_then(|c| rhythm_x(score, c));
        let (l, r) = match (lx, rx) {
            (Some(l), Some(r)) => (l, r),
            (None, Some(r)) => (r - hook, r),
            (Some(l), None) => (l, l + hook),
            (None, None) => continue,
        };
        let y = y1 - it.level * BEAM_STEP - BEAM_THICK;
        container.push(dolce_engrave::prims::fill_rect(0xff000000u32 as f64, l, y, r - l + score.options.line_widths.stem / 2.0, BEAM_THICK));
    }
}

/// 一行谱里六线谱 `k` 上跨音的技巧（击勾弦、起止配对的滑音，画法见 `dolce_engrave::tab::draw_tab_spans`）。`ypos` 是谱表顶线在系统里的 y
pub fn draw_tab_spans(score: &StaffLayout, container: &mut Node, sys: SysId, k: usize, ypos: f64, env: &Env) {
    let s = &score[sys];
    let ps = s.staves[k].part_staff;
    let lw = score.options.line_widths.stem;
    let fonts = tab_fonts(score);
    let mut notes: Vec<SpanHead> = Vec::new();
    let mut end_x = 0.0;
    for &mif in &s.measures {
        let x0 = score.measure_xpos(mif);
        end_x = x0 + score[mif].width;
        let Some(&md) = score[ps.part].measures.get(score[mif].index) else { continue };
        for &c in &score[md].chords {
            let ch = &score[c];
            if ch.rest() {
                continue;
            }
            for &n in &ch.notes {
                if score.note_staff(n) != ps.sub {
                    continue;
                }
                let Some(t) = score.note_tab(n) else { continue };
                let w = fonts.fret.measure_text(env.mc, &fret_label(t, score[n].tie_end));
                let at = score.chord_tick(c).to_float();
                notes.push(SpanHead { at, voice: ch.src.voice, string: t.string, fret: t.fret, x: x0 + score.note_cx(n), w, cy: score.note_cy(n), tab: t });
            }
        }
    }
    js::sort_by(&mut notes, |a, b| a.at - b.at);
    let mut g = translated(0.0, ypos);
    draw_spans(&mut g, &notes, end_x, &fonts, lw, env);
    if !g.k.is_empty() {
        container.push(g);
    }
}
