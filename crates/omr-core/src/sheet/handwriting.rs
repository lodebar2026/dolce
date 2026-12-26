//! 简谱是不是手写的：看**同一页里同一个数字的字形是否一致**。
//!
//! 印刷谱的同一个数字出自同一套字模，扫描、压缩、拍照只磨掉边缘，叠起来大半重合；
//! 手写的每个都不同，粗细、斜度、起笔都在变，叠起来重合不到一半。
//! 只比本页自己的字形，不拿外面的字模作参照，所以换字体、换字号都不影响。
//!
//! 满拍的小节多不多不作判据：印刷谱认坏了也会不满拍，说明不了是谁写的。

use super::jianpu::RecognizedScore;
use crate::geom::median;
use crate::image::{Binary, Rect};

/// 归一字形的格数（宽、高）。
const GRID: (usize, usize) = (12, 16);
/// 每格每边取几个样点。
const SUB: usize = 3;
/// 一个数字至少出现这么多次才拿来比，再少中位数说明不了问题。
const MIN_SAME: usize = 4;
/// 重合不到一半，就是没有共同的字模。
const SAME_TYPE: f64 = 0.5;

/// 框里的字形缩到同一张小格图上，每格是墨的占比。
fn glyph(b: &Binary, r: &Rect) -> Vec<f64> {
    let (gw, gh) = GRID;
    let at = |k: usize, s: usize, n: usize| (k as f64 + (s as f64 + 0.5) / SUB as f64) / n as f64;
    (0..gw * gh)
        .map(|k| {
            let ink = (0..SUB * SUB)
                .filter(|s| {
                    let (x, y) = (r.x + at(k % gw, s % SUB, gw) * r.w, r.y + at(k / gw, s / SUB, gh) * r.h);
                    b.ink(x as i64, y as i64)
                })
                .count();
            ink as f64 / (SUB * SUB) as f64
        })
        .collect()
}

/// 两个字形重合的墨占两者合起来的墨的几成。
fn overlap(a: &[f64], b: &[f64]) -> f64 {
    let (both, any) = a.iter().zip(b).fold((0.0, 0.0), |(l, h), (x, y)| (l + x.min(*y), h + x.max(*y)));
    if any > 0.0 { both / any } else { 0.0 }
}

/// 全页同一数字两两重合程度的中位数；可比的字形不够就没有。
///
/// 只用 2～7：1 是一竖、0 是一圈，谁写都差不多；拿不准的字也不算。
fn consistency(score: &RecognizedScore, b: &Binary) -> Option<f64> {
    let mut all = vec![];
    for d in 2..=7 {
        let nums = score.rows.iter().flat_map(|r| &r.nums).filter(|n| n.digit == d && n.doubt.is_empty());
        let g: Vec<Vec<f64>> = nums.map(|n| glyph(b, &n.bbox)).collect();
        if g.len() < MIN_SAME {
            continue;
        }
        for i in 0..g.len() {
            all.extend((i + 1..g.len()).map(|j| overlap(&g[i], &g[j])));
        }
    }
    (!all.is_empty()).then(|| median(&all, 1.0))
}

/// 像不像手写谱。`b` 是出 `score` 的那张二值图。
pub fn looks_handwritten(score: &RecognizedScore, b: &Binary) -> bool {
    consistency(score, b).is_some_and(|v| v < SAME_TYPE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::jianpu::{JpNum, StaffRow};

    /// 每个 `(数字, 斜度)` 一个框，框里画一根斜线：同字模的斜度一样，手写的各斜各的。
    fn page(items: &[(u8, f64)]) -> (RecognizedScore, Binary) {
        let (w, h) = (40 * items.len(), 60);
        let mut data = vec![0u8; w * h];
        let nums = items
            .iter()
            .enumerate()
            .map(|(k, &(digit, lean))| {
                let r = Rect::new(k as f64 * 40.0 + 4.0, 10.0, 24.0, 32.0);
                for y in 0..32 {
                    let x = 10.0 + lean * (y as f64 - 16.0);
                    for d in 0..4 {
                        data[(10 + y) * w + (r.x + x) as usize + d] = 1;
                    }
                }
                JpNum { digit, bbox: r, ..Default::default() }
            })
            .collect();
        (RecognizedScore { rows: vec![StaffRow { nums, ..Default::default() }], ..Default::default() }, Binary { w, h, data })
    }

    #[test]
    fn same_type_is_print() {
        let (s, b) = page(&[(5, 0.3), (5, 0.3), (5, 0.3), (5, 0.3), (3, -0.2), (3, -0.2), (3, -0.2), (3, -0.2)]);
        assert!(!looks_handwritten(&s, &b));
    }

    #[test]
    fn varying_shapes_are_handwriting() {
        let leans = [-0.55, -0.2, 0.15, 0.5];
        let (s, b) = page(&leans.map(|l| (5, l)));
        assert!(looks_handwritten(&s, &b));
        // 一竖的 1 不拿来比
        let (s, b) = page(&leans.map(|l| (1, l)));
        assert!(!looks_handwritten(&s, &b));
    }

    /// 同一个数字不到四个，说不准，不判
    #[test]
    fn too_few_to_tell() {
        let (s, b) = page(&[(5, -0.5), (5, 0.0), (5, 0.5)]);
        assert!(!looks_handwritten(&s, &b));
    }
}
