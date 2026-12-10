//! `ScoreDoc` → [`GpScore`]（写出端的前半段，`import` 的反方向）。GP5 二进制（`gp5write`）与 .gp（`gpifwrite`）都从这份中间结构写。
//!
//! 口径：
//! - 先经 `project_for_music_xml` 投成 **MusicXML 形状**（与 `toxml` 同一条，123 等简谱来源也有了绝对音高、每小节 divisions）。
//! - 只写第一首。**一个声部的每条谱表一条音轨**（钢琴两条）；打击乐（节奏音符）声部不写。
//! - 一条谱表里按 `voice` 首次出现的次序取前 4 个声部（GP5 只写前 2 个，`gp5write` 里截）。
//! - **GP 的每个音都在弦上**：有 `strings` 的声部用它的调弦，弦品取 `Note.tab`，没有的按自动指法补
//!   （`fingering::assign_part`）；其余声部（人声、钢琴…）给一套七弦调弦（标准吉他加低音 B，按音域下移整八度）、
//!   品数放宽到够着最高音，只显示五线谱，弦品逐个和弦现挑（`assign_chord`，延音线后的音钉在前音的弦上）。
//!   放不下的音（比最低空弦低、和弦音比弦多）不写，回 `gp.unreachable`。
//! - 时值：`Duration.kind` + 附点 + `time_mod` → GP 的音符种类、附点、连音（n:m）；没有 `kind` 的按 divisions 反推；
//!   声部中间的空当（`onset` 跳过去的）补休止；不满一小节的照原样不补（GP 自己存的文件也有）。
//! - 倚音和弦挂到后面那一拍同弦（找不到同弦的就第一个音）的音上（GP3–5 的写法，GPIF 写出时再拆成倚音拍）。
//! - 小节头：拍号、调号、反复（次数）、房号（房的每小节都记）、排练号 → 段落标记、复纵线、segno / coda / fine 与跳转文字、换行。
//! - 速度、文字只取第一条音轨（GP 的速度是全曲的）；力度各音轨各记，按 GP 的「每个音一个力度」从力度记号起一直带下去。
//! - 歌词：取第一个带词的声部、前 5 段，每段从它第一个字所在的小节起；音节之间空格分、同一词内连字符分。
//!   GP 按「有音、不是延音」的拍依次配字，**没有字的音（拖腔）没有写法**，那一段后面的字会往前挪。

use super::song::*;
use crate::base::Msg;
use crate::edit::midi_of_pitch;
use crate::fingering::{assign_part, fret_of, part_transpose, standard_tuning, DEFAULT_FRETS};
use crate::harmony::harmony_to_text;
use crate::tabproject::element_onsets;
use crate::xmlproject::{project_for_music_xml, ProjectOptions};
use crate::*;
use std::collections::HashMap;

/// 写出结果：中间结构 + 给状态栏的提示（只有键）
pub struct GpExport {
    pub score: GpScore,
    pub warnings: Vec<Msg>,
}

/// 小于这个当相等（divisions 是浮点）
const EPS: f64 = 1e-6;
/// 一条谱表最多写几个声部（GPIF 的上限）
const MAX_VOICES: usize = 4;
/// 品数上限（GP 文件里品是一个有符号字节；再高的乐器也没有）
const MAX_FRETS: f64 = 99.0;

const DYNAMICS: [&str; 8] = ["ppp", "pp", "p", "mp", "mf", "f", "ff", "fff"];

fn dynamic_name(s: &str) -> Option<&'static str> {
    DYNAMICS.iter().copied().find(|d| *d == s)
}

/// MusicXML `<type>` → GP 的音符种类（1 全音符…64）。比六十四分还短的按 64
fn gp_duration(t: &NoteType) -> u32 {
    match t {
        NoteType::Maxima | NoteType::Long | NoteType::Breve | NoteType::Whole => 1,
        NoteType::Half => 2,
        NoteType::Quarter => 4,
        NoteType::Eighth => 8,
        NoteType::N16th => 16,
        NoteType::N32nd => 32,
        _ => 64,
    }
}

/// 名义时值（以四分音符计，不计连音）→（种类，附点）。凑不上的取最接近的不带附点的
fn duration_of_quarters(q: f64) -> (u32, u8) {
    for d in [1u32, 2, 4, 8, 16, 32, 64] {
        for dots in 0..=2u8 {
            let v = 4.0 / d as f64 * (2.0 - 0.5f64.powi(dots as i32));
            if (v - q).abs() < 1e-6 {
                return (d, dots);
            }
        }
    }
    let d = [1u32, 2, 4, 8, 16, 32, 64].into_iter().min_by(|a, b| (4.0 / *a as f64 - q).abs().total_cmp(&(4.0 / *b as f64 - q).abs())).unwrap_or(4);
    (d, 0)
}

/// 一段空当（以四分音符计）拆成几个休止：从长到短贪心，带附点的也用上
fn rests_for(mut q: f64) -> Vec<(u32, u8)> {
    let mut out = vec![];
    let units: Vec<(f64, u32, u8)> = [1u32, 2, 4, 8, 16, 32, 64]
        .into_iter()
        .flat_map(|d| [(4.0 / d as f64 * 1.5, d, 1u8), (4.0 / d as f64, d, 0u8)])
        .collect();
    while q > 1e-6 && out.len() < 64 {
        let Some(&(v, d, dots)) = units.iter().find(|u| u.0 <= q + 1e-6) else { break };
        out.push((d, dots));
        q -= v;
    }
    out
}

fn rest_beat(d: u32, dots: u8) -> GpBeat {
    GpBeat { rest: true, duration: d, dots, ..GpBeat::default() }
}

/// 不是弦乐器的声部的调弦：七弦（标准吉他加低音 B，和弦音多的钢琴也放得下）整八度下移到最低空弦不高于最低音，品数放宽到最高音
fn tuning_for(lo: f64, hi: f64) -> (Vec<i32>, i32) {
    let mut base: Vec<i32> = standard_tuning("guitar").unwrap_or_default().iter().map(|p| midi_of_pitch(p) as i32).collect();
    if let Some(&low) = base.last() {
        base.push(low - 5);
    }
    let low = *base.iter().min().unwrap_or(&40);
    let mut shift = 0;
    while (low + shift) as f64 > lo && low + shift > 0 {
        shift -= 12;
    }
    let tuning: Vec<i32> = base.iter().map(|m| m + shift).collect();
    let top = *tuning.iter().max().unwrap_or(&64) as f64;
    let frets = (hi - top).clamp(DEFAULT_FRETS, MAX_FRETS) as i32;
    (tuning, frets)
}

fn chord_of(h: &Harmony) -> GpChord {
    let mut c = GpChord { name: harmony_to_text(h, false), first_fret: 1, ..GpChord::default() };
    if let Some(f) = &h.frame {
        c.first_fret = f.first_fret.unwrap_or(1.0) as i32;
        c.frets = vec![-1; f.strings.max(0.0) as usize];
        for n in &f.notes {
            let i = n.string as usize;
            if (1..=c.frets.len()).contains(&i) {
                c.frets[i - 1] = n.fret as i32;
            }
        }
        // 横按：从 start（低音弦）到 stop（高音弦）
        let start = f.notes.iter().find(|n| n.barre == Some(SpanType::Start));
        let stop = f.notes.iter().find(|n| n.barre == Some(SpanType::Stop));
        if let (Some(a), Some(b)) = (start, stop) {
            c.barres.push((a.fret as i32, b.string.min(a.string) as u32, b.string.max(a.string) as u32));
        }
    }
    c
}

/// 推弦 / 摇把技巧 → 曲线（有整条的照抄，没有的按最高值、预推、放补出几个点）
fn curve_of(t: &Technique) -> Option<Vec<(f64, f64)>> {
    if let Some(p) = t.points.as_ref().filter(|p| p.len() >= 2) {
        return Some(p.iter().map(|b| (b.pos, b.value)).collect());
    }
    let v = t.value.filter(|v| *v != 0.0)?;
    Some(match (t.pre == Some(true), t.release == Some(true)) {
        (true, true) => vec![(0.0, v), (0.5, v), (1.0, 0.0)],
        (true, false) => vec![(0.0, v), (1.0, v)],
        (false, true) => vec![(0.0, 0.0), (0.33, v), (0.66, v), (1.0, 0.0)],
        (false, false) => vec![(0.0, 0.0), (0.5, v), (1.0, v)],
    })
}

fn tremolo_value(strokes: f64) -> u32 {
    match strokes as i32 {
        1 => 8,
        3.. => 32,
        _ => 16,
    }
}

/// 一个音的技巧与演奏法落到 GP 的音、拍上
fn apply_techniques(note: &Note, chord: &Chord, n: &mut GpNote, b: &mut GpBeat) {
    for t in note.tab.as_ref().and_then(|t| t.techniques.as_ref()).into_iter().flatten() {
        let start = t.span != Some(SpanType::Stop);
        match t.kind {
            TechKind::HammerOn | TechKind::PullOff if t.span == Some(SpanType::Start) => n.hammer = true,
            TechKind::Slide if start => n.slides.push(t.slide.clone().unwrap_or(SlideKind::Shift)),
            TechKind::Bend => n.bend = curve_of(t),
            TechKind::Whammy => b.whammy = curve_of(t),
            TechKind::Harmonic => n.harmonic = Some(false),
            TechKind::ArtificialHarmonic => n.harmonic = Some(true),
            TechKind::PalmMute => n.palm_mute = true,
            TechKind::LetRing => n.let_ring = true,
            TechKind::Vibrato => n.vibrato = true,
            TechKind::WideVibrato => b.wide_vibrato = true,
            TechKind::Ghost => n.ghost = true,
            TechKind::Dead => n.dead = true,
            TechKind::Slap => b.slap = true,
            TechKind::Pop => b.pop = true,
            TechKind::Tap => b.tap = true,
            TechKind::TremoloPicking => n.tremolo_picking = Some(n.tremolo_picking.unwrap_or(16)),
            TechKind::StrokeUp => b.stroke_up = Some(true),
            TechKind::StrokeDown => b.stroke_up = Some(false),
            TechKind::Fingering => n.left_finger = t.text.as_deref().and_then(|s| if s == "t" || s == "T" { Some(0) } else { s.parse().ok().filter(|v| *v <= 4) }),
            TechKind::Pluck => n.right_finger = t.text.as_deref().and_then(|s| ["p", "i", "m", "a", "c"].iter().position(|x| x.eq_ignore_ascii_case(s)).map(|i| i as u8)),
            _ => {}
        }
    }
    if let Some(no) = &chord.notations {
        for a in no.articulations.iter().flatten() {
            match a.as_str() {
                "accent" => n.accent = n.accent.max(1),
                "strong-accent" => n.accent = 2,
                "staccato" | "staccatissimo" | "spiccato" => n.staccato = true,
                _ => {}
            }
        }
        if no.ornaments.iter().flatten().any(|o| o == "trill-mark") {
            n.trill = true;
        }
        if let Some(t) = no.tremolo.filter(|t| *t > 0.0 && no.tremolo_start.is_none() && no.tremolo_stop.is_none()) {
            n.tremolo_picking = Some(tremolo_value(t));
        }
        for t in no.technical.iter().flatten() {
            match t.as_str() {
                "up-bow" => b.pick = Some(true),
                "down-bow" => b.pick = Some(false),
                _ => {}
            }
        }
    }
}

/// 一条谱表上的一个声部，按起点排好的元素下标
struct VoiceLane {
    voice: f64,
    items: Vec<usize>,
}

/// 一个声部（谱表）的写出上下文
struct TrackCx<'a> {
    part: &'a Part,
    staff: f64,
    inst: Option<StringedInstrument>,
    /// 实际音高 = 记谱 + 这么多
    transpose: f64,
}

pub fn score_doc_to_gp(doc: &ScoreDoc) -> Result<GpExport, Msg> {
    let src = doc.songs.first().ok_or_else(|| Msg::new("err.noSong"))?;
    let popts = ProjectOptions { slur_ties: Some(!crate::xmlproject::has_tie_syntax(doc)), ..ProjectOptions::default() };
    let projected = project_for_music_xml(src, &popts)?;
    let mut song = projected.into_owned();
    // 弦乐器声部：补齐弦品（显式的不动）
    for p in &mut song.parts {
        if p.strings.as_ref().is_some_and(|i| !i.tuning.is_empty()) {
            assign_part(p);
        }
    }
    let mut warnings: Vec<Msg> = vec![];
    let mut warn = |k: &str| {
        let m = Msg::new(k);
        if !warnings.contains(&m) {
            warnings.push(m);
        }
    };
    if doc.songs.len() > 1 {
        warn("gp.onlyFirstSong");
    }

    let mut s = GpScore { tempo: 120.0, ..GpScore::default() };
    s.title = song.work.title.clone().unwrap_or_default();
    s.subtitle = song.work.subtitles.first().cloned().unwrap_or_default();
    if let Some(id) = &song.identification {
        for c in &id.creators {
            let slot = match c.kind.as_str() {
                "composer" => &mut s.music,
                "lyricist" | "poet" => &mut s.words,
                "artist" => &mut s.artist,
                "transcriber" | "arranger" if s.tab_author.is_empty() => &mut s.tab_author,
                _ => continue,
            };
            if slot.is_empty() {
                *slot = c.text.clone();
            }
        }
        s.copyright = id.rights.clone().unwrap_or_default();
    }

    let n_bars = song.parts.iter().map(|p| p.measures.len()).max().unwrap_or(0);
    if n_bars == 0 {
        return Err(Msg::new("err.noLines"));
    }
    let first_part = song.parts.iter().find(|p| !p.measures.is_empty()).ok_or_else(|| Msg::new("err.noLines"))?;
    s.bars = master_bars(first_part, n_bars, &mut s.tempo);

    // 音轨：每个声部的每条谱表
    let mut cxs: Vec<TrackCx> = vec![];
    for p in &song.parts {
        let rhythm = p.measures.iter().flat_map(|m| &m.elements).any(|e| matches!(e, Element::Chord(c) if c.rhythm == Some(true)));
        if rhythm {
            warn("gp.drumsSkipped");
            continue;
        }
        let staves = p.measures.iter().flat_map(|m| &m.elements).map(|e| e.staff()).fold(1.0f64, f64::max) as usize;
        let inst = p.strings.clone().filter(|i| !i.tuning.is_empty());
        for k in 1..=staves.max(1) {
            cxs.push(TrackCx { part: p, staff: k as f64, inst: inst.clone(), transpose: part_transpose(p) });
        }
    }
    if cxs.is_empty() {
        return Err(Msg::new("err.noLines"));
    }
    let mut lyric_track: Option<(usize, &Part)> = None;
    for (ti, cx) in cxs.iter().enumerate() {
        let mut t = write_track(cx, n_bars, &s.bars, ti == 0, &mut warn);
        let multi = cxs.iter().filter(|c| std::ptr::eq(c.part, cx.part)).count() > 1;
        let base = cx.part.name.clone().unwrap_or_else(|| format!("Track {}", ti + 1));
        t.name = if multi { format!("{base} ({})", cx.staff) } else { base };
        if lyric_track.is_none() && cx.staff == 1.0 && cx.part.measures.iter().flat_map(|m| &m.elements).any(|e| matches!(e, Element::Chord(c) if c.lyrics.as_ref().is_some_and(|l| !l.is_empty()))) {
            lyric_track = Some((ti, cx.part));
        }
        s.tracks.push(t);
    }
    if let Some((ti, part)) = lyric_track {
        s.lyrics = lyrics_of(part, ti, &mut warn);
    }
    Ok(GpExport { score: s, warnings })
}

/// 小节头（取第一个声部的小节线、属性与记号）。`tempo`：回写开头速度
fn master_bars(part: &Part, n_bars: usize, tempo: &mut f64) -> Vec<GpMasterBar> {
    let mut out: Vec<GpMasterBar> = vec![];
    let mut cur = GpMasterBar { num: 4, den: 4, ..GpMasterBar::default() };
    let mut ending: u32 = 0;
    for bi in 0..n_bars {
        let m = part.measures.get(bi);
        let mut b = GpMasterBar { num: cur.num, den: cur.den, key: cur.key, ..GpMasterBar::default() };
        if let Some(a) = m.and_then(|m| m.attrs.as_ref()) {
            if let Some(t) = &a.time {
                b.num = t.beats.max(1.0) as u32;
                b.den = t.beat_type.max(1.0) as u32;
            }
            if let Some(k) = &a.key {
                b.key = (k.fifths as i32, k.mode.as_deref() == Some("minor"));
            }
        }
        if let Some(m) = m {
            for bl in m.barlines.iter().flatten() {
                if bl.repeat == Some(RepeatDir::Forward) {
                    b.repeat_start = true;
                }
                if bl.repeat == Some(RepeatDir::Backward) {
                    b.repeat_end = Some(bl.repeat_times.map_or(2, |t| t.max(2.0) as u32));
                }
                if bl.location == BarLocation::Right && bl.style == Some(BarStyle::LightLight) {
                    b.double_bar = true;
                }
                if let Some(e) = &bl.ending {
                    if e.kind == EndingType::Start {
                        ending = e.numbers.iter().filter(|n| (1.0..=32.0).contains(*n)).fold(0, |a, n| a | 1 << (*n as u32 - 1));
                    }
                }
            }
            b.alternates = ending;
            // 房子在本小节收尾（stop / discontinue）的，下一小节起不算房
            if m.barlines.iter().flatten().any(|bl| bl.ending.as_ref().is_some_and(|e| e.kind != EndingType::Start)) {
                ending = 0;
            }
            if m.print.as_ref().is_some_and(|p| p.new_system == Some(true) || p.new_page == Some(true)) && bi > 0 {
                b.line_break = true;
            }
            for d in m.directions.iter().flatten() {
                match d.kind.as_str() {
                    "rehearsal" => {
                        if let Some(t) = d.text.as_ref().filter(|t| !t.trim().is_empty()) {
                            b.marker.get_or_insert_with(|| t.trim().to_string());
                        }
                    }
                    "segno" => b.jumps.push(GpJump::Mark("segno")),
                    "coda" => b.jumps.push(GpJump::Mark("coda")),
                    "metronome" => {
                        if let Some(bpm) = d.tempo.as_ref().and_then(quarter_bpm).or_else(|| d.sound.as_ref().and_then(|s| s.tempo)) {
                            if bi == 0 && d.after_elements.unwrap_or(0.0) == 0.0 && out.is_empty() {
                                *tempo = bpm;
                            }
                        }
                    }
                    "words" => {
                        let snd = d.sound.as_ref();
                        if snd.is_some_and(|s| s.fine == Some(true)) {
                            b.jumps.push(GpJump::Mark("fine"));
                        } else if snd.is_some_and(|s| s.dacapo == Some(true) || s.dalsegno.is_some() || s.tocoda.is_some()) {
                            b.jumps.push(GpJump::Direction(d.text.clone().unwrap_or_default().trim().to_string()));
                        }
                    }
                    _ => {}
                }
            }
        }
        cur = b.clone();
        out.push(b);
    }
    out
}

/// 速度记号 → 每分钟几个四分音符
fn quarter_bpm(m: &Metronome) -> Option<f64> {
    let pm = m.per_minute.filter(|v| *v > 0.0)?;
    let unit = m.beat_unit.as_ref().map_or(1.0, |u| 4.0 / gp_duration(u) as f64);
    let unit = if m.beat_unit_dot == Some(true) { unit * 1.5 } else { unit };
    Some((pm * unit).round())
}

/// 一条谱表 → 音轨
fn write_track(cx: &TrackCx, n_bars: usize, bars: &[GpMasterBar], first: bool, warn: &mut impl FnMut(&str)) -> GpTrack {
    let p = cx.part;
    let notes_midi: Vec<f64> = p
        .measures
        .iter()
        .flat_map(|m| &m.elements)
        .filter_map(|e| match e {
            Element::Chord(c) if c.staff == cx.staff => Some(c),
            _ => None,
        })
        .flat_map(|c| c.notes.iter().filter_map(|n| n.pitch.as_ref()).map(|pt| midi_of_pitch(pt) + cx.transpose))
        .collect();
    let mut t = GpTrack { frets: DEFAULT_FRETS as i32, ..GpTrack::default() };
    let inst = match &cx.inst {
        Some(i) => {
            t.tuning = i.tuning.iter().map(|pt| midi_of_pitch(pt) as i32).collect();
            t.capo = i.capo.unwrap_or(0.0) as i32;
            t.frets = i.frets.unwrap_or(DEFAULT_FRETS) as i32;
            t.show_tab = true;
            t.show_standard = i.display != TabDisplay::Tab;
            i.clone()
        }
        None => {
            let lo = notes_midi.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = notes_midi.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let (tuning, frets) = if notes_midi.is_empty() { tuning_for(40.0, 64.0) } else { tuning_for(lo, hi) };
            t.tuning = tuning;
            t.frets = frets;
            t.show_standard = true;
            StringedInstrument {
                tuning: t.tuning.iter().map(|&m| crate::formats::midi::import::spell(m as f64, 0.0)).collect(),
                capo: None,
                frets: Some(frets as f64),
                display: TabDisplay::Standard,
                instrument: None,
                label: None,
                tab_rhythm: None,
                hide_tab_clef: None,
            }
        }
    };
    // 记谱八度：吉他类的 treble-8 已是实际音高，不另记；其余照 `<transpose>`
    let tr = cx.transpose as i32;
    if cx.inst.is_none() && tr != 0 {
        t.transpose_chromatic = tr.rem_euclid(12) - if tr.rem_euclid(12) > 6 { 12 } else { 0 };
        t.transpose_octave = (tr - t.transpose_chromatic) / 12;
    }

    let mut divisions = 1.0;
    let mut dynamic: Option<&'static str> = None;
    // 弦 → 上一个音的实际音高（延音线接续用），分声部
    let mut last: HashMap<(usize, i64), (u32, i32)> = HashMap::new();
    let mut prev_pos: Option<f64> = None;
    for (bi, mb) in bars.iter().enumerate().take(n_bars) {
        let mut bar = GpBar::default();
        let Some(m) = p.measures.get(bi) else {
            bar.voices.push(vec![rest_beat(1, 0)]);
            t.bars.push(bar);
            continue;
        };
        if let Some(d) = m.attrs.as_ref().and_then(|a| a.divisions).filter(|d| *d > 0.0) {
            divisions = d;
        }
        let onsets = element_onsets(m);
        // 声部
        let mut lanes: Vec<VoiceLane> = vec![];
        for (ei, el) in m.elements.iter().enumerate() {
            let Element::Chord(c) = el else { continue };
            if c.staff != cx.staff {
                continue;
            }
            match lanes.iter_mut().find(|l| l.voice == c.voice) {
                Some(l) => l.items.push(ei),
                None => lanes.push(VoiceLane { voice: c.voice, items: vec![ei] }),
            }
        }
        if lanes.len() > MAX_VOICES {
            warn("gp.voicesDropped");
            lanes.truncate(MAX_VOICES);
        }
        // 力度记号按元素下标排（GP 的力度记在每个音上，各音轨各记各的）
        let dyn_at: Vec<(usize, &'static str)> = m
            .directions
            .iter()
            .flatten()
            .filter(|d| d.kind == "dynamics")
            .filter_map(|d| Some((d.after_elements.unwrap_or(0.0) as usize, dynamic_name(d.text.as_deref()?.trim())?)))
            .collect();
        let tempo_at: Vec<(usize, f64)> = if first {
            m.directions
                .iter()
                .flatten()
                .filter(|d| d.kind == "metronome" && !(bi == 0 && d.after_elements.unwrap_or(0.0) == 0.0))
                .filter_map(|d| Some((d.after_elements.unwrap_or(0.0) as usize, d.tempo.as_ref().and_then(quarter_bpm).or_else(|| d.sound.as_ref().and_then(|s| s.tempo))?)))
                .collect()
        } else {
            vec![]
        };
        let text_at: Vec<(usize, String)> = if first {
            m.directions
                .iter()
                .flatten()
                .filter(|d| d.kind == "words" && d.sound.is_none())
                .filter_map(|d| Some((d.after_elements.unwrap_or(0.0) as usize, d.text.clone().filter(|t| !t.trim().is_empty())?)))
                .collect()
        } else {
            vec![]
        };
        let bar_q = 4.0 * mb.num as f64 / mb.den.max(1) as f64;
        for (li, lane) in lanes.iter().enumerate() {
            let mut beats: Vec<GpBeat> = vec![];
            let mut cursor = 0.0; // 四分音符计
            let mut pending_grace: Vec<&Chord> = vec![];
            for &ei in &lane.items {
                let Element::Chord(c) = &m.elements[ei] else { continue };
                if c.grace.is_some() {
                    pending_grace.push(c);
                    continue;
                }
                let at = onsets[ei] / divisions;
                if at > cursor + EPS {
                    beats.extend(rests_for(at - cursor).into_iter().map(|(d, dots)| rest_beat(d, dots)));
                }
                let real_q = c.duration.divisions / divisions;
                let (num, den) = c.duration.time_mod.as_ref().map_or((1.0, 1.0), |tm| (tm.actual, tm.normal));
                let nominal_q = real_q * num / den;
                let (d, dots) = match &c.duration.kind {
                    Some(k) if (4.0 / gp_duration(k) as f64 * (2.0 - 0.5f64.powi(c.duration.dots as i32)) - nominal_q).abs() < 1e-6 => (gp_duration(k), c.duration.dots as u8),
                    _ => duration_of_quarters(nominal_q),
                };
                let mut b = GpBeat { duration: d, dots, ..GpBeat::default() };
                if num != den {
                    b.tuplet = Some((num as u32, den as u32));
                }
                if c.rest.is_some() || c.notes.is_empty() {
                    b.rest = true;
                    if c.print_object == Some(false) && li > 0 {
                        b.empty = true;
                    }
                } else {
                    let want: Vec<(usize, f64)> = c.notes.iter().enumerate().filter_map(|(i, n)| Some((i, midi_of_pitch(n.pitch.as_ref()?) + cx.transpose))).collect();
                    // 弦品：弦乐器用 `tab`（`assign_part` 已补齐，延音线前后同弦）；其余现挑——延音线后的音钉在前音的弦上，别的音避开这几根弦
                    let mut placed: Vec<(usize, u32, i32)> = if cx.inst.is_some() {
                        want.iter()
                            .filter_map(|&(i, _)| c.notes[i].tab.as_ref().filter(|t| t.string >= 1.0 && t.fret.is_finite()).map(|t| (i, t.string as u32, t.fret as i32)))
                            .collect()
                    } else {
                        let mut tied: Vec<(usize, u32, i32)> = vec![];
                        let mut free: Vec<(usize, f64)> = vec![];
                        for &(i, midi) in &want {
                            let is_tie = c.notes[i].tie.as_ref().is_some_and(|t| t.stop == Some(true));
                            match last.get(&(li, midi as i64)).filter(|_| is_tie).filter(|(st, _)| !tied.iter().any(|x| x.1 == *st)) {
                                Some(&(st, fr)) => tied.push((i, st, fr)),
                                None => free.push((i, midi)),
                            }
                        }
                        let fixed: Vec<(f64, f64)> = tied.iter().map(|x| (x.1 as f64, x.2 as f64)).collect();
                        let mut all = tied;
                        all.extend(crate::fingering::assign_chord(&inst, &fixed, &free, prev_pos).into_iter().map(|(i, s, f)| (i, s as u32, f as i32)));
                        all
                    };
                    if placed.len() < want.len() {
                        warn("gp.unreachable");
                    }
                    placed.sort_by_key(|x| x.1);
                    for &(i, string, fret) in &placed {
                        let note = &c.notes[i];
                        let mut n = GpNote { string, fret, ..GpNote::default() };
                        n.tie = note.tie.as_ref().is_some_and(|t| t.stop == Some(true));
                        apply_techniques(note, c, &mut n, &mut b);
                        if let Some(midi) = want.iter().find(|w| w.0 == i).map(|w| w.1) {
                            last.insert((li, midi as i64), (string, fret));
                        }
                        b.notes.push(n);
                    }
                    let fretted: Vec<f64> = placed.iter().map(|x| x.2 as f64).filter(|f| *f > 0.0).collect();
                    if !fretted.is_empty() {
                        prev_pos = Some(fretted.iter().sum::<f64>() / fretted.len() as f64);
                    }
                    b.rest = b.notes.is_empty();
                    // 倚音：挂到同弦（没有就第一个）音上
                    for g in pending_grace.drain(..) {
                        let Some(gn) = g.notes.first() else { continue };
                        let Some(gm) = gn.pitch.as_ref().map(|pt| midi_of_pitch(pt) + cx.transpose) else { continue };
                        let gs = gn.tab.as_ref().map(|t| t.string as u32);
                        let Some(target) = b.notes.iter_mut().position(|n| Some(n.string) == gs).or(if b.notes.is_empty() { None } else { Some(0) }) else { continue };
                        let string = b.notes[target].string;
                        let Some(fret) = fret_of(&inst, string as f64, gm) else { continue };
                        let techs = gn.tab.as_ref().and_then(|t| t.techniques.as_ref());
                        let transition = if techs.is_some_and(|ts| ts.iter().any(|t| matches!(t.kind, TechKind::HammerOn | TechKind::PullOff))) {
                            3
                        } else if techs.is_some_and(|ts| ts.iter().any(|t| t.kind == TechKind::Slide)) {
                            1
                        } else {
                            0
                        };
                        let gd = g.duration.kind.as_ref().map_or(32, gp_duration).max(16);
                        b.notes[target].grace = Some(GpGrace { fret: fret as i32, duration: gd, transition, dead: false });
                    }
                }
                pending_grace.clear();
                if let Some(h) = &c.harmony {
                    b.chord = Some(chord_of(h));
                }
                if li == 0 {
                    if let Some(&(_, d)) = dyn_at.iter().rev().find(|(k, _)| *k <= ei) {
                        dynamic = Some(d);
                    }
                }
                if li == 0 && first {
                    if let Some((_, bpm)) = tempo_at.iter().find(|(k, _)| *k == ei) {
                        b.tempo = Some(*bpm);
                    }
                    if let Some((_, text)) = text_at.iter().find(|(k, _)| *k == ei) {
                        b.text = Some(text.trim().to_string());
                    }
                }
                if !b.rest {
                    b.dynamic = dynamic;
                }
                cursor = at + real_q;
                beats.push(b);
            }
            if beats.is_empty() {
                beats.push(GpBeat { empty: true, duration: 4, ..GpBeat::default() });
            }
            bar.voices.push(beats);
        }
        if bar.voices.is_empty() {
            bar.voices.push(rests_for(bar_q).into_iter().map(|(d, dots)| rest_beat(d, dots)).collect());
        }
        t.bars.push(bar);
    }
    t
}

/// 歌词：前 5 段，每段从它第一个字所在的小节起
fn lyrics_of(part: &Part, track: usize, warn: &mut impl FnMut(&str)) -> Option<GpLyrics> {
    // 有字可配的拍：第一声部、有音、不是延音线后的、不是倚音
    let mut slots: Vec<(usize, &Chord)> = vec![];
    for (bi, m) in part.measures.iter().enumerate() {
        let v1 = m.elements.iter().filter_map(|e| match e {
            Element::Chord(c) if c.staff == 1.0 => Some(c.voice),
            _ => None,
        }).next();
        for el in &m.elements {
            let Element::Chord(c) = el else { continue };
            if c.staff != 1.0 || Some(c.voice) != v1 || c.grace.is_some() || c.rest.is_some() || c.notes.is_empty() {
                continue;
            }
            if c.notes.iter().all(|n| n.tie.as_ref().is_some_and(|t| t.stop == Some(true))) {
                continue;
            }
            slots.push((bi, c));
        }
    }
    let mut verses: Vec<f64> = slots.iter().flat_map(|(_, c)| c.lyrics.iter().flatten().map(|l| l.number)).collect();
    verses.sort_by(f64::total_cmp);
    verses.dedup();
    if verses.len() > 5 {
        warn("gp.versesDropped");
        verses.truncate(5);
    }
    let mut lines = vec![];
    for v in verses {
        let mut start: Option<usize> = None;
        let mut text = String::new();
        let mut joiner = "";
        for (bi, c) in &slots {
            let Some(l) = c.lyrics.iter().flatten().find(|l| l.number == v) else {
                continue;
            };
            let word = l.text.trim().replace(char::is_whitespace, "_");
            if word.is_empty() {
                continue;
            }
            start.get_or_insert(*bi);
            text.push_str(joiner);
            text.push_str(&word);
            joiner = match l.syllabic {
                Some(Syllabic::Begin) | Some(Syllabic::Middle) => "-",
                _ => " ",
            };
        }
        if let Some(st) = start {
            lines.push((st, text));
        }
    }
    (!lines.is_empty()).then_some(GpLyrics { track, lines })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(duration_of_quarters(1.5), (4, 1));
        assert_eq!(duration_of_quarters(0.25), (16, 0));
        assert_eq!(rests_for(2.5), vec![(2, 0), (8, 0)]);
        assert_eq!(rests_for(3.0), vec![(2, 1)]);
    }

    #[test]
    fn tuning_follows_range() {
        let (t, f) = tuning_for(28.0, 60.0);
        assert_eq!((t.len(), *t.iter().min().unwrap()), (7, 23));
        assert_eq!(f, 24);
        let (t, f) = tuning_for(55.0, 96.0);
        assert_eq!(*t.iter().min().unwrap(), 35);
        assert_eq!(f, 32);
    }
}
