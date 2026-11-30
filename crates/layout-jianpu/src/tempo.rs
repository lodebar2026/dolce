//! 速度记号「♩=132」的拆法：页眉的曲首速度与谱面上的曲中换速度共用。
//! 音符画 SMuFL 节拍器字形（正文字体里的 ♩ 多是回退来的，字小、占一整个汉字宽），附点与音符墨迹之间留字号的一成，
//! 「=」两侧按墨迹留一样宽的空（与调号「1 = F」同一个 `EQ_PAD_EM`）。

pub use dolce_engrave::spacing::EQ_PAD_EM;

/// 附点与音符墨迹之间的空（字号的几成）
pub const DOT_GAP_EM: f64 = 0.1;

/// 「♩=132」拆开的几样
pub struct TempoParts<'a> {
    /// 节拍器音符的 SMuFL 字形名
    pub note: &'static str,
    pub dot: bool,
    /// 「=」后面的字
    pub value: &'a str,
}

/// 「音符[.]=…」开头的拆开；别的返回 None（照普通文字画）
pub fn split_tempo(s: &str) -> Option<TempoParts<'_>> {
    let mut cs = s.chars();
    let note = match cs.next() {
        Some('♩') => "metNoteQuarterUp",
        Some('♪') => "metNote8thUp",
        Some('𝅗') if cs.next() == Some('\u{1D165}') => "metNoteHalfUp",
        Some('𝅝') => "metNoteWhole",
        _ => return None,
    };
    let rest = cs.as_str();
    let (dot, rest) = match rest.strip_prefix('.') {
        Some(r) => (true, r),
        None => (false, rest),
    };
    let value = rest.strip_prefix('=')?.trim_start();
    (!value.is_empty()).then_some(TempoParts { note, dot, value })
}
