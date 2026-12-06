//! CJK 标点分类与「标点挤压」（CLREQ 3.1.6）。度量由调用方给（`advance` / `slack`），接线在 `MeasureCtx`（`text/mod.rs`）。
//! TS 侧 `src/common/cjkpunct.ts` 是同口径的一份（编辑器与 Node 脚本用），两边要一起改。
//!
//! **为什么挤压而不换字符**：全角标点墨只占半格，两个相邻就空出一个字宽。换成 U+FF61 系半角形的旧做法——印刷字库多半没有那些码位、
//! 半角 `,` 是西文逗号（宽度巧合、位置不对）、改了内容里的字（简繁、导出、搜索拿到的都被改过）——挤压是排版的事，不改字。
//!
//! **两档**（[`CompressMode`]）：`halfwidth` 半身式（句读点号一律占半个字身，对应 OpenType `halt`）、`clreq` 全身式加上下文挤压
//! （只在相邻标点与行首行末压掉多余的半格，对应 `chws`）。谱面歌词与成书正文都走半身：歌词逐字挂音符、标点只挂在字后，
//! 原书印的就是半身；走全身会把音符间距整排撑开、成书多出二十来页、规整分行排不出来。编辑器视图的混排歌词用 `clreq`。
//! 字体带 `halt` / `chws` 就交给字体（`MeasureCtx::has_font_feature` 实测开关前后 advance），没有就走 [`compress_run`]；
//! 成书那套字体一个都没有。Chromium 缺省的 `text-spacing-trim` 已把相邻全角标点挤过一遍、开关前后量得一样，于是浏览器下也一律走 `compress_run`；
//! Node 与桌面后端照同一套规则挤（`compat.rs::han_kern_shifts`）。**渲染端绝不再叠 `font-feature-settings`**（会挤两遍）：
//! 逐字笔位 `charXs` 一路带到 SVG `<text x="…">` 与成书 DrawList 的 `xs`。
//!
//! **只压空白，绝不压墨**：压缩量受该侧实际留白（advance − 墨迹，`slack`）封顶——我们只能挪笔位、挪不动字形在方框里的位置，
//! 照规则压满半格，`》《` 这种墨伸出半格的就压穿。表里**只收全角形**：ASCII 括号与半角形没有那半格，收进来就压到墨上。
//!
//! **半身不是把 advance 砍一半**：真 `halt` 换的是窄字形，我们只挪笔位，所以 ①把字形放进半角格里**居中**
//! （`w = max(0.5em, 墨宽)`，楷体全角括号墨很窄、只压空的那半格两侧还多出边距）；②相邻两个标点之间摞着两截边距，
//! 再收到 [`PUNCT_PAIR_GAP`]（普通汉字墨间距的量级）。汉字与标点之间不收：那是字形自身的边距。
//! 起始类的墨在方框右半边，笔位要往左挪半格；点号与收尾类笔位不动、只是下一个字早半格接上。
//!
//! **跨音符的一对标点**（`召：` 与 `“将` 分属两个音节）各压各的，由 `dolce-layout-jianpu::place::spacing` 补一道下限：
//! 挤完的墨间距不许比两字同在一个 `<text>` 里还紧，即前引号的悬挂只吃字距那道呼吸。两头留白要从**挤压后**的笔位起算，
//! 照字形墨迹算就把已压掉的半格又算一遍，上一个字的尾标点被压住。
//!
//! **字符表只集中定义、不统一语义**：`LYRIC_SPLIT_PUNCT` 含数字（行首段号 `1.`）与半角冒号（`呼召:` 引出引语）；
//! 文本谱那份（`dolce-model::formats::abc::lyricpunct`）含 `、…—～《》` 不含 `「」『』`；`MIXED_PUNCT` 含 `「」` 不含 `、…`；
//! 断句判据（`dolce-model::play::phrase` 的句末 / 句中标点）与挤压无关，**不要并进来**。

/// 标点的挤压类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PunctClass {
    /// 起始类：左半空（`“（「`）
    Open,
    /// 收尾类：右半空（`”）」`）
    Close,
    /// 句读点号：右半空（`。，、；：！？`）
    Stop,
    /// 占满一格、两侧都不空（`…—·`）
    Middle,
    None,
}

// 只收全角形（ASCII 括号与半角形没有那半格，压了就压到墨上）
const OPEN: &str = "“‘（「『《〈【〔［｛";
const CLOSE: &str = "”’）」』》〉】〕］｝";
const STOP: &str = "。，、；：！？";
const MIDDLE: &str = "…—‥·・";

/// `punctClass(ch)`。TS 用 `includes`：`ch` 是多字串时按子串找（调用方都只给单字）。
pub fn punct_class(ch: &str) -> PunctClass {
    if ch.is_empty() {
        return PunctClass::None;
    }
    if OPEN.contains(ch) {
        PunctClass::Open
    } else if CLOSE.contains(ch) {
        PunctClass::Close
    } else if STOP.contains(ch) {
        PunctClass::Stop
    } else if MIDDLE.contains(ch) {
        PunctClass::Middle
    } else {
        PunctClass::None
    }
}

/// 左侧能压掉的 em。
pub fn trim_left(ch: &str) -> f64 {
    if punct_class(ch) == PunctClass::Open {
        0.5
    } else {
        0.0
    }
}

/// 右侧能压掉的 em。
pub fn trim_right(ch: &str) -> f64 {
    match punct_class(ch) {
        PunctClass::Close | PunctClass::Stop => 0.5,
        _ => 0.0,
    }
}

/// 相邻两字之间压掉几个 em（全身式：两截空白超过半格才压到只剩半格）。
pub fn pair_trim(prev: &str, next: &str) -> f64 {
    if prev.is_empty() || next.is_empty() {
        return 0.0;
    }
    dolce_model::base::js::max(0.0, trim_right(prev) + trim_left(next) - 0.5)
}

/// 行末那个字能悬挂 / 压缩出去的量（em）。
pub fn hang_trim(ch: &str) -> f64 {
    trim_right(ch)
}

/// 行首那个字能压掉的量（em）。
pub fn head_trim(ch: &str) -> f64 {
    trim_left(ch)
}

/// 挤压档：`clreq` 全身式 + 上下文挤压（书级正文）、`halfwidth` 半身式（简谱歌词）、`none` 不压。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CompressMode {
    #[default]
    Clreq,
    Halfwidth,
    None,
}

impl CompressMode {
    /// 样式值 → 挤压档（`clreq` / `halfwidth` / `none`）；认不出的按 `clreq`（同 TS 走了特性那条路以外的缺省）。
    pub fn parse(s: &str) -> CompressMode {
        match s {
            "halfwidth" => CompressMode::Halfwidth,
            "none" => CompressMode::None,
            _ => CompressMode::Clreq,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            CompressMode::Clreq => "clreq",
            CompressMode::Halfwidth => "halfwidth",
            CompressMode::None => "none",
        }
    }
}

/// 歌词首尾切出去的标点（含数字与半角标点，见模块说明）。
pub const LYRIC_SPLIT_PUNCT: &str = "1234567890.,;:'\"!?。：，；！？“”｡､";
/// 混排歌词首尾当标点的字（判哪些字算 CJK 主体）。
pub const MIXED_PUNCT: &str = "「」（），。！；：、“”？｡";

/// 一个字两侧的实际留白（px，advance 减墨迹）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlackLR {
    pub left: f64,
    pub right: f64,
}

/// 相邻两个标点收拢后留多少（em）。
pub const PUNCT_PAIR_GAP: f64 = 0.1;

fn trim_left_px(ch: &str, em: f64, slack: Option<&dyn Fn(&str) -> SlackLR>) -> f64 {
    let want = trim_left(ch) * em;
    match slack {
        Some(s) => dolce_model::base::js::min(want, dolce_model::base::js::max(0.0, s(ch).left)),
        None => want,
    }
}

fn trim_right_px(ch: &str, em: f64, slack: Option<&dyn Fn(&str) -> SlackLR>) -> f64 {
    let want = trim_right(ch) * em;
    match slack {
        Some(s) => dolce_model::base::js::min(want, dolce_model::base::js::max(0.0, s(ch).right)),
        None => want,
    }
}

/// 相邻两字之间压掉几个 em——按档。
pub fn pair_trim_in(mode: CompressMode, prev: &str, next: &str) -> f64 {
    match mode {
        CompressMode::None => 0.0,
        CompressMode::Halfwidth => trim_right(prev) + trim_left(next),
        CompressMode::Clreq => pair_trim(prev, next),
    }
}

/// 同上，出像素且受墨迹封顶。挤压量的规则出口。
pub fn pair_trim_px(mode: CompressMode, prev: &str, next: &str, em: f64, slack: Option<&dyn Fn(&str) -> SlackLR>) -> f64 {
    use dolce_model::base::js::{max, min};
    if mode == CompressMode::None || prev.is_empty() || next.is_empty() {
        return 0.0;
    }
    let r = trim_right_px(prev, em, slack);
    let l = trim_left_px(next, em, slack);
    if mode == CompressMode::Halfwidth {
        return r + l;
    }
    max(0.0, min(r + l, trim_right(prev) * em + trim_left(next) * em - 0.5 * em))
}

/// 一串字挤压后的逐字笔位与总宽。`chars` 按码点。半身式下每个字压多少与前后无关，折行逐字累加就等于整行宽（全身式要看上下文）。
pub fn compress_run(
    chars: &[&str],
    advance_of: &dyn Fn(&str) -> f64,
    em: f64,
    mode: CompressMode,
    slack: Option<&dyn Fn(&str) -> SlackLR>,
) -> (Vec<f64>, f64) {
    use dolce_model::base::js::max;
    let mut xs = Vec::with_capacity(chars.len());
    let mut x = 0.0f64;
    let mut prev_pad = -1.0f64;
    for (i, &ch) in chars.iter().enumerate() {
        if mode == CompressMode::Halfwidth {
            let adv = advance_of(ch);
            let can_trim = trim_left(ch) > 0.0 || trim_right(ch) > 0.0;
            if !can_trim {
                xs.push(x);
                x += adv;
                prev_pad = -1.0;
                continue;
            }
            if let Some(s) = slack {
                let sk = s(ch);
                let ink_w = max(0.0, adv - max(0.0, sk.left) - max(0.0, sk.right));
                let w = max(0.5 * em, ink_w);
                let pad = (w - ink_w) / 2.0;
                if prev_pad >= 0.0 {
                    x -= max(0.0, prev_pad + pad - PUNCT_PAIR_GAP * em);
                }
                xs.push(x - max(0.0, sk.left) + pad);
                x += w;
                prev_pad = pad;
                continue;
            }
            prev_pad = -1.0;
            let l = trim_left_px(ch, em, None);
            xs.push(x - l);
            x += adv - l - trim_right_px(ch, em, None);
            continue;
        }
        prev_pad = -1.0;
        if i > 0 && mode != CompressMode::None {
            x -= pair_trim_px(mode, chars[i - 1], ch, em, slack);
        }
        xs.push(x);
        x += advance_of(ch);
    }
    let _ = prev_pad;
    (xs, x)
}

/// 按码点切（同 TS `[...text]`）。
pub fn code_points(text: &str) -> Vec<&str> {
    text.char_indices().map(|(i, c)| &text[i..i + c.len_utf8()]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_and_trims() {
        assert_eq!(punct_class("“"), PunctClass::Open);
        assert_eq!(punct_class("。"), PunctClass::Stop);
        assert_eq!(punct_class("("), PunctClass::None);
        assert_eq!(pair_trim("：", "“"), 0.5);
        assert_eq!(pair_trim("。", "人"), 0.0);
        assert_eq!(pair_trim_in(CompressMode::Halfwidth, "。", "人"), 0.5);
    }

    #[test]
    fn run_clreq_and_halfwidth() {
        let adv = |_: &str| 10.0;
        let cs = code_points("说：“好");
        let (xs, w) = compress_run(&cs, &adv, 10.0, CompressMode::Clreq, None);
        assert_eq!(xs, vec![0.0, 10.0, 15.0, 25.0]);
        assert_eq!(w, 35.0);
        let (xs, w) = compress_run(&cs, &adv, 10.0, CompressMode::Halfwidth, None);
        assert_eq!(xs, vec![0.0, 10.0, 10.0, 20.0]);
        assert_eq!(w, 30.0);
    }
}
