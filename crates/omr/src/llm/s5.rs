//! **S5 文字（歌词换字）**：OCR 读错的歌词字，多半是形近字（「祢 / 你」「裏 / 裹」），OCR 自己的前几名里就有对的那个。
//!
//! 出题：逐行歌词（汉字行；拉丁词行不问）按识别切出的音节范围从源图裁一条，重新交 OCR 排逐字前 K 名（[`RANK_K`]，走 OCR 缓存）。
//! 排出的字数与这一行识别的汉字数对不上的整行不问（对不上号）。逐字看：OCR 这回读出的字与识别的不同、或第二名的分
//! 够得上第一名的 [`CLOSE`] 倍的，算拿不准。一行有拿不准的字才问：裁图上方按字的 x 标号，文字列出整行读法、
//! 各号现在的字与 OCR 前几名，要它照谱面写出那个字（繁简照印的）。整行图之后再逐号附一张特写（[`closeups`]）：
//! 整行图为了放得下一行，字高只有几十像素，细笔画看不清。但印刷 / 扫描本身也会掉笔画（《基督更美》「祂已得胜」的「已」
//! 印出来左竖只到半截，特写里就是「己」；只叫它照形认，它还把「捨命」认成「括命」），所以题面说：形近两可时取在这行词里
//! 成词的那个；笔画看得清的照印的写，哪怕是错字（《沧海一声笑》印的就是「竞惹寂寥」，GT 照谱面），繁简 / 异体也照印的。
//!
//! **简谱**（[`review_jianpu`]）：识别时已给每个歌词汉字挂了 OCR 前几名与字框（`JpNum::lyric_alts`），不用重排；
//! 同一判据挑字（首选不是现在的字、或第二名接近），按 (谱行, 段) 一问。答案折成换字约束
//! （`dolce_omr_core::todoc::reflyrics::LyricFix`，建模前落到识别结果上）。裁图取识别用的拼页灰度图（坐标同结果）。
//!
//! 验收：回答的字必须在这个位置 OCR 的前 [`RANK_K`] 名里（OCR 认可是这个字形的候选），否则不收；
//! 还要两方证据一致（[`backed`]）：回答就是 OCR 的首选（识别现读与 OCR 首选不一致、LLM 站 OCR 一边），或只是同一个字的
//! 繁简 / 异体互换。OCR 首选仍是现在的字、LLM 要换成另一个字的不收——抽样里这类改动错多对少（已→己、竞→竟、捨→括，
//! 同一个字几次问答得前后不一），题面怎么写都压不住。收了折成 `Op::Text`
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
/// 特写里字高放到多少像素（源图更小时放大；只截字本身与左右各小半字）。
const CLOSE_PX: f64 = 96.0;

/// 这个字值不值得问：有个过得了 [`backed`] 的候选——OCR 首选不是现在的字，或候选里有现在这个字的繁简 / 异体；
/// 繁简 / 异体只算与整行用字一致的方向（`trad_line`：这行别的字里有繁体）：繁体行只问换成繁体 / 异体，简体行只问换成简体。
/// 都没有的不问：简谱抽样 27 问全是答什么都收不下的；独唱谱繁体行拿简体候选去问（險 / 险、時 / 时）18 问只收了繁体方向的 4 问。
fn worth(now: char, alts: &[char], trad_line: bool) -> bool {
    let trad = |c: char| dolce_omr_core::text::hanvariant::simplified_of(c).is_some();
    let same = |a: char| backed(now, a, &[]);
    let fits = |a: char| if same(a) { trad(a) == trad_line } else { true };
    alts.first().is_some_and(|&a| a != now && fits(a)) || alts.iter().any(|&a| a != now && same(a) && fits(a))
}

/// 这行除了要问的字以外有没有繁体字（判整行用字）。
fn trad_line(text: &str, asked: &[char]) -> bool {
    text.chars().filter(|c| !asked.contains(c)).any(|c| dolce_omr_core::text::hanvariant::simplified_of(c).is_some())
}

/// 换字有没有两方证据：`pick` 是 OCR 首选（`alts[0]`），或与 `now` 只差繁简 / 异体。
fn backed(now: char, pick: char, alts: &[char]) -> bool {
    let norm = |c: char| dolce_omr_core::text::hanvariant::simplified_of(c).unwrap_or(c);
    alts.first() == Some(&pick) || norm(pick) == norm(now)
}

/// 逐号特写：`items` 是 (号, 字框，核对坐标)。裁不出来的号跳过。
fn closeups(gray: GrayRef, items: &[(usize, Rect)]) -> Vec<Block> {
    let mut out = Vec::new();
    for &(n, r) in items {
        let h = r.h.max(1.0);
        let view = Rect::new(r.x - 0.4 * h, r.y - 0.1 * h, r.w + 0.8 * h, 1.2 * h);
        if let Ok(png) = crop::render(gray, view, (CLOSE_PX / h).clamp(0.5, 6.0), &[]) {
            out.push(Block::Text(format!("Close-up of #{n}:")));
            out.push(Block::Png(png));
        }
    }
    out
}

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
                let line: String = l.row.syls.iter().map(|s| s.text.as_str()).collect();
                let mut doubts = Vec::new();
                for (m, t) in mine.iter().zip(&theirs) {
                    let alts: Vec<char> = t.alts.iter().filter_map(|s| one_cjk(s)).collect();
                    let close = t.scores.len() >= 2 && t.scores[1] >= CLOSE * t.scores[0];
                    if (one_cjk(&t.ch) != Some(m.2) || close) && alts.len() >= 2 && worth(m.2, &alts, trad_line(&line, &[m.2])) {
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
    // 字框：竖向取这一行的范围，横向按字中心取一个字高宽
    let h = t.view.h / 1.1;
    let items: Vec<(usize, Rect)> = t.doubts.iter().enumerate().map(|(k, d)| (k + 1, Rect::new(d.x - 0.5 * h, t.view.y + 0.05 * h, h, h))).collect();
    let mut blocks = vec![Block::Text(prompt_text(&t.text, &list)), Block::Png(png)];
    blocks.extend(closeups(gray, &items));
    Some(blocks)
}

/// 题面（五线谱、简谱同一份）：整行读法与各号的候选。
fn prompt_text(line: &str, list: &str) -> String {
    format!(
        "You are checking the output of an optical music recognition program. The image shows one line of Chinese lyrics from a printed score. \
The program read the line as: \"{line}\".\n\
The red numbers in the white band above the image point at characters it was unsure about:\n{list}\n\
After the line image comes a close-up of each numbered character; use it to see the strokes. Printing and scanning can blur or drop small strokes, \
so only when the strokes are unclear and the glyph could be either of two similar characters, answer the one that makes sense as a word in this lyric line. \
When the strokes clearly show a character, answer exactly that character, even if it looks like a misprint; also keep the printed form for traditional vs simplified or variant forms of one character.\n\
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
        if !backed(d.now, c, &d.alts) {
            rejected.push(format!("#{n}「{c}」只 LLM 一方说改（OCR 首选仍是「{}」）", d.alts[0]));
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
            let line: String = row.nums.iter().filter_map(|n| n.lyrics.get(v)).map(String::as_str).collect();
            let mut doubts = Vec::new();
            for (ni, n) in row.nums.iter().enumerate() {
                let Some(text) = n.lyrics.get(v) else { continue };
                // 字号与识别挂候选（`LyricAlt::idx`）、落换字（`apply_lyric_fixes`）同一把尺子
                let han: Vec<char> = text.chars().filter(|&c| dolce_omr_core::text::chars::is_han(c)).collect();
                for a in n.lyric_alts.iter().filter(|a| a.verse == v) {
                    let Some(&now) = han.get(a.idx) else { continue };
                    let alts: Vec<char> = a.alts.iter().take(RANK_K).filter_map(|s| one_cjk(s)).collect();
                    let close = a.scores.len() >= 2 && a.scores[1] >= CLOSE * a.scores[0];
                    if (alts.first() != Some(&now) || close) && alts.len() >= 2 && worth(now, &alts, trad_line(&line, &[now])) {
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
    let items: Vec<(usize, Rect)> = t.doubts.iter().enumerate().map(|(k, d)| (k + 1, d.4)).collect();
    let mut blocks = vec![Block::Text(prompt_text(&t.text, &list)), Block::Png(png)];
    blocks.extend(closeups(gray, &items));
    Some(blocks)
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
                            if !backed(d.2, c, &d.3) {
                                rejected.push(format!("#{n}「{c}」只 LLM 一方说改（OCR 首选仍是「{}」）", d.3[0]));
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
    fn two_sided() {
        // OCR 首选就是回答：收；OCR 首选仍是现读：不收；繁简互换：收
        assert!(backed('竟', '竞', &['竞', '竟']));
        assert!(!backed('已', '己', &['已', '己']));
        assert!(backed('贵', '貴', &['贵', '貴']));
        assert!(backed('為', '爲', &['為', '爲']));
        // 值不值得问：首选不同、或有繁简异体
        assert!(worth('竟', &['竞', '竟'], false));
        assert!(worth('贵', &['贵', '貴'], true));
        assert!(worth('為', &['為', '爲'], true));
        assert!(!worth('已', &['已', '己', '巳'], false));
        // 繁体行拿简体候选：不问；简体行里读成繁体的：问
        assert!(!worth('險', &['險', '险'], true));
        assert!(!worth('將', &['将', '將'], true));
        assert!(worth('貴', &['貴', '贵'], false));
    }

    #[test]
    fn cjk_only() {
        assert_eq!(one_cjk("主"), Some('主'));
        assert_eq!(one_cjk("，"), None);
        assert_eq!(one_cjk("ab"), None);
    }
}
