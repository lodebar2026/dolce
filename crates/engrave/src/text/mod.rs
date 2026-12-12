//! 排版量字层：缓存与和后端无关的规则、`Font` 的量法、浏览器口径层。
//!
//! 分三层，各自可换：
//! - [`TextMeasurer`]：后端——「这串字在这个字体下多宽、墨在哪」，不缓存。实现有
//!   [`BrowserCompat`]（套在系统文字引擎上，把结果折成浏览器的口径；桌面 / CLI 用 `native` 模块（`native` 特性）的 CoreText / DirectWrite / Linux 的 fontdb + rustybuzz）；
//!   网页版经 dolce-wasm 回调浏览器量字（`crates/wasm` 的 `JsBackend`）；录下的后端调用见 [`MeasureRecord`]（`dolce-dev measure-check` 拿它对原生）；
//! - [`MeasureCtx`]：一次排版贯穿两引擎的量字上下文——按键缓存、`chws` 探测、挤压后的逐字笔位；
//! - [`Font`]：族串 + 字号 + 粗斜，量法都经 `MeasureCtx`。
//!
//! 坐标口径：基线 y = 0、向下为正，单位 px（= 字号的单位）。

use std::cell::RefCell;
use std::collections::HashMap;

use dolce_model::base::geom::Rect;
use serde::{Deserialize, Serialize};

pub mod cjkpunct;
mod compat;
#[cfg(feature = "fontfile")]
pub mod fontfile;
#[cfg(feature = "native")]
pub mod native;
pub mod own;
mod record;
pub mod syllable;

pub use cjkpunct::CompressMode;
pub use compat::{browser_path_bounds, css_families, han_kern_shifts, BrowserCompat, Engine, Measured, Platform, RawFontMetrics, SystemText};
pub use record::MeasureRecord;

use cjkpunct::{code_points, compress_run, pair_trim_px, trim_left, SlackLR};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    #[default]
    Normal,
    Bold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontStyle {
    #[default]
    Normal,
    Italic,
}

impl Weight {
    pub fn as_str(self) -> &'static str {
        match self {
            Weight::Normal => "normal",
            Weight::Bold => "bold",
        }
    }
}
impl FontStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            FontStyle::Normal => "normal",
            FontStyle::Italic => "italic",
        }
    }
}

/// 一串字的 advance 与墨迹盒（相对落笔点，基线 y = 0）。
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct TextMetrics {
    pub width: f64,
    pub bbox: Rect,
}

/// 逐码点落笔点与总宽。
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Positions {
    pub xs: Vec<f64>,
    pub width: f64,
}

/// 字体全局 ascent（负，基线以上）/ descent（正）。
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct FontMetrics {
    pub ascent: f64,
    pub descent: f64,
}

/// 量字后端（`MeasureBackend`）。`features` 为空 = 不开特性。
pub trait TextMeasurer {
    fn glyph(&self, text: &str, family: &str, size: f64, weight: Weight, features: &[String], style: FontStyle) -> TextMetrics;
    fn positions(&self, text: &str, family: &str, size: f64, weight: Weight, features: &[String]) -> Positions;
    fn font_metrics(&self, family: &str, size: f64, weight: Weight, style: FontStyle) -> FontMetrics;
    fn path_bounds(&self, d: &str) -> Rect;
    /// 宿主画 SVG 文字时做不做字偶距（WebKit 不做）。Rust 自量的字体（[`own`]）按它定量不量字偶距。
    fn svg_kerning(&self) -> bool {
        true
    }
}

/// JS `\s`（码点级）。
fn is_js_space(c: char) -> bool {
    dolce_model::base::js::is_space(c)
}

/// SVG `<text>` 的空白折叠（`svgCollapsedText`）：ASCII 空格、制表、换行连成一段折成一个空格，去掉串首串尾那一个；
/// 整串都是空白（JS `\s`，含不换行空格、全角空格）的不折。
pub fn svg_collapsed_text(text: &str) -> String {
    if !text.is_empty() && text.chars().all(is_js_space) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut in_ws = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            if !in_ws {
                out.push(' ');
                in_ws = true;
            }
        } else {
            out.push(c);
            in_ws = false;
        }
    }
    let s = out.strip_prefix(' ').unwrap_or(&out);
    let s = s.strip_suffix(' ').unwrap_or(s);
    s.to_string()
}

/// 横排标点挤压（上下文）。
pub const CHWS: &str = "chws";
/// 无条件半角标点。
pub const HALT: &str = "halt";
/// 伪特性「不做字距调整」：WebKit 的 SVG 文字不 kern（`BrowserCompat` 在 WebKit 口径下给每次量字带上），
/// 系统后端见到它就去掉、改关字距（CoreText `kCTKernAttributeName = 0`）。不是 OpenType 特性，不进 `font-feature-settings`。
pub const NO_KERN: &str = "-kern";

/// 拆出 [`NO_KERN`]：(要不要关字距, 余下的真特性)。
pub fn split_no_kern(features: &[String]) -> (bool, Vec<String>) {
    let off = features.iter().any(|f| f == NO_KERN);
    (off, features.iter().filter(|f| *f != NO_KERN).cloned().collect())
}

/// 挤压档 → OpenType 特性。
pub fn features_for(mode: CompressMode) -> Vec<String> {
    match mode {
        CompressMode::Halfwidth => vec![HALT.into()],
        CompressMode::Clreq => vec![CHWS.into()],
        CompressMode::None => vec![],
    }
}

/// CSS `font-feature-settings` 写法（也当缓存键）。
pub fn feature_settings(features: &[String]) -> String {
    features.iter().map(|f| format!("\"{f}\" 1")).collect::<Vec<_>>().join(", ")
}

fn size_key(size: f64) -> String {
    dolce_model::base::js::num_to_string(size)
}

/// 单张缓存表的条数上限：长时间开着的编辑器（网页 wasm 宿主、桌面排版线程）一直往里添，到这么多就整表清掉重来。
/// 量字结果只取决于键，清掉只多量几次、不改输出；条数按「一本几百页的歌本量一遍也碰不到」取。
const CACHE_CAP: usize = 1 << 18;

/// 满了先清再插（见 [`CACHE_CAP`]）。
fn cache_put<V>(map: &RefCell<HashMap<String, V>>, key: String, v: V) {
    let mut m = map.borrow_mut();
    if m.len() >= CACHE_CAP {
        m.clear();
    }
    m.insert(key, v);
}

/// 一次排版的量字上下文：后端 + 按键缓存。
pub struct MeasureCtx<'a> {
    backend: &'a dyn TextMeasurer,
    text_cache: RefCell<HashMap<String, TextMetrics>>,
    path_cache: RefCell<HashMap<String, Rect>>,
    metrics_cache: RefCell<HashMap<String, FontMetrics>>,
    feature_cache: RefCell<HashMap<String, bool>>,
}

impl<'a> MeasureCtx<'a> {
    pub fn new(backend: &'a dyn TextMeasurer) -> Self {
        MeasureCtx {
            backend,
            text_cache: RefCell::default(),
            path_cache: RefCell::default(),
            metrics_cache: RefCell::default(),
            feature_cache: RefCell::default(),
        }
    }

    pub fn backend(&self) -> &dyn TextMeasurer {
        self.backend
    }

    /// 字体变了以后，之前量的数作废。
    pub fn clear(&self) {
        self.text_cache.borrow_mut().clear();
        self.path_cache.borrow_mut().clear();
        self.metrics_cache.borrow_mut().clear();
        self.feature_cache.borrow_mut().clear();
    }

    /// `measureGlyphText`（features 进键：开不开 `chws` 宽度不同）。
    pub fn glyph_text(&self, text: &str, family: &str, size: f64, weight: Weight, features: &[String], style: FontStyle) -> TextMetrics {
        let key = format!(
            "{family}\x01{}\x01{}\x01{}\x01{}\x01{text}",
            weight.as_str(),
            style.as_str(),
            size_key(size),
            feature_settings(features)
        );
        if let Some(m) = self.text_cache.borrow().get(&key) {
            return *m;
        }
        let m = match self.own(family, weight, style, features) {
            Some((face, kern)) => face.metrics(text, size, kern),
            None => None,
        };
        let m = m.unwrap_or_else(|| self.backend.glyph(text, family, size, weight, features, style));
        cache_put(&self.text_cache, key, m);
        m
    }

    /// 这个字体由 Rust 自量（[`own`]）时给出字体与量不量字偶距；粗斜体、带了 `-kern` 以外的特性的交宿主。
    fn own(&self, family: &str, weight: Weight, style: FontStyle, features: &[String]) -> Option<(&'static own::OwnFace, bool)> {
        let face = own::own_face(family)?;
        if weight != Weight::Normal || style != FontStyle::Normal {
            return None;
        }
        let (no_kern, rest) = split_no_kern(features);
        if !rest.is_empty() {
            return None;
        }
        Some((face, !no_kern && self.backend.svg_kerning()))
    }

    /// `pathTightBounds`。
    pub fn path_tight_bounds(&self, d: &str) -> Rect {
        if let Some(r) = self.path_cache.borrow().get(d) {
            return *r;
        }
        let r = self.backend.path_bounds(d);
        cache_put(&self.path_cache, d.to_string(), r);
        r
    }

    /// `measureFontMetrics`。
    pub fn font_metrics(&self, family: &str, size: f64, weight: Weight, style: FontStyle) -> FontMetrics {
        let key = format!("{family}\x01{}\x01{}\x01{}", weight.as_str(), style.as_str(), size_key(size));
        if let Some(m) = self.metrics_cache.borrow().get(&key) {
            return *m;
        }
        let m = match self.own(family, weight, style, &[]) {
            Some((face, _)) => face.font_metrics(size),
            None => self.backend.font_metrics(family, size, weight, style),
        };
        cache_put(&self.metrics_cache, key, m);
        m
    }

    /// `slackOf`：一个字两侧的实际留白（advance 减墨迹）。
    pub fn slack(&self, ch: &str, family: &str, size: f64, weight: Weight) -> SlackLR {
        let m = self.glyph_text(ch, family, size, weight, &[], FontStyle::Normal);
        SlackLR { left: m.bbox.left, right: m.width - m.bbox.right }
    }

    /// `hasFontFeature`：开 / 关同一样本串比 advance。缓存键只有族与特性（不含字号）。
    pub fn has_font_feature(&self, family: &str, feature: &str, size: f64) -> bool {
        self.has_font_feature_sample(family, feature, size, "：“")
    }

    pub fn has_font_feature_sample(&self, family: &str, feature: &str, size: f64, sample: &str) -> bool {
        let key = format!("{family}\x01{feature}");
        if let Some(&v) = self.feature_cache.borrow().get(&key) {
            return v;
        }
        let on = self.glyph_text(sample, family, size, Weight::Normal, &[feature.to_string()], FontStyle::Normal).width;
        let off = self.glyph_text(sample, family, size, Weight::Normal, &[], FontStyle::Normal).width;
        let res = (on - off).abs() > 0.01;
        cache_put(&self.feature_cache, key, res);
        res
    }

    /// `measureGlyphRun`：挤压后的逐码点笔位与总宽。
    pub fn glyph_run(&self, text: &str, family: &str, size: f64, weight: Weight, mode: CompressMode) -> Positions {
        let chars = code_points(text);
        if chars.is_empty() {
            return Positions::default();
        }
        let features = features_for(mode);
        let use_feature = !features.is_empty() && features.iter().any(|f| self.has_font_feature(family, f, size));
        if !use_feature {
            let adv = |ch: &str| self.glyph_text(ch, family, size, weight, &[], FontStyle::Normal).width;
            let slack = |ch: &str| self.slack(ch, family, size, weight);
            let (xs, width) = compress_run(&chars, &adv, size, mode, Some(&slack));
            return Positions { xs, width };
        }
        let own = self.own(family, weight, FontStyle::Normal, &features).and_then(|(f, k)| f.positions(text, size, k));
        let Positions { mut xs, width } = own.unwrap_or_else(|| self.backend.positions(text, family, size, weight, &features));
        // 起始类标点把笔位往左挪回压掉的那截（绘制端画的是全宽字形）
        for (i, ch) in chars.iter().enumerate() {
            if trim_left(ch) <= 0.0 {
                continue;
            }
            let next = if i + 1 < chars.len() { xs[i + 1] } else { width };
            let feat_adv = next - xs[i];
            let full_adv = self.glyph_text(ch, family, size, weight, &[], FontStyle::Normal).width;
            if full_adv - feat_adv > 0.5 {
                xs[i] -= full_adv - feat_adv;
            }
        }
        Positions { xs, width }
    }

    /// `punctTrim`：相邻两字之间该压掉多少 px——标点挤压的唯一出口。
    pub fn punct_trim(&self, prev: &str, next: &str, family: &str, size: f64, weight: Weight, mode: CompressMode) -> f64 {
        if prev.is_empty() || next.is_empty() || mode == CompressMode::None {
            return 0.0;
        }
        let features = features_for(mode);
        if features.iter().any(|f| self.has_font_feature(family, f, size)) {
            let w = |s: &str| self.glyph_text(s, family, size, weight, &features, FontStyle::Normal).width;
            let joined = format!("{prev}{next}");
            return dolce_model::base::js::max(0.0, w(prev) + w(next) - w(&joined));
        }
        let slack = |ch: &str| self.slack(ch, family, size, weight);
        pair_trim_px(mode, prev, next, size, Some(&slack))
    }
}

/// 字体：CSS 族串 + 字号（+ 粗 / 斜）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Font {
    pub family: String,
    pub size: f64,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
}

impl Font {
    pub fn new(family: impl Into<String>, size: f64) -> Font {
        Font { family: family.into(), size, bold: false, italic: false }
    }
    pub fn weight(&self) -> Weight {
        if self.bold {
            Weight::Bold
        } else {
            Weight::Normal
        }
    }
    pub fn style(&self) -> FontStyle {
        if self.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        }
    }
    pub fn scaled(&self, sc: f64) -> Font {
        Font { size: self.size * sc, ..self.clone() }
    }
    pub fn with_size(&self, sz: f64) -> Font {
        Font { size: sz, ..self.clone() }
    }
    pub fn with_bold(&self) -> Font {
        Font { bold: true, ..self.clone() }
    }

    /// advance（空串 0）。
    pub fn measure_text(&self, ctx: &MeasureCtx, s: &str) -> f64 {
        if s.is_empty() {
            return 0.0;
        }
        ctx.glyph_text(s, &self.family, self.size, self.weight(), &[], self.style()).width
    }

    /// 挤压后的逐字笔位与总宽（`run`）。
    pub fn run(&self, ctx: &MeasureCtx, s: &str, mode: CompressMode) -> Positions {
        if s.is_empty() {
            return Positions::default();
        }
        ctx.glyph_run(s, &self.family, self.size, self.weight(), mode)
    }

    pub fn punct_trim(&self, ctx: &MeasureCtx, prev: &str, next: &str, mode: CompressMode) -> f64 {
        ctx.punct_trim(prev, next, &self.family, self.size, self.weight(), mode)
    }

    /// 紧墨迹盒（`charBound`）。
    pub fn char_bound(&self, ctx: &MeasureCtx, ch: &str) -> Rect {
        ctx.glyph_text(ch, &self.family, self.size, self.weight(), &[], self.style()).bbox
    }

    /// 墨迹横向中心（相对落笔点）。
    pub fn ink_center(&self, ctx: &MeasureCtx, ch: &str) -> f64 {
        let b = self.char_bound(ctx, ch);
        (b.left + b.right) / 2.0
    }

    /// 字体全局 ascent / descent。
    pub fn metrics(&self, ctx: &MeasureCtx) -> FontMetrics {
        ctx.font_metrics(&self.family, self.size, self.weight(), self.style())
    }
}

/// 测试用的定宽量字：每字宽 0.6 em、墨迹 [0.1, −0.7, 0.5, 0] em（多字按字数排开）、ascent / descent −0.9 / 0.3 em，路径盒按浏览器口径现算。
#[cfg(test)]
pub(crate) struct FixedMeasurer;

#[cfg(test)]
impl TextMeasurer for FixedMeasurer {
    fn glyph(&self, text: &str, _: &str, size: f64, _: Weight, _: &[String], _: FontStyle) -> TextMetrics {
        let n = text.chars().count() as f64;
        if n == 0.0 {
            return TextMetrics::default();
        }
        TextMetrics { width: 0.6 * size * n, bbox: Rect::new(0.1 * size, -0.7 * size, (0.6 * (n - 1.0) + 0.5) * size, 0.0) }
    }
    fn positions(&self, text: &str, _: &str, size: f64, _: Weight, _: &[String]) -> Positions {
        let xs: Vec<f64> = (0..text.chars().count()).map(|i| 0.6 * size * i as f64).collect();
        Positions { width: 0.6 * size * xs.len() as f64, xs }
    }
    fn font_metrics(&self, _: &str, size: f64, _: Weight, _: FontStyle) -> FontMetrics {
        FontMetrics { ascent: -0.9 * size, descent: 0.3 * size }
    }
    fn path_bounds(&self, d: &str) -> Rect {
        browser_path_bounds(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapse() {
        assert_eq!(svg_collapsed_text("  a \t\n b  "), "a b");
        assert_eq!(svg_collapsed_text("   "), "   ");
        assert_eq!(svg_collapsed_text("\u{3000}"), "\u{3000}");
        assert_eq!(svg_collapsed_text(""), "");
        assert_eq!(svg_collapsed_text("a\u{3000} b"), "a\u{3000} b");
    }
}

/// 随 crate 带的 Bravura 资产（与 `public/redist/` 同一份，`scripts/publish-crates.sh` 发布前核对）：
/// 宿主拿不到字体文件时用（命令行导出的 PDF / PPTX 嵌字、SMuFL 元数据紧盒）。`const` 只在用到处链进去，wasm 不受影响。
pub mod assets {
    /// `Bravura.otf` 原文
    pub const BRAVURA_OTF: &[u8] = include_bytes!("../../assets/Bravura.otf");
    /// `bravura_metadata.json` 原文（`smufl::MetaData::from_json` 读）
    pub const BRAVURA_METADATA: &str = include_str!("../../assets/bravura_metadata.json");
}
