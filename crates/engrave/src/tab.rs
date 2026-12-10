//! 六线谱（TAB）的共用画法：品位数字与演奏技巧记号。五线谱引擎的 TAB 谱表与简谱引擎的 TAB 行都调这里，不各写一份。
//!
//! 坐标：以所在谱表的顶线（第 1 弦）为 y = 0、向下为正，单位与调用方谱表相同（tenths）；`gap` 是弦距。
//! 调用方负责把音放到哪根弦（`(string - 1) * gap`）与横向位置，这里只管落笔。
//!
//! 画法照常见吉他谱版式：
//! - 品位数字落在弦线上，数字后面衬一块白底把弦线断开（不衬就读不清）。
//! - 延音线后音的品位加括号；幽灵音同样加括号；泛音用尖括号；闷音（dead note）画 `x`。
//! - 推弦：从品位右边起一道弧线升到谱表上方，箭头顶上写推几度（`full` = 全音、`½` = 半音）；放弦是从顶上落回来的弧。
//! - 击弦 / 勾弦：两音之间谱表上方一道小弧，弧顶写 `H` / `P`。
//! - 滑音：两音品位之间一道斜线，往高品滑朝上斜。
//! - 揉弦：品位上方一截波浪线（宽揉弦振幅加大）。
//! - 文字类技巧（`P.M.`、`let ring`、`T`、`S`、`P`、`w/bar`）写在谱表上方。
//!
//! 和弦指法图（[`draw_frame`]）：竖线是弦（最右是第 1 弦）、横线是品，图顶从第 1 品起时画粗线当琴枕，否则在第一格左边写起始品位；
//! 按点是实心圆、空弦在图顶上方画空心圆、没列出的弦（不弹）画 `x`；横按画一道粗横条连起起止两根弦。

use crate::prims::{fill_rect, stroke_path, text_item};
use crate::scene::build::Env;
use crate::scene::Node;
use crate::text::Font;
use crate::dot::jp_dot;
use dolce_model::doc::{ChordFrame, SpanType, TabNote, TechKind, Technique};

const BLACK: f64 = 0xff000000u32 as f64;
const WHITE: f64 = 0xffffffffu32 as f64;

/// 数字墨迹的半高约为字号的这个倍数（阿拉伯数字的字身高约 0.7 em）：数字竖向居中在弦线上按它摆基线
const DIGIT_HALF_EM: f64 = 0.35;
/// 白底比数字墨迹左右各宽出的量（tenths）
const KNOCKOUT_PAD: f64 = 1.0;

/// 音的品位标签：闷音 `x`、泛音 `<n>`、幽灵音或延音线后音 `(n)`、其余就是品位数字
pub fn fret_label(t: &TabNote, tie_stop: bool) -> String {
    let fret = dolce_model::base::js::num_to_string(t.fret);
    let has = |k: TechKind| techniques(t).any(|x| x.kind == k);
    if has(TechKind::Dead) {
        "x".into()
    } else if has(TechKind::Harmonic) || has(TechKind::ArtificialHarmonic) {
        format!("<{fret}>")
    } else if has(TechKind::Ghost) || tie_stop {
        format!("({fret})")
    } else {
        fret
    }
}

/// 音上的技巧
pub fn techniques(t: &TabNote) -> impl Iterator<Item = &Technique> {
    t.techniques.iter().flatten()
}

/// 写在谱表上方的文字类技巧
pub fn above_text(kind: &TechKind) -> Option<&'static str> {
    Some(match kind {
        TechKind::PalmMute => "P.M.",
        TechKind::LetRing => "let ring",
        TechKind::Tap => "T",
        TechKind::Slap => "S",
        TechKind::Pop => "P",
        TechKind::Whammy => "w/bar",
        _ => return None,
    })
}

/// 推弦量的写法：`value` 是半音数。2 = `full`，1 = `½`，其余按全音数写（`1½`、`2`）
pub fn bend_label(value: f64) -> String {
    let whole = (value / 2.0).floor();
    let half = value - whole * 2.0;
    if value <= 0.0 {
        return String::new();
    }
    if (value - 2.0).abs() < 1e-9 {
        return "full".into();
    }
    let frac = if (half - 1.0).abs() < 1e-9 {
        "½"
    } else if (half - 0.5).abs() < 1e-9 {
        "¼"
    } else if (half - 1.5).abs() < 1e-9 {
        "¾"
    } else {
        ""
    };
    if whole > 0.0 {
        format!("{}{frac}", dolce_model::base::js::num_to_string(whole))
    } else {
        frac.to_string()
    }
}

/// 一个品位标签：白底 + 数字，`cx` 是标签中心、`cy` 是弦线。返回标签宽
pub fn draw_fret(g: &mut Node, label: &str, cx: f64, cy: f64, font: &Font, env: &Env) -> f64 {
    let w = font.measure_text(env.mc, label);
    let h = font.size * DIGIT_HALF_EM * 2.0;
    g.push(fill_rect(WHITE, cx - w / 2.0 - KNOCKOUT_PAD, cy - h / 2.0, w + 2.0 * KNOCKOUT_PAD, h));
    g.push(text_item(label, font.clone(), BLACK, cx - w / 2.0, cy + font.size * DIGIT_HALF_EM, false, env));
    w
}

/// 居中写一段文字，`y` 是基线
pub fn draw_text_centered(g: &mut Node, s: &str, cx: f64, y: f64, font: &Font, env: &Env) {
    let w = font.measure_text(env.mc, s);
    g.push(text_item(s, font.clone(), BLACK, cx - w / 2.0, y, false, env));
}

/// 实心小箭头，尖在 `(x, y)`，`up` 朝上
fn arrow_head(g: &mut Node, x: f64, y: f64, up: bool, size: f64) {
    let d = if up { size } else { -size };
    let mut n = Node::path();
    let p = n.path_mut();
    p.move_to(x, y);
    p.line_to(x - size * 0.45, y + d);
    p.line_to(x + size * 0.45, y + d);
    p.close();
    p.fill = true;
    p.fill_color = BLACK;
    g.push(n);
}

/// 推弦（`release = false`）或放弦：从 `(x0, cy)` 一道弧升到 `(x0 + dx, top)`，顶上写推弦量；放弦反过来从顶上落到 `cy`
#[allow(clippy::too_many_arguments)]
pub fn draw_bend(g: &mut Node, x0: f64, cy: f64, dx: f64, top: f64, label: &str, release: bool, font: &Font, lw: f64, env: &Env) {
    let mut n = stroke_path(BLACK, lw);
    let p = n.path_mut();
    let x1 = x0 + dx;
    let head = 4.0;
    if release {
        p.move_to(x0, top);
        p.cubic_to(x0 + dx * 0.6, top, x1, top + (cy - top) * 0.4, x1, cy - head);
    } else {
        p.move_to(x0, cy);
        p.cubic_to(x0 + dx * 0.6, cy, x1, cy - (cy - top) * 0.4, x1, top + head);
    }
    g.push(n);
    if release {
        arrow_head(g, x1, cy, false, head);
    } else {
        arrow_head(g, x1, top, true, head);
        if !label.is_empty() {
            draw_text_centered(g, label, x1, top - 2.0, font, env);
        }
    }
}

/// 揉弦：`x0..x1` 一截波浪线，中线在 `y`，`wide` 振幅加倍
pub fn draw_vibrato(g: &mut Node, x0: f64, x1: f64, y: f64, wide: bool, lw: f64) {
    let amp = if wide { 3.0 } else { 1.5 };
    let half = 3.0;
    let mut n = stroke_path(BLACK, lw);
    let p = n.path_mut();
    p.move_to(x0, y);
    let mut x = x0;
    let mut up = true;
    while x + half <= x1 + 1e-9 {
        let cyc = if up { y - amp * 2.0 } else { y + amp * 2.0 };
        p.cubic_to(x + half * 0.3, cyc, x + half * 0.7, cyc, x + half, y);
        x += half;
        up = !up;
    }
    g.push(n);
}

/// 击弦 / 勾弦：`x0..x1` 之间、底在 `y` 的小弧，弧顶写 `letter`
#[allow(clippy::too_many_arguments)]
pub fn draw_hp_arc(g: &mut Node, x0: f64, x1: f64, y: f64, letter: &str, font: &Font, lw: f64, env: &Env) {
    let h = dolce_model::base::js::min(8.0, (x1 - x0) * 0.25) + 2.0;
    let mut n = stroke_path(BLACK, lw);
    let p = n.path_mut();
    p.move_to(x0, y);
    p.cubic_to(x0 + (x1 - x0) * 0.25, y - h, x1 - (x1 - x0) * 0.25, y - h, x1, y);
    g.push(n);
    if !letter.is_empty() {
        draw_text_centered(g, letter, (x0 + x1) / 2.0, y - h * 0.75 - 2.0, font, env);
    }
}

/// 滑音：`(x0, y0)` 到 `(x1, y1)` 一道斜线
pub fn draw_slide(g: &mut Node, x0: f64, y0: f64, x1: f64, y1: f64, lw: f64) {
    let mut n = stroke_path(BLACK, lw);
    let p = n.path_mut();
    p.move_to(x0, y0);
    p.line_to(x1, y1);
    g.push(n);
}

/// 扫弦箭头：`x` 处从 `y0` 到 `y1` 一道竖线，箭头在 `up` 指的那头。
/// 下扫（从低音弦扫到高音弦）在六线谱上是往上（高音弦在上），所以调用方给 `up = true`
pub fn draw_stroke(g: &mut Node, x: f64, y0: f64, y1: f64, up: bool, lw: f64) {
    let head = 4.0;
    let (top, bot) = (dolce_model::base::js::min(y0, y1), dolce_model::base::js::max(y0, y1));
    let mut n = stroke_path(BLACK, lw);
    let p = n.path_mut();
    if up {
        p.move_to(x, bot);
        p.line_to(x, top + head);
    } else {
        p.move_to(x, top);
        p.line_to(x, bot - head);
    }
    g.push(n);
    if up {
        arrow_head(g, x, top, true, head);
    } else {
        arrow_head(g, x, bot, false, head);
    }
}

/// 指法图的弦距、品距（tenths）
pub const FRAME_STRING_GAP: f64 = 7.0;
pub const FRAME_FRET_GAP: f64 = 8.5;
/// 图顶上方空弦 / 不弹记号那一排的高
const FRAME_MARK_ROW: f64 = 6.0;

/// 指法图占的宽高（含图顶上方记号那一排；起始品位写在左边，不算进宽）
pub fn frame_size(f: &ChordFrame) -> (f64, f64) {
    let strings = f.strings.max(2.0);
    ((strings - 1.0) * FRAME_STRING_GAP, frame_frets(f) * FRAME_FRET_GAP + FRAME_MARK_ROW)
}

/// 图上画几格：没写或写少了按按点所在的最高格补够、至少 4 格
fn frame_frets(f: &ChordFrame) -> f64 {
    let first = f.first_fret.unwrap_or(1.0).max(1.0);
    let need = f.notes.iter().map(|n| n.fret - first + 1.0).fold(0.0, f64::max);
    f.frets.max(need).max(4.0)
}

/// 空心圆
fn ring(cx: f64, cy: f64, r: f64, lw: f64) -> Node {
    let mut n = stroke_path(BLACK, lw);
    let p = n.path_mut();
    let k = r * 0.5523;
    p.move_to(cx - r, cy);
    p.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
    p.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
    p.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
    p.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
    p.close();
    n
}

/// 一张和弦指法图，横向中心 `cx`、底（最下一道品线）在 `bottom`；`font` 写起始品位与指法
pub fn draw_frame(g: &mut Node, f: &ChordFrame, cx: f64, bottom: f64, font: &Font, lw: f64, env: &Env) {
    let strings = f.strings.max(2.0);
    let frets = frame_frets(f);
    let first = f.first_fret.unwrap_or(1.0).max(1.0);
    let (w, _) = frame_size(f);
    let x0 = cx - w / 2.0;
    let top = bottom - frets * FRAME_FRET_GAP;
    let sx = |string: f64| x0 + (strings - string) * FRAME_STRING_GAP;
    let mut grid = stroke_path(BLACK, lw * 0.6);
    {
        let p = grid.path_mut();
        for i in 0..strings as usize {
            let x = x0 + i as f64 * FRAME_STRING_GAP;
            p.move_to(x, top);
            p.line_to(x, bottom);
        }
        for i in 0..=frets as usize {
            let y = top + i as f64 * FRAME_FRET_GAP;
            p.move_to(x0, y);
            p.line_to(x0 + w, y);
        }
    }
    g.push(grid);
    if first <= 1.0 {
        g.push(fill_rect(BLACK, x0 - lw * 0.3, top - 2.0, w + lw * 0.6, 2.0));
    } else {
        let label = dolce_model::base::js::num_to_string(first);
        let lw_ = font.measure_text(env.mc, &label);
        g.push(text_item(&label, font.clone(), BLACK, x0 - lw_ - 2.0, top + FRAME_FRET_GAP * 0.5 + font.size * DIGIT_HALF_EM, false, env));
    }
    let mark_y = top - FRAME_MARK_ROW / 2.0 - 1.0;
    let r = FRAME_STRING_GAP * 0.3;
    for s in 1..=strings as usize {
        let s = s as f64;
        let x = sx(s);
        let on: Vec<_> = f.notes.iter().filter(|n| n.string == s).collect();
        if on.is_empty() {
            let mut n = stroke_path(BLACK, lw * 0.6);
            let p = n.path_mut();
            p.move_to(x - r, mark_y - r);
            p.line_to(x + r, mark_y + r);
            p.move_to(x + r, mark_y - r);
            p.line_to(x - r, mark_y + r);
            g.push(n);
            continue;
        }
        for n in on {
            if n.fret <= 0.0 {
                g.push(ring(x, mark_y, r, lw * 0.6));
            } else {
                let y = top + (n.fret - first + 0.5) * FRAME_FRET_GAP;
                g.push(jp_dot(x, y, FRAME_STRING_GAP * 0.38, BLACK));
            }
        }
    }
    // 横按：同一品上记了 start 与 stop 的两根弦之间一道粗条
    for a in f.notes.iter().filter(|n| n.barre == Some(SpanType::Start)) {
        if let Some(b) = f.notes.iter().find(|n| n.barre == Some(SpanType::Stop) && n.fret == a.fret) {
            let y = top + (a.fret - first + 0.5) * FRAME_FRET_GAP;
            let (l, r_) = (sx(a.string.max(b.string)), sx(a.string.min(b.string)));
            g.push(fill_rect(BLACK, l, y - FRAME_STRING_GAP * 0.3, r_ - l, FRAME_STRING_GAP * 0.6));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(fret: f64, k: &[TechKind]) -> TabNote {
        TabNote { string: 1.0, fret, explicit: None, techniques: Some(k.iter().cloned().map(Technique::of).collect()) }
    }

    #[test]
    fn labels() {
        assert_eq!(fret_label(&tab(5.0, &[]), false), "5");
        assert_eq!(fret_label(&tab(5.0, &[]), true), "(5)");
        assert_eq!(fret_label(&tab(12.0, &[TechKind::Harmonic]), false), "<12>");
        assert_eq!(fret_label(&tab(3.0, &[TechKind::Dead]), false), "x");
        assert_eq!(fret_label(&tab(3.0, &[TechKind::Ghost]), false), "(3)");
        assert_eq!(bend_label(2.0), "full");
        assert_eq!(bend_label(1.0), "½");
        assert_eq!(bend_label(3.0), "1½");
        assert_eq!(bend_label(4.0), "2");
    }
}
