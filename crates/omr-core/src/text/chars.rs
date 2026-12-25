//! 字的种类。

/// 汉字（含扩展 A）。
pub fn is_han(c: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&c)
}

/// 拉丁字母（含带符号的）。
pub fn is_latin(c: char) -> bool {
    c.is_ascii_alphabetic() || ('\u{00c0}'..='\u{024f}').contains(&c)
}

pub fn han_count(s: &str) -> usize {
    s.chars().filter(|&c| is_han(c)).count()
}

pub fn latin_count(s: &str) -> usize {
    s.chars().filter(|&c| is_latin(c)).count()
}

/// 一串字以哪种文字为主。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Han,
    Latin,
    Other,
}

pub fn script_of(s: &str) -> Script {
    let (h, l) = (han_count(s), latin_count(s));
    if h == 0 && l == 0 {
        Script::Other
    } else if h * 2 >= l {
        // 一个汉字顶两个字母
        Script::Han
    } else {
        Script::Latin
    }
}

/// 「称 / 稱」成词时后头、前头跟的字（称颂、称谢、称扬、称义、称祢为王、称作、堪称、相称、颂称、妄称、被称）。
const CALL_NEXT: &str = "颂頌谢謝赞讚讃为為爲义義呼许許述王臣奇羡羨心是作做道歌扬揚尊神祝祢祂你他她我";
const CALL_PREV: &str = "堪相宣名自号號尊声聲被人颂頌妄又";

/// 识别把「祢」读成形近的「称 / 稱」：歌词里这个字几乎只出现在几个固定的词里，前后都不成词的就是「祢」。
/// 词表收不全，调用处还要看整页一共几处：孤零零一处的不改。
/// `text` 是同一行歌词连起来的字（夹着空格的跳过去看前后；紧跟着标点的，词到这里断了，不与标点后头的字成词）。
/// 回要改的字的下标。
pub fn misread_thou(text: &[char]) -> Vec<usize> {
    let han: Vec<(usize, char)> = text.iter().copied().enumerate().filter(|&(_, c)| is_han(c)).collect();
    // 后头第一个不是空白的字
    let stopped = |i: usize| text[i + 1..].iter().find(|c| !c.is_whitespace()).is_some_and(|c| "，。、；：！？,.;:!?".contains(*c));
    (0..han.len())
        .filter(|&k| "称稱".contains(han[k].1))
        .filter(|&k| stopped(han[k].0) || !han.get(k + 1).is_some_and(|n| CALL_NEXT.contains(n.1)))
        .filter(|&k| !(k > 0 && CALL_PREV.contains(han[k - 1].1)))
        // 行首行尾的看不全前后文：换行正好断在词中间（「称｜颂」），不动；行尾有标点的词已经完了
        .filter(|&k| k + 1 < han.len() || stopped(han[k].0))
        .map(|k| han[k].0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 祢读成称() {
        let at = |t: &str| misread_thou(&t.chars().collect::<Vec<_>>());
        assert_eq!(at("我愛称，主耶穌"), vec![2]);
        assert_eq!(at("主稱真偉大"), vec![1]);
        assert!(at("高声称颂主").is_empty() && at("堪稱奇妙").is_empty() && at("恩相称，行").is_empty() && at("我要称").is_empty());
        assert_eq!(at("敬拜稱，我一生"), vec![2]);
        assert_eq!(at("何等愛稱。"), vec![3]);
        assert!(at("稱祢為王").is_empty() && at("要被称作神的儿女").is_empty());
    }
}
