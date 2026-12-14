//! **S5 文字（歌词换字）**：OCR 读错的歌词字，多半是形近字（「祢 / 你」「裏 / 裹」），OCR 自己的前几名里就有对的那个。
//!
//! 出题：逐行歌词（汉字行；拉丁词行不问）按识别切出的音节范围从源图裁一条，重新交 OCR 排逐字前 K 名（[`RANK_K`]，走 OCR 缓存）。
//! 排出的字数与这一行识别的汉字数对不上的整行不问（对不上号）。逐字看：OCR 这回读出的字与识别的不同、或第二名的分
//! 够得上第一名的 [`CLOSE`] 倍的，算拿不准。一行有拿不准的字才问：裁图上方按字的 x 标号，文字列出整行读法、
//! 各号现在的字与 OCR 前几名，要它照谱面写出那个字（繁简照印的）。
//!
//! **简谱**（[`review_jianpu`]）：识别时已给每个歌词汉字挂了 OCR 前几名与字框（`JpNum::lyric_alts`），不用重排；
//! 同一判据挑字（首选不是现在的字、或第二名接近），按 (谱行, 段) 一问。答案折成换字约束
//! （`dolce_omr_core::todoc::reflyrics::LyricFix`，建模前落到识别结果上）。裁图取识别用的拼页灰度图（坐标同结果）。
//!
//! 验收：回答的字必须在这个位置 OCR 的前 [`RANK_K`] 名里（OCR 认可是这个字形的候选），否则不收；收了折成 `Op::Text`
//! （拼好的乐谱里这个音节的字串里把那个字换掉；乐谱里那个音节已不含原字——别处改过——的不改）。
use super::acp::Block;
use super::crop::{self, GrayRef};
use super::{json_array, Reviewer};
use dolce_omr_core::image::Rect;
use dolce_omr_core::ocr::cache::CachedOcr;
use dolce_omr_core::ocr::surface::Gray;
use dolce_omr_core::sheet::jianpu::RecognizedScore;
use dolce_omr_core::sheet::result::Rid;
use dolce_omr_core::todoc::reflyrics::{apply_lyric_fixes, LyricFix};
use dolce_omr_staff::session::{Op, Session};
use serde_json::json;

/// OCR 每字排前几名（验收也只认这几名）。
pub const RANK_K: usize = 8;
/// 第二名的分到第一名的这么多倍就算拿不准。
pub const CLOSE: f32 = 0.15;
/// 出题时每字列给 LLM 看的前几名。
const SHOW: usize = 5;

fn cjk(c: char) -> bool {
    matches!(c, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '\u{f900}'..='\u{faff}')
}

fn one_cjk(s: &str) -> Option<char> {
    let mut it = s.chars();
    let c = it.next()?;
    (it.next().is_none() && cjk(c)).then_some(c)
}

/// 一个拿不准的字。
#[derive(Clone, Debug)]
pub struct Doubtful {
    /// 第几个音节、音节里第几个字（按 char 数）。
    pub syl: usize,
    pub at: usize,
    pub now: char,
    /// OCR 前 K 名（只留单个汉字）。
    pub alts: Vec<char>,
    /// 字中心 x（核对坐标）。
    pub x: f64,
}

/// 一问：一行歌词。
#[derive(Clone, Debug)]
pub struct Target {
    pub pi: usize,
    pub si: usize,
    pub line: usize,
    pub text: String,
    /// 各音节的识别 id 与字。
    pub syls: Vec<(Rid, String)>,
    pub doubts: Vec<Doubtful>,
    /// 裁图范围（核对坐标）。
    pub view: Rect,
}

/// 从源图裁一条（核对坐标）。
fn strip(gray: GrayRef, r: Rect) -> Option<Gray> {
    let k = if gray.scale > 0.0 { gray.scale } else { 1.0 };
    let (x0, y0) = ((r.x * k).floor().max(0.0) as usize, (r.y * k).floor().max(0.0) as usize);
    let (x1, y1) = ((((r.x + r.w) * k).ceil() as usize).min(gray.w), (((r.y + r.h) * k).ceil() as usize).min(gray.h));
    if x1 <= x0 + 2 || y1 <= y0 + 2 {
        return None;
    }
    let mut g = Gray::new(x1 - x0, y1 - y0, 255);
    for y in y0..y1 {
        g.data[(y - y0) * g.w..(y - y0 + 1) * g.w].copy_from_slice(&gray.data[y * gray.w + x0..y * gray.w + x1]);
    }
    Some(g)
}

/// 全曲要问的各行：(结果页, 页内谱行, 第几行歌词)，按页、谱行、行。
pub fn targets(session: &Session, grays: &[Option<GrayRef>], ocr: &CachedOcr) -> Vec<Target> {
    let ids = dolce_omr_staff::song::numbered_syls(session.pages());
    let mut out = Vec::new();
    for (pi, page) in session.pages().iter().enumerate() {
        let Some(Some(gray)) = grays.get(pi).copied() else { continue };
        let up = page.layout.up;
        for (si, row) in page.text.rows.iter().enumerate() {
            for (li, l) in row.lyrics.iter().enumerate() {
                if l.latin || l.row.syls.is_empty() {
                    continue;
                }
                let Some(rids) = ids.get(pi).and_then(|p| p.get(si)).and_then(|r| r.get(li)) else { continue };
                if rids.len() != l.row.syls.len() {
                    continue;
                }
                let h = (l.y1 - l.y0) / up;
                let (sx0, sx1) = (l.row.syls[0].x / up, l.row.syls.iter().map(|s| (s.x + s.w) / up).fold(f64::MIN, f64::max));
                let r = Rect::new(sx0 - 0.5 * h, l.y0 / up - 0.15 * h, sx1 - sx0 + h, 1.3 * h);
                let Some(g) = strip(gray, r) else { continue };
                let Ok(ranked) = ocr.rank_chars(&g, RANK_K) else { continue };
                // 识别的各汉字（音节, 音节内第几字, 字, 中心 x）
                let mut mine: Vec<(usize, usize, char, f64)> = Vec::new();
                for (j, s) in l.row.syls.iter().enumerate() {
                    let n = s.text.chars().count().max(1);
                    for (a, c) in s.text.chars().enumerate().filter(|(_, c)| cjk(*c)) {
                        mine.push((j, a, c, (s.x + s.w * (a as f64 + 0.5) / n as f64) / up));
                    }
                }
                let theirs: Vec<_> = ranked.iter().filter(|r| one_cjk(&r.ch).is_some()).collect();
                if mine.is_empty() || theirs.len() != mine.len() {
                    continue;
                }
                let mut doubts = Vec::new();
                for (m, t) in mine.iter().zip(&theirs) {
                    let alts: Vec<char> = t.alts.iter().filter_map(|s| one_cjk(s)).collect();
                    let close = t.scores.len() >= 2 && t.scores[1] >= CLOSE * t.scores[0];
                    if (one_cjk(&t.ch) != Some(m.2) || close) && alts.len() >= 2 {
                        doubts.push(Doubtful { syl: m.0, at: m.1, now: m.2, alts, x: m.3 });
                    }
                }
                if doubts.is_empty() {
                    continue;
                }
                let text: String = l.row.syls.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join("");
                let syls = rids.iter().copied().zip(l.row.syls.iter().map(|s| s.text.clone())).collect();
                // 只裁这一行：歌词几段上下挨着，多带一点邻行，标号的竖线就穿过上一行、对错行
                let view = Rect::new(r.x - h, l.y0 / up - 0.05 * h, r.w + 2.0 * h, 1.1 * h);
                out.push(Target { pi, si, line: li, text, syls, doubts, view });
            }
        }
    }
    out
}

/// 出一问：图与文字。
pub fn question(t: &Target, grays: &[Option<GrayRef>]) -> Option<Vec<Block>> {
    let gray = (*grays.get(t.pi)?)?;
    // 字高放到约 40 像素
    let zoom = (40.0 / (t.view.h / 1.1)).clamp(0.5, 4.0);
    let labels: Vec<(usize, f64)> = t.doubts.iter().enumerate().map(|(k, d)| (k + 1, d.x)).collect();
    let png = crop::render_labeled(gray, t.view, zoom, &labels).ok()?;
    let mut list = String::new();
    for (k, d) in t.doubts.iter().enumerate() {
        let shown: Vec<String> = d.alts.iter().take(SHOW).map(|c| c.to_string()).collect();
        list.push_str(&format!("#{}: read as \"{}\"; the OCR also considered: {}\n", k + 1, d.now, shown.join(" ")));
    }
    Some(vec![Block::Text(prompt_text(&t.text, &list)), Block::Png(png)])
}

/// 题面（五线谱、简谱同一份）：整行读法与各号的候选。
fn prompt_text(line: &str, list: &str) -> String {
    format!(
        "You are checking the output of an optical music recognition program. The image shows one line of Chinese lyrics from a printed score. \
The program read the line as: \"{line}\".\n\
The red numbers in the white band above the image point at characters it was unsure about:\n{list}\n\
For each numbered character, give the character actually printed there. Copy it exactly as printed: keep traditional characters traditional and simplified ones simplified. \
Answer with only a JSON array: [{{\"n\": 1, \"char\": \"主\"}}]. Leave out a number if the reading is already right or you cannot clearly see the character. Do not use any tools."
    )
}

/// 解析回答：(号, 字)。号越界、不是单个字的整问作废。
pub fn parse(text: &str, t: &Target) -> Result<Vec<(usize, char)>, String> {
    parse_n(text, t.doubts.len())
}

/// 拼好的乐谱里这个音节现在的字串。
fn lyric_now(session: &Session, rid: Rid) -> Option<String> {
    session.song().score.parts.iter().flat_map(|p| p.measures.iter()).flat_map(|m| m.events.iter()).flat_map(|e| e.lyrics.iter()).find(|l| l.src.rid == Some(rid)).map(|l| l.text.clone())
}

/// 选的字 → 换字操作与拒收原因（不在 OCR 前 K 名里的不收）。同一音节几处改动并成一条。
pub fn ops(session: &Session, t: &Target, picks: &[(usize, char)]) -> (Vec<Op>, Vec<String>) {
    let mut out: Vec<(Rid, String)> = Vec::new();
    let mut rejected = Vec::new();
    for &(n, c) in picks {
        let d = &t.doubts[n - 1];
        if c == d.now {
            continue;
        }
        if !d.alts.contains(&c) {
            rejected.push(format!("#{n}「{c}」不在 OCR 前 {RANK_K} 名"));
            continue;
        }
        let (rid, _) = &t.syls[d.syl];
        let cur = match out.iter().find(|o| o.0 == *rid) {
            Some(o) => o.1.clone(),
            None => match lyric_now(session, *rid) {
                Some(s) => s,
                None => {
                    rejected.push(format!("#{n} 乐谱里找不到这个音节"));
                    continue;
                }
            },
        };
        // 乐谱里的字串照音节内的位置换；位置上不是原字（别处改过）就找第一个原字，再没有不改
        let mut cs: Vec<char> = cur.chars().collect();
        let pos = if cs.get(d.at) == Some(&d.now) { Some(d.at) } else { cs.iter().position(|&x| x == d.now) };
        let Some(p) = pos else {
            rejected.push(format!("#{n} 乐谱里这个音节已不是「{}」", d.now));
            continue;
        };
        cs[p] = c;
        let s: String = cs.into_iter().collect();
        match out.iter_mut().find(|o| o.0 == *rid) {
            Some(o) => o.1 = s,
            None => out.push((*rid, s)),
        }
    }
    (out.into_iter().map(|(rid, text)| Op::Text { rid, text }).collect(), rejected)
}

/// 复核一首的歌词换字，回做了几条操作。没有 OCR（`ocr` 为 None）不问。
pub fn review(rv: &Reviewer, song: &str, session: &mut Session, grays: &[Option<GrayRef>], ocr: Option<&CachedOcr>) -> usize {
    let Some(ocr) = ocr else { return 0 };
    let mut applied = 0;
    for t in targets(session, grays, ocr) {
        let Some(blocks) = question(&t, grays) else { continue };
        let doubts: Vec<String> = t.doubts.iter().map(|d| format!("{}:{}", d.now, d.alts.iter().take(SHOW).collect::<String>())).collect();
        let mut entry = json!({ "song": song, "kind": "s5", "page": t.pi + 1, "staff": t.si, "line": t.line + 1, "text": t.text, "doubts": doubts });
        entry["at"] = super::at_json(t.pi + 1, t.view);
        match rv.ask(&blocks) {
            Err(e) => entry["error"] = json!(e),
            Ok(a) => {
                entry["cached"] = json!(a.cached);
                entry["secs"] = json!((a.secs * 10.0).round() / 10.0);
                match parse(&a.text, &t) {
                    Err(e) => {
                        entry["error"] = json!(e);
                        entry["answer"] = json!(a.text.chars().take(600).collect::<String>());
                    }
                    Ok(picks) => {
                        entry["answer"] = json!(picks.iter().map(|(n, c)| format!("#{n}{c}")).collect::<Vec<_>>());
                        let (o, rej) = ops(session, &t, &picks);
                        if !rej.is_empty() {
                            entry["rejected"] = json!(rej);
                        }
                        let mut done = Vec::new();
                        for op in o {
                            let desc = serde_json::to_value(&op).unwrap_or_default();
                            match session.apply(op) {
                                Ok(_) => done.push(desc),
                                Err(e) => entry["error"] = json!(e),
                            }
                        }
                        applied += done.len();
                        if !done.is_empty() {
                            entry["ops"] = json!(done);
                        }
                    }
                }
            }
        }
        rv.record(entry);
    }
    applied
}

/// 简谱一问：一行谱的一段歌词。
#[derive(Clone, Debug)]
pub struct JpTarget {
    pub row: usize,
    pub verse: usize,
    pub text: String,
    /// 拿不准的字：(音, 段内第几个汉字, 现在的字, 前几名, 字框)。
    pub doubts: Vec<(usize, usize, char, Vec<char>, Rect)>,
}

/// 简谱里要问的各行各段。
pub fn jianpu_targets(score: &RecognizedScore) -> Vec<JpTarget> {
    let mut out = Vec::new();
    for (ri, row) in score.rows.iter().enumerate() {
        let verses = row.nums.iter().map(|n| n.lyrics.len()).max().unwrap_or(0);
        for v in 0..verses {
            let mut doubts = Vec::new();
            for (ni, n) in row.nums.iter().enumerate() {
                let Some(text) = n.lyrics.get(v) else { continue };
                // 字号与识别挂候选（`LyricAlt::idx`）、落换字（`apply_lyric_fixes`）同一把尺子
                let han: Vec<char> = text.chars().filter(|&c| dolce_omr_core::text::chars::is_han(c)).collect();
                for a in n.lyric_alts.iter().filter(|a| a.verse == v) {
                    let Some(&now) = han.get(a.idx) else { continue };
                    let alts: Vec<char> = a.alts.iter().take(RANK_K).filter_map(|s| one_cjk(s)).collect();
                    let close = a.scores.len() >= 2 && a.scores[1] >= CLOSE * a.scores[0];
                    if (alts.first() != Some(&now) || close) && alts.len() >= 2 {
                        doubts.push((ni, a.idx, now, alts, a.bbox));
                    }
                }
            }
            if doubts.is_empty() {
                continue;
            }
            let text: String = row.nums.iter().filter_map(|n| n.lyrics.get(v)).map(String::as_str).collect();
            out.push(JpTarget { row: ri, verse: v, text, doubts });
        }
    }
    out
}

/// 简谱出一问：裁这一行这一段歌词（各候选字框的并，左右各带一点）。
pub fn jianpu_question(score: &RecognizedScore, t: &JpTarget, gray: GrayRef) -> Option<Vec<Block>> {
    let boxes: Vec<Rect> = score.rows[t.row].nums.iter().flat_map(|n| n.lyric_alts.iter().filter(|a| a.verse == t.verse).map(|a| a.bbox)).collect();
    let all = boxes.iter().skip(1).fold(*boxes.first()?, |a, b| a.union(b));
    let h = boxes.iter().map(|b| b.h).fold(0.0, f64::max).max(1.0);
    let view = Rect::new(all.x - 1.5 * h, all.y - 0.05 * h, all.w + 3.0 * h, all.h + 0.1 * h);
    let zoom = (40.0 / h).clamp(0.5, 4.0);
    let labels: Vec<(usize, f64)> = t.doubts.iter().enumerate().map(|(k, d)| (k + 1, d.4.x + d.4.w / 2.0)).collect();
    let png = crop::render_labeled(gray, view, zoom, &labels).ok()?;
    let list: String = t.doubts.iter().enumerate().map(|(k, d)| format!("#{}: read as \"{}\"; the OCR also considered: {}\n", k + 1, d.2, d.3.iter().take(SHOW).map(|c| c.to_string()).collect::<Vec<_>>().join(" "))).collect();
    Some(vec![Block::Text(prompt_text(&t.text, &list)), Block::Png(png)])
}

/// 解析回答：(号, 字)，号在 1..=`n`。
fn parse_n(text: &str, n: usize) -> Result<Vec<(usize, char)>, String> {
    let v = json_array(text)?;
    v.iter()
        .map(|o| {
            let k = o["n"].as_u64().ok_or("缺 n")? as usize;
            if !(1..=n).contains(&k) {
                return Err(format!("没问 #{k}"));
            }
            let s = o["char"].as_str().ok_or("缺 char")?;
            let mut cs = s.trim().chars();
            let c = cs.next().ok_or("char 是空的")?;
            if cs.next().is_some() {
                return Err(format!("#{k} 答了不止一个字「{s}」"));
            }
            Ok((k, c))
        })
        .collect()
}

/// 复核一首简谱的歌词换字：换字约束直接落到 `score` 上，回落了几条。`gray`：识别用的拼页灰度图。
pub fn review_jianpu(rv: &Reviewer, song: &str, score: &mut RecognizedScore, gray: GrayRef) -> usize {
    let mut applied = 0;
    for t in jianpu_targets(score) {
        let Some(blocks) = jianpu_question(score, &t, gray) else { continue };
        let doubts: Vec<String> = t.doubts.iter().map(|d| format!("{}:{}", d.2, d.3.iter().take(SHOW).collect::<String>())).collect();
        let mut entry = json!({ "song": song, "kind": "s5", "row": t.row, "verse": t.verse + 1, "text": t.text, "doubts": doubts });
        // 简谱的核对坐标就是拼页图上的坐标，只有一「页」
        entry["at"] = t.doubts.iter().map(|d| d.4).reduce(|a, b| a.union(&b)).map_or(serde_json::Value::Null, |r| super::at_json(1, r));
        match rv.ask(&blocks) {
            Err(e) => entry["error"] = json!(e),
            Ok(a) => {
                entry["cached"] = json!(a.cached);
                entry["secs"] = json!((a.secs * 10.0).round() / 10.0);
                match parse_n(&a.text, t.doubts.len()) {
                    Err(e) => {
                        entry["error"] = json!(e);
                        entry["answer"] = json!(a.text.chars().take(600).collect::<String>());
                    }
                    Ok(picks) => {
                        entry["answer"] = json!(picks.iter().map(|(n, c)| format!("#{n}{c}")).collect::<Vec<_>>());
                        let mut fixes = Vec::new();
                        let mut rejected = Vec::new();
                        for (n, c) in picks {
                            let d = &t.doubts[n - 1];
                            if c == d.2 {
                                continue;
                            }
                            if !d.3.contains(&c) {
                                rejected.push(format!("#{n}「{c}」不在 OCR 前 {RANK_K} 名"));
                                continue;
                            }
                            fixes.push(LyricFix { row: t.row, num: d.0, verse: t.verse, idx: d.1, ch: c.to_string() });
                        }
                        if !rejected.is_empty() {
                            entry["rejected"] = json!(rejected);
                        }
                        let n = apply_lyric_fixes(score, &fixes);
                        applied += n;
                        if n > 0 {
                            entry["ops"] = json!(fixes);
                        }
                    }
                }
            }
        }
        rv.record(entry);
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;
    use dolce_omr_core::sheet::result::RidKind;

    fn target() -> Target {
        let rid = |n| Rid { kind: RidKind::Lyric, n };
        Target {
            pi: 0,
            si: 0,
            line: 0,
            text: "主我".into(),
            syls: vec![(rid(1), "主".into()), (rid(2), "我".into())],
            doubts: vec![Doubtful { syl: 1, at: 0, now: '我', alts: vec!['我', '找', '戏'], x: 0.0 }],
            view: Rect::new(0.0, 0.0, 10.0, 10.0),
        }
    }

    #[test]
    fn parse_answers() {
        let t = target();
        assert_eq!(parse("[{\"n\":1,\"char\":\"找\"}]", &t).unwrap(), vec![(1, '找')]);
        assert!(parse("[{\"n\":2,\"char\":\"找\"}]", &t).is_err());
        assert!(parse("[{\"n\":1,\"char\":\"找到\"}]", &t).is_err());
        assert!(parse("[]", &t).unwrap().is_empty());
    }

    #[test]
    fn cjk_only() {
        assert_eq!(one_cjk("主"), Some('主'));
        assert_eq!(one_cjk("，"), None);
        assert_eq!(one_cjk("ab"), None);
    }
}
