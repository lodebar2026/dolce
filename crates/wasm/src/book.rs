//! 成书样式（`dolce_engrave::style::{bookstyle, bookss}`）与标点挤压（`dolce_engrave::text::cjkpunct`）的绑定。
//! 编辑器不用，只给 Node 脚本（成书统计、出 PDF 的量字与落字），门面 `src/cli/book.ts`。
//!
//! 挤压的度量回调不过边界：门面先按字量好 advance / 留白，交数组进来，这里按字查表（同一个字量出来的数相同）。
//! 留白数组每字两项 `[left, right]`，空数组表示没给（不按墨迹封顶）。

use std::collections::HashMap;

use dolce_engrave::style::sheet::StyleSheet;
use dolce_engrave::style::{bookss, bookstyle};
use dolce_engrave::text::cjkpunct::{self, CompressMode, SlackLR};
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

use crate::model::{parse, to_json};

/// 缺省成书样式（`home` 是用户目录，拼默认字体的路径）
#[wasm_bindgen(js_name = bookDefaultStyle)]
pub fn book_default_style(home: &str) -> String {
    to_json(&bookstyle::default_book_style_in(home))
}

/// 缺省字体表（`home` 同上）
#[wasm_bindgen(js_name = bookDefaultFonts)]
pub fn book_default_fonts(home: &str) -> String {
    to_json(&bookstyle::default_fonts_in(home))
}

/// 角色 → `{font, align}`
#[wasm_bindgen(js_name = bookRoleFontDefaults)]
pub fn book_role_font_defaults() -> String {
    to_json(&bookstyle::role_font_defaults())
}

/// 补齐缺省值并校验：回 `{style, errors}`
#[wasm_bindgen(js_name = bookValidateStyle)]
pub fn book_validate_style(style: &str, home: &str) -> Result<String, JsValue> {
    let s: Value = parse("BookStyle", style)?;
    let (style, errors) = bookstyle::validate_book_style_in(&s, home);
    Ok(to_json(&json!({ "style": style, "errors": errors })))
}

/// 角色量墨迹高用的样本字
#[wasm_bindgen(js_name = bookInkSample)]
pub fn book_ink_sample(role: &str) -> String {
    bookstyle::ink_sample_of(role).into()
}

/// computed 样式表（`StyleSheet` JSON）→ `BookStyle` JSON；样式表写错抛 `Error`（`message` 是说明原文）
#[wasm_bindgen(js_name = bookStyleOf)]
pub fn book_style_of(sheet: &str, id: &str) -> Result<String, JsValue> {
    let sheet: Value = parse("StyleSheet", sheet)?;
    bookss::book_style_of(&StyleSheet(sheet), id).map(|v| to_json(&v)).map_err(|e| super::js_sys_error(&e))
}

/// `BookStyle` JSON → 歌本样式表的实测部分（`.ss` 文本）
#[wasm_bindgen(js_name = bookPrintSs)]
pub fn book_print_ss(style: &str) -> Result<String, JsValue> {
    let s: Value = parse("BookStyle", style)?;
    bookss::print_book_ss(&s).map_err(|e| super::js_sys_error(&e))
}

/// 全身式（`clreq`）下相邻两字压掉几个 em
#[wasm_bindgen(js_name = punctPairTrim)]
pub fn punct_pair_trim(prev: &str, next: &str) -> f64 {
    cjkpunct::pair_trim(prev, next)
}

/// 按挤压档（`clreq` / `halfwidth` / `none`）相邻两字压掉几个 em
#[wasm_bindgen(js_name = punctPairTrimIn)]
pub fn punct_pair_trim_in(mode: &str, prev: &str, next: &str) -> f64 {
    cjkpunct::pair_trim_in(CompressMode::parse(mode), prev, next)
}

/// 同上出像素、受墨迹封顶。`slack` 是 `[prev.left, prev.right, next.left, next.right]`，空 = 不封顶
#[wasm_bindgen(js_name = punctPairTrimPx)]
pub fn punct_pair_trim_px(mode: &str, prev: &str, next: &str, em: f64, slack: &[f64]) -> f64 {
    let at = |i: usize| slack.get(i).copied().unwrap_or(f64::NAN);
    let (p, n) = (SlackLR { left: at(0), right: at(1) }, SlackLR { left: at(2), right: at(3) });
    let f = |ch: &str| if ch == prev { p } else { n };
    let s: Option<&dyn Fn(&str) -> SlackLR> = if slack.is_empty() { None } else { Some(&f) };
    cjkpunct::pair_trim_px(CompressMode::parse(mode), prev, next, em, s)
}

/// 一串字挤压后的逐字笔位与总宽：回 `[x0, x1, …, 总宽]`。`advances` 每字一项，`slack` 每字两项或空
#[wasm_bindgen(js_name = punctCompressRun)]
pub fn punct_compress_run(chars: Vec<String>, advances: &[f64], em: f64, mode: &str, slack: &[f64]) -> Vec<f64> {
    let cs: Vec<&str> = chars.iter().map(String::as_str).collect();
    let mut adv: HashMap<&str, f64> = HashMap::new();
    let mut sk: HashMap<&str, SlackLR> = HashMap::new();
    for (i, &c) in cs.iter().enumerate() {
        adv.entry(c).or_insert(advances.get(i).copied().unwrap_or(f64::NAN));
        if !slack.is_empty() {
            let at = |k: usize| slack.get(k).copied().unwrap_or(f64::NAN);
            sk.entry(c).or_insert(SlackLR { left: at(2 * i), right: at(2 * i + 1) });
        }
    }
    let advance_of = |c: &str| adv.get(c).copied().unwrap_or(f64::NAN);
    let slack_of = |c: &str| sk.get(c).copied().unwrap_or(SlackLR { left: f64::NAN, right: f64::NAN });
    let s: Option<&dyn Fn(&str) -> SlackLR> = if slack.is_empty() { None } else { Some(&slack_of) };
    let (mut xs, w) = cjkpunct::compress_run(&cs, &advance_of, em, CompressMode::parse(mode), s);
    xs.push(w);
    xs
}
