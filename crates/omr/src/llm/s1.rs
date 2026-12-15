//! **S1 行首上下文**：谱号、调号、拍号。一处读错（或没读出、沿用了前面的），整行音高或拍子跟着错，问一次的回报大。
//!
//! 出题：有 `key.carried` / `clef.carried` 可疑的系统，加每页第一个系统（页首最容易换调换谱号，也最常读漏）。
//! 一问一个系统：裁出系统左端（谱表左缘到行首区右缘再往右几个线距，上下各留几格），各行画框标号，
//! 文字里列出识别现在认的（并注明哪些是读出来的、哪些是沿用的），要它逐行回答印着的谱号、调号升降数、拍号。
//!
//! 折成操作（`Op::Context`，从这个系统起生效）：
//! - 谱号：逐行，答的与现在的不同就改那个槽位的；
//! - 调号、拍号是整个系统的：答了的各行须一致，与现在的不同才改；各行说法不一不收。
//!   调号不让它报个数，而是按印刷次序列出每个记号的音名，且须是标准次序的前缀（升 F C G D A E B、降 B E A D G C F），否则那一行的调号不算——
//!   只报个数时多数一个、少数一个都看不出来（天父世界歌伴奏 3 降读成 2、耶和华是我的牧者 2 升读成 3）。
//! - 图上各行只标号、不画框：框线压住伸出谱表的调号（第一个降号在第三间往上），模型少数一个。
//!   拍号只在答「印着」时才比——没印就是沿用，什么都不改。
use super::acp::Block;
use super::crop::{self, GrayRef, Mark};
use super::{json_array, Reviewer};
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::music::{Clef, ClefSign, Time, TimeSymbol};
use dolce_omr_core::sheet::result::codes;
use dolce_omr_staff::session::{Op, Session};
use dolce_omr_staff::song::Context;
use serde_json::{json, Value};

/// 一行谱在这个系统起头时识别认的（生效的）谱号、调号、拍号，以及行首是否真读到了。
#[derive(Clone, Debug, PartialEq)]
pub struct RowNow {
    pub slot: usize,
    pub clef: Option<Clef>,
    pub fifths: i8,
    pub time: Option<Time>,
    pub clef_read: bool,
    pub key_read: bool,
    pub time_read: bool,
}

/// 一行的回答。
#[derive(Clone, Debug, PartialEq)]
pub struct RowAns {
    pub clef: Option<Clef>,
    pub fifths: Option<i8>,
    pub time: Option<Time>,
}

/// 要问的系统（全曲系统号）。
pub fn systems(session: &Session) -> Vec<usize> {
    let song = session.song();
    let mut v: Vec<usize> = song.doubts.iter().filter(|d| d.code == codes::KEY_CARRIED || d.code == codes::CLEF_CARRIED).map(|d| d.at.system).collect();
    let mut last_page = 0;
    for (i, s) in song.systems.iter().enumerate() {
        if s.page != last_page {
            v.push(i);
            last_page = s.page;
        }
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// 第 `sys` 个系统各行现在认的。
pub fn rows_now(session: &Session, sys: usize) -> Vec<RowNow> {
    let song = session.song();
    let Some(s) = song.systems.get(sys) else { return Vec::new() };
    let page = &session.pages()[s.page - 1];
    s.rows
        .iter()
        .zip(&s.staves)
        .map(|(r, &si)| {
            let (part, staff) = song.slot_at.get(r.part).copied().unwrap_or((r.part, 1));
            let (clef, fifths, time) = effective(&song.score, part, staff, r.from);
            let a = &page.attrs[si];
            RowNow { slot: r.part, clef, fifths, time, clef_read: a.clef.is_some(), key_read: a.key.is_some(), time_read: a.time.is_some() }
        })
        .collect()
}

/// 第 `part` 声部第 `staff` 谱表到第 `upto` 小节起头时生效的谱号、调号、拍号。
pub(super) fn effective(score: &dolce_omr_core::sheet::score::Score, part: usize, staff: u8, upto: usize) -> (Option<Clef>, i8, Option<Time>) {
    let (mut clef, mut fifths, mut time) = (None, 0, None);
    let Some(p) = score.parts.get(part) else { return (clef, fifths, time) };
    let mine = |s: u8| s.max(1) == staff.max(1);
    for m in p.measures.iter().take(upto + 1) {
        for a in std::iter::once(&m.attrs).chain(m.staff_attrs.iter()) {
            if a.clef.is_some() && mine(a.staff) {
                clef = a.clef;
            }
            if let Some(k) = a.key {
                fifths = k.fifths;
            }
            if a.time.is_some() {
                time = a.time;
            }
        }
    }
    (clef, fifths, time)
}

/// 出一问：图与文字。没有源图（矢量页）或裁不出回 None。
pub fn question(session: &Session, sys: usize, grays: &[Option<GrayRef>], now: &[RowNow]) -> Option<Vec<Block>> {
    let song = session.song();
    let s = song.systems.get(sys)?;
    let page = session.pages().get(s.page - 1)?;
    let gray = (*grays.get(s.page - 1)?)?;
    let up = page.layout.up;
    let staves: Vec<_> = s.staves.iter().map(|&i| &page.layout.staves[i]).collect();
    let sp = staves.iter().map(|st| st.space()).sum::<f64>() / staves.len() as f64;
    let left = staves.iter().map(|st| st.left).fold(f64::INFINITY, f64::min);
    // 行首区右缘：调号没读出时量得偏左（祢話如甘霖 5 升只裁进 4 个），至少放到左缘往右 14 个线距（谱号 + 7 个升降号）
    let lead = s.staves.iter().map(|&i| page.attrs[i].lead_end).fold(left + 14.0 * sp, f64::max);
    let top = staves.iter().map(|st| st.top(st.left)).fold(f64::INFINITY, f64::min);
    let bottom = staves.iter().map(|st| st.bottom(st.left)).fold(f64::NEG_INFINITY, f64::max);
    // 往右多带几个线距（拍号常在调号之后、行首区右缘量偏时也不至于切掉），上下各留三格（高音谱号、加线）
    let view = Rect::new((left - 4.0 * sp) / up, (top - 3.5 * sp) / up, (lead - left + 8.0 * sp) / up, (bottom - top + 7.0 * sp) / up);
    let marks: Vec<Mark> = staves
        .iter()
        .enumerate()
        .map(|(k, st)| Mark { label: k + 1, rect: Rect::new((st.left - 0.5 * sp) / up, (st.top(st.left) - 0.5 * sp) / up, (lead - st.left + 1.0 * sp) / up, (st.bottom(st.left) - st.top(st.left) + sp) / up), frame: false })
        .collect();
    let png = crop::render(gray, view, crop::zoom_for(sp / up), &marks).ok()?;
    let mut cur = String::new();
    for (k, r) in now.iter().enumerate() {
        cur.push_str(&format!(
            "- staff {}: clef {} ({}), key {} ({}), time {} ({})\n",
            k + 1,
            clef_name(r.clef),
            if r.clef_read { "read here" } else { "not read, carried over" },
            key_name(r.fifths),
            if r.key_read { "read here" } else { "not read, carried over" },
            time_name(r.time),
            if r.time_read { "read here" } else { "not printed here or not read" },
        ));
    }
    let text = format!(
        "You are checking the output of an optical music recognition program. The image is the left end of one system of a printed score. \
Each staff of the system is numbered in red on its left.\n\n\
For every numbered staff, read what is printed at the very start of that staff (right after the left edge): the clef, the key signature, and the time signature if one is printed there.\n\n\
The program currently believes:\n{cur}\n\
Answer with only a JSON array, one object per numbered staff, in order:\n\
[{{\"staff\": 1, \"clef\": \"treble\" | \"treble8vb\" | \"bass\" | \"alto\" | \"tenor\" | \"percussion\" | \"none\", \"key\": [\"F#\", \"C#\"], \"time\": \"3/4\" | \"C\" | \"cut\" | null}}]\n\
\"key\" lists every sharp or flat of the key signature, one entry per printed symbol, left to right, named by the line or space it sits on \
(e.g. [\"Bb\", \"Eb\", \"Ab\"]); use [] when there is no key signature. Count the symbols one by one; some stick out above or below the staff. \
Ignore accidentals in front of notes. \"treble8vb\" is a treble clef with a small 8 below it. \
\"time\" is null when no time signature is printed at the start of this staff. Do not use any tools."
    );
    Some(vec![Block::Text(text), Block::Png(png)])
}

/// 解析回答（行数要对上）。
pub fn parse(text: &str, rows: usize) -> Result<Vec<RowAns>, String> {
    let v = json_array(text)?;
    if v.len() != rows {
        return Err(format!("答了 {} 行、系统有 {rows} 行", v.len()));
    }
    v.iter()
        .map(|o| {
            let clef = match o["clef"].as_str().unwrap_or("none").to_ascii_lowercase().as_str() {
                "treble" | "g" => Some(Clef::TREBLE),
                "treble8vb" | "treble_8vb" | "treble-8vb" => Some(Clef::TREBLE_8VB),
                "bass" | "f" => Some(Clef::BASS),
                "alto" => Some(Clef::ALTO),
                "tenor" => Some(Clef::TENOR),
                "percussion" => Some(Clef::PERCUSSION),
                "none" | "" => None,
                c => return Err(format!("不认识的谱号「{c}」")),
            };
            let fifths = match &o["key"] {
                Value::Array(a) => key_fifths(a),
                _ => None,
            };
            let time = match &o["time"] {
                Value::Null => None,
                Value::String(t) => Some(parse_time(t).ok_or_else(|| format!("不认识的拍号「{t}」"))?),
                t => return Err(format!("拍号不是字符串：{t}")),
            };
            Ok(RowAns { clef, fifths, time })
        })
        .collect()
}

/// 调号记号的音名序列 → 升降数；不是标准次序的前缀（或升降混着）回 None（这一行的调号不算）。
fn key_fifths(a: &[Value]) -> Option<i8> {
    let names: Vec<String> = a.iter().map(|v| v.as_str().map(|s| s.trim().to_string())).collect::<Option<_>>()?;
    if names.is_empty() {
        return Some(0);
    }
    if names.len() > 7 {
        return None;
    }
    let sharp = names.iter().all(|n| n.ends_with('#') || n.ends_with('♯'));
    let flat = names.iter().all(|n| n.ends_with('b') || n.ends_with('♭')) && names.iter().all(|n| n.chars().count() == 2);
    let (order, sign) = match (sharp, flat) {
        (true, false) => ("FCGDAEB", 1),
        (false, true) => ("BEADGCF", -1),
        _ => return None,
    };
    let ok = names.iter().zip(order.chars()).all(|(n, o)| n.chars().next().is_some_and(|c| c.to_ascii_uppercase() == o));
    ok.then_some(sign * names.len() as i8)
}

fn parse_time(t: &str) -> Option<Time> {
    let t = t.trim();
    match t.to_ascii_lowercase().as_str() {
        "c" | "common" => return Some(Time { beats: 4, beat_type: 4, symbol: TimeSymbol::Common }),
        "cut" | "c|" | "¢" => return Some(Time { beats: 2, beat_type: 2, symbol: TimeSymbol::Cut }),
        _ => {}
    }
    let (a, b) = t.split_once('/')?;
    let (beats, beat_type) = (a.trim().parse::<u8>().ok()?, b.trim().parse::<u8>().ok()?);
    (beats > 0 && beat_type.is_power_of_two()).then_some(Time { beats, beat_type, symbol: TimeSymbol::Normal })
}

/// 回答 → 操作。识别在行首**读到了**的不让 LLM 推翻，只补没读出、靠沿用的：独唱谱档量过，识别读到的调号与 LLM 说法不一时
/// 一对两错（LLM 数升降号会多数少数一个，扫描件更甚），推翻读数净亏；调号、拍号要系统里各行都没读到才改。
pub fn ops(sys: usize, now: &[RowNow], ans: &[RowAns]) -> Vec<Op> {
    let mut out = Vec::new();
    for (r, a) in now.iter().zip(ans) {
        if let Some(c) = a.clef.filter(|c| Some(*c) != r.clef && !r.clef_read) {
            out.push(Op::Context { system: sys, context: Context::Clef { slot: r.slot, clef: c } });
        }
    }
    let agree = |v: Vec<i64>| -> Option<i64> { (!v.is_empty() && v.iter().all(|x| *x == v[0])).then(|| v[0]) };
    let key_free = now.iter().all(|r| !r.key_read);
    let time_free = now.iter().all(|r| !r.time_read);
    if let (Some(f), Some(r0), true) = (agree(ans.iter().filter_map(|a| a.fifths.map(i64::from)).collect()), now.first(), key_free) {
        if f as i8 != r0.fifths {
            out.push(Op::Context { system: sys, context: Context::Key { fifths: f as i8 } });
        }
    }
    let times: Vec<Time> = ans.iter().filter_map(|a| a.time).collect();
    if let (Some(t), Some(r0), true) = (times.first(), now.first(), time_free) {
        if times.iter().all(|x| x == t) && Some(*t) != r0.time {
            out.push(Op::Context { system: sys, context: Context::Time { time: *t } });
        }
    }
    out
}

/// 复核一首的行首上下文，回做了几条操作。
pub fn review(rv: &Reviewer, song: &str, session: &mut Session, grays: &[Option<GrayRef>]) -> usize {
    let mut applied = 0;
    for sys in systems(session) {
        let now = rows_now(session, sys);
        if now.is_empty() {
            continue;
        }
        // 谱号、调号、拍号都读到了（按「读到的不推翻」答什么都不改）的不问——独唱谱档 53 问里 48 问是这样
        if now.iter().all(|r| r.clef_read) && now.iter().any(|r| r.key_read) && now.iter().any(|r| r.time_read) {
            continue;
        }
        let Some(blocks) = question(session, sys, grays, &now) else { continue };
        let mut entry = json!({ "song": song, "kind": "s1", "system": sys, "now": now.iter().map(row_desc).collect::<Vec<_>>() });
        entry["at"] = super::system_at(session, sys).unwrap_or_default();
        match rv.ask(&blocks) {
            Err(e) => entry["error"] = json!(e),
            Ok(a) => {
                entry["cached"] = json!(a.cached);
                entry["secs"] = json!((a.secs * 10.0).round() / 10.0);
                match parse(&a.text, now.len()) {
                    Err(e) => {
                        entry["error"] = json!(e);
                        entry["answer"] = json!(a.text.chars().take(600).collect::<String>());
                    }
                    Ok(ans) => {
                        entry["answer"] = json!(ans.iter().map(|x| format!("{} {} {}", clef_name(x.clef), x.fifths.map_or("?".into(), key_name), time_name(x.time))).collect::<Vec<_>>());
                        let ops = ops(sys, &now, &ans);
                        let mut done = Vec::new();
                        for op in ops {
                            let desc = serde_json::to_value(&op).unwrap_or_default();
                            match session.apply(op) {
                                Ok(_) => done.push(desc),
                                Err(e) => entry["error"] = json!(e),
                            }
                        }
                        applied += done.len();
                        entry["ops"] = json!(done);
                    }
                }
            }
        }
        rv.record(entry);
    }
    applied
}

fn row_desc(r: &RowNow) -> String {
    format!("{}{} {}{} {}{}", clef_name(r.clef), if r.clef_read { "" } else { "*" }, key_name(r.fifths), if r.key_read { "" } else { "*" }, time_name(r.time), if r.time_read { "" } else { "*" })
}

pub(super) fn clef_name(c: Option<Clef>) -> &'static str {
    match c {
        None => "none",
        Some(c) if c == Clef::TREBLE_8VB => "treble8vb",
        Some(c) => match c.sign {
            ClefSign::G => "treble",
            ClefSign::F => "bass",
            ClefSign::C if c.line == 4 => "tenor",
            ClefSign::C => "alto",
            _ => "percussion",
        },
    }
}

pub(super) fn key_name(f: i8) -> String {
    match f {
        0 => "no sharps/flats".into(),
        f if f > 0 => format!("{f} sharp{}", if f > 1 { "s" } else { "" }),
        f => format!("{} flat{}", -f, if f < -1 { "s" } else { "" }),
    }
}

fn time_name(t: Option<Time>) -> String {
    match t {
        None => "none".into(),
        Some(t) if t.symbol == TimeSymbol::Common => "C".into(),
        Some(t) if t.symbol == TimeSymbol::Cut => "cut".into(),
        Some(t) => format!("{}/{}", t.beats, t.beat_type),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now(slot: usize, clef: Clef, fifths: i8, time: Option<Time>) -> RowNow {
        RowNow { slot, clef: Some(clef), fifths, time, clef_read: false, key_read: false, time_read: false }
    }

    #[test]
    fn parse_answers() {
        let a = parse("```json\n[{\"staff\":1,\"clef\":\"treble\",\"key\":[\"F#\",\"C#\"],\"time\":\"3/4\"},{\"staff\":2,\"clef\":\"bass\",\"key\":[\"Bb\",\"Eb\",\"Ab\"],\"time\":null}]\n```", 2).unwrap();
        assert_eq!(a[0], RowAns { clef: Some(Clef::TREBLE), fifths: Some(2), time: Some(Time { beats: 3, beat_type: 4, symbol: TimeSymbol::Normal }) });
        assert_eq!(a[1].fifths, Some(-3));
        assert!(parse("[{\"clef\":\"treble\"}]", 2).is_err());
        // 不是标准次序 / 升降混着：这一行调号不算
        assert_eq!(parse("[{\"clef\":\"treble\",\"key\":[\"F#\",\"G#\"]}]", 1).unwrap()[0].fifths, None);
        assert_eq!(parse("[{\"clef\":\"treble\",\"key\":[\"Bb\",\"F#\"]}]", 1).unwrap()[0].fifths, None);
        assert_eq!(parse("[{\"clef\":\"treble\",\"key\":[]}]", 1).unwrap()[0].fifths, Some(0));
        assert!(parse("[{\"clef\":\"treble\",\"time\":\"3/5\"}]", 1).is_err());
    }

    #[test]
    fn ops_only_where_different_and_agreed() {
        let t34 = Some(Time { beats: 3, beat_type: 4, symbol: TimeSymbol::Normal });
        let n = [now(0, Clef::TREBLE, 0, t34), now(1, Clef::TREBLE, 0, t34)];
        // 第二行其实是低音谱号，两行都说 1 个降号；拍号没印
        let a = [RowAns { clef: Some(Clef::TREBLE), fifths: Some(-1), time: None }, RowAns { clef: Some(Clef::BASS), fifths: Some(-1), time: None }];
        let o = ops(3, &n, &a);
        assert_eq!(o, vec![Op::Context { system: 3, context: Context::Clef { slot: 1, clef: Clef::BASS } }, Op::Context { system: 3, context: Context::Key { fifths: -1 } }]);
        // 两行调号说法不一：不改调号
        let a2 = [RowAns { clef: Some(Clef::TREBLE), fifths: Some(-1), time: None }, RowAns { clef: Some(Clef::TREBLE), fifths: Some(0), time: None }];
        assert!(ops(3, &n, &a2).is_empty());
        // 识别读到了的不推翻
        let read: Vec<RowNow> = n.iter().map(|r| RowNow { clef_read: true, key_read: true, ..r.clone() }).collect();
        assert!(ops(3, &read, &a).is_empty());
    }
}
