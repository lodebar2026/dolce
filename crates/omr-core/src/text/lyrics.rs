//! 歌词：一行字切成音节（段号、标点归属、连字符）、音节对到音上。纯文本与纯几何。
use crate::text::chars::{is_han, is_latin};
use crate::text::Ch;

/// 贴在字尾的标点。半角句点不算：英文歌词句末的点谱面上印着、GT 照例不记，rec 也常把字下的墨渣读成点。
fn is_tail_punct(c: char) -> bool {
    "，。、；：！？…—,;:!?”’)）".contains(c)
}

/// 领起后一字的开引号、开括号。
fn is_open(c: char) -> bool {
    "“‘\"'(（".contains(c)
}

/// 半角句读折全角（贴在汉字后）。
fn full(c: char) -> char {
    match c {
        ',' => '，',
        ';' => '；',
        ':' => '：',
        '!' => '！',
        '?' => '？',
        c => c,
    }
}

/// 全角折半角（贴在拉丁音节后）。
fn half(c: char) -> char {
    match c {
        '，' => ',',
        '；' => ';',
        '：' => ':',
        '！' => '!',
        '？' => '?',
        '。' => '.',
        '（' => '(',
        '）' => ')',
        c => c,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Syllabic {
    Single,
    Begin,
    Middle,
    End,
}

impl Syllabic {
    pub fn xml(&self) -> &'static str {
        match self {
            Syllabic::Single => "single",
            Syllabic::Begin => "begin",
            Syllabic::Middle => "middle",
            Syllabic::End => "end",
        }
    }
}

/// 一个音节：字、横向中心、词内位置。
#[derive(Clone, Debug, PartialEq)]
pub struct Syl {
    pub text: String,
    pub x: f64,
    /// 字墨的宽（源框用；与 `x` 同一坐标系）。
    pub w: f64,
    pub syllabic: Syllabic,
}

/// 一行歌词切出来的：行首印的段号（照谱面：`1.`、不带点的 `1`）与各音节。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LyricRow {
    pub label: Option<String>,
    pub syls: Vec<Syl>,
}

/// 行首段号：一两位数字 + 可选的点；后面要跟着字。回 (段号, 吃掉几个字)。
fn verse_label(cs: &[Ch]) -> Option<(String, usize)> {
    let n = cs.iter().take_while(|c| c.ch.is_ascii_digit()).count();
    if n == 0 || n > 2 {
        return None;
    }
    let num: String = cs[..n].iter().map(|c| c.ch).collect();
    let mut i = n;
    let dot = cs.get(i).is_some_and(|c| ".．、".contains(c.ch));
    if dot {
        i += 1;
    }
    while cs.get(i).is_some_and(|c| c.ch == ' ') {
        i += 1;
    }
    let next = cs.get(i)?.ch;
    if is_han(next) {
        // 汉字段号一律带点（点常读丢）
        Some((format!("{num}."), i))
    } else if is_latin(next) || is_open(next) {
        Some((if dot { format!("{num}.") } else { num }, i))
    } else {
        None
    }
}

/// 行中的段号（「大工。2. 哦主基督」：前一段在房子里收尾，下一段的弱起接着印在同一行）：数字后一定带点——
/// 不带点的数字分不清是段号还是读错的杂字。段号跟着自己那一段走，离后面的字比离前面的字（右沿 `prev`）近；
/// 贴着前一个词的是词尾读错的（扫描件「dawn. Glo」的 n. 糊成 6.）。同语言标签一样并在它后面那个音节前。回 (段号, 吃掉几个字)。
fn inner_label(prev: f64, cs: &[Ch]) -> Option<(String, usize)> {
    let n = cs.iter().take_while(|c| c.ch.is_ascii_digit()).count();
    cs.get(n).filter(|c| "．.、".contains(c.ch))?;
    let (l, eaten) = verse_label(cs)?;
    let next = cs[eaten..].iter().find(|c| !c.ch.is_whitespace())?;
    if next.x0 - cs[n].x1 >= cs[0].x0 - prev {
        return None;
    }
    let latin = cs.get(eaten).is_some_and(|c| is_latin(c.ch));
    Some((if latin { format!("{l} ") } else { l }, eaten))
}

/// 行首括号里的语言标签（几种文字的词上下排着，各行行首印「(中)」「(台)」「(國)」）：标的是这一行，自己不占音，
/// 同段号一样并在首字前、位置按首字。只认语言名——括号里的别的单字（「(啊)」）是和声唱的词，占一个音。回 (标签, 吃掉几个字)。
fn tongue_label(cs: &[Ch]) -> Option<(String, usize)> {
    let solid: Vec<(usize, char)> = cs.iter().enumerate().filter(|(_, c)| c.ch != ' ').take(4).map(|(i, c)| (i, c.ch)).collect();
    let [(_, '(' | '（'), (_, t), (_, ')' | '）'), (n, next)] = solid[..] else { return None };
    ("中國国台臺粵粤英".contains(t) && (is_han(next) || is_latin(next) || is_open(next))).then(|| (format!("({t})"), n))
}

/// 一行字（空格用 `' '` 标出）切成音节。汉字一字一个音节；拉丁字母按空格断词、按连字符断音节；
/// 句读与闭引号贴前一个音节，开引号领起后一个；其余的字（数字、符号）不要。
pub fn syllables(chars: &[Ch]) -> LyricRow {
    let mut row = LyricRow::default();
    let mut cs = chars;
    let mut lead = String::new();
    if let Some((l, n)) = verse_label(cs) {
        // 英文第一段常以「O」起头：`1 O for` 读成 `10 for`
        if l.len() == 2 && l.ends_with('0') && cs.get(n).is_some_and(|c| c.ch.is_ascii_lowercase()) {
            row.label = Some(l[..1].to_string());
            row.syls.push(Syl { text: "O".into(), x: cs[1].cx(), w: cs[1].x1 - cs[1].x0, syllabic: Syllabic::Single });
        } else {
            row.label = Some(l);
        }
        cs = &cs[n..];
    }
    if let Some((l, n)) = tongue_label(cs) {
        lead = l;
        cs = &cs[n..];
    }
    // 正在攒的拉丁音节：(字, 左缘, 右缘)；`cont` = 前一个音节以连字符收尾
    let mut cur: Option<(String, f64, f64)> = None;
    let mut cont = false;
    let flush = |row: &mut LyricRow, cur: &mut Option<(String, f64, f64)>, cont: &mut bool, hyphen: bool| {
        if let Some((t, a, b)) = cur.take() {
            let syllabic = match (*cont, hyphen) {
                (false, false) => Syllabic::Single,
                (false, true) => Syllabic::Begin,
                (true, true) => Syllabic::Middle,
                (true, false) => Syllabic::End,
            };
            row.syls.push(Syl { text: t, x: (a + b) / 2.0, w: b - a, syllabic });
            *cont = hyphen;
        }
    };
    // 第 i 个字之后第一个不是空格的字是拉丁字母
    let latin_next = |i: usize| cs[i + 1..].iter().find(|c| c.ch != ' ').is_some_and(|c| is_latin(c.ch));
    let last_latin = |row: &LyricRow| row.syls.last().is_some_and(|s| s.text.chars().last().is_some_and(is_latin));
    let mut skip = 0;
    for (i, c) in cs.iter().enumerate() {
        if skip > 0 {
            skip -= 1;
            continue;
        }
        let ch = c.ch;
        if ch.is_ascii_digit() && cur.is_none() && lead.is_empty() && !row.syls.is_empty() && !cs[i - 1].ch.is_ascii_digit() {
            let prev = cs[..i].iter().rev().find(|c| !c.ch.is_whitespace()).map_or(c.x0, |p| p.x1);
            if let Some((l, n)) = inner_label(prev, &cs[i..]) {
                lead = l;
                skip = n - 1;
                continue;
            }
        }
        // 撇号前读出了空格（`it 's`）：后面跟着的是缩写词尾（s t d m ll re ve）就并回前一个词
        if (ch == '\'' || ch == '’') && cur.is_none() && last_latin(&row) {
            let tail: String = cs[i + 1..].iter().map(|c| c.ch).take_while(|c| is_latin(*c)).collect();
            if ["s", "t", "d", "m", "ll", "re", "ve"].contains(&tail.to_ascii_lowercase().as_str()) {
                let s = row.syls.last_mut().unwrap();
                s.text.push(ch);
                s.text.push_str(&tail);
                skip = tail.chars().count();
                continue;
            }
        }
        // 两边留空的「一」夹在拉丁字母之间（`e 一 cono`）：连字符读成的，同 `thou - sand`
        if ch == '一' && cur.is_none() && !cont && last_latin(&row) && latin_next(i) {
            let s = row.syls.last_mut().unwrap();
            s.syllabic = if s.syllabic == Syllabic::End { Syllabic::Middle } else { Syllabic::Begin };
            cont = true;
            continue;
        }
        if ch == '一' && cur.is_some() {
            // 夹在拉丁字母后的「一」是连字符读成的（`e一cono`）
            flush(&mut row, &mut cur, &mut cont, true);
        } else if is_han(ch) {
            flush(&mut row, &mut cur, &mut cont, false);
            row.syls.push(Syl { text: format!("{}{ch}", std::mem::take(&mut lead)), x: c.cx(), w: c.x1 - c.x0, syllabic: Syllabic::Single });
        } else if is_latin(ch) || ((ch == '\'' || ch == '’') && cur.is_some()) {
            match cur.as_mut() {
                Some((t, _, b)) => {
                    t.push(ch);
                    *b = c.x1;
                }
                None => cur = Some((format!("{}{ch}", std::mem::take(&mut lead)), c.x0, c.x1)),
            }
        } else if "-–—".contains(ch) && cur.is_some() {
            flush(&mut row, &mut cur, &mut cont, true);
        } else if "-–".contains(ch) && !cont && row.syls.last().is_some_and(|s| s.text.chars().last().is_some_and(is_latin)) {
            // 连字符与前一个音节隔着空当（`thou - sand`）：照样连着
            let s = row.syls.last_mut().unwrap();
            s.syllabic = if s.syllabic == Syllabic::End { Syllabic::Middle } else { Syllabic::Begin };
            cont = true;
        } else if ch == ' ' || ch == '_' || (ch == '.' && cur.is_some()) {
            // 半角句点不记，但收住这个词（`thing.It's` 读丢了空格）
            flush(&mut row, &mut cur, &mut cont, false);
        } else if is_tail_punct(ch) {
            if let Some((t, _, _)) = cur.as_mut() {
                // 句读收住这个词（`King,The` 读丢了空格）
                t.push(half(ch));
                flush(&mut row, &mut cur, &mut cont, false);
            } else if let Some(s) = row.syls.last_mut() {
                let latin = s.text.chars().last().is_some_and(|l| is_latin(l) || l == '\'');
                s.text.push(if latin { half(ch) } else { full(ch) });
            }
        } else if is_open(ch) {
            flush(&mut row, &mut cur, &mut cont, false);
            lead.push(ch);
        }
    }
    flush(&mut row, &mut cur, &mut cont, false);
    row
}

/// 音节以句读收住（「地，」「方？」「in.”」）：一句到此为止。
pub fn phrase_end(text: &str) -> bool {
    let t = text.trim_end_matches(['”', '’', ')', '）', '"', '\'']);
    t.chars().last().is_some_and(|c| "，。、；：！？…,.;:!?".contains(c))
}

/// 按句读切成句，回各句的音节数（末尾没收住的残句也算一句）。
pub fn phrase_lens<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
    let mut out = Vec::new();
    let mut n = 0;
    for t in texts {
        n += 1;
        if phrase_end(t) {
            out.push(n);
            n = 0;
        }
    }
    if n > 0 {
        out.push(n);
    }
    out
}

/// 附段按句对第 1 段：附段各句（`stanza`）依次对第 1 段开头若干句（`base`）。一组是附段连着的几句对第 1 段连着的几句
/// （各段句读印法不同，逗号、顿号的位置不一），组内字数差不过 1、总差不过 3，附段的句要全对上。
/// 取总差最小的，同差取分组最多的（对齐点越多，差错越关得住）。整段并成一组就是按总字数对。
/// 整段只成一组（按总字数）时容差 2。附段收在第 1 段的哪一句后由 `ends` 定（`ends[j]`：第 1 段前 j 句之后能收——强句读或整行末）。
/// 回各组 (第 1 段句的范围, 附段句的范围)；对不上回 `None`。
pub fn align_phrases(base: &[usize], stanza: &[usize], ends: &[bool]) -> Option<Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>> {
    let (m, n) = (base.len(), stanza.len());
    if n == 0 || m == 0 {
        return None;
    }
    let cum = |v: &[usize]| std::iter::once(0).chain(v.iter().scan(0, |a, &x| { *a += x; Some(*a) })).collect::<Vec<usize>>();
    let (cb, cs) = (cum(base), cum(stanza));
    // best[i][j]：附段前 i 句对上第 1 段前 j 句的 (总差, −组数)；from 记上一格
    let mut best: Vec<Vec<Option<(usize, i64)>>> = vec![vec![None; m + 1]; n + 1];
    let mut from = vec![vec![(0usize, 0usize); m + 1]; n + 1];
    best[0][0] = Some((0, 0));
    for i in 0..n {
        for j in 0..m {
            let Some((c, g)) = best[i][j] else { continue };
            for i2 in i + 1..=n {
                for j2 in j + 1..=m {
                    let d = (cs[i2] - cs[i]).abs_diff(cb[j2] - cb[j]);
                    let whole = i == 0 && i2 == n;
                    if d > if whole { 2 } else { 1 } || c + d > 3 {
                        continue;
                    }
                    let cand = (c + d, g - 1);
                    if best[i2][j2].is_none_or(|o| cand < o) {
                        best[i2][j2] = Some(cand);
                        from[i2][j2] = (i, j);
                    }
                }
            }
        }
    }
    // 附段全对上，取第 1 段对到的句数里最好的（同分取对得长的）
    let j = (1..=m).filter(|&j| best[n][j].is_some() && ends.get(j).copied().unwrap_or(true)).min_by_key(|&j| (best[n][j].unwrap(), std::cmp::Reverse(j)))?;
    let mut out = Vec::new();
    let (mut i, mut j) = (n, j);
    while i > 0 {
        let (pi, pj) = from[i][j];
        out.push((pj..j, pi..i));
        (i, j) = (pi, pj);
    }
    out.reverse();
    Some(out)
}

/// 音节对到音上：保序，每个音节取它后面还空着的音里横向最近的；后面没有音了的并进前一个音。
/// 回每个音节挂的音的下标（一个音都没有时为空）。
pub fn align(syl_xs: &[f64], note_xs: &[f64]) -> Vec<usize> {
    if note_xs.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(syl_xs.len());
    let mut next = 0usize;
    for (k, &sx) in syl_xs.iter().enumerate() {
        if next >= note_xs.len() {
            out.push(note_xs.len() - 1);
            continue;
        }
        // 后面还有多少音节：给它们各留一个音（留不够就不留）
        let rest = syl_xs.len() - k - 1;
        let hi = note_xs.len().saturating_sub(rest).max(next + 1);
        let j = (next..hi).min_by(|&a, &b| (note_xs[a] - sx).abs().total_cmp(&(note_xs[b] - sx).abs())).unwrap();
        out.push(j);
        next = j + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn phrases_align_by_sentence() {
        // 句式与第 1 段对不上、总数也差得远 → 对不上
        assert!(super::align_phrases(&[7, 6, 7, 5], &[9, 9, 9, 9], &[]).is_none());
        // 177：后半句读断法不同，并成一组照总数对上
        let g = super::align_phrases(&[7, 6, 7, 5, 7, 8, 3, 12, 9, 3, 3, 3], &[7, 6, 7, 5, 7, 7, 7, 7, 3, 3, 3, 3], &[]).unwrap();
        assert_eq!(&g[..5], &[(0..1, 0..1), (1..2, 1..2), (2..3, 2..3), (3..4, 3..4), (4..5, 4..5)]);
        // 差一字关在组里
        let g = super::align_phrases(&[7, 6, 7, 5], &[7, 5, 7, 5], &[]).unwrap();
        assert_eq!(g, vec![(0..1, 0..1), (1..2, 1..2), (2..3, 2..3), (3..4, 3..4)]);
        // 句读印法不同：两句并一句
        let g = super::align_phrases(&[3, 4, 7], &[7, 7], &[]).unwrap();
        assert_eq!(g, vec![(0..2, 0..1), (2..3, 1..2)]);
        // 收不到强句读处的不算：只能收在第 2 句后
        let g = super::align_phrases(&[3, 4, 7], &[3, 4], &[false, false, true, true]).unwrap();
        assert_eq!(g, vec![(0..1, 0..1), (1..2, 1..2)]);
        assert!(super::align_phrases(&[3, 4, 7], &[3], &[false, false, true, true]).is_none());
        assert_eq!(super::phrase_lens(["每", "地，", "泪", "伤。", "残"]), vec![2, 2, 1]);
    }

    use super::*;

    fn line(s: &str) -> Vec<Ch> {
        s.chars().enumerate().map(|(i, ch)| Ch { ch, x0: i as f64 * 10.0, x1: i as f64 * 10.0 + 8.0 }).collect()
    }

    #[test]
    fn tongue_label_joins_first_word() {
        let r = syllables(&line("(中)等候(啊)"));
        assert_eq!(r.syls.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["(中)等", "候", "(啊)"]);
        assert_eq!(r.syls[0].x, 34.0);
        // 别的单字照旧是词
        assert_eq!(syllables(&line("(啊)主")).syls.len(), 2);
    }

    #[test]
    fn han_with_label_and_punct() {
        let r = syllables(&line("1.哦,千“万”"));
        assert_eq!(r.label.as_deref(), Some("1."));
        let t: Vec<&str> = r.syls.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(t, ["哦，", "千", "“万”"]);
    }

    #[test]
    fn 行中段号并进后一个音节() {
        let t = |s: &str| syllables(&line(s)).syls.into_iter().map(|s| s.text).collect::<Vec<_>>();
        assert_eq!(t("大工。  2. 哦 主"), ["大", "工。", "2.哦", "主"]);
        assert_eq!(t("a-men.  12. Be"), ["a", "men", "12. Be"]);
        // 不带点的、后面没有字的不算
        assert_eq!(t("大工 2 哦"), ["大", "工", "哦"]);
        assert_eq!(t("大工 2."), ["大", "工"]);
        // 贴着前一个词、离后一个词远的是词尾读错的
        assert_eq!(t("da 6.    Glo"), ["da", "Glo"]);
    }

    #[test]
    fn latin_syllables() {
        let r = syllables(&line("3 Je-sus! the name"));
        assert_eq!(r.label.as_deref(), Some("3"));
        let t: Vec<(&str, Syllabic)> = r.syls.iter().map(|s| (s.text.as_str(), s.syllabic)).collect();
        assert_eq!(t, [("Je", Syllabic::Begin), ("sus!", Syllabic::End), ("the", Syllabic::Single), ("name", Syllabic::Single)]);
        let r = syllables(&line("thou - sand"));
        assert_eq!(r.syls.iter().map(|s| s.syllabic).collect::<Vec<_>>(), [Syllabic::Begin, Syllabic::End]);
        let r = syllables(&line("10 for King,The 'Tis"));
        assert_eq!(r.label.as_deref(), Some("1"));
        let t: Vec<&str> = r.syls.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(t, ["O", "for", "King,", "The", "'Tis"]);
    }

    #[test]
    fn align_keeps_order_and_skips_melisma() {
        assert_eq!(align(&[10.0, 52.0, 60.0], &[10.0, 30.0, 50.0, 70.0]), vec![0, 2, 3]);
        // 音不够：多出来的并到最后一个
        assert_eq!(align(&[10.0, 20.0, 30.0], &[10.0, 20.0]), vec![0, 1, 1]);
    }
}
