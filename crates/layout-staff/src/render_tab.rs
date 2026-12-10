//! 六线谱谱表的画法（`render` 在谱表是 TAB 时转到这里）：品位、纯六线谱的节奏、技巧记号。
//! 落笔的共用部分（品位白底、推弦、揉弦、击勾弦弧、滑音、扫弦）在 `dolce_engrave::tab`，简谱引擎的 TAB 行同用。
//!
//! 六线谱上不画符头、加线、附点、临时记号（读入与 `entry_layout` 已跳过），也不画调号、延音线弧（后音的品位加括号代替）。
//! 两者显示（五线谱 + 六线谱）时节奏看五线谱，六线谱不画符干；纯六线谱按声部 `tab_rhythm` 在谱下画符干、符尾、符杠。
//! 跨音的击勾弦与滑音在一行谱里找同声部、同一根弦的下一个音配对（[`draw_tab_spans`]）；这一行找不到（跨行）就画到行尾。

use crate::model::*;
use crate::prims::{add_line, add_smufl, chord_group, translated};
use crate::render::{build_beam_items, f4};
use dolce_engrave::scene::build::Env;
use dolce_engrave::scene::Node;
use dolce_engrave::tab::{
    above_text, bend_label, draw_bend, draw_fret, draw_hp_arc, draw_slide, draw_stroke, draw_text_centered, draw_vibrato, fret_label, techniques,
};
use dolce_engrave::text::Font;
use dolce_model::base::js;
use dolce_model::doc::{SlideKind, SpanType, TechKind};

/// 品位数字字号（tenths）：数字身高约为弦距的三分之二
const FRET_SIZE: f64 = 14.0;
/// 技巧文字字号
const LABEL_SIZE: f64 = 11.0;
/// 谱表上方第一排（推弦量、揉弦、击勾弦字母）的底，离顶线的距离
const ROW0: f64 = 4.0;
/// 谱表上方第二排（文字类技巧）比第一排再高出的量
const ROW_STEP: f64 = 11.0;
/// 推弦箭头横向伸出的量
const BEND_DX: f64 = 8.0;
/// 纯六线谱节奏的符杠厚与层距
const BEAM_THICK: f64 = 4.0;
const BEAM_STEP: f64 = 7.0;

pub fn fret_font(score: &StaffLayout) -> Font {
    Font::new(score.options.word_font.as_str(), FRET_SIZE)
}
fn label_font(score: &StaffLayout) -> Font {
    Font { italic: true, ..Font::new(score.options.word_font.as_str(), LABEL_SIZE) }
}

/// 谱表上方要占几排（0 / 1 / 2）：轮廓（`sys_staff_skyline`）与这里画的同一套
pub fn tab_rows_above(score: &StaffLayout, c: ChordId) -> f64 {
    let mut rows: f64 = 0.0;
    for &n in &score[c].notes {
        let Some(t) = score.note_tab(n) else { continue };
        for x in techniques(t) {
            if above_text(&x.kind).is_some() {
                rows = rows.max(2.0);
            } else if matches!(x.kind, TechKind::Bend | TechKind::Vibrato | TechKind::WideVibrato | TechKind::HammerOn | TechKind::PullOff) {
                rows = rows.max(1.0);
            }
        }
    }
    rows
}
/// 谱表上方占的高（cy 口径，负数朝上）
pub fn tab_above_extent(rows: f64) -> f64 {
    if rows <= 0.0 {
        0.0
    } else {
        -(ROW0 + rows * ROW_STEP)
    }
}

/// 一个声部小节里落在六线谱 `sub_staff` 上的和弦
pub fn draw_tab_notes(score: &StaffLayout, container: &mut Node, md: PmId, sub_staff: usize, tab: &TabStaff, env: &Env) {
    let eng = &score.options;
    let fs = eng.music_font.size;
    let lw = eng.line_widths.stem;
    let ffont = fret_font(score);
    let lfont = label_font(score);
    let pm = &score[md];
    for &c in &pm.chords {
        let ch = &score[c];
        if ch.notes.first().map(|&n| score.note_staff(n)) != Some(sub_staff) {
            continue;
        }
        let mut g = chord_group(ch.src.src_id.unwrap_or(ch.src.id));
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
        let mut cxs: Vec<f64> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();
        let mut text_row: Vec<&'static str> = Vec::new();
        let mut stroke: Option<bool> = None;
        for &n in &ch.notes {
            let Some(t) = score.note_tab(n) else { continue };
            if !score.note_visible(n) {
                continue;
            }
            let cx = score.note_cx(n);
            let cy = score.note_cy(n);
            let w = draw_fret(&mut g, &fret_label(t, score[n].tie_end), cx, cy, &ffont, env);
            cxs.push(cx);
            ys.push(cy);
            let right = cx + w / 2.0 + 1.0;
            for x in techniques(t) {
                if let Some(s) = above_text(&x.kind) {
                    if !text_row.contains(&s) {
                        text_row.push(s);
                    }
                    continue;
                }
                match x.kind {
                    TechKind::Bend => {
                        let label = if x.pre == Some(true) { String::new() } else { bend_label(x.value.unwrap_or(2.0)) };
                        draw_bend(&mut g, right, cy, BEND_DX, -ROW0 - 2.0, &label, x.release == Some(true), &lfont, lw, env);
                    }
                    TechKind::Vibrato | TechKind::WideVibrato => {
                        draw_vibrato(&mut g, cx - 4.0, cx + 14.0, -ROW0 - 3.0, x.kind == TechKind::WideVibrato, lw);
                    }
                    TechKind::Slide => match x.slide {
                        Some(SlideKind::InFromBelow) => draw_slide(&mut g, cx - w / 2.0 - 9.0, cy + 4.0, cx - w / 2.0 - 2.0, cy - 1.0, lw),
                        Some(SlideKind::InFromAbove) => draw_slide(&mut g, cx - w / 2.0 - 9.0, cy - 4.0, cx - w / 2.0 - 2.0, cy + 1.0, lw),
                        Some(SlideKind::OutDown) => draw_slide(&mut g, right + 1.0, cy - 1.0, right + 8.0, cy + 4.0, lw),
                        Some(SlideKind::OutUp) => draw_slide(&mut g, right + 1.0, cy + 1.0, right + 8.0, cy - 4.0, lw),
                        _ => {}
                    },
                    TechKind::StrokeDown => stroke = Some(true),
                    TechKind::StrokeUp => stroke = Some(false),
                    TechKind::TremoloPicking => {
                        add_smufl(&mut g, &gs("tremolo3"), cx - 4.0, -ROW0 - 4.0, fs, env);
                    }
                    _ => {}
                }
            }
        }
        if cxs.is_empty() {
            continue;
        }
        let cx = cxs[0];
        if !text_row.is_empty() {
            draw_text_centered(&mut g, &text_row.join(" "), cx, -ROW0 - ROW_STEP, &lfont, env);
        }
        if let Some(up) = stroke {
            let x = js_min_of(cxs.iter().copied()) - 9.0;
            draw_stroke(&mut g, x, js_min_of(ys.iter().copied()) - 5.0, js_max_of(ys.iter().copied()) + 5.0, up, lw);
        }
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

/// 一个音在行里的位置（跨音技巧配对用）
#[derive(Clone)]
struct SpanNote<'a> {
    tick: dolce_model::base::fraction::Fraction,
    voice: f64,
    string: f64,
    fret: f64,
    x: f64,
    w: f64,
    cy: f64,
    tech: &'a dolce_model::doc::TabNote,
}

/// 一行谱里六线谱 `k` 上跨音的技巧：击弦 / 勾弦的弧与字母、起止配对的滑音线。`ypos` 是谱表顶线在系统里的 y
pub fn draw_tab_spans(score: &StaffLayout, container: &mut Node, sys: SysId, k: usize, ypos: f64, env: &Env) {
    let s = &score[sys];
    let ps = s.staves[k].part_staff;
    let lw = score.options.line_widths.stem;
    let ffont = fret_font(score);
    let lfont = label_font(score);
    let mut notes: Vec<SpanNote> = Vec::new();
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
                let w = ffont.measure_text(env.mc, &fret_label(t, score[n].tie_end));
                notes.push(SpanNote { tick: score.chord_tick(c), voice: ch.src.voice, string: t.string, fret: t.fret, x: x0 + score.note_cx(n), w, cy: score.note_cy(n), tech: t });
            }
        }
    }
    js::sort_by(&mut notes, |a, b| a.tick.compare_to(&b.tick) as f64);
    let mut g = translated(0.0, ypos);
    for (i, a) in notes.iter().enumerate() {
        for x in techniques(a.tech) {
            let hp = matches!(x.kind, TechKind::HammerOn | TechKind::PullOff);
            let paired_slide = x.kind == TechKind::Slide && matches!(x.slide, None | Some(SlideKind::Shift) | Some(SlideKind::Legato));
            if !(hp || paired_slide) || x.span == Some(SpanType::Stop) {
                continue;
            }
            // 配同声部紧接的那个和弦：同一根弦上有音取它，没有取那个和弦的第一个音（谱上弦号记错时弧也不跨出去）
            let after = notes[i + 1..].iter().filter(|b| b.voice == a.voice && b.tick.compare_to(&a.tick) > 0);
            let next_tick = after.clone().map(|b| b.tick).next();
            let next = next_tick.and_then(|t| {
                let mut same = after.filter(|b| b.tick.compare_to(&t) == 0);
                let first = same.clone().next();
                same.find(|b| b.string == a.string).or(first)
            });
            let (x1, cy1, f1) = match next {
                Some(b) => (b.x - b.w / 2.0 - 1.0, b.cy, b.fret),
                None => (end_x - 2.0, a.cy, a.fret),
            };
            let x0 = a.x + a.w / 2.0 + 1.0;
            if hp {
                let letter = x.text.clone().unwrap_or_else(|| if x.kind == TechKind::HammerOn { "H".into() } else { "P".into() });
                let top = js::min(a.cy, cy1) - FRET_SIZE * 0.4;
                draw_hp_arc(&mut g, a.x, next.map_or(x1, |b| b.x), js::min(top, -ROW0 + 2.0), &letter, &lfont, lw, env);
            } else {
                // 往高品滑：线从左下到右上
                let d = if f1 > a.fret { 3.0 } else if f1 < a.fret { -3.0 } else { 0.0 };
                draw_slide(&mut g, x0, a.cy + d, x1, cy1 - d, lw);
            }
        }
    }
    if !g.k.is_empty() {
        container.push(g);
    }
}
