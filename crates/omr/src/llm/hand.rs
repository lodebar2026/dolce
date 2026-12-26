//! 手写简谱：整页图交视觉 LLM 转写成 123，程序查语法、拍数、歌词对位，有问题带原图、上一稿和问题清单回问。
//!
//! 印刷谱那条路靠字形和几何尺寸，手写的八度点、减时线、歌词逐处都可能错，局部复核（S1–S5）救不过来，所以整页重读：
//! - **不切带**：照片常有歪斜，水平切线会斜穿谱行，把音符和它的点、减时线、歌词分到两张图里；一般手机照片整页就看得清。
//! - **123 只是中间稿**：短、有严格语法，读得回来就能查；成品格式由现有写出端写。
//! - **问题清单只由程序查得出的事实构成**，模型自报的存疑、与本机识别的不同读法都不计数。新稿问题不增加才采用，
//!   谱面本来就不满拍的允许保持原样——为了过检查硬凑，比如实报出来更糟。
//! - 第一问不给模型看本机识别的读法，免得被错误带偏；回问时才作线索（见 [`super::handalign`]）。
use super::acp::Block;
use super::crop::{page_png, GrayRef};
use super::handalign::{align, sung_rows, Conflict, NoteAt, Place, Sung};
use super::{json_array, Answer, Reviewer};
use dolce_model::base::msg::{Msg, MsgArg};
use dolce_model::beatcheck::{check_measure_durations, BeatCheckOptions};
use dolce_model::doc::{Diagnostic, Element, ElementId, MarkType, ScoreDoc};
use dolce_model::formats::abc::lyricslot::{is_lyric_slot, LyricSlotRule};
use dolce_model::formats::abc::parse::parse_123;
use dolce_omr_core::progress::{Hook, CANCELLED};
use dolce_omr_core::sheet::jianpu::RecognizedScore;
use serde::Serialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const PROMPT: &str = include_str!("hand_prompt.md");

/// 整页转写比局部复核慢得多（要写出整首谱）。
const HAND_TIMEOUT: Duration = Duration::from_secs(900);

/// 查出问题后最多回问几轮。
const MAX_RECHECK: usize = 2;

/// 一次最多几页：各页要在同一问里给（反复、歌词段次要通看）。多出来的不悄悄丢，直接报错。
pub const MAX_PAGES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IssueKind {
    /// 程序查出、回问后仍在的（歌词对位、语法）
    Check,
    /// 程序查出、回问后仍不满拍或超拍的小节（编辑器自己也查拍数，开着时不重复列）
    Beat,
    /// 模型自己说看不清的
    Unsure,
    /// 本机识别读成别的音
    Differ,
}

/// 要用户对着原图看一眼的地方。`row` 是谱面第几行（页眉 0），`bar` 是这行第几小节（说不出是 0），都从 1 数。
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub kind: IssueKind,
    pub row: usize,
    pub bar: usize,
    /// 中文说明：回问、命令行用
    pub note: String,
    /// 同一句话给界面的键与参数（按界面语言出）；模型自报的存疑没有，照 `note` 给
    #[serde(skip_serializing_if = "Option::is_none")]
    pub msg: Option<Msg>,
    /// 123 稿里的位置（0 基行、UTF-16 列）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<(u32, u32)>,
}

impl Issue {
    /// 「第 3 行第 2 小节：……」
    pub fn describe(&self) -> String {
        let at = match (self.row, self.bar) {
            (0, _) => "页眉".into(),
            (r, 0) => format!("第 {r} 行"),
            (r, b) => format!("第 {r} 行第 {b} 小节"),
        };
        format!("{at}：{}", self.note)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandResult {
    /// 123 稿
    pub text: String,
    pub issues: Vec<Issue>,
    /// 各音在本机识别里的位置（没有本机结果时为空）
    pub places: Vec<Place>,
    /// 问了几问、其中几问来自缓存、问 agent 花的秒数
    pub asked: usize,
    pub cached: usize,
    pub secs: f64,
    /// 回问中途出错（稿子仍是上一稿）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// 模型自报的存疑用什么语言写。中文界面不加这一句：提示词不变，存着的回答才接着用得上。
fn note_rule(lang: &str) -> &'static str {
    match lang {
        "en" => "\n存疑清单里的 `note` 用英文写（给不懂中文的人看）；谱里的标题、歌词等照原图，不翻译。\n",
        _ => "",
    }
}

/// 转写整首。`pages`：各页灰度原图；`local`：本机识别结果，用来借坐标、互证，没有也照样出稿；`lang`：界面语言（`zh` / `en`）。
pub fn transcribe(rv: &Reviewer, pages: &[GrayRef], local: Option<&RecognizedScore>, lang: &str, hook: Hook) -> Result<HandResult, String> {
    if pages.is_empty() {
        return Err("没有可转写的页".into());
    }
    let images = pages.iter().map(|p| page_png(*p)).collect::<Result<Vec<_>, _>>()?;
    let ask = |text: String| {
        let mut blocks: Vec<Block> = images.iter().map(|p| Block::Png(p.clone())).collect();
        blocks.push(Block::Text(text));
        let r = rv.ask_with(&blocks, HAND_TIMEOUT, &|t| read_answer(t).is_some(), &|| hook.cancelled());
        rv.record(match &r {
            Ok(a) => json!({ "kind": "hand", "cached": a.cached, "secs": a.secs, "answer": a.text }),
            Err(e) => json!({ "kind": "hand", "error": e }),
        });
        r
    };
    run(&ask, local, lang, hook)
}

/// 问答流程本身：`ask` 收提示词、回答案（图由外面配），测试时换成假的。
fn run(ask: &dyn Fn(String) -> Result<Answer, String>, local: Option<&RecognizedScore>, lang: &str, hook: Hook) -> Result<HandResult, String> {
    let total = MAX_RECHECK + 1;
    let (mut asked, mut cached, mut secs) = (0, 0, 0.0);
    let mut once = |k: usize, prompt: String| -> Result<Draft, String> {
        hook.step(k, total, if k == 0 { "AI 转写" } else { "AI 复查" })?;
        let a = ask(prompt + note_rule(lang))?;
        if hook.cancelled() {
            return Err(CANCELLED.into());
        }
        asked += 1;
        cached += usize::from(a.cached);
        secs += a.secs;
        let (text, unsure) = read_answer(&a.text).ok_or("AI 的回答里没有可读的谱")?;
        Ok(Draft::new(text, unsure, local))
    };
    let mut best = once(0, PROMPT.to_string())?;
    let mut warning = None;
    for k in 1..=MAX_RECHECK {
        if best.problems.is_empty() {
            break;
        }
        match once(k, recheck_prompt(&best)) {
            Ok(d) => {
                let (old, new) = (best.problems.len(), d.problems.len());
                if new <= old {
                    best = d;
                }
                // 没有进展就不再问：要么谱面本来如此，要么它看不出来
                if new >= old {
                    break;
                }
            }
            Err(e) if e == CANCELLED => return Err(e),
            Err(e) => {
                warning = Some(e);
                break;
            }
        }
    }
    hook.step(total, total, "AI 转写")?;
    let mut issues = best.problems;
    issues.extend(best.unsure);
    issues.extend(best.differ);
    issues.sort_by_key(|i| (i.row, i.bar));
    Ok(HandResult { text: best.text, issues, places: best.places, asked, cached, secs, warning })
}

struct Draft {
    text: String,
    problems: Vec<Issue>,
    unsure: Vec<Issue>,
    differ: Vec<Issue>,
    places: Vec<Place>,
}

impl Draft {
    fn new(text: String, unsure: Vec<(usize, usize, String)>, local: Option<&RecognizedScore>) -> Draft {
        let doc = parse_123(&text);
        let rows = sung_rows(&doc);
        let problems = check(&text, &doc, &rows);
        let (places, conflicts) = local.map(|s| align(&rows, s)).unwrap_or_default();
        let at = |row: usize, bar: usize, nth: usize| {
            let r = rows.get(row.wrapping_sub(1))?;
            r.iter().find(|s| s.at.bar == bar && s.at.nth == nth).or(r.first()).map(|s| (s.line, s.col))
        };
        let unsure = unsure.into_iter().map(|(row, bar, note)| Issue { kind: IssueKind::Unsure, at: at(row, bar, 1), row, bar, note, msg: None }).collect();
        let differ = conflicts
            .into_iter()
            .map(|Conflict { at: NoteAt { row, bar, nth }, ours, local }| Issue {
                kind: IssueKind::Differ,
                row,
                bar,
                note: format!("第 {nth} 个音写的是 {}，本机识别读成 {}", digit_name(ours), digit_name(local)),
                msg: Some(Msg::new("omr.hand.differ").arg("nth", nth as f64).arg("ours", digit_name(ours)).arg("local", digit_name(local))),
                at: at(row, bar, nth),
            })
            .collect();
        Draft { text, problems, unsure, differ, places }
    }
}

fn digit_name(d: u8) -> String {
    if d == 9 { "X".into() } else { d.to_string() }
}

/// 回答 → 123 稿与自报的存疑（行、小节、说明）。没有完整的谱（没写完、报错的提示）回 None。
fn read_answer(answer: &str) -> Option<(String, Vec<(usize, usize, String)>)> {
    let mut rest = answer;
    let mut found = None;
    while let Some(a) = rest.find("```") {
        let body = &rest[a + 3..];
        // 围栏标记后面到行尾是语言名；没有收尾的围栏 = 没写完
        let Some(start) = body.find('\n') else { break };
        let Some(end) = body[start..].find("```") else { break };
        let block = body[start..start + end].trim();
        rest = &body[start + end + 3..];
        if !sung_rows(&parse_123(block)).is_empty() && block.lines().any(|l| l.starts_with("K:") || l.starts_with("M:") || l.starts_with("T:")) {
            found = Some(block.to_string() + "\n");
            break;
        }
    }
    let text = found?;
    let num = |v: &serde_json::Value| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok()).unwrap_or(0) as usize;
    let unsure = json_array(rest)
        .unwrap_or_default()
        .iter()
        .filter_map(|v| Some((num(&v["row"]), num(&v["bar"]), v["note"].as_str()?.trim().to_string())))
        .filter(|u| !u.2.is_empty())
        .collect();
    Some((text, unsure))
}

fn recheck_prompt(d: &Draft) -> String {
    let list = |v: &[Issue]| v.iter().enumerate().map(|(i, p)| format!("{}. {}", i + 1, p.describe())).collect::<Vec<_>>().join("\n");
    let mut s = format!(
        "{PROMPT}\n## 这次是复查\n下面是你上一稿：\n```123\n{}```\n\n程序查出这些地方对不上：\n{}\n\n\
         请对着图重看这些地方：数清数字下面有几道减时线、有没有附点和增时线、小节线在哪、弧线盖住哪几个音、歌词哪个字对哪个音。\
         看错了就改；**谱面本来就是这样的，保持原样**，不要为了让程序满意去凑。没列出的地方不要改动，除非你确实看到写错了。\n",
        d.text,
        list(&d.problems)
    );
    if !d.differ.is_empty() {
        s += &format!("\n另有一套识别程序在这些地方读得不同。它认手写常常出错，只当提醒，以图为准：\n{}\n", list(&d.differ));
    }
    s + "\n按上面的回答格式给出改好的**完整**一稿。\n"
}

/// 程序查得出的问题：语法、拍数、歌词对位。
fn check(text: &str, doc: &ScoreDoc, rows: &[Vec<Sung>]) -> Vec<Issue> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<Issue> = doc.diagnostics.iter().map(|d| syntax_issue(d, rows, &lines)).collect();
    let by_id: HashMap<ElementId, &Sung> = rows.iter().flatten().map(|s| (s.id, s)).collect();
    for b in check_measure_durations(doc, &BeatCheckOptions::default()) {
        let notes: Vec<&Sung> = b.ids.iter().filter_map(|id| by_id.get(id).copied()).collect();
        let (Some(first), Some(last)) = (notes.first(), notes.last()) else { continue };
        let (on, key) = if last.line == first.line { ("", "omr.hand.beat") } else { ("（跨到下一行）", "omr.hand.beatAcross") };
        let (want, got, raw) = (num(b.want), num(b.got), excerpt(&lines, &notes));
        out.push(Issue {
            kind: IssueKind::Beat,
            row: first.at.row,
            bar: first.at.bar,
            note: format!("这小节{on}应有 {want} 拍（四分音符为 1 拍），现在是 {got} 拍：`{raw}`"),
            msg: Some(Msg::new(key).arg("want", want).arg("got", got).arg("raw", raw)),
            at: Some((first.line, first.col)),
        });
    }
    out.extend(short_lyrics(doc, rows, &lines));
    out.sort_by_key(|i| (i.row, i.bar));
    out
}

fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// 这几个音的原文（跨行的两段用 `$` 隔开）。
fn excerpt(lines: &[&str], notes: &[&Sung]) -> String {
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < notes.len() {
        let line = notes[i].line;
        let e = notes[i..].iter().position(|s| s.line != line).map_or(notes.len(), |k| i + k);
        let u: Vec<u16> = lines.get(line as usize).unwrap_or(&"").encode_utf16().collect();
        let to = ((notes[e - 1].col + notes[e - 1].len) as usize).min(u.len());
        out.push(String::from_utf16_lossy(&u[(notes[i].col as usize).min(to)..to]));
        i = e;
    }
    out.join(" $ ")
}

fn show(v: &MsgArg) -> String {
    match v {
        MsgArg::Str(s) => s.clone(),
        MsgArg::Num(n) => num(*n),
        MsgArg::Msg(m) => m.key.clone(),
    }
}

/// 解析诊断 → 问题。文案照着界面里同键的说法写短，没列的键带参数原样给（模型看得懂出错行原文就够）。
fn syntax_issue(d: &Diagnostic, rows: &[Vec<Sung>], lines: &[&str]) -> Issue {
    let line = d.source.line;
    // 歌词行归它上面那行曲谱
    let row = rows.iter().take_while(|r| r.first().is_some_and(|s| s.line <= line)).count();
    let here = row.checked_sub(1).map(|r| &rows[r]).filter(|r| r[0].line == line);
    let bar = here.and_then(|r| r.iter().rfind(|s| s.col <= d.source.column)).map_or(0, |s| s.at.bar);
    let arg = |k: &str| d.msg.args.iter().find(|a| a.0 == k).map(|a| show(&a.1)).unwrap_or_default();
    let what = match d.msg.key.trim_start_matches("diag.") {
        "j123.lyricOverflow" => format!("第 {} 条歌词比这行的音多 {} 个字", arg("verse"), arg("left")),
        "j123.extraParen" => "多了一个 `)`".into(),
        "j123.tupletOpen" => "三连音缺 `)`".into(),
        "j123.emptySlur" => "弧线里没有音".into(),
        "j123.orphanSustain" => "增时线前面没有音".into(),
        "j123.badChordGroup" => format!("方括号 `{}` 写法不对", arg("text")),
        "abc.badChar" => format!("认不出的记号 `{}`", arg("ch")),
        "abc.badChord" => format!("看不懂的和弦名 `{}`", arg("body")),
        "badKey" => format!("看不懂的调号 {}", arg("v")),
        "badTime" => format!("看不懂的拍号 {}", arg("v")),
        key => {
            let args: Vec<String> = d.msg.args.iter().map(|a| format!("{}={}", a.0, show(&a.1))).collect();
            format!("写法有误（{key} {}）", args.join(" "))
        }
    };
    let raw = lines.get(line as usize).copied().unwrap_or("").trim();
    let msg = Msg::new("omr.hand.syntax").arg("what", d.msg.clone()).arg("raw", raw);
    Issue { kind: IssueKind::Check, row, bar, note: format!("{what}，出在：`{raw}`"), msg: Some(msg), at: Some((line, d.source.column)) }
}

/// 歌词比音少：一条歌词写完了，后面还有音既没有字、也没有写 `_` 或 `/`。
/// 弧线里起头以外的音不算（行末一字多音省掉 `_` 是允许的写法）；整行都没有词的不报（前奏、间奏）。
fn short_lyrics(doc: &ScoreDoc, rows: &[Vec<Sung>], lines: &[&str]) -> Vec<Issue> {
    let mut words: HashMap<ElementId, Vec<usize>> = HashMap::new();
    let mut slots: HashSet<ElementId> = HashSet::new();
    let mut held: HashSet<ElementId> = HashSet::new();
    for song in &doc.songs {
        let Some(part) = song.parts.first() else { continue };
        let els: Vec<&Element> = part.measures.iter().flat_map(|m| &m.elements).collect();
        let index: HashMap<ElementId, usize> = els.iter().enumerate().filter_map(|(i, e)| if let Element::Chord(c) = e { Some((c.id, i)) } else { None }).collect();
        for e in &els {
            let Element::Chord(c) = e else { continue };
            if is_lyric_slot(e, LyricSlotRule::J123, c.voice) {
                slots.insert(c.id);
                words.insert(c.id, c.lyrics.iter().flatten().map(|l| l.number as usize).collect());
            }
        }
        for m in song.marks.iter().filter(|m| matches!(m.kind, MarkType::Slur | MarkType::Tied)) {
            let (Some(&a), Some(&b)) = (index.get(&m.start), index.get(&m.end)) else { continue };
            for e in els.iter().take(b + 1).skip(a + 1) {
                if let Element::Chord(c) = e {
                    held.insert(c.id);
                }
            }
        }
    }
    let mut out = vec![];
    for row in rows {
        let slots: Vec<&Sung> = row.iter().filter(|s| slots.contains(&s.id)).collect();
        let below = lines.iter().skip(row[0].line as usize + 1);
        let verses = below.take_while(|l| l.starts_with("w:") || l.starts_with("+:") || l.starts_with('%') || l.trim().is_empty()).filter(|l| l.starts_with("w:"));
        for (v, w) in verses.enumerate() {
            let last = slots.iter().rposition(|s| words[&s.id].contains(&(v + 1)));
            let Some(last) = last else { continue };
            if w.trim_end().ends_with('/') {
                continue;
            }
            let left: Vec<&&Sung> = slots[last + 1..].iter().filter(|s| !held.contains(&s.id)).collect();
            // 几段合用的词只印在第一条下：别的段到合用处为止是照谱面写的。余下的音只在一个小节里时
            // 更像数漏了一两个字，照报——误报只多问一次，漏报就错过了
            let shared = v > 0 && left.first().zip(left.last()).is_some_and(|(a, b)| a.at.bar != b.at.bar) && left.iter().any(|s| words[&s.id].contains(&1));
            if shared {
                continue;
            }
            if let Some(s) = left.first() {
                out.push(Issue {
                    kind: IssueKind::Check,
                    row: s.at.row,
                    bar: s.at.bar,
                    note: format!("第 {} 条歌词写完后，这行末尾还有 {} 个音没有字（一字多音要写 `_`，没有词的音写 `/`）：`{}`", v + 1, left.len(), w.trim()),
                    msg: Some(Msg::new("omr.hand.shortLyrics").arg("verse", (v + 1) as f64).arg("left", left.len() as f64).arg("raw", w.trim())),
                    at: Some((s.line, s.col)),
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn problems(text: &str) -> Vec<Issue> {
        Draft::new(text.into(), vec![], None).problems
    }

    /// 提示词里自编的例子要过得了自己的检查，不然等于教模型写错
    #[test]
    fn prompt_example_is_clean() {
        let at = PROMPT.find("自编的例子").unwrap();
        let (text, _) = read_answer(&PROMPT[at..]).unwrap();
        assert_eq!(problems(&text), []);
        let rows = sung_rows(&parse_123(&text));
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn reads_answer() {
        let a = "好的\n```123\nT:甲\nM:4/4\n1 2 3 4 |]\n```\n说明\n```json\n[{\"row\": 1, \"bar\": \"1\", \"note\": \"第 2 个音像 7\"}]\n```";
        let (text, unsure) = read_answer(a).unwrap();
        assert_eq!(text, "T:甲\nM:4/4\n1 2 3 4 |]\n");
        assert_eq!(unsure, [(1, 1, "第 2 个音像 7".to_string())]);
        assert!(read_answer("额度用完了").is_none());
        assert!(read_answer("```123\nT:甲\nM:4/4\n1 2 3").is_none());
    }

    #[test]
    fn finds_beat_and_lyric_problems() {
        let p = problems("M:4/4\n1 2 3 4 | 5 6 7 | 1 2 3 4 | $\nw:一二三四五六七八九十甲\n1 2 3 4 | 5 6 7 1 |]\nw:一二三四五六七八九\n");
        assert_eq!(p.iter().map(|i| (i.row, i.bar)).collect::<Vec<_>>(), [(1, 2), (2, 0)], "{p:?}");
        assert!(p[0].note.contains("现在是 3 拍：`5 6 7`"), "{p:?}");
        let p = problems("M:4/4\n1 2 3 4 | 5 6 7 1 |]\nw:一二三四五六\n");
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].note.contains("还有 2 个音"), "{p:?}");
    }

    /// 跨行的小节、行末弧内省掉的 `_`、写明没词的 `/`、弱起都不算问题
    #[test]
    fn no_false_alarm() {
        assert_eq!(problems("M:4/4\n5 | 1 2 3 4 | 5 6 $\nw:一二三四五六七\n7 1 | 2 (3 2-) |]\nw:一二三四\n"), []);
        assert_eq!(problems("M:4/4\n1 2 3 4 | 5 6 7 1 |]\nw:一二三四五//\nw:一二三四五六七八\n").len(), 0);
        // 第二段到合用处为止；只差末小节一两个字的照报
        let shared = "M:4/4\n1 2 3 4 | 5 6 7 1 | 1 2 3 4 |]\nw:一二三四五六七八九十甲乙\nw:";
        assert_eq!(problems(&format!("{shared}一二三四\n")), []);
        assert_eq!(problems(&format!("{shared}一二三四五六七八九十\n")).len(), 1);
    }

    fn fake<'a>(answers: &'a [&'a str], seen: &'a RefCell<Vec<String>>) -> impl Fn(String) -> Result<Answer, String> + 'a {
        move |p| {
            seen.borrow_mut().push(p);
            let k = seen.borrow().len() - 1;
            answers.get(k).map(|a| Answer { text: format!("```123\n{a}\n```\n[]"), cached: false, secs: 1.0 }).ok_or("断了".into())
        }
    }

    #[test]
    fn recheck_flow() {
        let good = "M:4/4\n1 2 3 4 | 5 6 7 1 |]";
        let one = "M:4/4\n1 2 3 4 | 5 6 7 1 1 | 1 2 3 4 |]";
        let two = "M:4/4\n1 2 3 4 | 5 6 7 1 1 | 1 2 3 4 4 |]";
        let go = |a: &[&str]| {
            let seen = RefCell::new(vec![]);
            let r = run(&fake(a, &seen), None, "zh", Hook::NONE).unwrap();
            (r, seen.into_inner())
        };
        // 没问题就只问一次
        let (r, seen) = go(&[good]);
        assert_eq!((r.asked, r.issues.len(), seen.len()), (1, 0, 1));
        // 改好了：第二问带上一稿与问题
        let (r, seen) = go(&[one, good]);
        assert_eq!((r.asked, r.issues.len()), (2, 0));
        assert!(seen[1].contains("5 6 7 1 1") && seen[1].contains("第 1 行第 2 小节"));
        // 问题变多：不采用，也不再问
        let (r, _) = go(&[one, two, good]);
        assert_eq!((r.asked, r.issues.len()), (2, 1));
        assert!(r.text.contains("1 1 | 1 2 3 4 |]"));
        // 坚持原样：采用、报给用户
        let (r, _) = go(&[one, one, good]);
        assert_eq!((r.asked, r.issues.len()), (2, 1));
        // 一轮少一个，最多回问两轮
        let (r, _) = go(&[two, one, one, good]);
        assert_eq!((r.asked, r.issues.len()), (3, 1));
        // 回问出错：留上一稿
        let (r, _) = go(&[one]);
        assert_eq!((r.issues.len(), r.warning.as_deref()), (1, Some("断了")));
    }

    /// 英文界面：每一问都交代存疑用英文写；中文界面提示词一字不多（存着的回答接着用）
    #[test]
    fn note_language() {
        let one = "M:4/4\n1 2 3 4 | 5 6 7 1 1 | 1 2 3 4 |]";
        let ask = |lang: &str| {
            let seen = RefCell::new(vec![]);
            run(&fake(&[one, one], &seen), None, lang, Hook::NONE).unwrap();
            seen.into_inner()
        };
        let (zh, en) = (ask("zh"), ask("en"));
        assert_eq!((zh[0].as_str(), zh.len(), en.len()), (PROMPT, 2, 2));
        assert!(en.iter().zip(&zh).all(|(e, z)| e.strip_prefix(z.as_str()) == Some(note_rule("en"))));
    }

    /// 程序查出的都带键与参数，界面按自己的语言出
    #[test]
    fn issues_carry_keys() {
        let keys = |text: &str| problems(text).iter().map(|i| i.msg.as_ref().unwrap().key.clone()).collect::<Vec<_>>();
        assert_eq!(keys("M:4/4\n1 2 3 4 | 5 6 7 | 1 2 3 4 |]\n"), ["omr.hand.beat"]);
        assert_eq!(keys("M:4/4\n1 2 3 4 | 5 6 7 1 |]\nw:一二三四五六\n"), ["omr.hand.shortLyrics"]);
        let p = problems("M:4/4\n1 2 3 4 | 5 6 7 1 |]\nw:一二三四五六七八九\n");
        let j = serde_json::to_value(&p[0]).unwrap();
        assert_eq!((j["msg"]["key"].as_str(), j["msg"]["args"]["what"]["key"].as_str()), (Some("omr.hand.syntax"), Some("diag.j123.lyricOverflow")), "{j}");
    }
}
