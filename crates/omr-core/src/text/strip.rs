//! 取条读字的共用环节（简谱 `omr-jianpu::text` 与五线谱 `omr-staff::text::lines` 同一机制）：
//! 纵向投影切出有墨的各截、行里按有墨的列段分段、一段送 OCR 后把逐字位置折回页内坐标并按段内空白列补词间空格。
//!
//! 只收两路**判据相同**的部分。切行的并截、切深谷、按行距切挤成一截的几行两路各一套，不合：
//! 简谱按像素占用图投影（已归音符的墨不算字），五线谱按墨块标号投影、另有「待定块」（字里的假符头、扁稀块）的账，
//! 两边的门是各拿自己的语料换来的，合成一份要么丢简谱的「切线不穿字」、要么丢五线谱的「有正经字身才并截」。
use super::spaces::{recover_spaces, spread_all};
use super::Ch;

/// `0..n` 里连续满足 `on` 的各段 `(起, 止)`（含两端），自小到大。投影找有墨的截、找有墨的列段都用它。
pub fn runs(n: usize, on: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        if !on(i) {
            i += 1;
            continue;
        }
        let a = i;
        while i < n && on(i) {
            i += 1;
        }
        out.push((a, i - 1));
    }
    out
}

/// `[xa, xb)` 里有墨的列段 `(起, 止)`（含止）；`col(x)`：这一列有没有算数的墨。
pub fn col_spans(xa: i64, xb: i64, col: impl Fn(i64) -> bool) -> Vec<(i64, i64)> {
    if xb <= xa {
        return Vec::new();
    }
    runs((xb - xa) as usize, |i| col(xa + i as i64)).into_iter().map(|(a, z)| (xa + a as i64, xa + z as i64)).collect()
}

/// 一段条读出的字放回页内：OCR 的逐字左右缘（条宽的比例）经 `to_page` 折成页内 x，`map` 折字（`None` 丢掉），
/// 再按 `spans`（这一段有墨的列段，页内坐标，自左而右）之间的空白补词间空格，`h` 是判词界的尺子（墨高或行高）。
/// `spans` 为空时墨的左右缘按 `frame` 算、不补。一个字也没有回空。
pub fn place_line<'a>(got: impl IntoIterator<Item = (&'a str, f64, f64)>, to_page: impl Fn(f64) -> f64, map: impl Fn(char) -> Option<char>, spans: &[(i64, i64)], frame: (f64, f64), h: f64) -> Vec<Ch> {
    let chars = spread_all(got, to_page, map);
    if chars.is_empty() {
        return chars;
    }
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else { return recover_spaces(&chars, &[], h, frame.0, frame.1) };
    let blanks: Vec<(f64, f64)> = spans.windows(2).map(|p| ((p[0].1 + 1) as f64, (p[1].0 - p[0].1 - 1) as f64)).collect();
    recover_spaces(&chars, &blanks, h, first.0 as f64, (last.1 + 1) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_and_spans() {
        let v = [0, 1, 1, 0, 0, 1, 0, 1];
        assert_eq!(runs(v.len(), |i| v[i] > 0), vec![(1, 2), (5, 5), (7, 7)]);
        assert_eq!(col_spans(10, 18, |x| v[(x - 10) as usize] > 0), vec![(11, 12), (15, 15), (17, 17)]);
        assert!(col_spans(5, 5, |_| true).is_empty());
    }

    #[test]
    fn place_empty_and_frame() {
        assert!(place_line([("", 0.0, 1.0)], |r| r * 10.0, Some, &[(0, 9)], (0.0, 10.0), 10.0).is_empty());
        let out = place_line([("ab", 0.0, 1.0)], |r| 100.0 + r * 20.0, Some, &[], (100.0, 120.0), 10.0);
        assert_eq!(out.iter().map(|c| c.ch).collect::<String>(), "ab");
    }
}
