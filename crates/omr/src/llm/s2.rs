//! **S2 声部指派**：行数比最满的系统少的系统（伴奏前奏只印钢琴两行、某段只印一个声部），各行配哪个声部
//! 由识别按谱号、花括号、有没有词、音域打分保序排（`dolce_omr_staff::song::assign::auto_slots`）；
//! 打分接近时配错一行，那一行的音整段进了别的声部。
//!
//! 出题：只问识别自己的证据定不下来的——按行首**读到的**谱号筛保序指派，剩下不止一种、或现在这种已被谱号否掉的。
//! 槽位的谱号取最满那一档系统同号行读到的众数。行数、各行谱号读数、现在的指派都相同的几个系统并成一问（版式规矩：
//! 同样印法的系统各行身份也一样），问代表那个，答案用到整组。
//! 图两张：最满的系统（就近取）左端各行标声部号，要问的系统左端各行标行号；文字列出各声部的谱号、有没有词与现在的指派。
//!
//! 验收：回答须是保序、不重号、谱号不与读数冲突的那几种之一（识别读到的谱号不推翻）；做完（`Op::Rebuild`）全曲不满拍的
//! 处数不能变多，否则换回原表。
use super::acp::Block;
use super::crop::{self, GrayRef, Mark};
use super::s3::bad_spots;
use super::{json_array, Reviewer};
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::music::{Clef, ClefSign};
use dolce_omr_staff::session::{Op, Session};
use serde_json::json;

/// 一组同样印法的少行系统。
#[derive(Clone, Debug)]
pub struct Group {
    /// 全曲系统号，第一个是代表。
    pub systems: Vec<usize>,
    /// 现在各行配的声部（0 起）。
    pub now: Vec<usize>,
    /// 谱号读数允许的各种保序指派。
    pub feasible: Vec<Vec<usize>>,
}

/// 声部 `n` 个、`k` 行的各种保序指派。
fn combos(n: usize, k: usize) -> Vec<Vec<usize>> {
    fn go(start: usize, n: usize, k: usize, cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if cur.len() == k {
            out.push(cur.clone());
            return;
        }
        for v in start..n {
            if n - v < k - cur.len() {
                break;
            }
            cur.push(v);
            go(v + 1, n, k, cur, out);
            cur.pop();
        }
    }
    let mut out = Vec::new();
    go(0, n, k, &mut Vec::new(), &mut out);
    out
}

/// 各系统各行读到的谱号（没读出为 None）。
fn read_clefs(session: &Session, sys: usize) -> Vec<Option<Clef>> {
    let s = &session.song().systems[sys];
    let page = &session.pages()[s.page - 1];
    s.staves.iter().map(|&i| page.attrs[i].clef).collect()
}

/// 各声部的谱号（最满那一档系统同号行读到的众数）与有没有词（过半）。
fn slot_traits(session: &Session, n: usize, table: &[Vec<Option<usize>>]) -> Vec<(Option<ClefSign>, bool)> {
    let song = session.song();
    let mut clefs: Vec<Vec<ClefSign>> = vec![Vec::new(); n];
    let mut lyric = vec![(0usize, 0usize); n];
    for (i, s) in song.systems.iter().enumerate().filter(|(_, s)| s.staves.len() == n) {
        let page = &session.pages()[s.page - 1];
        for (k, &si) in s.staves.iter().enumerate() {
            let Some(Some(v)) = table[i].get(k) else { continue };
            if let Some(c) = page.attrs[si].clef {
                clefs[*v].push(c.sign);
            }
            lyric[*v].0 += !page.text.rows[si].lyrics.is_empty() as usize;
            lyric[*v].1 += 1;
        }
    }
    clefs
        .into_iter()
        .zip(lyric)
        .map(|(cs, (y, all))| {
            let mut best: Option<(ClefSign, usize)> = None;
            for c in &cs {
                let m = cs.iter().filter(|x| *x == c).count();
                if best.is_none_or(|b| m > b.1) {
                    best = Some((*c, m));
                }
            }
            (best.map(|b| b.0), all > 0 && y * 2 > all)
        })
        .collect()
}

/// 要问的几组。全曲槽位不到 2 个、有不要的行（编辑器改过切分）时不问。
pub fn groups(session: &Session) -> (usize, Vec<Group>) {
    let song = session.song();
    let table = session.assignment();
    let n = song.systems.iter().map(|s| s.staves.len()).max().unwrap_or(0);
    if n < 2 || table.len() != song.systems.len() || table.iter().flatten().any(|v| v.is_none()) {
        return (n, Vec::new());
    }
    let traits = slot_traits(session, n, &table);
    let mut out: Vec<(Vec<Option<Clef>>, Group)> = Vec::new();
    for (i, s) in song.systems.iter().enumerate() {
        let k = s.staves.len();
        if k == 0 || k >= n {
            continue;
        }
        let clefs = read_clefs(session, i);
        let now: Vec<usize> = table[i].iter().flatten().copied().collect();
        if let Some(g) = out.iter_mut().find(|g| g.0 == clefs && g.1.now == now) {
            g.1.systems.push(i);
            continue;
        }
        let ok = |a: &Vec<usize>| a.iter().zip(&clefs).all(|(&v, c)| match (c, traits[v].0) {
            (Some(c), Some(t)) => c.sign == t,
            _ => true,
        });
        let feasible: Vec<Vec<usize>> = combos(n, k).into_iter().filter(ok).collect();
        if feasible.is_empty() || (feasible.len() == 1 && feasible[0] == now) {
            continue;
        }
        out.push((clefs, Group { systems: vec![i], now, feasible }));
    }
    (n, out.into_iter().map(|g| g.1).collect())
}

/// 第 `sys` 个系统左端的图，各行在左边标号（`labels` 与行同序）。
fn system_png(session: &Session, sys: usize, grays: &[Option<GrayRef>], labels: &[usize]) -> Option<Vec<u8>> {
    let s = session.song().systems.get(sys)?;
    let page = session.pages().get(s.page - 1)?;
    let gray = (*grays.get(s.page - 1)?)?;
    let up = page.layout.up;
    let staves: Vec<_> = s.staves.iter().map(|&i| &page.layout.staves[i]).collect();
    let sp = staves.iter().map(|st| st.space()).sum::<f64>() / staves.len() as f64;
    let left = staves.iter().map(|st| st.left).fold(f64::INFINITY, f64::min);
    let right = staves.iter().map(|st| st.right).fold(f64::NEG_INFINITY, f64::max).min(left + 45.0 * sp);
    let top = staves.iter().map(|st| st.top(st.left)).fold(f64::INFINITY, f64::min);
    let bottom = staves.iter().map(|st| st.bottom(st.left)).fold(f64::NEG_INFINITY, f64::max);
    // 左边多留几个线距：行首印的声部名（S.A.、Piano、女高）在谱表左缘外
    let x0 = (left - 14.0 * sp).max(0.0);
    let view = Rect::new(x0 / up, (top - 4.0 * sp) / up, (right - x0 + 2.0 * sp) / up, (bottom - top + 9.0 * sp) / up);
    let marks: Vec<Mark> = staves
        .iter()
        .zip(labels)
        .map(|(st, &l)| Mark { label: l, rect: Rect::new((st.left - 0.5 * sp) / up, (st.top(st.left) - 0.5 * sp) / up, 3.0 * sp / up, (st.bottom(st.left) - st.top(st.left) + sp) / up), frame: false })
        .collect();
    crop::render(gray, view, crop::zoom_for(sp / up) * 0.8, &marks).ok()
}

/// 出一问：图与文字。
pub fn question(session: &Session, n: usize, g: &Group, grays: &[Option<GrayRef>]) -> Option<Vec<Block>> {
    let song = session.song();
    let table = session.assignment();
    let sys = g.systems[0];
    // 就近取一个最满的系统作参照（先往前找）
    let full = (0..sys).rev().chain(sys + 1..song.systems.len()).find(|&i| song.systems[i].staves.len() == n && grays.get(song.systems[i].page - 1).is_some_and(|x| x.is_some()))?;
    let ref_labels: Vec<usize> = table[full].iter().map(|v| v.map_or(0, |v| v + 1)).collect();
    let ref_png = system_png(session, full, grays, &ref_labels)?;
    let k = g.now.len();
    let png = system_png(session, sys, grays, &(1..=k).collect::<Vec<_>>())?;
    let traits = slot_traits(session, n, &table);
    let sign = |c: Option<ClefSign>| match c {
        Some(ClefSign::G) => "treble clef",
        Some(ClefSign::F) => "bass clef",
        Some(ClefSign::C) => "C clef",
        Some(_) => "other clef",
        None => "clef unknown",
    };
    let mut voices = String::new();
    for (v, (c, ly)) in traits.iter().enumerate() {
        let name = song.slot_at.get(v).and_then(|&(p, _)| song.score.parts.get(p)).and_then(|p| p.name.clone());
        voices.push_str(&format!("- voice {}: {}{}{}\n", v + 1, sign(*c), if *ly { ", with lyrics" } else { ", no lyrics" }, name.map_or(String::new(), |n| format!(", named \"{n}\""))));
    }
    let clefs = read_clefs(session, sys);
    let mut now = String::new();
    for (r, (&v, c)) in g.now.iter().zip(&clefs).enumerate() {
        now.push_str(&format!("- staff {} ({}) → voice {}\n", r + 1, sign(c.map(|c| c.sign)), v + 1));
    }
    let text = format!(
        "You are checking the output of an optical music recognition program. A full system of this score has {n} staves, one per voice \
(instrument or singer part); the first image shows the left end of such a system, with each staff numbered in red by its voice.\n{voices}\n\
The second image shows the left end of a system that prints only {k} of these voices, its staves numbered in red from top to bottom. \
Voices keep their top-to-bottom order. The program currently assigns:\n{now}\n\
Decide which voice each staff of the second image belongs to: compare clefs, part names printed at the left, lyrics under the staff, \
the pitch range and the musical role (melody, accompaniment) with the first image. \
Answer with only a JSON array, one object per staff of the second image, in order: [{{\"staff\": 1, \"voice\": 2}}]. \
Answer [] if you cannot tell. Do not use any tools."
    );
    Some(vec![Block::Text(text), Block::Png(ref_png), Block::Png(png)])
}

/// 解析回答（行数要对上；声部 1 起，回 0 起）。
pub fn parse(text: &str, k: usize, n: usize) -> Result<Option<Vec<usize>>, String> {
    let v = json_array(text)?;
    if v.is_empty() {
        return Ok(None);
    }
    if v.len() != k {
        return Err(format!("答了 {} 行，要 {k} 行", v.len()));
    }
    let mut out = Vec::new();
    for (r, o) in v.iter().enumerate() {
        if o["staff"].as_u64() != Some(r as u64 + 1) {
            return Err(format!("第 {} 条不是 staff {}", r + 1, r + 1));
        }
        let x = o["voice"].as_u64().ok_or("缺 voice")? as usize;
        if !(1..=n).contains(&x) {
            return Err(format!("没有声部 {x}"));
        }
        out.push(x - 1);
    }
    Ok(Some(out))
}

/// 复核一首的少行系统声部指派，回做了几条操作。
pub fn review(rv: &Reviewer, song: &str, session: &mut Session, grays: &[Option<GrayRef>]) -> usize {
    let mut applied = 0;
    let (n, gs) = groups(session);
    for g in gs {
        let Some(blocks) = question(session, n, &g, grays) else { continue };
        let mut entry = json!({ "song": song, "kind": "s2", "systems": g.systems, "now": g.now, "feasible": g.feasible.len() });
        entry["at"] = super::system_at(session, g.systems[0]).unwrap_or_default();
        match rv.ask(&blocks) {
            Err(e) => entry["error"] = json!(e),
            Ok(a) => {
                entry["cached"] = json!(a.cached);
                entry["secs"] = json!((a.secs * 10.0).round() / 10.0);
                match parse(&a.text, g.now.len(), n) {
                    Err(e) => {
                        entry["error"] = json!(e);
                        entry["answer"] = json!(a.text.chars().take(600).collect::<String>());
                    }
                    Ok(None) => entry["answer"] = json!([]),
                    Ok(Some(ans)) => {
                        entry["answer"] = json!(ans);
                        if ans == g.now {
                        } else if !g.feasible.contains(&ans) {
                            entry["rejected"] = json!("不保序、重号或与读到的谱号冲突");
                        } else {
                            let old = session.assignment();
                            let mut table = old.clone();
                            for &s in &g.systems {
                                table[s] = ans.iter().map(|&v| Some(v)).collect();
                            }
                            let before = bad_spots(session).len();
                            let op = Op::Rebuild { slots: table };
                            let desc = serde_json::to_value(&op).unwrap_or_default();
                            match session.apply(op) {
                                Err(e) => entry["rejected"] = json!(e),
                                Ok(_) => {
                                    let after = bad_spots(session).len();
                                    if after > before {
                                        let _ = session.apply(Op::Rebuild { slots: old });
                                        entry["rejected"] = json!(format!("全曲不满拍的处数 {before} → {after}"));
                                    } else {
                                        applied += 1;
                                        entry["ops"] = json!([desc]);
                                    }
                                }
                            }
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

    #[test]
    fn order_preserving_combos() {
        assert_eq!(combos(3, 2), vec![vec![0, 1], vec![0, 2], vec![1, 2]]);
        assert_eq!(combos(4, 1).len(), 4);
        assert_eq!(combos(2, 2), vec![vec![0, 1]]);
    }

    #[test]
    fn parse_answer() {
        assert_eq!(parse("[{\"staff\":1,\"voice\":2},{\"staff\":2,\"voice\":3}]", 2, 3).unwrap(), Some(vec![1, 2]));
        assert_eq!(parse("[]", 2, 3).unwrap(), None);
        assert!(parse("[{\"staff\":1,\"voice\":4}]", 1, 3).is_err());
        assert!(parse("[{\"staff\":1,\"voice\":1}]", 2, 3).is_err());
    }
}
