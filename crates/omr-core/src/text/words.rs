//! 速度与节拍器、跳转、表情术语、力度的词表与判据。纯文本。
use regex::Regex;
use std::sync::LazyLock;

/// 节拍器记号（`♩ = 72`、`J=c.78`：音符字形读成一两个字母）。
static METRO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[=＝]\s*(c(?:a|irca)?\s*\.?\s*)?(\d ?\d ?\d?)").unwrap());
/// 表情与速度术语。
static TERM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(rit|rall|riten|ritard|accel|tempo|cresc|decresc|dim|poco|molto|dolce|legato|unis|unison|solo|tutti|div|sim|sub|piu|meno|mosso|espress|cantabile|sost|marc|stacc|fine|coda|segno|slower|faster|broadly|andante|allegro|allegretto|moderato|adagio|largo|lento|maestoso|vivace|presto|pizz|arco)\b|\bd\. ?[sc]\b").unwrap()
});
/// 五线谱谱面上另有的表情词：缩写（`espr.`、`Ped.`）、弦乐指明弦的 `sul G`，与英文副词（诗歌本、合唱谱的「Gently」「Freely」）。
/// 英文副词也是常见的歌词词，只在五线谱路线（文字带分得出谱表上下的记号行）连同 [`TERM`] 一起用（[`has_staff_term`]）。
static EXPR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(espr|expr|pedal|ped|delicately|sul|freely|harmonically|gently|smoothly|quietly|tenderly|prayerfully|reverently|majestically|expressively|gradually|flowing|joyful|joyfully|joyously|steady|moderately|expression|rubato|simile|descant|parts|marcato|allargando|ritardando|sostenuto|diminuendo|crescendo|anima|slowing|smoother|accented|broaden|broader|forcefully|rejoicing|building|stagger|quicken|cappella|driving|section|rehearsal|jubilation|intempo)\b|\b(?:bring out|cue notes?|optional repeat|with intensity|second (?:time|group)|first group|s?tagger breathing|a tempp|moving ahead|solo voice|great expression)\b|\b(?:1st|2nd|3rd|both) times?\b").unwrap()
});
/// 声部名（「Women」「Soprano 1」「Tenor & Bass」「A few sopranos」「Sopranos (or all women)」、分两队唱的「Choir I: Sop. and Ten.」），与间奏（谱上也有印作「Interelude」的）。
static PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:a few |all |solo )?(?:women|men|sopranos?|altos?|tenors?|bass(?:es)?|baritones?)(?: ?[1-4]| i{1,3})?(?: ?[&+,/] ?(?:women|men|sopranos?|altos?|tenors?|bass(?:es)?|baritones?)(?: ?[1-4]| i{1,3})?)*(?: ?\((?:or )?(?:all )?(?:women|men|sopranos?|altos?|tenors?|bass(?:es)?)\))?|intere?lude|choir (?:i{1,3}|[1-3]) ?:?(?: ?(?:and |[&,] ?)?(?:sop|soprano|alto|ten|tenor|bass)s?\.?)*)$").unwrap()
});
/// 整串是乐器进出的提示：带正负号的缩写（「+Tpt.」「-fl.」，加进来 / 停下），或单独一个首字母大写的乐器名（「Flute」）、带点的缩写（「Vln.」）。
/// 不带点、不带号的缩写只有两三个字母，分不出是不是碎墨，不收。
static INSTRUMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[+\-–−] ?(?i:tpts?|trp?t?s?|tbns?|hns?|horns?|fls?|flutes?|obs?|oboes?|cls?|bsns?|vlns?|violins?|vlas?|violas?|vcs?|cellos?|db|str|strings|brass|org|organ|pno|piano|perc|timp|hdbls?|(?:[bc]b?|eb)[. ]*inst|bass|tenor|alto|sop)\.?|(?:Flute|Oboe|Clarinet|Bassoon|Trumpet|Trombone|Horn|Violin|Viola|Cello|Organ|Percussion|Timpani|Handbells)s?(?: ?[1-3]| I{1,3})?\.?|(?:Tpt|Tbn|Hn|Fl|Ob|Cl|Bsn|Vln|Vla|Vc|Perc|Timp|Org|Pno)\.)$").unwrap()
});
/// 演唱提示的开头：第几遍、第几节谁来唱（「1st verse - SA unison」「2nd time only」「Verse 2: CHOIR Parts」「3-part Round」），
/// 或声部、全体后面紧跟着齐唱 / 分部（「ALL unison」「TB-unison」「CHOIR parts」）。斜体的「1st」OCR 常读成「Ist」「lst」。
/// 光看「all」「only」「verse」分不出歌词，要与遍次的序数、齐唱分部这些词连着才算。
static SING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[\s*(]*(?:(?:[1il]st|2nd|3rd|both) ?(?:times?|verses?)\b|verse ?\d\s*[:\-–]|\d[ -]?parts?\b|part ?(?:\d|i{1,3})\b|(?:(?:all|choir|ladies|women|men|sopranos?|altos?|tenors?|bass(?:es)?|s\.? ?a\.?(?: ?t\.? ?b\.?)?|t\.? ?b\.?)[\s:–-]*)+(?:unison|unis|parts)\b)").unwrap()
});
/// 序数「1st」读成字母开头的「Ist」「lst」。
static FIRST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[Il]st( ?(?:times?|verses?)\b)").unwrap());
static DYNAMIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(ppp|pp|p|mp|mf|fff|ff|f|sfz|sf|fz|fp)$").unwrap());
static JUMP_MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:D\.?\s*[SC]\b.*|fine\.?|to\s*coda.*|coda)$").unwrap());

/// 节拍器：每分钟多少拍、带不带 `c.`。
pub fn metronome(text: &str) -> Option<(u32, bool)> {
    if text.chars().any(crate::text::chars::is_han) {
        return None;
    }
    let c = METRO.captures(text)?;
    let n: u32 = c[2].replace(' ', "").parse().ok()?;
    (30..=260).contains(&n).then_some((n, c.get(1).is_some()))
}

/// 节拍器写成一段区间的（`♩ = 120-126`），后一个数。
pub fn metronome_to(text: &str) -> Option<u32> {
    static RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[=＝]\s*(?:c(?:a|irca)?\s*\.?\s*)?(\d{2,3})\s*[-–—~]\s*(\d{2,3})\b").unwrap());
    let c = RANGE.captures(text)?;
    let (a, z): (u32, u32) = (c[1].parse().ok()?, c[2].parse().ok()?);
    (a < z && z <= 260).then_some(z)
}

/// 含表情 / 速度术语。
pub fn has_term(text: &str) -> bool {
    TERM.is_match(text)
}

/// 含表情 / 速度术语，连同五线谱谱面上的表情缩写与英文表情副词（`EXPR`）。
pub fn has_staff_term(text: &str) -> bool {
    TERM.is_match(text) || EXPR.is_match(text)
}

/// 以演唱提示开头（`SING`）：哪一遍、哪一节、哪些声部怎么唱。
pub fn sing_direction(text: &str) -> bool {
    SING.is_match(text)
}

/// 含「by 姓名」的署名（「Open Our Eyes by Bob Cull」「Words by WILLIAM R. FEATHERSTONE」）：`by` 后面连着两个以上大写开头的词，到段尾为止（或接着节拍器）。
/// 歌词里的「by whom」「by the pow'r」不成立。
pub fn byline(text: &str) -> bool {
    static BY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[^A-Za-z])[Bb][Yy] ?:? ?[A-Z][A-Za-z.'’-]*(?: ?[A-Z][A-Za-z.'’-]*)+(?:$| [^ ]{0,3}=)").unwrap());
    BY.is_match(text.trim())
}

/// 夹着生卒年份的（「…Christopher Wordsworth (1807-1885).」）是署名、出处说明，不是歌词：歌词里没有年份区间。
pub fn lifespan(text: &str) -> bool {
    static YEARS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b1[4-9]\d\d ?[-–—] ?(?:1[4-9]|20)\d\d\b").unwrap());
    YEARS.is_match(text)
}

/// 整串是几个乐器进出的提示排在一起（「-Tpt. +Tpt.」），旁边的重音、符尾读成的单个字母不算。
pub fn instrument_row(text: &str) -> bool {
    let toks: Vec<&str> = text.split_whitespace().collect();
    let cue = |t: &str| t.starts_with(['+', '-', '–', '−']) && instrument(t);
    toks.iter().any(|t| cue(t)) && toks.iter().all(|t| cue(t) || t.chars().count() == 1)
}

/// 整串是伴奏唱片的轨号（「CD:35」）：连唱谱在每支曲子的起头标一个。
pub fn cue_track(text: &str) -> bool {
    static CUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^CD ?: ?\d{1,3}$").unwrap());
    CUE.is_match(text.trim())
}

/// 整串是乐器进出的提示（`INSTRUMENT`）。
pub fn instrument(text: &str) -> bool {
    INSTRUMENT.is_match(text.trim())
}

/// 等号前那一截像一句速度提示（「Ballad」「With thanksgiving」「Leisurely; not rushed」）：首字母大写，全是拉丁词与句读，
/// 有四个以上字母连着的词。只该拿去问紧贴在节拍器前面的字——印在那里的就是速度提示，不必是认得的术语。
pub fn tempo_phrase(text: &str) -> bool {
    let t = text.trim();
    t.starts_with(|c: char| c.is_ascii_uppercase())
        && t.chars().all(|c| c.is_ascii_alphabetic() || " ,.;!'’-".contains(c))
        && t.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w.len() >= 4)
}

/// 指示里读错的改回来：序数（「Ist verse」→「1st verse」），斜体词头那一笔读丢的「oco」（→「poco」）。
pub fn fix_ordinal(text: &str) -> String {
    static WORN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\boco ?(rit|a|cresc|dim)").unwrap());
    WORN.replace_all(&FIRST.replace_all(text, "1st$1"), "poco $1").into_owned()
}

/// 整串是合唱声部的缩写标签（`S.A.`、`TB`、`S. A. T. B.`）：两个以上不重复的声部字母，或一个带点的字母。
/// 单独一个不带点的 `A`、`B` 与和弦分不开，不算。
pub fn voice_label(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(char::is_ascii_alphabetic).collect();
    text.chars().all(|c| matches!(c, 'S' | 'A' | 'T' | 'B' | '.' | ' ')) && (letters.len() >= 2 || letters.len() == 1 && text.trim().ends_with('.')) && letters.iter().enumerate().all(|(i, c)| !letters[..i].contains(c))
}

/// OCR 读的字里的声部缩写标签（`S.A.`、`TB`）：比 [`voice_label`] 严——两个以上字母、照高到低的次序、女高或男高起头，
/// 和弦（`A B`）与大写的 `AT`、`AS` 都不成立。
pub fn voice_label_ocr(text: &str) -> bool {
    let at: Vec<usize> = text.chars().filter_map(|c| "SATB".find(c)).collect();
    voice_label(text) && at.len() >= 2 && at.windows(2).all(|w| w[0] < w[1]) && (at[0] == 0 || at[0] == 2)
}

/// 一段文字指示是不是从开头就写着：头一个词是术语、声部标签，或是 `a tempo`、`1st time`。
pub fn leads_direction(text: &str) -> bool {
    static TWO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:a ?tempo|(?:1st|2nd|3rd|both) times?)\b").unwrap());
    let head: String = text.chars().take_while(|c| !c.is_whitespace() && !",;()".contains(*c)).collect();
    TWO.is_match(text) || sing_direction(text) || has_staff_term(&head) || voice_label_ocr(&head)
}

/// 整串是声部名或间奏提示：交出写法（`&` 两边补上空格——词间的窄空白 OCR 常读丢）。英文歌词里也有「men」，只认首字母大写的。
pub fn part_name(text: &str) -> Option<String> {
    let t = text.trim();
    if !t.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    if PART.is_match(t) {
        return Some(t.split('&').map(str::trim).collect::<Vec<_>>().join(" & "));
    }
    // 粗体大字的字距宽，词里多读出空格（「Tenor & B ass」）：并起来再认
    let tight: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    (t.contains('&') && PART.is_match(&tight)).then(|| tight.replace('&', " & "))
}

/// 整串是力度记号（小写比）。
pub fn dynamic(text: &str) -> Option<&'static str> {
    let t: String = text.chars().filter(|c| !c.is_whitespace() && *c != '.').collect::<String>().to_lowercase();
    const ALL: [&str; 12] = ["ppp", "pp", "p", "mp", "mf", "fff", "ff", "f", "sfz", "sf", "fz", "fp"];
    DYNAMIC.is_match(&t).then(|| ALL.into_iter().find(|d| *d == t)).flatten()
}

/// 跳转记号的种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Jump {
    DalSegno,
    DaCapo,
    Fine,
    ToCoda,
    Coda,
}

/// 整串是跳转记号（`D.S. al Fine`、`D.C.`、`Fine`、`To Coda`）。
pub fn jump(text: &str) -> Option<Jump> {
    let t = text.trim();
    if !JUMP_MARK.is_match(t) {
        return None;
    }
    let l = t.to_lowercase();
    Some(if l.starts_with("fine") {
        Jump::Fine
    } else if l.starts_with("to") {
        Jump::ToCoda
    } else if l.starts_with("coda") {
        Jump::Coda
    } else if l.replace(['.', ' '], "").starts_with("ds") {
        Jump::DalSegno
    } else {
        Jump::DaCapo
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(metronome("J=c.78"), Some((78, true)));
        assert_eq!(metronome("♩ = 110"), Some((110, false)));
        assert_eq!(metronome("1=C"), None);
        assert_eq!(metronome_to("(♩=ca. 120-126)"), Some(126));
        assert_eq!(metronome_to("♩=80"), None);
        assert!(voice_label_ocr("S.A.") && voice_label_ocr("TB") && !voice_label_ocr("AT") && !voice_label_ocr("A B") && !voice_label_ocr("S."));
        assert!(leads_direction("a tempo") && leads_direction("unis.") && leads_direction("S.A. unison") && !leads_direction("a child"));
        for t in ["Ist verse-SA-unison", "2nd time only", "Verse 2: CHOIR Parts", "3-part Round", "Part 2 mf", "(part 3", "TB-unison", "All Men-unison", "T.B.Unison p"] {
            assert!(sing_direction(t), "{t}");
        }
        for t in ["all the earth", "Men of God", "is thy verse", "Sabbath", "All part of me", "first time"] {
            assert!(!sing_direction(t), "{t}");
        }
        assert_eq!(fix_ordinal("Ist time-SOLO"), "1st time-SOLO");
        assert_eq!(dynamic("mf"), Some("mf"));
        assert_eq!(dynamic("me"), None);
        assert_eq!(jump("D.S. al Fine"), Some(Jump::DalSegno));
        assert_eq!(jump("D.C."), Some(Jump::DaCapo));
        assert_eq!(jump("Fine"), Some(Jump::Fine));
        assert_eq!(jump("Finely"), None);
        assert_eq!(part_name("Soprano&Alto").as_deref(), Some("Soprano & Alto"));
        assert_eq!(part_name("Soprano 1").as_deref(), Some("Soprano 1"));
        assert_eq!(part_name("A few sopranos").as_deref(), Some("A few sopranos"));
        assert_eq!(part_name("Tenor&B ass").as_deref(), Some("Tenor & Bass"));
        assert_eq!(part_name("Choir II: Alto,Bass").as_deref(), Some("Choir II: Alto,Bass"));
        assert_eq!(part_name("Sopranos(or all women)").as_deref(), Some("Sopranos(or all women)"));
        assert!(part_name("Choir of angels").is_none() && cue_track("CD:35") && !cue_track("CD"));
        assert!(byline("Open Our Eyes by Bob Cull") && byline("Words by WILLIAM R. FEATHERSTONE") && !byline("saved by the Lamb") && !byline("by God"));
        assert_eq!(part_name("men"), None);
        assert_eq!(part_name("Men of God"), None);
        assert!(has_term("poco rit.") && has_term("D.S.") && !has_term("praise") && !has_term("divine"));
    }
}
