//! 文字：谱行之间的歌词行（切行、分段取条送 rec、对到音上）、页眉（标题、署名、曲号、调号、拍号、速度）。
//!
//! 行按像素的纵向投影切（顺着行带的斜率投影），已归了音符的墨（减时线、低音点）不算字。
//! 字的分类、切音节、对音、页眉分类用 `omr-core::text`（与五线谱路线同一份）。
use crate::frame::{digit_cell, RowFrame};
use crate::notes::RowNotes;
use crate::prep::{Comp, Ink};
use crate::result::{KeySig, RecognizedScore, TextRegion, TimeSig};
use dolce_omr_core::geom::median;
use dolce_omr_core::image::Rect;
use dolce_omr_core::ocr::cache::CachedOcr;
use dolce_omr_core::text::chars::{han_count, is_han};
use dolce_omr_core::text::header::{credits, ends_with_role, CreditType, WordLine};
use dolce_omr_core::text::lyrics::{align, align_phrases, phrase_lens, syllables};
use dolce_omr_core::text::spaces::{box_ink, recover_spaces, spread_all};
use dolce_omr_core::text::strip::{col_spans, place_line, runs as proj_runs};
use dolce_omr_core::text::{chords, words, Ch};
use regex::Regex;
use std::sync::LazyLock;

mod chord_row;
mod header;
mod lyrics;
mod meters;
#[cfg(test)]
mod tests;
pub use chord_row::*;
pub use header::*;
pub use lyrics::*;
pub use meters::*;

/// 页面大小的占用图：已归了音符的墨。
pub struct Claims {
    w: usize,
    mask: Vec<u8>,
}

impl Claims {
    pub fn new(ink: &Ink, rects: impl Iterator<Item = Rect>) -> Claims {
        let (w, h) = (ink.w(), ink.h());
        let mut mask = vec![0u8; w * h];
        for r in rects {
            for y in (r.y.max(0.0) as usize)..(r.bottom().ceil() as usize).min(h) {
                for x in (r.x.max(0.0) as usize)..(r.right().ceil() as usize).min(w) {
                    mask[y * w + x] = 1;
                }
            }
        }
        Claims { w, mask }
    }
    /// 只占这些块自己的墨（外框里别的块不占：弧的外框盖进相邻的和弦字，按框占会把字抹掉半边）。
    pub fn comps<'a>(ink: &Ink, comps: impl Iterator<Item = &'a Comp>) -> Claims {
        let (w, h) = (ink.w(), ink.h());
        let mut mask = vec![0u8; w * h];
        for c in comps {
            let r = &c.rect;
            for y in (r.y.max(0.0) as usize)..(r.bottom().ceil() as usize).min(h) {
                for x in (r.x.max(0.0) as usize)..(r.right().ceil() as usize).min(w) {
                    if ink.owns(c, x as i64, y as i64) {
                        mask[y * w + x] = 1;
                    }
                }
            }
        }
        Claims { w, mask }
    }
    /// 竖着连续不短于 `min_len` 的墨（连谱号、系统线、贯穿几行的小节线）也记成占用：字的竖笔不过一行字高，
    /// 这种竖线在投影里每行都留几个像素，把上下几行歌词连成一截、切不开。竖墨段整页扫一遍存在 `runs` 里，各处按自己的门槛挑。
    pub fn tall_runs(mut self, runs: &VRuns, min_len: f64) -> Claims {
        let min_len = min_len.max(2.0) as usize;
        debug_assert!(min_len >= runs.min);
        for &(x, a, b) in runs.runs.iter().filter(|r| (r.2 - r.1) as usize >= min_len) {
            for y in a..b {
                self.mask[y as usize * self.w + x as usize] = 1;
            }
        }
        self
    }
    fn free(&self, ink: &Ink, x: i64, y: i64) -> bool {
        ink.at(x, y) && self.mask[y as usize * self.w + x as usize] == 0
    }
}

/// 整页竖着连续不短于 `min` 像素的墨段 `(x, 起, 止)`（[`Claims::tall_runs`] 用）。一页扫一遍：原先各行上方带各扫整页，
/// 31 MP 的页一遍识别光这个就九十毫秒，分轮时每轮都跑。
pub struct VRuns {
    min: usize,
    runs: Vec<(u32, u32, u32)>,
}

impl VRuns {
    /// 门槛同 [`Claims::tall_runs`] 的取法（`min_len` 不到 2 按 2）；之后挑的门槛不能比它低。按行扫（逐列扫跨步访问，大图慢）。
    pub fn scan(ink: &Ink, min_len: f64) -> VRuns {
        let (w, h) = (ink.w(), ink.h());
        let min = min_len.max(2.0) as usize;
        let mut start = vec![u32::MAX; w];
        let mut runs = Vec::new();
        for y in 0..=h {
            for (x, st) in start.iter_mut().enumerate() {
                if y < h && ink.at(x as i64, y as i64) {
                    if *st == u32::MAX {
                        *st = y as u32;
                    }
                } else if *st != u32::MAX {
                    if y - *st as usize >= min {
                        runs.push((x as u32, *st, y as u32));
                    }
                    *st = u32::MAX;
                }
            }
        }
        VRuns { min, runs }
    }
}

/// 弧顶粘着上方的字（和弦字母的脚立在弧上、弧尾穿过字）：块的**下包络**（每列最低墨点）按相邻列落差切成平滑段，最长那段
/// ≥1.2 字号宽、墨中位厚 ≤0.15 字号、两端比最高处低 ≥0.15 字号（拱形）就是弧；剩下的墨得从弧顶以上 0.3 字号起笔（字立在弧上）。
/// 回弧的像素（段内每列最低墨点往上一个中位厚；底段整段不过 0.2 字号的列整段归弧）。不是这种块回空。
fn under_glyph_arc(ink: &Ink, k: &Comp, num_h: f64) -> Vec<(i64, i64)> {
    let b = &k.rect;
    if b.w < num_h * 1.5 || b.h <= num_h * 0.8 || b.h > num_h * 2.0 {
        return Vec::new();
    }
    let (bx, by, bw, bh) = (b.x as i64, b.y as i64, b.w as i64, b.h as i64);
    let own = |xx: i64, yy: i64| ink.owns(k, bx + xx, by + yy);
    let mut low = vec![-1i64; bw as usize];
    let mut thick = vec![0i64; bw as usize];
    for xx in 0..bw {
        let mut yy = bh - 1;
        while yy >= 0 && !own(xx, yy) {
            yy -= 1;
        }
        low[xx as usize] = yy;
        let mut t = 0;
        while yy - t >= 0 && own(xx, yy - t) {
            t += 1;
        }
        thick[xx as usize] = t;
    }
    let step = (num_h * 0.06).max(2.0);
    let (mut best, mut x0) = ((0i64, -1i64), -1i64);
    for xx in 0..=bw {
        let ok = xx < bw && low[xx as usize] >= 0 && (x0 < 0 || ((low[xx as usize] - low[xx as usize - 1]).abs() as f64) <= step);
        if ok && x0 < 0 {
            x0 = xx;
        } else if !ok && x0 >= 0 {
            if xx - 1 - x0 > best.1 - best.0 {
                best = (x0, xx - 1);
            }
            x0 = if xx < bw && low[xx as usize] >= 0 { xx } else { -1 };
        }
    }
    let run_w = best.1 - best.0 + 1;
    if run_w <= 0 {
        return Vec::new();
    }
    let in_run = |xx: i64| xx >= best.0 && xx <= best.1;
    let t0 = median(&(best.0..=best.1).map(|xx| thick[xx as usize] as f64).filter(|&t| t > 0.0).collect::<Vec<_>>(), 0.0);
    let top_y = (best.0..=best.1).map(|xx| low[xx as usize]).min().unwrap_or(0);
    let end_y = low[best.0 as usize].min(low[best.1 as usize]);
    if (run_w as f64) < num_h * 1.2 || t0 > num_h * 0.15 || ((end_y - top_y) as f64) < num_h * 0.15 {
        return Vec::new();
    }
    let cap = t0.ceil() as i64 + 1;
    let cap_max = (cap as f64).max(num_h * 0.2);
    let arc_px = |xx: i64, yy: i64| {
        in_run(xx) && yy <= low[xx as usize] && yy > low[xx as usize] - if (thick[xx as usize] as f64) <= cap_max { thick[xx as usize] } else { cap }
    };
    let (mut arc, mut arc_top, mut glyph_top) = (Vec::new(), i64::MAX, i64::MAX);
    let (mut glyph_n, mut glyph_beside) = (0usize, 0usize);
    for yy in 0..bh {
        for xx in 0..bw {
            if !own(xx, yy) {
                continue;
            }
            if arc_px(xx, yy) {
                arc.push((bx + xx, by + yy));
                arc_top = arc_top.min(yy);
            } else {
                glyph_top = glyph_top.min(yy);
                glyph_n += 1;
                if !in_run(xx) {
                    glyph_beside += 1;
                }
            }
        }
    }
    // 字得从弧顶以上起笔（字脚压在弧上，字身在上面）；弧从字的侧边起（「D7」的 7 接着弧头，青年诗歌 48）字身大半在弧段外，比弧顶高就行
    // 整块都在弧段里的就是一道高拱的弧（比上面弧门的字号上限高，青年诗歌 48 跨四拍的长弧）
    if glyph_n == 0 && !arc.is_empty() {
        return arc;
    }
    let beside = glyph_n > 0 && glyph_beside as f64 >= glyph_n as f64 * 0.6;
    if arc.is_empty() || glyph_top == i64::MAX || glyph_top as f64 > arc_top as f64 - if beside { 1.0 } else { num_h * 0.3 } {
        return Vec::new();
    }
    arc
}

/// 一条带 `[ya, yb)` 里的字行（纵向范围）。`slope`：行带斜率，投影时折掉。
/// 一截墨行不矮于 `min_h`、墨够密才算字行；几行挤成一截的在投影的谷里切开。
/// `one`：本页一行字的高（没给就不切挤在一起的行，回的是原始的各截——第一遍估行高用）。
fn cut_lines(ink: &Ink, claims: &Claims, slope: f64, ya: i64, yb: i64, xr: (i64, i64), min_h: f64, one: Option<f64>) -> Vec<(i64, i64)> {
    cut_lines_at(ink, claims, slope, ya, yb, xr, min_h, one, LINE_INK)
}

/// 一行字的墨至少占「行高 × 页宽」的这么多（弧、点凑的一截到不了）。
const LINE_INK: f64 = 0.006;
/// 谱后诗行里独占一行的段号（一个「二」）只有这么点墨。
const LABEL_INK: f64 = 0.0006;

/// 同 [`cut_lines`]，墨的密度门由 `min_ink` 给。
#[allow(clippy::too_many_arguments)]
fn cut_lines_at(ink: &Ink, claims: &Claims, slope: f64, ya: i64, yb: i64, xr: (i64, i64), min_h: f64, one: Option<f64>, min_ink: f64) -> Vec<(i64, i64)> {
    let w = ink.w() as i64;
    let (xa, xb) = (xr.0.max(0), xr.1.min(w));
    if yb <= ya {
        return Vec::new();
    }
    let n = (yb - ya) as usize;
    let mut proj = vec![0u32; n];
    for y in ya.max(0)..yb.min(ink.h() as i64) {
        for x in xa..xb {
            if claims.free(ink, x, y) {
                let yy = y - (slope * (x - w / 2) as f64).round() as i64 - ya;
                if yy >= 0 && (yy as usize) < n {
                    proj[yy as usize] += 1;
                }
            }
        }
    }
    let mut runs = proj_runs(n, |i| proj[i] >= 2);
    // 上下分开的几笔（「二」「三」两三道横）：空当不过六成行字高、合起来不过一行字高的并成一截
    if let Some(one) = one {
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for r in runs {
            match merged.last_mut() {
                Some(m) if ((r.0 - m.1 - 1) as f64) <= one * 0.6 && ((r.1 - m.0 + 1) as f64) <= one * 1.1 && ((m.1 - m.0 + 1) as f64) < one * 0.5 => m.1 = r.1,
                _ => merged.push(r),
            }
        }
        runs = merged;
    }
    let dense = |a: usize, b: usize| proj[a..=b].iter().sum::<u32>() as f64 >= (b - a + 1) as f64 * (xb - xa).max(1) as f64 * min_ink;
    let Some(one) = one else {
        return runs.into_iter().filter(|&(a, b)| (b - a + 1) as f64 >= min_h && dense(a, b)).map(|(a, b)| (ya + a as i64, ya + b as i64)).collect();
    };
    // 高过一行半的截先在深谷处切开：谷底的墨不到本截字身墨（九成分位）的二十分之一（连谱号的钩、贴边的残墨留下的那几个像素）
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    for (a, b) in runs {
        if ((b - a + 1) as f64) < one * 1.5 {
            pieces.push((a, b));
            continue;
        }
        let mut vals: Vec<f64> = proj[a..=b].iter().map(|&v| v as f64).collect();
        vals.sort_by(f64::total_cmp);
        let floor = vals[(vals.len() * 9 / 10).min(vals.len() - 1)] / 20.0;
        let mut from = a;
        let mut i = a;
        while i <= b {
            if proj[i] as f64 > floor {
                i += 1;
                continue;
            }
            let v0 = i;
            while i <= b && proj[i] as f64 <= floor {
                i += 1;
            }
            // 切下的两边都得够半行字高（一个字顶上伸出的一笔、行间的残墨不单成一截）
            if v0 > from && i <= b && (v0 - from) as f64 >= one * 0.5 && (b + 1 - i) as f64 >= one * 0.5 {
                pieces.push((from, v0 - 1));
                from = i;
            }
        }
        pieces.push((from, b));
    }
    let mut out = Vec::new();
    for (a, b) in pieces {
        let hh = (b - a + 1) as f64;
        if std::env::var("OMR_JP_DEBUG").is_ok() {
            eprintln!("  截 y{}-{} 高{hh} 密{}", ya + a as i64, ya + b as i64, dense(a, b));
        }
        if hh < min_h || !dense(a, b) {
            continue;
        }
        let k = (hh / one).round() as usize;
        if hh > one * 1.7 && k >= 2 {
            // 挤在一起的几行：在各等分点附近切，切线尽量不穿过字——穿过的块按切下较小那头的墨计，取最少的，一样少再看投影
            // （本截里小字注记与歌词错开半行并排时，投影没有谷，按投影切会把一排字切成上下两半各读一行）
            let comps: Vec<(f64, f64, f64)> = ink
                .comps()
                .iter()
                .filter(|c| c.rect.right() > xa as f64 && c.rect.x < xb as f64)
                .map(|c| {
                    let off = slope * (c.cx - (w / 2) as f64) + ya as f64;
                    (c.rect.y - off, c.rect.bottom() - off, c.area)
                })
                .filter(|&(t, bt, _)| bt > a as f64 && t < (b + 1) as f64)
                .collect();
            let cost = |y: usize| -> f64 {
                let y = y as f64 + 0.5;
                comps.iter().filter(|&&(t, bt, _)| t < y && bt > y).map(|&(t, bt, ar)| ar * (y - t).min(bt - y) / (bt - t)).sum()
            };
            let mut from = a;
            for j in 1..k {
                let t = a + (b - a) * j / k;
                let r = (one * 0.5) as usize;
                let lo = t.saturating_sub(r).max(from + (one * 0.5) as usize);
                let cut = (lo..=(t + r).min(b)).min_by(|&p, &q| cost(p).total_cmp(&cost(q)).then(proj[p].cmp(&proj[q]))).unwrap_or(t);
                out.push((ya + from as i64, ya + cut as i64));
                from = cut + 1;
            }
            out.push((ya + from as i64, ya + b as i64));
        } else {
            out.push((ya + a as i64, ya + b as i64));
        }
    }
    out
}

/// 读一行：行里的墨按宽空当分段，各段从灰度图取条送 rec，字位折回页内坐标、补词间空格；段与段之间隔一个空格。
fn read_line(ink: &Ink, claims: &Claims, ocr: &CachedOcr, slope: f64, y0: i64, y1: i64, xa: i64, xb: i64, doubts: Option<&mut LineRanks>) -> Vec<Ch> {
    let mut out: Vec<Ch> = Vec::new();
    for seg in read_segs(ink, claims, ocr, slope, y0, y1, xa, xb, doubts, None) {
        if let Some(l) = out.last() {
            let x = l.x1;
            out.push(Ch { ch: ' ', x0: x, x1: x });
        }
        out.extend(seg);
    }
    out
}

/// 歌词字复核的门：OCR 第一名比第二名高不了这么多（logit 差）就算把握不大。
pub const LYRIC_DOUBT_MARGIN: f32 = 0.7;

/// 一行字的逐字候选：把握不大的汉字的中心 x；各汉字的前几名候选（中心 x、候选、得分），参照歌词选字用。
#[derive(Default)]
struct LineRanks {
    doubt_xs: Vec<f64>,
    chars: Vec<(f64, Vec<String>, Vec<f32>)>,
}

/// 参照歌词选字时看 OCR 前几名。
const RANK_K: usize = 10;

/// 同 [`read_line`]，各段分开回。`doubts` 给了：再取逐字前几名（同一条画面，走内容缓存），把握不大的汉字的中心 x 与各汉字的候选记进去。
/// `spill`：给了一行字高，就先剔掉别行的字露进来的列段（[`spills_in`]），剔掉的段数记进去；剔掉处断开分段。
#[allow(clippy::too_many_arguments)]
fn read_segs(ink: &Ink, claims: &Claims, ocr: &CachedOcr, slope: f64, y0: i64, y1: i64, xa: i64, xb: i64, mut doubts: Option<&mut LineRanks>, mut spill: Option<(f64, &mut usize)>) -> Vec<Vec<Ch>> {
    let w = ink.w() as i64;
    let hh = (y1 - y0 + 1) as f64;
    let shift = |x: i64| (slope * (x - w / 2) as f64).round() as i64;
    let col = |x: i64| (y0..=y1).any(|y| claims.free(ink, x, y + shift(x)));
    let spans = col_spans(xa.max(0), xb.min(w), col);
    // 隔着 1.6 行高以上空当的分成两段
    let mut segs: Vec<Vec<(i64, i64)>> = Vec::new();
    let mut cut = false;
    for s in spans {
        if let Some((one, n)) = spill.as_mut() {
            if spills_in(ink, slope, (s.0 as f64, (s.1 + 1) as f64), (y0, y1), *one) {
                **n += 1;
                cut = true;
                continue;
            }
        }
        match segs.last_mut() {
            Some(g) if !cut && (s.0 - g.last().unwrap().1) as f64 <= hh * 1.6 => g.push(s),
            _ => segs.push(vec![s]),
        }
        cut = false;
    }
    let mut out: Vec<Vec<Ch>> = Vec::new();
    for g in segs {
        let (sa, sb) = (g[0].0, g.last().unwrap().1);
        if ((sb - sa + 1) as f64) < hh * 0.25 {
            continue;
        }
        let mid = (sa + sb) / 2;
        let rect = Rect::new(sa as f64, (y0 + shift(mid)) as f64, (sb - sa + 1) as f64, hh);
        let pad = (hh * 0.12).ceil() as i64;
        let mut strip = ink.strip(&rect, pad);
        // 从条顶到条底整列是墨的细竖线：贯穿整条的竖线（没认成小节线的连谱号、谱框竖线；字的笔画到不了上下留白那几行）。抹白，
        // 免得行首段号贴着它印的（新编赞美诗·四声部 2「1恳」）跟竖线读成一团、整个读丢。成片整列黑的（实底的图块）不是线，不动
        // 按二值墨量（灰度图在有的 PDF 页上字周围是暗底）
        let (sx0, sy0) = (rect.x.floor() as i64 - pad, rect.y.floor() as i64 - pad);
        let full: Vec<bool> = (0..strip.w).map(|x| (0..strip.h).all(|y| ink.at(sx0 + x as i64, sy0 + y as i64))).collect();
        let thin = (hh * 0.15).max(2.0) as usize;
        for (a, z) in proj_runs(strip.w, |x| full[x]) {
            if z - a < thin {
                for c in a..=z {
                    for y in 0..strip.h {
                        strip.data[y * strip.w + c] = 255;
                    }
                }
            }
        }
        strip.dump_strip(rect.x, rect.y);
        // 要候选时贪心解码与前几名一次推理出来
        let frame = crate::read::strip_frame(&rect, pad);
        let (got, ranks) = if doubts.is_some() {
            let Ok((g, r)) = crate::read::line_ranked(ink, ocr, &frame, RANK_K, || strip.clone()) else { continue };
            (g, Some(r))
        } else {
            let Ok(g) = crate::read::line(ink, ocr, &frame, || strip.clone()) else { continue };
            (g, None)
        };
        let sw = strip.w as f64;
        let x_left = sa as f64 - pad as f64;
        if let Some(d) = doubts.as_deref_mut() {
            // 排名与贪心解码按同一套分段，逐个对上；对不上（个数不同）就不判
            if let Some(rk) = ranks {
                if rk.len() == got.len() {
                    for (c, r) in got.iter().zip(&rk) {
                        let mut it = c.ch.chars();
                        let (Some(ch), None) = (it.next(), it.next()) else { continue };
                        if !is_han(ch) || r.alts.is_empty() {
                            continue;
                        }
                        let cx = x_left + (c.x0 + c.x1) / 2.0 * sw;
                        let margin = r.scores.first().copied().unwrap_or(1.0) - r.scores.get(1).copied().unwrap_or(0.0);
                        if r.alts[0] != c.ch || margin < LYRIC_DOUBT_MARGIN {
                            d.doubt_xs.push(cx);
                        }
                        d.chars.push((cx, r.alts.clone(), r.scores.clone()));
                    }
                }
            }
        }
        let chars = place_line(got.iter().map(|c| (c.ch.as_str(), c.x0, c.x1)), |r| x_left + r * sw, |c| Some(fold(c)), &g, (sa as f64, (sb + 1) as f64), hh);
        if chars.is_empty() {
            continue;
        }
        if std::env::var("OMR_SPACE_DEBUG").is_ok() {
            eprintln!("段 h{hh} 白{:?} 字{}", g.windows(2).map(|p| p[1].0 - p[0].1 - 1).collect::<Vec<_>>(), chars.iter().map(|c| c.ch).collect::<String>());
        }
        out.push(chars);
    }
    out
}

/// 全角拉丁字母、数字折半角（中文标点不动）。
pub(crate) fn fold(c: char) -> char {
    match c {
        '０'..='９' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        '＃' => '#',
        c => c,
    }
}
