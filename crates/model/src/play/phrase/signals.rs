//! 标点、指纹与每个和弦的「格数 / 时值」量法：断句的信号来源。

use super::*;


/// 句末标点（分号并列的是两个完整分句，与句号同级）：`。！？…；`
pub(super) fn is_punct_end(c: char) -> bool {
    matches!(c, '。' | '！' | '？' | '…' | '；')
}

/// 句中标点：`，、：`
pub(super) fn is_punct_mid(c: char) -> bool {
    matches!(c, '，' | '、' | '：')
}

/// 收尾的引号/括号。判标点前要先剥掉它们——「再相亲，”」是个收了尾的分句（068《天使报信》）。
pub(super) fn is_trail_quote(c: char) -> bool {
    matches!(c, '”' | '’' | '＂' | '"' | '』' | '」' | '）' | ')' | '〉' | '》' | '〕' | '】')
}

pub(super) fn last_char_after_quotes(text: &str) -> Option<char> {
    text.trim_end_matches(is_trail_quote).chars().last()
}

/// 一个和弦上的「主歌词」（第 1 段或副歌那一条）。断句判据与逐行报告共用同一份取法。
pub fn main_lyric_text(c: &PhraseChord) -> &str {
    let Some(nt) = c.notes.first() else { return "" };
    nt.lyrics
        .iter()
        .find(|x| x.number == 1.0 || x.refrain)
        .or(nt.lyrics.first())
        .map(|l| l.text.as_str())
        .unwrap_or("")
}

/// 一行开头拿几个音做「平行乐句」的指纹。
pub const HEAD_FP_LEN: usize = 8;

/// 一个和弦的旋律键（音级+八度，休止记 R）。与 `measureFp` 同一套写法。
pub fn note_key_of(c: &PhraseChord) -> String {
    match c.notes.first() {
        Some(nt) if !c.rest => format!("{}:{}", nt.number, js::num_to_string(nt.jp_octave)),
        _ => "R".to_string(),
    }
}

/// 一行开头的旋律指纹（前 `HEAD_FP_LEN` 个音）。**两行的指纹相同 = 平行乐句开头**（070、077、175）。
/// **跳过行首的休止**：那是弱起的留白（363《倾听我的心》第 1 行 `0_ 5,_`、第 3 行 `5,_`）。不足 8 个音返回空串。
pub fn head_fp_of(chords: &[&PhraseChord]) -> String {
    let mut i = 0;
    while i < chords.len() && chords[i].rest {
        i += 1;
    }
    let notes = &chords[i..(i + HEAD_FP_LEN).min(chords.len())];
    if notes.len() < HEAD_FP_LEN {
        return String::new();
    }
    notes.iter().map(|c| note_key_of(c)).collect::<Vec<_>>().join(",")
}

/// 歌词末尾标点的分量：句末 6 / 句中 4 / 无 0。
pub fn punct_score(text: &str) -> f64 {
    match last_char_after_quotes(text) {
        Some(c) if is_punct_end(c) => 6.0,
        Some(c) if is_punct_mid(c) => 4.0,
        _ => 0.0,
    }
}

/// 一个和弦上**各段歌词**的标点分，取**中位数**（只算这个音符上真有词的段）。
///
/// 最大值会把「五段里只有一段点了句号」判成落点；均值又稀释得太狠（077 从 7 行塌成 5 行）。
/// 中位数：**多数段认同才算数，而认同了就给足分**。分母只数有词的段（一字多音时别的段在这里是空的）。
pub fn lyric_punct_score(c: &PhraseChord) -> f64 {
    let mut ps: Vec<f64> = Vec::new();
    for nt in &c.notes {
        for l in &nt.lyrics {
            if !l.text.is_empty() {
                ps.push(punct_score(&l.text));
            }
        }
    }
    if ps.is_empty() {
        return 0.0;
    }
    js::sort_num(&mut ps);
    ps[ps.len() / 2]
}

/// 一个和弦是不是**句末**（口径同 `lyric_punct_score`：多数段在这里收句才算）。
pub fn lyric_is_sentence_end(c: &PhraseChord) -> bool {
    let mut end = 0;
    let mut n = 0;
    for nt in &c.notes {
        for l in &nt.lyrics {
            if l.text.is_empty() {
                continue;
            }
            if is_sentence_end(&l.text) {
                end += 1;
            }
            n += 1;
        }
    }
    n > 0 && end * 2 > n
}

/// 这个字是不是**句末**（句号/问号/叹号/省略号/分号）。分量会被「很短的分句减半」打对折，
/// 拿 `== 6` 判句末会漏掉（077「难当；」）。**要句末就问这个，别拿分数去比。**
pub fn is_sentence_end(text: &str) -> bool {
    matches!(last_char_after_quotes(text), Some(c) if is_punct_end(c))
}

// 行长以「小节数」计（简谱/圣诗按小节成行）。经验初值，可回归调参。
pub(super) const DEF_MIN_MEAS: f64 = 3.0;
pub(super) const DEF_TARGET_MEAS: f64 = 4.0;
pub(super) const DEF_MAX_MEAS: f64 = 7.0;
// 每行格数上限（流行敬拜谱副歌密集，光按小节数会超出页宽）。格 = 简谱横向占位，增时线按实测比例折算。
pub(super) const DEF_MAX_CELLS: f64 = 25.0;
// **一整句独占一行**时行长上限放宽（「我們成為一家人」副歌 8 小节 32.5 格）。
pub(super) const DEF_MAX_SENTENCE_CELLS: f64 = 33.0;
pub(super) const DEF_MAX_SENTENCE_MEAS: f64 = 8.0;
// 行长下限也认格数：`MIN_MEAS` 与 `MIN_CELLS` 满足其一即可。
pub(super) const DEF_MIN_CELLS: f64 = 14.0;
// 「乐句收尾」的音乐凭据：够长的长音（≥3 拍）。「耶稣普治」句中逗号落在 4 拍、「我們成為一家人」句中只有 2 拍。
pub(super) const LONG_NOTE_BEATS: f64 = 3.0;
// 「前奏/间奏」至少这么多个连续的**无词小节**，其后的交界才算乐句起点（按小节而不是按音符）。
pub(super) const INTRO_MIN_MEAS: usize = 2;
pub(super) const DASH_W: f64 = 0.7;

pub(super) fn cells_of(c: &PhraseChord) -> f64 {
    1.0 + jmax(0.0, c.beats.floor() - 1.0) * DASH_W
}

/// `Math.max(1, Math.floor(c.beats) || 1)`
pub(super) fn cells_int_of(c: &PhraseChord) -> f64 {
    jmax(1.0, jor(c.beats.floor(), 1.0))
}

pub(super) fn dur_of(c: &PhraseChord) -> f64 {
    c.duration.map(|d| d.to_float()).unwrap_or(0.0)
}

/// 小节旋律指纹：各和弦「音级+八度」（休止记 R），供重复段检测复用。
pub(super) fn measure_fp(chords: &[&PhraseChord]) -> String {
    chords.iter().map(|c| note_key_of(c)).collect::<Vec<_>>().join(",")
}

/// 一行放得下 `cells` 格时，行长目标该定几小节（「一小节几格」按本曲实测：005 每小节 3.2 格、001 每小节 4 格）。
/// 目标直接按容量定，DP 一次就能挑中最强的断点（377《我宁愿有耶稣》）。
pub fn target_meas_for_cells(part: &PhrasePart, cells: f64) -> f64 {
    let mut tot = 0.0;
    let mut nm = 0.0;
    for m in &part.measures {
        nm += 1.0;
        for c in &m.chords {
            tot += cells_of(c);
        }
    }
    if nm == 0.0 || !(cells > 0.0) {
        return DEF_TARGET_MEAS;
    }
    jmax(3.0, jmin(12.0, js::round(cells / jmax(0.5, tot / nm))))
}

