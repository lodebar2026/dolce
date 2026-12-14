//! **S3 不满拍小节重读**：满拍裁决只能在识别自己给的候选里选，凑不满（`beat.short` / `beat.over`）或拍位与别的行不齐
//! （`beat.misaligned`）的小节，多半是符尾 / 符杠道数、叠头、别的墨收成了头或休止、漏了头——人看一眼就定。
//!
//! 出题：一问一个小节（一行）。裁出这一小节（左右各带一点邻小节），图上方另起一条白带按元素的 x 标号
//! （[`super::crop::render_labeled`]，谱面上不画框，免得压住附点、符尾）；系统有几行时另附一张同一小节各行的图看拍位。
//! 文字列出各号现在认的（时值、音高、干向、连杠）、拍号与各声部现在的合计。
//!
//! LLM 只能回四种改动（不让它整小节重写）：改时值 / 附点、删、改音高（只许挪一个音级）、在两号之间补音。
//! 折成会话操作：改时值、删、改音高 → `Op::Pin`；补音按音高算 y、在前后两号之间开窗回原图找头（[`Heads`]），**找不到墨、头型对不上都不收**。
//!
//! 验收（不看 LLM 自报的把握，只看墨与满拍）：整组做完后，这一小节这一行不能还有 `beat.short` / `beat.over` / `beat.misaligned`，
//! 同系统这三类可疑的个数不能变多；过不了整组撤回（`Op::Unpin`）。验收前先看这处可疑还在不在——前面别的小节改完，
//! 这一处可能已经跟着好了。
use super::acp::Block;
use super::crop::{self, GrayRef};
use super::{json_array, Reviewer};
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::music::{Clef, Key, Pitch};
use dolce_omr_core::sheet::result::{codes, Rid};
use dolce_omr_core::sheet::score::{Event, NoteType, DIVISIONS};
use dolce_omr_core::source::raster::SourceImage;
use dolce_omr_staff::notes::heads::HeadKind;
use dolce_omr_staff::page::PageFrame;
use dolce_omr_staff::session::{Op, Session};
use dolce_omr_staff::song::{Fact, NewNote};
use serde_json::{json, Value};
use std::cell::RefCell;

/// 算「这一处还不满拍」的可疑码。
pub(super) const BAD: [&str; 3] = [codes::BEAT_SHORT, codes::BEAT_OVER, codes::BEAT_MISALIGNED];

/// 回原图找头：各页（结果页下标）的源图，取景（[`dolce_omr_staff::page::frame_page`]）用到才做、做一次留着。纯矢量页没有源图，不补音。
pub struct Heads<'a> {
    srcs: Vec<Option<&'a SourceImage>>,
    frames: RefCell<Vec<Option<Option<PageFrame>>>>,
}

impl<'a> Heads<'a> {
    pub fn new(srcs: Vec<Option<&'a SourceImage>>) -> Heads<'a> {
        let n = srcs.len();
        Heads { srcs, frames: RefCell::new((0..n).map(|_| None).collect()) }
    }

    pub fn none() -> Heads<'static> {
        Heads { srcs: Vec::new(), frames: RefCell::new(Vec::new()) }
    }

    /// 第 `pi` 页第 `si` 行谱上 (x, y)（工作坐标）附近找头（[`dolce_omr_staff::notes::head_near`]）。
    fn near(&self, session: &Session, pi: usize, si: usize, x: f64, y: f64) -> Option<(f64, i32, HeadKind, Option<dolce_omr_staff::notes::stems::Stem>)> {
        let src = (*self.srcs.get(pi)?)?;
        let mut frames = self.frames.borrow_mut();
        let f = frames[pi].get_or_insert_with(|| dolce_omr_staff::page::frame_page(src, None)).as_ref()?;
        let page = session.pages().get(pi)?;
        let (h, stem, _) = dolce_omr_staff::notes::head_near(f, &page.attrs, si, x, y)?;
        Some((h.x, h.pos, h.kind, stem))
    }
}

/// 小节里的一个元素（一个和弦或一个休止），号码自左而右从 1 起。
#[derive(Clone, Debug)]
pub struct Item {
    /// 和弦各音 / 休止的识别 id。
    pub rids: Vec<Rid>,
    pub pitches: Vec<Pitch>,
    pub ntype: NoteType,
    pub dots: u8,
    pub stem_up: Option<bool>,
    pub beamed: bool,
    pub tuplet: Option<(u8, u8)>,
    pub voice: u8,
    /// 源框（核对坐标）。
    pub rect: Rect,
}

impl Item {
    fn rest(&self) -> bool {
        self.pitches.is_empty()
    }

    fn cx(&self) -> f64 {
        self.rect.x + self.rect.w / 2.0
    }

    /// 占多少份（连音折算后）。
    fn dur(&self) -> u32 {
        let d = self.ntype.dotted(self.dots);
        self.tuplet.map_or(d, |(a, n)| d * n as u32 / a.max(1) as u32)
    }
}

/// 一问：哪一处、现在认的元素。
#[derive(Clone, Debug)]
pub struct Target {
    pub code: String,
    pub system: usize,
    pub row: usize,
    pub measure: usize,
    /// 结果页下标、页内谱行。
    pub pi: usize,
    pub si: usize,
    /// 小节框（核对坐标；可疑项的框）。
    pub rect: Rect,
    pub want: u32,
    pub clef: Clef,
    pub fifths: i8,
    pub items: Vec<Item>,
}

/// 现在不满拍的各处（全曲系统号, 行, 小节, 码, 框）。
pub(super) fn bad_spots(session: &Session) -> Vec<(usize, usize, usize, String, Rect)> {
    session.song().doubts.iter().filter(|d| BAD.contains(&d.code.as_str())).filter_map(|d| Some((d.at.system, d.at.row, d.at.measure?, d.code.clone(), d.rect))).collect()
}

/// 第 `system` 个系统第 `row` 行第 `measure` 小节现在认的，出一问的底子；小节里没有带源框的元素回 None。
pub fn target(session: &Session, system: usize, row: usize, measure: usize, code: &str, rect: Rect) -> Option<Target> {
    let song = session.song();
    let s = song.systems.get(system)?;
    let r = s.rows.get(row)?;
    let si = *s.staves.get(row)?;
    let (part, staff) = song.slot_at.get(r.part).copied().unwrap_or((r.part, 1));
    let (clef, fifths, time) = super::s1::effective(&song.score, part, staff, measure);
    let m = song.score.parts.get(part)?.measures.get(measure)?;
    let mine = |e: &&Event| e.staff.max(1) == staff.max(1);
    let mut items: Vec<Item> = m
        .events
        .iter()
        .filter(mine)
        .filter_map(|e| {
            let at = e.src.iter().find_map(|h| h.src.at)?;
            let rect = e.src.iter().filter_map(|h| h.src.at).map(|a| a.rect).fold(at.rect, |a, b| a.union(&b));
            Some(Item {
                rids: e.src.iter().filter_map(|h| h.src.rid).collect(),
                pitches: e.pitches.clone(),
                ntype: e.ntype,
                dots: e.dots,
                stem_up: e.stem_up,
                beamed: e.beam != 0,
                tuplet: e.tuplet.map(|t| (t.actual, t.normal)),
                voice: e.voice,
                rect,
            })
        })
        .filter(|it| !it.rids.is_empty())
        .collect();
    if items.is_empty() {
        return None;
    }
    items.sort_by(|a, b| a.cx().total_cmp(&b.cx()).then(a.voice.cmp(&b.voice)));
    let want = time.map_or(DIVISIONS * 4, dolce_omr_core::sheet::score::measure_divisions);
    Some(Target { code: code.to_string(), system, row, measure, pi: s.page - 1, si, rect, want, clef: clef.unwrap_or(Clef::TREBLE), fifths, items })
}

pub(super) fn type_name(t: NoteType) -> &'static str {
    match t {
        NoteType::Whole => "whole",
        NoteType::Half => "half",
        NoteType::Quarter => "quarter",
        NoteType::Eighth => "eighth",
        NoteType::N16th => "16th",
        NoteType::N32nd => "32nd",
    }
}

fn type_of(s: &str) -> Option<NoteType> {
    Some(match s.trim().to_ascii_lowercase().as_str() {
        "whole" => NoteType::Whole,
        "half" => NoteType::Half,
        "quarter" => NoteType::Quarter,
        "eighth" | "8th" => NoteType::Eighth,
        "16th" | "sixteenth" => NoteType::N16th,
        "32nd" | "thirty-second" => NoteType::N32nd,
        _ => return None,
    })
}

pub(super) fn pitch_name(p: &Pitch) -> String {
    let acc = match p.alter {
        1 => "#",
        -1 => "b",
        2 => "##",
        -2 => "bb",
        _ => "",
    };
    format!("{}{acc}{}", p.step_name(), p.octave)
}

/// 「G4」→ (音名序号, 八度)；升降不看（照调号补）。
fn parse_pitch(s: &str) -> Option<(u8, i8)> {
    let s = s.trim();
    let mut cs = s.chars();
    let step = "CDEFGAB".find(cs.next()?.to_ascii_uppercase())? as u8;
    let rest: String = cs.filter(|c| !matches!(c, '#' | 'b' | '♯' | '♭' | 'n' | '♮')).collect();
    let oct: i8 = rest.parse().ok()?;
    (0..=9).contains(&oct).then_some((step, oct))
}

/// 份 → 「n quarter notes」。
pub(super) fn quarters(d: u32) -> String {
    let q = d as f64 / DIVISIONS as f64;
    if (q - q.round()).abs() < 1e-6 { format!("{}", q.round()) } else { format!("{q:.3}").trim_end_matches('0').to_string() }
}

/// 出一问：图与文字。
pub fn question(session: &Session, t: &Target, grays: &[Option<GrayRef>]) -> Option<Vec<Block>> {
    let song = session.song();
    let page = session.pages().get(t.pi)?;
    let gray = (*grays.get(t.pi)?)?;
    let up = page.layout.up;
    let st = &page.layout.staves[t.si];
    let sp = st.space() / up;
    let (top, bottom) = (st.top(st.left) / up, st.bottom(st.left) / up);
    let y0 = t.items.iter().map(|i| i.rect.y).fold(top - 4.0 * sp, f64::min) - sp;
    let y1 = t.items.iter().map(|i| i.rect.y + i.rect.h).fold(bottom + 4.0 * sp, f64::max) + sp;
    let view = Rect::new(t.rect.x - 3.0 * sp, y0, t.rect.w + 6.0 * sp, y1 - y0);
    let labels: Vec<(usize, f64)> = t.items.iter().enumerate().map(|(k, it)| (k + 1, it.cx())).collect();
    let png = crop::render_labeled(gray, view, crop::zoom_for(sp), &labels).ok()?;
    let mut blocks = Vec::new();
    let s = &song.systems[t.system];
    let multi = s.staves.len() > 1;
    let mut lines = String::new();
    for (k, it) in t.items.iter().enumerate() {
        let what = if it.rest() {
            format!("{}{} rest", type_name(it.ntype), if it.dots > 0 { format!(" with {} dot(s)", it.dots) } else { String::new() })
        } else {
            let ps: Vec<String> = it.pitches.iter().map(pitch_name).collect();
            let mut d = format!("{}{} {} {}", type_name(it.ntype), if it.dots > 0 { format!(" dotted{}", if it.dots > 1 { "x2" } else { "" }) } else { String::new() }, if ps.len() > 1 { "chord" } else { "note" }, ps.join("+"));
            if let Some(u) = it.stem_up {
                d.push_str(if u { ", stem up" } else { ", stem down" });
            }
            if it.beamed {
                d.push_str(", beamed");
            }
            d
        };
        let tup = it.tuplet.map_or(String::new(), |(a, n)| format!(", in a {a}:{n} tuplet"));
        lines.push_str(&format!("#{} {what}{tup}{}\n", k + 1, if t.items.iter().any(|i| i.voice != 1) { format!(" (voice {})", it.voice) } else { String::new() }));
    }
    let mut voices: Vec<u8> = t.items.iter().map(|i| i.voice).collect();
    voices.sort_unstable();
    voices.dedup();
    let totals: Vec<String> = voices.iter().map(|&v| format!("voice {v}: {}", quarters(t.items.iter().filter(|i| i.voice == v || i.voice == 0).map(Item::dur).sum()))).collect();
    let problem = match t.code.as_str() {
        c if c == codes::BEAT_OVER => "the durations add up to MORE than the time signature allows",
        c if c == codes::BEAT_MISALIGNED => "the durations add up correctly, but the beat positions do not line up with the other staves of the system",
        _ => "the durations add up to LESS than the time signature requires",
    };
    let text = format!(
        "You are checking the output of an optical music recognition program. The first image shows one measure of one staff of a printed score \
(a little of the neighbouring measures is visible at the left and right edges; only the measure between the barlines matters). \
The red numbers in the white band above the image mark the elements the program found, left to right; each red tick points down at its element.{}\n\n\
Clef: {}. Key signature: {}. The measure should last {} quarter notes, but {problem}. Current totals in quarter notes: {}.\n\n\
The program read:\n{lines}\n\
Compare with what is printed. Count flags and beams, check filled vs hollow note heads and augmentation dots, look for note heads the program missed \
and for elements that are not notes or rests at all (stray marks, text, a small grace note read as a normal note). \
Answer with only a JSON array of the minimal changes that make the reading match the printed music, using only these forms:\n\
{{\"op\": \"duration\", \"n\": 3, \"type\": \"eighth\", \"dots\": 0}}  — element #3 has another printed duration (type: whole, half, quarter, eighth, 16th, 32nd)\n\
{{\"op\": \"delete\", \"n\": 3}}  — #3 is not a printed note or rest\n\
{{\"op\": \"pitch\", \"n\": 3, \"pitch\": \"A4\"}}  — the single note head #3 sits one line or space higher or lower (letter and octave only, ignore accidentals)\n\
{{\"op\": \"insert\", \"after\": 3, \"pitch\": \"G4\", \"type\": \"quarter\", \"dots\": 0}}  — a printed note head (not a rest) was missed between #3 and #4 (\"after\": 0 means before #1)\n\
Answer [] if the reading already matches what is printed (for example when the measure really is incomplete: a pickup, or a measure split by a repeat or line break). \
Do not guess: only change what you can clearly see. Do not use any tools.",
        if multi { " The second image shows the same measure on all staves of the system, for comparing beat positions." } else { "" },
        super::s1::clef_name(Some(t.clef)),
        super::s1::key_name(t.fifths),
        quarters(t.want),
        totals.join(", "),
    );
    blocks.push(Block::Text(text));
    blocks.push(Block::Png(png));
    if multi {
        let all: Vec<_> = s.staves.iter().map(|&i| &page.layout.staves[i]).collect();
        let stop = all.iter().map(|s| s.top(s.left)).fold(f64::INFINITY, f64::min) / up;
        let sbot = all.iter().map(|s| s.bottom(s.left)).fold(f64::NEG_INFINITY, f64::max) / up;
        let v = Rect::new(t.rect.x - 3.0 * sp, stop - 4.0 * sp, t.rect.w + 6.0 * sp, sbot - stop + 8.0 * sp);
        if let Ok(p) = crop::render(gray, v, crop::zoom_for(sp) * 0.7, &[]) {
            blocks.push(Block::Png(p));
        }
    }
    Some(blocks)
}

/// 一条改动（号码从 1 起）。
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Duration { n: usize, ntype: NoteType, dots: u8 },
    Delete { n: usize },
    Pitch { n: usize, step: u8, octave: i8 },
    Insert { after: usize, step: u8, octave: i8, ntype: NoteType, dots: u8 },
}

/// 解析回答；号码越界、取值不认识的整问作废（不答）。
pub fn parse(text: &str, items: usize) -> Result<Vec<Change>, String> {
    let v = json_array(text)?;
    let num = |o: &Value, k: &str| o[k].as_u64().map(|n| n as usize).ok_or_else(|| format!("缺 {k}"));
    let dots = |o: &Value| -> Result<u8, String> {
        let d = o["dots"].as_u64().unwrap_or(0);
        if d > 2 {
            return Err(format!("附点 {d}"));
        }
        Ok(d as u8)
    };
    let ty = |o: &Value| o["type"].as_str().and_then(type_of).ok_or_else(|| format!("不认识的时值 {}", o["type"]));
    let pitch = |o: &Value| o["pitch"].as_str().and_then(parse_pitch).ok_or_else(|| format!("不认识的音高 {}", o["pitch"]));
    let check = |n: usize| if (1..=items).contains(&n) { Ok(n) } else { Err(format!("没有 #{n}")) };
    v.iter()
        .map(|o| {
            Ok(match o["op"].as_str().unwrap_or("") {
                "duration" => Change::Duration { n: check(num(o, "n")?)?, ntype: ty(o)?, dots: dots(o)? },
                "delete" => Change::Delete { n: check(num(o, "n")?)? },
                "pitch" => {
                    let (step, octave) = pitch(o)?;
                    Change::Pitch { n: check(num(o, "n")?)?, step, octave }
                }
                "insert" => {
                    let after = num(o, "after")?;
                    if after > items {
                        return Err(format!("没有 #{after}"));
                    }
                    let (step, octave) = pitch(o)?;
                    Change::Insert { after, step, octave, ntype: ty(o)?, dots: dots(o)? }
                }
                op => return Err(format!("不认识的改动「{op}」")),
            })
        })
        .collect()
}

/// 一组里改时值、改音高至多几处。再多就是整小节重写（凑满拍的办法总有，对不对没法验）：独唱谱档量过，正常的组至多三处，
/// 超的那组把一小节十个元素八个改成十六分音符凑满了拍，判分变坏。删、补不算——删假元素（调号读成音）一组删五六个是常事，补音另有原图验墨。
const MAX_REREADS: usize = 3;

/// 补音的头型对上时值。
fn kind_of(t: NoteType) -> HeadKind {
    match t {
        NoteType::Whole => HeadKind::Whole,
        NoteType::Half => HeadKind::Half,
        _ => HeadKind::Filled,
    }
}

fn tails_of(t: NoteType) -> u8 {
    match t {
        NoteType::Eighth => 1,
        NoteType::N16th => 2,
        NoteType::N32nd => 3,
        _ => 0,
    }
}

/// 改动 → 会话操作。改音高只许挪一个音级、只对单音；补音回原图找头，找不到、头型对不上回 Err（整组不收）。
pub fn ops(session: &Session, t: &Target, changes: &[Change], heads: &Heads) -> Result<Vec<Op>, String> {
    let page = session.pages().get(t.pi).ok_or("没有这一页")?;
    let up = page.layout.up;
    let st = &page.layout.staves[t.si];
    let sp = st.space();
    let key = Key { fifths: t.fifths };
    let rereads = changes.iter().filter(|c| matches!(c, Change::Duration { .. } | Change::Pitch { .. })).count();
    if rereads > MAX_REREADS {
        return Err(format!("改时值、音高 {rereads} 处，等于重写整小节"));
    }
    let mut out = Vec::new();
    for c in changes {
        match *c {
            Change::Duration { n, ntype, dots } => {
                let it = &t.items[n - 1];
                if (it.ntype, it.dots) != (ntype, dots) {
                    out.push(Op::Pin { rid: it.rids[0], fact: Fact::Duration { ntype, dots } });
                }
            }
            Change::Delete { n } => out.extend(t.items[n - 1].rids.iter().map(|&rid| Op::Pin { rid, fact: Fact::Drop })),
            Change::Pitch { n, step, octave } => {
                let it = &t.items[n - 1];
                if it.pitches.len() != 1 {
                    return Err(format!("#{n} 不是单音，不改音高"));
                }
                let pitch = Pitch { step, octave, alter: key.alter_of(step) };
                let d = (t.clef.pos_of(pitch) - t.clef.pos_of(it.pitches[0])).abs();
                if d > 1 {
                    return Err(format!("#{n} 音高挪了 {d} 个音级"));
                }
                if d == 1 {
                    out.push(Op::Pin { rid: it.rids[0], fact: Fact::Pitch { pitch } });
                }
            }
            Change::Insert { after, step, octave, ntype, dots } => {
                // 前后两号之间（工作坐标）；两头没有元素就到小节线
                let left = if after == 0 { t.rect.x } else { t.items[after - 1].cx() } * up;
                let right = t.items.get(after).map_or(t.rect.x + t.rect.w, |i| i.cx()) * up;
                let (lo, hi) = (left + 0.6 * sp, right - 0.6 * sp);
                if hi <= lo {
                    return Err(format!("#{after} 之后没有空当补音"));
                }
                let pos = t.clef.pos_of(Pitch { step, octave, alter: 0 });
                let mid = (lo + hi) / 2.0;
                let tries = [mid, mid - 1.5 * sp, mid + 1.5 * sp];
                let found = tries.iter().filter(|&&x| x >= lo && x <= hi).find_map(|&x| heads.near(session, t.pi, t.si, x, st.y_of(x, pos as f64)).filter(|h| h.0 > lo && h.0 < hi));
                let Some((hx, hpos, _, stem)) = found else { return Err(format!("#{after} 之后 {} 处原图上找不到头", pitch_name(&Pitch { step, octave, alter: 0 }))) };
                // 头型照 LLM 说的：找头的实心模板在空心头上也够得上分（独唱谱《主我敬拜你》漏认的附点二分音符报成实心头），
                // 原图上那里有头才是要验的，空心实心它看得清
                let kind = kind_of(ntype);
                let tails = if kind == HeadKind::Filled { tails_of(ntype) } else { 0 };
                out.push(Op::Add { note: NewNote { page: t.pi, staff: t.si, x: hx, y: st.y_of(hx, hpos as f64), pos: hpos, kind, tails, dots, stem } });
            }
        }
    }
    Ok(out)
}

/// 做一组操作；验收不过（或做到一半出错）整组撤回。回 Ok(做了的) / Err(撤回的原因)。
/// 验收：第 `system` 个系统第 `row` 行第 `measure` 小节做完不能不满拍；同系统不满拍的处数，这一处原本就不满拍（`was_bad`）的要少一处，否则不能变多。
pub(super) fn apply_checked(session: &mut Session, (system, row, measure): (usize, usize, usize), was_bad: bool, ops: Vec<Op>) -> Result<Vec<Value>, String> {
    let before = bad_spots(session).iter().filter(|b| b.0 == system).count();
    let limit = if was_bad { before.saturating_sub(1) } else { before };
    let mut undo: Vec<Rid> = Vec::new();
    let mut done = Vec::new();
    let mut err = None;
    for op in ops {
        let desc = serde_json::to_value(&op).unwrap_or_default();
        let pinned = match &op {
            Op::Pin { rid, .. } => Some(*rid),
            _ => None,
        };
        let add = matches!(op, Op::Add { .. });
        match session.apply(op) {
            Ok(_) => {
                undo.extend(pinned);
                if add {
                    undo.extend(session.last_added());
                }
                done.push(desc);
            }
            Err(e) => {
                err = Some(e);
                break;
            }
        }
    }
    let after = bad_spots(session);
    let still = after.iter().any(|b| (b.0, b.1, b.2) == (system, row, measure));
    let now = after.iter().filter(|b| b.0 == system).count();
    let why = match err {
        Some(e) => Some(e),
        None if still => Some("改完这一小节仍不满拍".to_string()),
        None if now > limit => Some(format!("同系统不满拍的处数 {before} → {now}")),
        None => None,
    };
    match why {
        None => Ok(done),
        Some(w) => {
            undo.sort_by_key(|r| r.to_string());
            undo.dedup();
            for rid in undo {
                let _ = session.apply(Op::Unpin { rid });
            }
            Err(w)
        }
    }
}

fn change_desc(c: &Change) -> String {
    let p = |step: u8, octave: i8| pitch_name(&Pitch { step, octave, alter: 0 });
    match *c {
        Change::Duration { n, ntype, dots } => format!("#{n}→{}{}", type_name(ntype), ".".repeat(dots as usize)),
        Change::Delete { n } => format!("#{n} 删"),
        Change::Pitch { n, step, octave } => format!("#{n}→{}", p(step, octave)),
        Change::Insert { after, step, octave, ntype, dots } => format!("#{after}后补 {} {}{}", p(step, octave), type_name(ntype), ".".repeat(dots as usize)),
    }
}

/// 复核一首里不满拍的小节，回做了几条操作。
pub fn review(rv: &Reviewer, song: &str, session: &mut Session, grays: &[Option<GrayRef>], heads: &Heads) -> usize {
    let mut applied = 0;
    let mut spots = bad_spots(session);
    spots.sort_by_key(|a| (a.0, a.2, a.1));
    spots.dedup_by(|a, b| (a.0, a.1, a.2) == (b.0, b.1, b.2));
    for (system, row, measure, _, _) in spots {
        // 前面改完这一处可能已经好了；码与框取现在的
        let Some((_, _, _, code, rect)) = bad_spots(session).into_iter().find(|b| (b.0, b.1, b.2) == (system, row, measure)) else { continue };
        let Some(t) = target(session, system, row, measure, &code, rect) else { continue };
        let Some(blocks) = question(session, &t, grays) else { continue };
        let mut entry = json!({ "song": song, "kind": "s3", "system": system, "row": row, "measure": measure + 1, "code": code, "items": t.items.len() });
        entry["at"] = super::rect_at(session, system, rect).unwrap_or_default();
        match rv.ask(&blocks) {
            Err(e) => entry["error"] = json!(e),
            Ok(a) => {
                entry["cached"] = json!(a.cached);
                entry["secs"] = json!((a.secs * 10.0).round() / 10.0);
                match parse(&a.text, t.items.len()) {
                    Err(e) => {
                        entry["error"] = json!(e);
                        entry["answer"] = json!(a.text.chars().take(600).collect::<String>());
                    }
                    Ok(changes) => {
                        entry["answer"] = json!(changes.iter().map(change_desc).collect::<Vec<_>>());
                        match ops(session, &t, &changes, heads).and_then(|o| if o.is_empty() { Ok(Vec::new()) } else { apply_checked(session, (t.system, t.row, t.measure), true, o) }) {
                            Ok(done) => {
                                applied += done.len();
                                entry["ops"] = json!(done);
                            }
                            Err(e) => entry["rejected"] = json!(e),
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
    fn parse_changes() {
        let c = parse("好的\n```json\n[{\"op\":\"duration\",\"n\":2,\"type\":\"eighth\",\"dots\":1},{\"op\":\"delete\",\"n\":3},{\"op\":\"pitch\",\"n\":1,\"pitch\":\"F#4\"},{\"op\":\"insert\",\"after\":0,\"pitch\":\"C5\",\"type\":\"quarter\"}]\n```", 3).unwrap();
        assert_eq!(c[0], Change::Duration { n: 2, ntype: NoteType::Eighth, dots: 1 });
        assert_eq!(c[1], Change::Delete { n: 3 });
        assert_eq!(c[2], Change::Pitch { n: 1, step: 3, octave: 4 });
        assert_eq!(c[3], Change::Insert { after: 0, step: 0, octave: 5, ntype: NoteType::Quarter, dots: 0 });
        assert!(parse("[]", 3).unwrap().is_empty());
        assert!(parse("[{\"op\":\"delete\",\"n\":4}]", 3).is_err());
        assert!(parse("[{\"op\":\"duration\",\"n\":1,\"type\":\"breve\"}]", 3).is_err());
        assert!(parse("[{\"op\":\"rewrite\"}]", 3).is_err());
    }

    #[test]
    fn quarter_totals() {
        assert_eq!(quarters(DIVISIONS * 3), "3");
        assert_eq!(quarters(DIVISIONS * 5 / 2), "2.5");
    }
}
