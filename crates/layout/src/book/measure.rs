//! 书级量字：目录引导点要填多宽、注解正文折在哪、
//! 调号拍号避让——这些量的是**落进 PDF 的那份字体**（与写出端同一份字节、含标点挤压），不是排版引擎的量字。
//!
//! 原生实现在 `crate::export::book::BookFonts`（读同一份字体文件、整形 + 挤压）。

pub trait BookMeasure {
    /// 一段字按 `role` 那一档字体、`size` 字号的宽（pt，含标点挤压）
    fn advance(&self, role: &str, text: &str, size: f64) -> f64;
    /// 角色样本字的「墨迹高 ÷ 字号」；量不出为 NaN
    fn ink_ratio(&self, role: &str, sample: &str) -> f64;
}
