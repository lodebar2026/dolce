//! **S4 候选打平**：识别自己拿不准、在两种读法里挑了一种的地方，交 LLM 看原图二选一。
//!
//! 两个来源，同一小节的并成一问：
//! - `beat.fix`：满拍裁决为凑满拍改过的元素（加一条符尾、删掉模板分低的头 / 休止）。凑满拍的改法常不止一种，
//!   裁决按花费挑；改的是哪几个，拿这一行识别原读（结果页的音符，裁决前）对拼好的乐谱逐个比出来——时值不同的是改了时值，
//!   乐谱里找不到的是删了（只在可疑说明里真有 `Tails` / `Drop` 时才认，免得把别处拿掉的当成裁决删的）。
//!   问：原读对，还是改后对。
//! - `head.weak`：模板分比本页中位低一截的实心头。问：这是印着的音符，还是别的墨（污点、字、连线的一截）。
//!   下面挂着歌词的头不问、也不给「删」：歌词对位本身就是它是音符的证据，删了歌词整段错开一格
//!   （合唱谱《当那天使歌声消失》删一个挂词的弱头，音符少错 1 步、歌词多错 5 步）。
//!
//! 图同 S3（[`super::crop::render_labeled`]，上方白带按 x 标号，谱面上不画东西）；一小节里的元素都标号，
//! 只有要问的那几个给选项，别的列出现在的读法当上下文。回答 `[{"n": 3, "pick": "a"}]`，没提到的保持现状。
//!
//! 折成操作：选原读 → 钉原时值（`Fact::Duration`；钉住的满拍裁决不再动，被删的也就留下了）；选删 → 各头 `Fact::Drop`。
//! 验收同 S3（[`super::s3::apply_checked`]）：做完这一小节不能不满拍、同系统不满拍的处数不能变多，否则整组撤回；
//! 另外满拍裁决不能把改动挪到没问过的元素上——钉住原读后它常改旁边一个凑满（独唱谱档两个模型几乎问问都选原读，
//! 照收的话《万古磐石歌》《你的信实广大》等六首变坏），那是换了一种凑法，墨与满拍都验不出对错。
use super::acp::Block;
use super::crop::{self, GrayRef};
use super::s3::{apply_checked, pitch_name, type_name};
use super::{json_array, Reviewer};
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::music::{Clef, Pitch};
use dolce_omr_core::sheet::result::{codes, Rid};
use dolce_omr_core::sheet::score::{Event, NoteType, DIVISIONS};
use dolce_omr_staff::notes::heads::HeadKind;
use dolce_omr_staff::notes::RowNotes;
use dolce_omr_staff::session::{Op, Session};
use dolce_omr_staff::song::Fact;
use serde_json::json;

/// 一小节里的一个元素（识别原读），号码自左而右从 1 起。
#[derive(Clone, Debug)]
pub struct Item {
    pub rids: Vec<Rid>,
    /// 中心 x（核对坐标）。
    pub x: f64,
    /// 原读：音高（休止为空）、时值。
    pub pitches: Vec<Pitch>,
    pub raw: (NoteType, u8),
    /// 拼好的乐谱里现在的时值；None = 被删了（不在乐谱里）。
    pub now: Option<(NoteType, u8)>,
    pub stem_up: Option<bool>,
    pub beamed: bool,
    /// 要问：改过（满拍裁决改了时值或删了）、头可疑。
    pub changed: bool,
    pub weak: bool,
    /// 拼好的乐谱里这个音下面挂着歌词（不给「删」）。
    pub sung: bool,
}

impl Item {
    fn asked(&self) -> bool {
        self.changed || self.weak
    }

    /// 选项：(字母, 说明, 选它要钉的事实；None = 就是现在的样子)。
    fn options(&self) -> Vec<(char, String, Option<Fact>)> {
        let read = |(t, d): (NoteType, u8)| dur_desc(t, d, self.pitches.is_empty());
        let mut v = Vec::new();
        if self.changed {
            let (t, d) = self.raw;
            v.push(('a', format!("{} (as first read)", read(self.raw)), Some(Fact::Duration { ntype: t, dots: d })));
            v.push(('b', self.now.map_or("not a note or rest at all (the program deleted it)".to_string(), |n| format!("{} (as corrected)", read(n))), None));
        } else {
            v.push(('a', format!("{} (as read)", read(self.now.unwrap_or(self.raw))), None));
        }
        if !self.sung && (self.weak || (self.changed && self.now.is_some())) {
            v.push((if v.len() == 1 { 'b' } else { 'c' }, "not a printed note head (a stray mark, text, part of a slur or of another symbol)".into(), Some(Fact::Drop)));
        }
        v
    }
}

fn dur_desc(t: NoteType, d: u8, rest: bool) -> String {
    format!("{}{} {}", if d > 0 { "dotted ".repeat(d as usize) } else { String::new() }, type_name(t), if rest { "rest" } else { "note" })
}

/// 一问：哪一小节、各元素。
#[derive(Clone, Debug)]
pub struct Target {
    pub system: usize,
    pub row: usize,
    pub measure: usize,
    pub pi: usize,
    pub si: usize,
    /// 小节的 x 段（核对坐标）。
    pub x0: f64,
    pub x1: f64,
    /// 这一小节该有多少份（拍号）。
    pub want: u32,
    pub items: Vec<Item>,
}

/// 这一处里拼好的乐谱中带这个 id 的事件。
fn event_of(session: &Session, rid: Rid) -> Option<&Event> {
    session.song().score.parts.iter().flat_map(|p| p.measures.iter()).flat_map(|m| m.events.iter()).find(|e| e.src.iter().any(|h| h.src.rid == Some(rid)))
}

/// 一处可疑：码、说明、id、框。
type Spot = (String, String, Option<Rid>, Rect);

/// 要问的小节：(系统, 行, 小节) → 落在这一小节的可疑（beat.fix 的说明、head.weak 的 id）。
fn spots(session: &Session) -> Vec<((usize, usize, usize), Vec<Spot>)> {
    let mut out: Vec<((usize, usize, usize), Vec<Spot>)> = Vec::new();
    for d in &session.song().doubts {
        if d.code != codes::BEAT_FIX && d.code != codes::HEAD_WEAK {
            continue;
        }
        let Some(m) = d.at.measure else { continue };
        let k = (d.at.system, d.at.row, m);
        let v = (d.code.clone(), d.note.clone(), d.rid, d.rect);
        match out.iter_mut().find(|o| o.0 == k) {
            Some(o) => o.1.push(v),
            None => out.push((k, vec![v])),
        }
    }
    out.sort_by_key(|o| o.0);
    out
}

/// 出一问的底子：这一小节这一行的识别原读逐个对拼好的乐谱。没有要问的元素回 None。
/// `numbered`：各页各行带号的识别原读（[`dolce_omr_staff::song::numbered_notes`]）。
pub fn target(session: &Session, numbered: &[Vec<RowNotes>], (system, row, measure): (usize, usize, usize), doubts: &[Spot]) -> Option<Target> {
    let song = session.song();
    let s = song.systems.get(system)?;
    let r = s.rows.get(row)?;
    let si = *s.staves.get(row)?;
    let pi = s.page - 1;
    let page = session.pages().get(pi)?;
    let up = page.layout.up;
    let (part, staff) = song.slot_at.get(r.part).copied().unwrap_or((r.part, 1));
    let (clef, _, time) = super::s1::effective(&song.score, part, staff, measure);
    let want = time.map_or(DIVISIONS * 4, dolce_omr_core::sheet::score::measure_divisions);
    let clef = clef.unwrap_or(Clef::TREBLE);
    // 小节的 x 段：可疑框中心左右最近的小节线（工作坐标），两头没有就到行首区右缘 / 谱表右缘
    let cx = doubts.iter().map(|d| d.3.x + d.3.w / 2.0).sum::<f64>() / doubts.len() as f64 * up;
    let st = &page.layout.staves[si];
    let lead = page.attrs[si].lead_end;
    let bars: Vec<f64> = page.layout.bars[si].iter().map(|b| b.x).filter(|&x| x > lead).collect();
    let x0 = bars.iter().copied().filter(|&x| x < cx).fold(lead, f64::max);
    let x1 = bars.iter().copied().filter(|&x| x > cx).fold(st.right, f64::min);
    let fix = doubts.iter().find(|d| d.0 == codes::BEAT_FIX).map(|d| d.1.as_str());
    let (tails_fixed, dropped) = fix.map_or((false, false), |n| (n.contains("Tails"), n.contains("Drop")));
    let weak: Vec<Rid> = doubts.iter().filter(|d| d.0 == codes::HEAD_WEAK).filter_map(|d| d.2).collect();
    let pinned = |rid: &Rid| session.constraints().pins.iter().any(|p| p.0 == *rid);
    let notes = numbered.get(pi)?.get(si)?;
    let mut items = Vec::new();
    for c in notes.chords.iter().filter(|c| c.x > x0 && c.x < x1) {
        let rids: Vec<Rid> = c.heads.iter().filter_map(|h| h.rid).collect();
        let Some(&first) = rids.first() else { continue };
        let raw = (c.ntype(), c.dots);
        let ev = event_of(session, first);
        let now = ev.map(|e| (e.ntype, e.dots));
        let sung = ev.is_some_and(|e| e.lyrics.iter().any(|l| !l.text.trim().is_empty()));
        let changed = fix.is_some() && !rids.iter().any(pinned) && match now {
            None => dropped,
            Some(n) => tails_fixed && n != raw,
        };
        let is_weak = rids.iter().any(|r| weak.contains(r)) && now.is_some() && !sung && c.kind() == HeadKind::Filled;
        items.push(Item {
            rids,
            x: c.x / up,
            pitches: c.heads.iter().map(|h| clef.pitch_at(h.pos)).collect(),
            raw,
            now,
            stem_up: c.stem.map(|s| s.up),
            beamed: c.beamed,
            changed,
            weak: is_weak,
            sung,
        });
    }
    for rs in notes.rests.iter().filter(|r| r.x > x0 && r.x < x1 && r.measures < 2) {
        let Some(rid) = rs.rid else { continue };
        let raw = (rs.ntype, rs.dots);
        let now = event_of(session, rid).map(|e| (e.ntype, e.dots));
        let changed = fix.is_some() && dropped && now.is_none() && !pinned(&rid);
        items.push(Item { rids: vec![rid], x: rs.x / up, pitches: Vec::new(), raw, now, stem_up: None, beamed: false, changed, weak: false, sung: false });
    }
    if !items.iter().any(Item::asked) {
        return None;
    }
    items.sort_by(|a, b| a.x.total_cmp(&b.x));
    Some(Target { system, row, measure, pi, si, x0: x0 / up, x1: x1 / up, want, items })
}

/// 出一问：图与文字。
pub fn question(session: &Session, t: &Target, grays: &[Option<GrayRef>]) -> Option<Vec<Block>> {
    let page = session.pages().get(t.pi)?;
    let gray = (*grays.get(t.pi)?)?;
    let up = page.layout.up;
    let st = &page.layout.staves[t.si];
    let sp = st.space() / up;
    let (top, bottom) = (st.top(st.left) / up, st.bottom(st.left) / up);
    let view = Rect::new(t.x0 - 3.0 * sp, top - 5.0 * sp, t.x1 - t.x0 + 6.0 * sp, bottom - top + 10.0 * sp);
    let labels: Vec<(usize, f64)> = t.items.iter().enumerate().map(|(k, it)| (k + 1, it.x)).collect();
    let png = crop::render_labeled(gray, view, crop::zoom_for(sp), &labels).ok()?;
    let mut lines = String::new();
    let mut asked = String::new();
    for (k, it) in t.items.iter().enumerate() {
        let what = if it.pitches.is_empty() {
            "rest".to_string()
        } else {
            let ps: Vec<String> = it.pitches.iter().map(pitch_name).collect();
            let mut d = format!("{} {}", if ps.len() > 1 { "chord" } else { "note head" }, ps.join("+"));
            if let Some(u) = it.stem_up {
                d.push_str(if u { ", stem up" } else { ", stem down" });
            }
            if it.beamed {
                d.push_str(", beamed");
            }
            d
        };
        if it.asked() {
            let opts: Vec<String> = it.options().iter().map(|(c, s, _)| format!("\"{c}\" = {s}")).collect();
            lines.push_str(&format!("#{} {what}: QUESTION\n", k + 1));
            asked.push_str(&format!("#{}: {}\n", k + 1, opts.join("; ")));
        } else {
            let now = it.now.map_or("deleted".to_string(), |(t, d)| dur_desc(t, d, it.pitches.is_empty()));
            lines.push_str(&format!("#{} {what}: {now}\n", k + 1));
        }
    }
    let text = format!(
        "You are checking the output of an optical music recognition program. The image shows one measure of one staff of a printed score \
(a little of the neighbouring measures is visible at the left and right edges; only the measure between the barlines matters). \
The red numbers in the white band above the image mark the elements the program found, left to right; each red tick points down at its element.\n\n\
The measure should last {} quarter notes in each voice.\n\n\
The program read:\n{lines}\n\
For some elements the program was unsure between readings. Pick the reading that matches what is printed:\n{asked}\n\
Count flags and beams, check filled vs hollow note heads and augmentation dots, and check whether a mark really is a note head. \
Answer with only a JSON array, one object per element you were asked about: [{{\"n\": 3, \"pick\": \"a\"}}]. \
Leave out an element if you cannot clearly see which reading is right. Do not use any tools.",
        super::s3::quarters(t.want)
    );
    Some(vec![Block::Text(text), Block::Png(png)])
}

/// 解析回答：(号, 选项字母)。号不是要问的、字母不在选项里的整问作废。
pub fn parse(text: &str, t: &Target) -> Result<Vec<(usize, char)>, String> {
    let v = json_array(text)?;
    v.iter()
        .map(|o| {
            let n = o["n"].as_u64().ok_or("缺 n")? as usize;
            let it = t.items.get(n.wrapping_sub(1)).filter(|it| it.asked()).ok_or(format!("没问 #{n}"))?;
            let c = o["pick"].as_str().and_then(|s| s.trim().chars().next()).map(|c| c.to_ascii_lowercase()).ok_or("缺 pick")?;
            if !it.options().iter().any(|o| o.0 == c) {
                return Err(format!("#{n} 没有选项 {c}"));
            }
            Ok((n, c))
        })
        .collect()
}

/// 选择 → 会话操作（只有与现状不同的）。
pub fn ops(t: &Target, picks: &[(usize, char)]) -> Vec<Op> {
    let mut out = Vec::new();
    for &(n, c) in picks {
        let it = &t.items[n - 1];
        let Some((_, _, Some(fact))) = it.options().into_iter().find(|o| o.0 == c) else { continue };
        match fact {
            Fact::Drop => out.extend(it.rids.iter().map(|&rid| Op::Pin { rid, fact: Fact::Drop })),
            f => out.push(Op::Pin { rid: it.rids[0], fact: f }),
        }
    }
    out
}

/// 这一小节现在被满拍裁决改过的元素（第一个头 / 休止的号）。
fn changed_now(session: &Session, numbered: &[Vec<RowNotes>], at: (usize, usize, usize)) -> Vec<Rid> {
    let Some((_, doubts)) = spots(session).into_iter().find(|s| s.0 == at) else { return Vec::new() };
    target(session, numbered, at, &doubts).map_or(Vec::new(), |t| t.items.iter().filter(|it| it.changed).map(|it| it.rids[0]).collect())
}

/// 这一问有没有答得过验收的选项：在会话副本上逐个试（单选一个元素的各选项，外加所有要问的元素选同一个字母），
/// 照 [`review`] 同一套验收（满拍、同系统不变差、裁决不挪改动）。一个都过不了的不问——答什么都收不下
/// （独唱谱、新编、合唱谱抽样 69 问一问没收：选原读后裁决挪改动、或改完不满拍）。
fn feasible(session: &Session, numbered: &[Vec<RowNotes>], t: &Target, at: (usize, usize, usize)) -> bool {
    let asked: Vec<usize> = t.items.iter().enumerate().filter(|(_, it)| it.asked()).map(|(k, _)| k + 1).collect();
    let mut tries: Vec<Vec<(usize, char)>> = Vec::new();
    for &n in &asked {
        for (c, _, fact) in t.items[n - 1].options() {
            if fact.is_some() {
                tries.push(vec![(n, c)]);
            }
        }
    }
    if asked.len() > 1 {
        for c in ['a', 'b', 'c'] {
            tries.push(asked.iter().map(|&n| (n, c)).collect());
        }
    }
    let was: Vec<Rid> = t.items.iter().filter(|it| it.changed).map(|it| it.rids[0]).collect();
    tries.into_iter().any(|picks| {
        let o = ops(t, &picks);
        if o.is_empty() {
            return false;
        }
        let mut s = session.clone();
        apply_checked(&mut s, at, false, o).is_ok() && changed_now(&s, numbered, at).into_iter().all(|r| was.contains(&r))
    })
}

/// 复核一首里满拍裁决改过的、头可疑的小节，回做了几条操作。
pub fn review(rv: &Reviewer, song: &str, session: &mut Session, grays: &[Option<GrayRef>]) -> usize {
    let mut applied = 0;
    let numbered = dolce_omr_staff::song::numbered_notes(session.pages());
    for (at, doubts) in spots(session) {
        let Some(t) = target(session, &numbered, at, &doubts) else { continue };
        if !feasible(session, &numbered, &t, at) {
            continue;
        }
        let Some(blocks) = question(session, &t, grays) else { continue };
        let asked: Vec<String> = t.items.iter().enumerate().filter(|(_, it)| it.asked()).map(|(k, it)| format!("#{}{}", k + 1, if it.changed { "改" } else { "弱" })).collect();
        let mut entry = json!({ "song": song, "kind": "s4", "system": at.0, "row": at.1, "measure": at.2 + 1, "items": t.items.len(), "asked": asked });
        entry["at"] = doubts.iter().map(|d| d.3).reduce(|a, b| a.union(&b)).and_then(|r| super::rect_at(session, at.0, r)).unwrap_or_default();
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
                        let o = ops(&t, &picks);
                        if !o.is_empty() {
                            let pinned: Vec<Rid> = o.iter().filter_map(|op| if let Op::Pin { rid, .. } = op { Some(*rid) } else { None }).collect();
                            match apply_checked(session, at, false, o) {
                                Ok(done) => {
                                    // 裁决把改动挪到了没问过的元素上：钉住一个、它改另一个，等于换了一种凑法，没法验
                                    let was: Vec<Rid> = t.items.iter().filter(|it| it.changed).map(|it| it.rids[0]).collect();
                                    let moved: Vec<Rid> = changed_now(session, &numbered, at).into_iter().filter(|r| !was.contains(r)).collect();
                                    if moved.is_empty() {
                                        applied += done.len();
                                        entry["ops"] = json!(done);
                                    } else {
                                        for rid in pinned {
                                            let _ = session.apply(Op::Unpin { rid });
                                        }
                                        entry["rejected"] = json!(format!("满拍裁决改去改了别的 {} 个", moved.len()));
                                    }
                                }
                                Err(e) => entry["rejected"] = json!(e),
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

    fn item(changed: bool, weak: bool, now: Option<(NoteType, u8)>) -> Item {
        let rid = Rid { kind: dolce_omr_core::sheet::result::RidKind::Note, n: 1 };
        Item { rids: vec![rid], x: 0.0, pitches: vec![Pitch { step: 4, octave: 4, alter: 0 }], raw: (NoteType::Quarter, 0), now, stem_up: Some(true), beamed: false, changed, weak, sung: false }
    }

    #[test]
    fn options_and_ops() {
        let t = Target { system: 0, row: 0, measure: 0, pi: 0, si: 0, x0: 0.0, x1: 10.0, want: DIVISIONS * 4, items: vec![item(true, false, Some((NoteType::Eighth, 0))), item(false, false, Some((NoteType::Quarter, 0))), item(false, true, Some((NoteType::Quarter, 0))), item(true, false, None)] };
        // 改过的：a 原读、b 改后、c 删
        assert_eq!(t.items[0].options().iter().map(|o| o.0).collect::<String>(), "abc");
        // 头可疑：a 留、b 删；删了的：a 原读、b 删着
        assert_eq!(t.items[2].options().iter().map(|o| o.0).collect::<String>(), "ab");
        assert_eq!(t.items[3].options().iter().map(|o| o.0).collect::<String>(), "ab");
        // 挂着歌词的改过的音：不给删
        let mut sung = item(true, false, Some((NoteType::Eighth, 0)));
        sung.sung = true;
        assert_eq!(sung.options().iter().map(|o| o.0).collect::<String>(), "ab");
        let picks = parse("```json\n[{\"n\":1,\"pick\":\"a\"},{\"n\":3,\"pick\":\"B\"},{\"n\":4,\"pick\":\"b\"}]\n```", &t).unwrap();
        let o = ops(&t, &picks);
        assert_eq!(o.len(), 2);
        assert!(matches!(o[0], Op::Pin { fact: Fact::Duration { ntype: NoteType::Quarter, dots: 0 }, .. }));
        assert!(matches!(o[1], Op::Pin { fact: Fact::Drop, .. }));
        assert!(parse("[{\"n\":2,\"pick\":\"a\"}]", &t).is_err());
        assert!(parse("[{\"n\":1,\"pick\":\"d\"}]", &t).is_err());
    }
}
