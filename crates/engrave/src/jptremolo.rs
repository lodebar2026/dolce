//! 简谱的震音号（GB/T 46845—2025 7.8.2）：同音高的是左低右高的几道并列短线，记在音符右下角；
//! 不同音高的（双音震音）画在两个音之间。

/// 一道斜线：下端中点 (x0, y0)、上端中点 (x1, y1)，两端水平截平、水平厚 `thick`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JpTremoloStroke {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub thick: f64,
}

/// 相对锚点（数字墨迹右缘 / 最后一个附点右缘；y 为数字墨迹中心）的几道斜线与伸出的宽。
pub fn jp_tremolo_strokes(n: usize, h: f64) -> (Vec<JpTremoloStroke>, f64) {
    let thick = h * 0.1;
    let lead = h * 0.45 + thick / 2.0;
    let dx = h * 0.58;
    let rise = h * 0.72;
    let step_x = h * 0.29;
    let step_y = h * 0.23;
    let top = -h / 2.0;
    let mut strokes = Vec::with_capacity(n);
    for i in 0..n {
        let i = i as f64;
        let x0 = lead + i * step_x;
        let y1 = top + i * step_y;
        strokes.push(JpTremoloStroke { x0, y0: y1 + rise, x1: x0 + dx, y1, thick });
    }
    let width = if n > 0 { lead + (n as f64 - 1.0) * step_x + dx + thick / 2.0 } else { 0.0 };
    (strokes, width)
}

/// 记号名 → 震音几道（`trem1`–`trem4`），不是震音为 0。
pub fn jp_tremolo_count(names: &[&str]) -> usize {
    for n in names {
        if let Some(d) = n.strip_prefix("trem") {
            if let Ok(k @ 1..=4) = d.parse::<usize>() {
                if d.len() == 1 {
                    return k;
                }
            }
        }
    }
    0
}

/// 双音震音的记号名（记在后一个音上）→ 几道（`trempair1`–`trempair4`），不是为 0。
pub fn jp_tremolo_pair_count(names: &[&str]) -> usize {
    names.iter().find_map(|n| n.strip_prefix("trempair")?.parse::<usize>().ok()).map_or(0, |k| k.min(4))
}

/// 双音震音（GB/T 46845—2025 7.8.2.2）：两个音之间左低右高的几道斜线，粗细同减时线。`x0`–`x1` 是两边墨迹之间的空当，
/// `cy` 是数字（和音取整摞）的竖向中心，`h` 数字墨迹高。空当宽的只占中间一段，不拉成贯穿的长线。
pub fn jp_tremolo_pair_strokes(n: usize, x0: f64, x1: f64, cy: f64, h: f64, thick: f64) -> Vec<JpTremoloStroke> {
    let pad = h * JP_TREMOLO_PAIR_PAD;
    let (l, r) = (x0 + pad, x1 - pad);
    if n == 0 || r <= l {
        return vec![];
    }
    let half = ((r - l) / 2.0).min(h * 1.1);
    let mid = (l + r) / 2.0;
    let rise = h * 0.6;
    let step = (thick * 2.2).max(h * 0.24);
    (0..n)
        .map(|i| {
            let y = cy + (i as f64 - (n as f64 - 1.0) / 2.0) * step;
            JpTremoloStroke { x0: mid - half, y0: y + rise / 2.0, x1: mid + half, y1: y - rise / 2.0, thick }
        })
        .collect()
}

/// 双音震音斜线两头离墨迹的空（数字墨迹高的倍数）
const JP_TREMOLO_PAIR_PAD: f64 = 0.2;
/// 后一个音左边要给斜线让出的宽（同上，含两头的空）
pub const JP_TREMOLO_PAIR_WIDTH: f64 = 1.4;
