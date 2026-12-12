//! [`GpScore`] → `ScoreDoc`（**MusicXML 形状**：绝对音高 + 每小节 divisions，与打开 MusicXML、导入 MIDI 同一形状）。
//!
//! 简谱度数由 `jianpu::assign_degrees` 投影，要 MusicXML 就走唯一写出端 `toxml`。口径：
//!
//! - **一条音轨一个声部**，打击乐音轨不转（提示）。GP5 每小节的两个声部记 `voice` 1、2，第二声部整小节空着就不出。
//! - **弦乐器**（显示六线谱的音轨）记 `Part.strings`，每个音带 `Note.tab`（`explicit`：弦品照文件）；显示照音轨的
//!   「五线谱 / 六线谱」开关。只显示五线谱的音轨（人声、钢琴、合成器——GP 一律当 6/7 弦记）不记弦品，只留音高。
//! - **音高**：实际发音 = 空弦 + 变调夹 + 品（品相对变调夹，与 `fingering.rs` 同口径）。谱号按调弦取：
//!   吉他这类用 treble-8（高八度记谱的通行写法，`pitch` 就是实际音高，不另记移调），贝斯用低音谱号 8vb，
//!   空弦都在中音 C 以上的（尤克里里）用高音谱号；不显示六线谱的按平均音高取高音 / 低音谱号。
//! - **时值**：divisions = 每四分音符 64 × 曲中出现过的连音数（n）的最小公倍数，六十四分音符带两个附点、
//!   任意连音都是整数。连音按 GP 的连续同比拍成组：攒到 n 个最小单位为止（`tuplet_groups`）。
//! - **延音线**：GP 的连音音（品照前音）接同声部同弦的前一个音；**击勾弦、滑音**记在起音上、连到同声部同弦的下一个音，
//!   看品高低定击弦（往高）还是勾弦（往低），找不到下一个音的撤掉（`pair_legato`）。
//! - GP3–5 的**倚音**挂在音上，转成主音前面的一个倚音和弦（同弦），带「击 / 滑」过渡的也连上。
//! - 小节头：拍号、调号、反复、房号（连续同房号的几小节成一段）、段落标记（排练号）、双纵线、跳转记号。
//! - 曲中速度变化记速度记号；力度只在与前一个不同时记（GP 缺省 f，开头的 f 不印）。
//! - 歌词按 GP 的写法切：空白与连字符分音节，汉字逐字一个音节；从起始小节起依次落在有音的拍上（跳过休止、延音、倚音）。
//!
//! 不转的（只影响回放或 GP 自己的版面）：混音表的音色音量、RSE、淡入、三连音感（摇摆）、符杠分组、页面设置。

use super::song::*;
use crate::base::Msg;
use crate::edit::respell_measure;
use crate::fingering::DEFAULT_FRETS;
use crate::formats::midi::import::spell;
use crate::harmony::text_harmony;
use crate::helpers::{empty_doc, empty_song, IdGen};
use crate::jianpu::assign_degrees;
use crate::*;
use std::collections::HashMap;

/// 导入结果：模型 + 给状态栏的提示（只有键）
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct GpImportResult {
    pub doc: ScoreDoc,
    pub warnings: Vec<Msg>,
}

const MAX_NOTES: usize = 200_000;

/// 整数版最大公约数：这里约的是 GP 时值分母（u64）。不用 `base::fraction::gcd`：那份照 JS number 走 f64，
/// 套过来要来回转型。
fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// 每四分音符的 divisions
fn divisions_of(s: &GpScore) -> f64 {
    let mut l: u64 = 1;
    for t in &s.tracks {
        for b in &t.bars {
            for beat in b.voices.iter().flatten() {
                if let Some((n, _)) = beat.tuplet {
                    let n = n as u64;
                    l = l / gcd(l, n) * n;
                }
            }
        }
    }
    (64 * l.min(1_000_000)) as f64
}

fn note_type(d: u32) -> NoteType {
    match d {
        1 => NoteType::Whole,
        2 => NoteType::Half,
        4 => NoteType::Quarter,
        8 => NoteType::Eighth,
        16 => NoteType::N16th,
        32 => NoteType::N32nd,
        64 => NoteType::N64th,
        _ => NoteType::N128th,
    }
}

/// 一拍的时值（divisions）
fn beat_len(b: &GpBeat, q: f64) -> f64 {
    let base = q * 4.0 / b.duration.max(1) as f64;
    let dotted = base * (2.0 - 0.5f64.powi(b.dots as i32));
    match b.tuplet {
        Some((n, m)) => dotted * m as f64 / n as f64,
        None => dotted,
    }
}

/// 连音成组：同比的连续拍，攒到「n 个组内最短的拍」那么长（按不计连音的名义时值算）为止。
/// 回（起，止）下标，含两端
fn tuplet_groups(beats: &[&GpBeat]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while i < beats.len() {
        let Some((n, m)) = beats[i].tuplet else {
            i += 1;
            continue;
        };
        let nominal = |b: &GpBeat| (2.0 - 0.5f64.powi(b.dots as i32)) / b.duration.max(1) as f64;
        let mut sum = 0.0;
        let mut unit = f64::INFINITY;
        let mut j = i;
        loop {
            sum += nominal(beats[j]);
            unit = unit.min(1.0 / beats[j].duration.max(1) as f64);
            let full = sum >= n as f64 * unit - 1e-9 && ((sum / unit).round() - sum / unit).abs() < 1e-9 && ((sum / unit).round() as u32).is_multiple_of(n);
            if full || j + 1 >= beats.len() || beats[j + 1].tuplet != Some((n, m)) {
                break;
            }
            j += 1;
        }
        if j > i {
            out.push((i, j));
        }
        i = j + 1;
    }
    out
}

fn creators(s: &GpScore) -> Vec<Creator> {
    let mut out = vec![];
    let mut add = |kind: &str, text: &str| {
        let t = text.trim();
        if !t.is_empty() {
            out.push(Creator { kind: kind.into(), text: t.into() });
        }
    };
    add("composer", &s.music);
    add("lyricist", &s.words);
    add("artist", &s.artist);
    add("transcriber", &s.tab_author);
    out
}

/// 谱号：见模块头
fn clef_of(t: &GpTrack, tab: bool, avg_pitch: f64) -> Clef {
    let g = |oct: Option<f64>| Clef { sign: ClefSign::G, line: Some(2.0), octave_change: oct, staff: None };
    let f = |oct: Option<f64>| Clef { sign: ClefSign::F, line: Some(4.0), octave_change: oct, staff: None };
    if tab {
        let low = t.tuning.iter().copied().min().unwrap_or(40);
        if low < 36 {
            f(Some(-1.0))
        } else if low >= 55 {
            g(None)
        } else {
            g(Some(-1.0))
        }
    } else if avg_pitch < 55.0 {
        f(None)
    } else {
        g(None)
    }
}

fn instrument_of(t: &GpTrack, display: TabDisplay) -> StringedInstrument {
    StringedInstrument {
        tuning: t.tuning.iter().map(|&m| spell(m as f64, 0.0)).collect(),
        capo: (t.capo > 0).then_some(t.capo as f64),
        frets: (t.frets > 0 && t.frets as f64 != DEFAULT_FRETS).then_some(t.frets as f64),
        tab_rhythm: (display == TabDisplay::Tab).then_some(true),
        display,
        instrument: None,
        label: None,
        hide_tab_clef: None,
    }
}

fn frame_of(c: &GpChord) -> Option<ChordFrame> {
    if c.frets.iter().all(|&f| f < 0) {
        return None;
    }
    let mut notes: Vec<FrameNote> = c
        .frets
        .iter()
        .enumerate()
        .filter(|(_, &f)| f >= 0)
        .map(|(i, &f)| FrameNote { string: (i + 1) as f64, fret: f as f64, ..FrameNote::default() })
        .collect();
    for &(fret, lo, hi) in &c.barres {
        if lo == hi {
            continue;
        }
        // MusicXML 口径：横按从低音弦（弦号大）起、到高音弦止
        for (s, ty) in [(hi, SpanType::Start), (lo, SpanType::Stop)] {
            if let Some(n) = notes.iter_mut().find(|n| n.string == s as f64 && n.fret == fret as f64) {
                n.barre = Some(ty);
            }
        }
    }
    let top = c.first_fret.max(1);
    let max = c.frets.iter().copied().max().unwrap_or(0);
    notes.sort_by(|a, b| b.string.total_cmp(&a.string));
    Some(ChordFrame {
        strings: c.frets.len() as f64,
        frets: ((max - top + 1).max(4)) as f64,
        first_fret: (top > 1).then_some(top as f64),
        notes,
    })
}

fn harmony_of(c: &GpChord, frames: bool) -> Option<Harmony> {
    let name = c.name.trim();
    let frame = if frames { frame_of(c) } else { None };
    if name.is_empty() && frame.is_none() {
        return None;
    }
    let mut h = text_harmony(name);
    h.frame = frame;
    Some(h)
}

/// 拍上的文字：位置只靠 `after_elements`（第一声部的拍下标）。不另记 `offset`——MusicXML 里那是相对位移，记拍位会再挪一次
fn words(text: &str, after: usize) -> Direction {
    Direction {
        kind: "words".into(),
        text: Some(text.into()),
        placement: Some(Placement::Above),
        after_elements: (after > 0).then_some(after as f64),
        ..Direction::default()
    }
}

fn metronome(bpm: f64, after: usize) -> Direction {
    Direction {
        kind: "metronome".into(),
        placement: Some(Placement::Above),
        tempo: Some(Metronome { beat_unit: Some(NoteType::Quarter), per_minute: Some(bpm), ..Metronome::default() }),
        sound: Some(Sound { tempo: Some(bpm), ..Sound::default() }),
        after_elements: (after > 0).then_some(after as f64),
        ..Direction::default()
    }
}

/// 小节开头的记号（segno / coda / 排练号）与小节末的跳转指示
fn jump_directions(b: &GpMasterBar, end: usize) -> Vec<Direction> {
    let mut out = vec![];
    for j in &b.jumps {
        match j {
            GpJump::Mark("fine") => out.push(Direction {
                kind: "words".into(),
                text: Some("Fine".into()),
                placement: Some(Placement::Above),
                sound: Some(Sound { fine: Some(true), ..Sound::default() }),
                after_elements: (end > 0).then_some(end as f64),
                ..Direction::default()
            }),
            GpJump::Mark(m) => out.push(Direction {
                kind: (*m).into(),
                placement: Some(Placement::Above),
                sound: Some(if *m == "segno" { Sound { segno: Some("segno".into()), ..Sound::default() } } else { Sound { coda: Some("coda".into()), ..Sound::default() } }),
                ..Direction::default()
            }),
            GpJump::Direction(text) => {
                let sound = if text.starts_with("D.C.") {
                    Sound { dacapo: Some(true), ..Sound::default() }
                } else if text.starts_with("D.S.") {
                    Sound { dalsegno: Some("segno".into()), ..Sound::default() }
                } else {
                    Sound { tocoda: Some("coda".into()), ..Sound::default() }
                };
                out.push(Direction {
                    kind: "words".into(),
                    text: Some(text.clone()),
                    placement: Some(Placement::Above),
                    sound: Some(sound),
                    after_elements: (end > 0).then_some(end as f64),
                    ..Direction::default()
                });
            }
        }
    }
    out
}

/// 一个音的技巧（不含要配对的击勾弦、滑音起点，那些在 [`pair_legato`] 里补）
fn techniques_of(n: &GpNote) -> Vec<Technique> {
    let mut out = vec![];
    if n.hammer {
        out.push(Technique { span: Some(SpanType::Start), ..Technique::of(TechKind::HammerOn) });
    }
    for k in n.slides.iter().cloned() {
        out.push(match k {
            SlideKind::Shift | SlideKind::Legato => Technique { span: Some(SpanType::Start), slide: Some(k), ..Technique::of(TechKind::Slide) },
            _ => Technique { slide: Some(k), ..Technique::of(TechKind::Slide) },
        });
    }
    if let Some(points) = &n.bend {
        if let Some(t) = bend_technique(points, TechKind::Bend) {
            out.push(t);
        }
    }
    if let Some(artificial) = n.harmonic {
        out.push(Technique::of(if artificial { TechKind::ArtificialHarmonic } else { TechKind::Harmonic }));
    }
    let flags = [
        (n.palm_mute, TechKind::PalmMute),
        (n.let_ring, TechKind::LetRing),
        (n.vibrato, TechKind::Vibrato),
        (n.ghost, TechKind::Ghost),
        (n.dead, TechKind::Dead),
        (n.tremolo_picking.is_some(), TechKind::TremoloPicking),
    ];
    out.extend(flags.into_iter().filter(|(on, _)| *on).map(|(_, k)| Technique::of(k)));
    if let Some(f) = n.left_finger {
        out.push(Technique { text: Some(if f == 0 { "t".into() } else { f.to_string() }), ..Technique::of(TechKind::Fingering) });
    }
    if let Some(f) = n.right_finger {
        out.push(Technique { text: Some(["p", "i", "m", "a", "c"][f as usize].into()), ..Technique::of(TechKind::Pluck) });
    }
    out
}

/// 推弦 / 摇把曲线 → 技巧：`value` 取最高处，开头就推着的是预推，收尾比最高处低的是放
fn bend_technique(points: &[(f64, f64)], kind: TechKind) -> Option<Technique> {
    let max = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let min = points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    if points.is_empty() || (max <= 0.0 && min >= 0.0) {
        return None;
    }
    let first = points.first().map_or(0.0, |p| p.1);
    let last = points.last().map_or(0.0, |p| p.1);
    let value = if max > 0.0 { max } else { min };
    Some(Technique {
        value: Some(value),
        pre: (first > 0.0 && first == max).then_some(true),
        release: (max > 0.0 && last < max).then_some(true),
        points: Some(points.iter().map(|&(pos, value)| BendPoint { pos, value }).collect()),
        ..Technique::of(kind)
    })
}

/// 歌词切音节：空白、连字符分音节，汉字逐字一个音节。回（字，音节位置）
fn syllables(text: &str) -> Vec<(String, Syllabic)> {
    let is_cjk = |c: char| ('\u{3400}'..='\u{9fff}').contains(&c) || ('\u{f900}'..='\u{faff}').contains(&c);
    let mut out: Vec<(String, Syllabic)> = vec![];
    for word in text.split_whitespace() {
        let parts: Vec<&str> = word.split('-').filter(|p| !p.is_empty()).collect();
        let n = parts.len();
        for (i, p) in parts.into_iter().enumerate() {
            // 汉字逐字拆开（字后贴着的标点并进前一个字）
            let mut pieces: Vec<String> = vec![];
            for c in p.chars() {
                let starts_new = is_cjk(c) || pieces.is_empty() || (c.is_alphanumeric() && pieces.last().is_some_and(|l| l.chars().all(is_cjk)));
                if starts_new {
                    pieces.push(c.to_string());
                } else {
                    pieces.last_mut().expect("非空").push(c);
                }
            }
            let cjk = p.chars().any(is_cjk);
            if cjk {
                out.extend(pieces.into_iter().map(|s| (s, Syllabic::Single)));
                continue;
            }
            let syl = match (n, i) {
                (1, _) => Syllabic::Single,
                (_, 0) => Syllabic::Begin,
                (_, i) if i + 1 == n => Syllabic::End,
                _ => Syllabic::Middle,
            };
            out.push((p.to_string(), syl));
        }
    }
    out
}

/// 一个音在模型里的位置：小节、元素、音的下标
type At = (usize, usize, usize);

fn note_at(part: &Part, (mi, ei, ni): At) -> Option<&Note> {
    match part.measures.get(mi)?.elements.get(ei)? {
        Element::Chord(c) => c.notes.get(ni),
        _ => None,
    }
}

fn techniques_at(part: &mut Part, (mi, ei, ni): At) -> Option<&mut Vec<Technique>> {
    match part.measures.get_mut(mi)?.elements.get_mut(ei)? {
        Element::Chord(c) => c.notes.get_mut(ni)?.tab.as_mut().map(|t| t.techniques.get_or_insert_with(Vec::new)),
        _ => None,
    }
}

/// 击勾弦、滑音配对：起音（带 `span: Start`）连到同声部同弦的下一个音
fn pair_legato(part: &mut Part) {
    let mut open: HashMap<(i64, i64), At> = HashMap::new();
    let mut pairs: Vec<(At, At)> = vec![];
    for (mi, m) in part.measures.iter().enumerate() {
        for (ei, el) in m.elements.iter().enumerate() {
            let Element::Chord(c) = el else { continue };
            for (ni, n) in c.notes.iter().enumerate() {
                let Some(tab) = &n.tab else { continue };
                let key = (c.voice as i64, tab.string as i64);
                if let Some(from) = open.remove(&key) {
                    pairs.push((from, (mi, ei, ni)));
                }
                if tab.techniques.iter().flatten().any(|t| t.span == Some(SpanType::Start)) {
                    open.insert(key, (mi, ei, ni));
                }
            }
        }
    }
    for (from, to) in pairs {
        let fret = |at| note_at(part, at).and_then(|n| n.tab.as_ref()).map_or(0.0, |t| t.fret);
        let (f_fret, t_fret) = (fret(from), fret(to));
        let mut stops = vec![];
        for t in techniques_at(part, from).into_iter().flatten() {
            if t.span != Some(SpanType::Start) {
                continue;
            }
            if t.kind == TechKind::HammerOn && t_fret < f_fret {
                t.kind = TechKind::PullOff;
            }
            stops.push(Technique { span: Some(SpanType::Stop), ..t.clone() });
        }
        if let Some(ts) = techniques_at(part, to) {
            ts.extend(stops);
        }
    }
    // 没有下一个音可连的起音撤掉
    for at in open.into_values() {
        if let Some(ts) = techniques_at(part, at) {
            ts.retain(|t| t.span != Some(SpanType::Start));
        }
    }
}

/// 一条音轨建声部时跨小节带着的状态
#[derive(Default)]
struct VoiceState {
    /// 弦 → 上一个音（和弦 id、第几个音、实际音高、品）。不在弦上的音（`midi`）按音高另记，键见 [`tie_key`]
    last: HashMap<u32, (ElementId, usize, f64, i32)>,
}

/// 延音线配对的键：在弦上的按弦号；记 MIDI 音高的（GP6+ 的人声、钢琴）没有弦，按音高（加 1000 与弦号错开）
fn tie_key(n: &GpNote) -> u32 {
    match n.midi {
        Some(m) => 1000 + m.max(0) as u32,
        None => n.string,
    }
}

pub fn gp_to_score_doc(s: &GpScore, fallback_title: &str) -> Result<GpImportResult, Msg> {
    let q = divisions_of(s);
    let mut warnings: Vec<Msg> = vec![];
    let mut ids = IdGen::new();
    let mut song = empty_song();
    let title = s.title.trim();
    song.work.title = Some(if title.is_empty() { fallback_title.to_string() } else { title.to_string() });
    if !s.subtitle.trim().is_empty() {
        song.work.subtitles.push(s.subtitle.trim().to_string());
    }
    let creators = creators(s);
    let rights = s.copyright.trim();
    if !creators.is_empty() || !rights.is_empty() {
        song.identification = Some(Identification { creators, rights: (!rights.is_empty()).then(|| rights.to_string()), software: None });
    }
    let first = s.bars.first().ok_or_else(|| Msg::new("gp.invalid"))?;
    let key_of = |b: &GpMasterBar| Key { fifths: b.key.0.clamp(-7, 7) as f64, mode: Some(if b.key.1 { "minor" } else { "major" }.into()), ..Key::default() };
    let time_of = |b: &GpMasterBar| Time { beats: b.num as f64, beat_type: b.den as f64, symbol: None, parenthesized: None };
    song.key = Some(key_of(first));
    song.time = Some(time_of(first));
    let bpm = if s.tempo > 0.0 { s.tempo } else { 120.0 };
    // 起始速度只记成第一小节的速度记号（与 MIDI 导入同口径），不另写 song.tempos，免得 123 写出两遍
    let mut cur_tempo = bpm;
    let total: usize = s.tracks.iter().flat_map(|t| t.bars.iter().flat_map(|b| b.voices.iter().flatten())).map(|b| b.notes.len()).sum();
    if total > MAX_NOTES {
        return Err(Msg::new("gp.limit"));
    }

    let mut marks: Vec<Mark> = vec![];
    let mut part_no = 0;
    let mut first_part = true;
    for (ti, t) in s.tracks.iter().enumerate() {
        if t.percussion {
            if !warnings.contains(&Msg::new("gp.drumsWarning")) {
                warnings.push(Msg::new("gp.drumsWarning"));
            }
            continue;
        }
        part_no += 1;
        let tab = t.show_tab && !t.tuning.is_empty();
        let display = match (t.show_tab, t.show_standard) {
            (true, false) => TabDisplay::Tab,
            _ => TabDisplay::Both,
        };
        let inst = tab.then(|| instrument_of(t, display));
        let midi_of = |n: &GpNote| -> f64 {
            match n.midi {
                Some(m) => m as f64,
                None => t.tuning.get((n.string as usize).max(1) - 1).copied().unwrap_or(0) as f64 + t.capo as f64 + n.fret as f64,
            }
        };
        // 移调乐器：实际 = 记谱 + 移调（与 MusicXML `<transpose>` 同向）。弦乐器的「低八度记谱」由 treble-8 谱号表达，八度那部分不另记
        let (tr_c, tr_o) = (t.transpose_chromatic, if tab { 0 } else { t.transpose_octave });
        let shift = (tr_c + 12 * tr_o) as f64;
        let all: Vec<f64> = t.bars.iter().flat_map(|b| b.voices.iter().flatten()).flat_map(|b| b.notes.iter().map(midi_of)).collect();
        let avg = if all.is_empty() { 60.0 } else { all.iter().sum::<f64>() / all.len() as f64 };
        let clef = clef_of(t, tab, avg);
        let mut part = Part { id: format!("P{part_no}"), name: (!t.name.trim().is_empty()).then(|| t.name.trim().to_string()), strings: inst.clone(), ..Part::default() };
        let mut states: Vec<VoiceState> = vec![VoiceState::default(), VoiceState::default()];
        let mut dynamic = "f";
        let mut lyric_slots: Vec<(usize, usize, usize)> = vec![]; // 小节、元素下标（第一声部有音的拍）
        let mut ending_open = false;

        for (bi, mb) in s.bars.iter().enumerate() {
            let bar = t.bars.get(bi).cloned().unwrap_or_default();
            let prev = bi.checked_sub(1).map(|i| &s.bars[i]);
            let mut m = Measure { number: (bi + 1).to_string(), ..Measure::default() };
            let key_changed = prev.is_some_and(|p| p.key != mb.key);
            let time_changed = prev.is_some_and(|p| (p.num, p.den) != (mb.num, mb.den));
            if bi == 0 {
                m.attrs = Some(MeasureAttrs {
                    divisions: Some(q),
                    key: Some(key_of(mb)),
                    time: Some(time_of(mb)),
                    clefs: Some(vec![clef.clone()]),
                    transpose: (shift != 0.0).then(|| Transpose { chromatic: tr_c as f64, diatonic: None, octave_change: (tr_o != 0).then_some(tr_o as f64) }),
                    ..MeasureAttrs::default()
                });
            } else if key_changed || time_changed {
                m.attrs = Some(MeasureAttrs {
                    key: key_changed.then(|| key_of(mb)),
                    time: time_changed.then(|| time_of(mb)),
                    ..MeasureAttrs::default()
                });
            }
            let mut dirs: Vec<Direction> = vec![];
            if first_part {
                if bi == 0 {
                    dirs.push(metronome(bpm, 0));
                } else if let Some(t) = mb.tempo.filter(|&t| t != cur_tempo) {
                    // GPIF 的速度自动化挂在小节头上（二进制版挂在拍的混音表上，见下）
                    dirs.push(metronome(t, 0));
                    cur_tempo = t;
                }
                if let Some(mk) = mb.marker.as_ref().filter(|x| !x.trim().is_empty()) {
                    dirs.push(Direction { kind: "rehearsal".into(), text: Some(mk.trim().into()), placement: Some(Placement::Above), ..Direction::default() });
                }
                dirs.extend(jump_directions(mb, 0).into_iter().filter(|d| d.kind != "words"));
            }
            let bar_len = q * 4.0 * mb.num as f64 / mb.den.max(1) as f64;
            let fifths = mb.key.0.clamp(-7, 7) as f64;

            for (vi, beats) in bar.voices.iter().enumerate() {
                if vi > 1 || beats.iter().all(|b| b.empty) {
                    if vi == 0 {
                        // 第一声部整小节空：记一个整小节休止
                        m.elements.push(Element::Chord(Chord {
                            id: ids.next(),
                            rest: Some(RestInfo { measure: Some(true), ..RestInfo::default() }),
                            duration: Duration { divisions: bar_len, kind: None, dots: 0.0, time_mod: None },
                            voice: 1.0,
                            staff: 1.0,
                            ..Chord::default()
                        }));
                    }
                    continue;
                }
                let voice = (vi + 1) as f64;
                let state = &mut states[vi];
                let start_len = m.elements.len();
                let refs: Vec<&GpBeat> = beats.iter().collect();
                let groups = tuplet_groups(&refs);
                let mut chord_ids: Vec<ElementId> = vec![];
                for beat in beats {
                    let len = beat_len(beat, q);
                    let after = m.elements.len();
                    if vi == 0 {
                        if let Some(text) = beat.text.as_ref().filter(|x| !x.trim().is_empty()) {
                            dirs.push(words(text.trim(), after));
                        }
                        // 混音表常把没变的速度也写一遍，只在变了时记
                        if let Some(bpm) = beat.tempo.filter(|&t| first_part && t != cur_tempo) {
                            dirs.push(metronome(bpm, after));
                            cur_tempo = bpm;
                        }
                        if let Some(d) = beat.dynamic {
                            if d != dynamic {
                                dirs.push(Direction { kind: "dynamics".into(), text: Some(d.into()), placement: Some(Placement::Below), after_elements: (after > 0).then_some(after as f64), ..Direction::default() });
                                dynamic = d;
                            }
                        }
                    }
                    // 倚音（GP3–5 挂在音上）
                    let graced: Vec<&GpNote> = beat.notes.iter().filter(|n| n.grace.is_some()).collect();
                    if !graced.is_empty() && !beat.rest && !beat.empty {
                        let dur = graced[0].grace.as_ref().map_or(32, |g| g.duration);
                        let mut gc = Chord {
                            id: ids.next(),
                            grace: Some(GraceInfo { slash: Some(true), ..GraceInfo::default() }),
                            duration: Duration { divisions: 0.0, kind: Some(note_type(dur)), dots: 0.0, time_mod: None },
                            voice,
                            staff: 1.0,
                            ..Chord::default()
                        };
                        for n in &graced {
                            let g = n.grace.as_ref().expect("filtered");
                            let gn = GpNote { string: n.string, fret: g.fret, dead: g.dead, hammer: g.transition == 3, slides: if g.transition == 1 { vec![SlideKind::Shift] } else { vec![] }, ..GpNote::default() };
                            gc.notes.push(make_note(&gn, midi_of(&gn) - shift, fifths, inst.is_some()));
                        }
                        m.elements.push(Element::Chord(gc));
                    }
                    let mut ch = Chord {
                        id: ids.next(),
                        duration: Duration {
                            divisions: len,
                            kind: Some(note_type(beat.duration)),
                            dots: beat.dots as f64,
                            time_mod: beat.tuplet.map(|(n, mm)| TimeMod { actual: n as f64, normal: mm as f64, normal_type: None }),
                        },
                        voice,
                        staff: 1.0,
                        ..Chord::default()
                    };
                    if beat.rest || beat.empty || beat.notes.is_empty() {
                        ch.rest = Some(RestInfo::default());
                        if beat.empty {
                            ch.print_object = Some(false);
                        }
                    } else {
                        let mut ns = beat.notes.clone();
                        // 低音在前（MusicXML 和弦音的通行次序）
                        ns.sort_by_key(|n| std::cmp::Reverse(n.string));
                        for (ni, n) in ns.iter().enumerate() {
                            let mut n = n.clone();
                            // GP6+ 的快速拨弦记在拍上：落到各音
                            n.tremolo_picking = n.tremolo_picking.or(beat.tremolo_picking);
                            let mut midi = midi_of(&n);
                            let mut tie_from = None;
                            if n.tie {
                                if let Some(&(pid, pidx, pmidi, pfret)) = state.last.get(&tie_key(&n)) {
                                    midi = pmidi;
                                    n.fret = pfret;
                                    tie_from = Some((pid, pidx));
                                }
                            }
                            let mut note = make_note(&n, midi - shift, fifths, inst.is_some());
                            if let Some((pid, pidx)) = tie_from {
                                note.tie = Some(Tie { start: None, stop: Some(true) });
                                marks.push(Mark { start_note: Some(pidx as f64), end_note: Some(ni as f64), ..Mark::new(MarkType::Tied, pid, ch.id) });
                                set_tie_start(&mut m, &mut part, pid, pidx);
                            }
                            if n.accent > 0 || n.staccato {
                                let a = ch.notations.get_or_insert_with(Notations::default).articulations.get_or_insert_with(Vec::new);
                                let names = [(n.accent == 1, "accent"), (n.accent == 2, "strong-accent"), (n.staccato, "staccato")];
                                for (on, name) in names {
                                    if on && !a.iter().any(|x| x == name) {
                                        a.push(name.into());
                                    }
                                }
                            }
                            if n.trill {
                                let o = ch.notations.get_or_insert_with(Notations::default).ornaments.get_or_insert_with(Vec::new);
                                if o.is_empty() {
                                    o.push("trill-mark".into());
                                }
                            }
                            if let Some(tp) = n.tremolo_picking.or(beat.tremolo_picking) {
                                ch.notations.get_or_insert_with(Notations::default).tremolo = Some(match tp {
                                    8 => 1.0,
                                    32 => 3.0,
                                    _ => 2.0,
                                });
                            }
                            state.last.insert(tie_key(&n), (ch.id, ni, midi, n.fret));
                            ch.notes.push(note);
                        }
                        // 拍级技巧挂在第一个音上
                        if inst.is_some() {
                            let mut beat_tech: Vec<Technique> = vec![];
                            if let Some(up) = beat.stroke_up {
                                beat_tech.push(Technique::of(if up { TechKind::StrokeUp } else { TechKind::StrokeDown }));
                            }
                            for (on, k) in [(beat.tap, TechKind::Tap), (beat.slap, TechKind::Slap), (beat.pop, TechKind::Pop), (beat.wide_vibrato, TechKind::WideVibrato)] {
                                if on {
                                    beat_tech.push(Technique::of(k));
                                }
                            }
                            if let Some(w) = beat.whammy.as_ref().and_then(|w| bend_technique(w, TechKind::Whammy)) {
                                beat_tech.push(w);
                            }
                            if !beat_tech.is_empty() {
                                if let Some(tab) = ch.notes.first_mut().and_then(|n| n.tab.as_mut()) {
                                    tab.techniques.get_or_insert_with(Vec::new).extend(beat_tech);
                                }
                            }
                        }
                        if let Some(up) = beat.pick {
                            ch.notations.get_or_insert_with(Notations::default).technical.get_or_insert_with(Vec::new).push(if up { "up-bow" } else { "down-bow" }.into());
                        }
                        if beat.grace {
                            ch.grace = Some(GraceInfo { slash: Some(true), ..GraceInfo::default() });
                            ch.duration.divisions = 0.0;
                        }
                        if vi == 0 && !ch.notes.iter().all(|n| n.tie.as_ref().is_some_and(|t| t.stop == Some(true))) && ch.grace.is_none() {
                            lyric_slots.push((bi, m.elements.len(), 0));
                        }
                    }
                    if let Some(c) = &beat.chord {
                        ch.harmony = harmony_of(c, inst.is_some());
                    }
                    chord_ids.push(ch.id);
                    m.elements.push(Element::Chord(ch));
                }
                for (a, b) in groups {
                    let (n, mm) = beats[a].tuplet.expect("连音组");
                    marks.push(Mark { tuplet_actual: Some(n as f64), tuplet_normal: Some(mm as f64), ..Mark::new(MarkType::Tuplet, chord_ids[a], chord_ids[b]) });
                }
                if vi > 0 {
                    if let Some(Element::Chord(c)) = m.elements.get_mut(start_len) {
                        c.onset = Some(0.0);
                    }
                }
            }
            if first_part {
                let end = m.elements.iter().filter(|e| matches!(e, Element::Chord(c) if c.voice == 1.0)).count();
                dirs.extend(jump_directions(mb, end).into_iter().filter(|d| d.kind == "words"));
            }
            if !dirs.is_empty() {
                m.directions = Some(dirs);
            }
            // 小节线
            let mut barlines: Vec<Barline> = vec![];
            if mb.repeat_start {
                barlines.push(Barline { style: Some(BarStyle::HeavyLight), repeat: Some(RepeatDir::Forward), ..Barline::at(BarLocation::Left) });
            }
            if mb.alternates != 0 && !ending_open {
                let numbers: Vec<f64> = (0..32).filter(|k| mb.alternates & (1 << k) != 0).map(|k| (k + 1) as f64).collect();
                let text = numbers.iter().map(|n| format!("{n}.")).collect::<Vec<_>>().join(" ");
                let ending = Ending { numbers, text: Some(text), kind: EndingType::Start, ..ending_default() };
                match barlines.iter_mut().find(|b| b.location == BarLocation::Left) {
                    Some(b) => b.ending = Some(ending),
                    None => barlines.push(Barline { ending: Some(ending), ..Barline::at(BarLocation::Left) }),
                }
                ending_open = true;
            }
            let next_alt = s.bars.get(bi + 1).map_or(0, |n| n.alternates);
            let mut right = Barline::at(BarLocation::Right);
            let mut has_right = false;
            if ending_open && (next_alt != mb.alternates || mb.repeat_end.is_some() || s.bars.get(bi + 1).is_some_and(|n| n.repeat_start)) {
                let numbers: Vec<f64> = (0..32).filter(|k| mb.alternates & (1 << k) != 0).map(|k| (k + 1) as f64).collect();
                let kind = if mb.repeat_end.is_some() { EndingType::Stop } else { EndingType::Discontinue };
                right.ending = Some(Ending { numbers, kind, ..ending_default() });
                ending_open = false;
                has_right = true;
            }
            if let Some(times) = mb.repeat_end {
                right.repeat = Some(RepeatDir::Backward);
                right.style = Some(BarStyle::LightHeavy);
                right.repeat_times = (times > 2).then_some(times as f64);
                has_right = true;
            } else if bi + 1 == s.bars.len() {
                right.style = Some(BarStyle::LightHeavy);
                has_right = true;
            } else if mb.double_bar {
                right.style = Some(BarStyle::LightLight);
                has_right = true;
            }
            if has_right {
                right.after_elements = Some(m.elements.len() as f64);
                barlines.push(right);
            }
            if !barlines.is_empty() {
                m.barlines = Some(barlines);
            }
            if mb.line_break && bi > 0 {
                m.print = Some(Print { new_system: Some(true), ..Print::default() });
            }
            respell_measure(&mut m, &key_of(mb));
            part.measures.push(m);
        }
        // 歌词
        if let Some(l) = s.lyrics.as_ref().filter(|l| l.track == ti) {
            for (li, (start, text)) in l.lines.iter().enumerate() {
                let slots = lyric_slots.iter().filter(|(b, _, _)| b >= start);
                for ((bi, ei, _), (word, syl)) in slots.zip(syllables(text)) {
                    if let Element::Chord(c) = &mut part.measures[*bi].elements[*ei] {
                        c.lyrics.get_or_insert_with(Vec::new).push(Lyric { number: (li + 1) as f64, text: word, syllabic: Some(syl), ..Lyric::default() });
                    }
                }
            }
        }
        pair_legato(&mut part);
        let initial = key_of(first);
        assign_degrees(&mut part, &initial);
        song.parts.push(part);
        first_part = false;
    }
    if song.parts.is_empty() {
        return Err(Msg::new("gp.empty"));
    }
    song.marks = marks;
    let mut doc = empty_doc(SourceFormat::MusicXml);
    doc.songs.push(song);
    Ok(GpImportResult { doc, warnings })
}

fn ending_default() -> Ending {
    Ending {
        numbers: vec![],
        text: None,
        kind: EndingType::Start,
        level: None,
        continuation_levels: None,
        lead_in_previous_line: None,
        start_offset: None,
        end_offset: None,
        pair: None,
        dangling_lead: None,
        captionless: None,
        collapsed: None,
        print_object: None,
    }
}

/// 一个 GP 音 → `Note`（音高按调号拼；带弦品时记 `tab`）
fn make_note(n: &GpNote, midi: f64, fifths: f64, tab: bool) -> Note {
    let mut note = Note { pitch: Some(spell(midi, fifths)), ..Note::default() };
    if n.dead {
        note.notehead = Some("x".into());
    }
    if tab {
        let ts = techniques_of(n);
        note.tab = Some(TabNote { string: n.string as f64, fret: n.fret.max(0) as f64, explicit: Some(true), techniques: (!ts.is_empty()).then_some(ts) });
    }
    note
}

/// 延音线的起音补上 `tie.start`：多半在本小节（还没进声部），跨小节的在声部已建好的小节里
fn set_tie_start(m: &mut Measure, part: &mut Part, id: ElementId, idx: usize) {
    let hit = |els: &mut Vec<Element>| -> bool {
        for el in els.iter_mut().rev() {
            if let Element::Chord(c) = el {
                if c.id == id {
                    if let Some(n) = c.notes.get_mut(idx) {
                        n.tie.get_or_insert_with(Tie::default).start = Some(true);
                    }
                    return true;
                }
            }
        }
        false
    };
    if hit(&mut m.elements) {
        return;
    }
    for pm in part.measures.iter_mut().rev() {
        if hit(&mut pm.elements) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllables_split() {
        let s = syllables("Hal-le-lu-jah 主 耶稣");
        let words: Vec<&str> = s.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(words, ["Hal", "le", "lu", "jah", "主", "耶", "稣"]);
        assert_eq!(s[0].1, Syllabic::Begin);
        assert_eq!(s[3].1, Syllabic::End);
        assert_eq!(s[4].1, Syllabic::Single);
    }

    #[test]
    fn tuplet_grouping() {
        let b = |d: u32, t: Option<(u32, u32)>| GpBeat { duration: d, tuplet: t, ..GpBeat::default() };
        let tri = Some((3, 2));
        let beats = [b(8, tri), b(8, tri), b(8, tri), b(4, tri), b(8, tri), b(4, None)];
        let refs: Vec<&GpBeat> = beats.iter().collect();
        assert_eq!(tuplet_groups(&refs), vec![(0, 2), (3, 4)]);
    }
}
