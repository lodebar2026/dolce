//! [`GpScore`] → `score.gpif`，再打成 GP7 的 `.gp`（zip：`VERSION` + `Content/score.gpif`）。
//!
//! 与 `gpif` 的读法对称：按 id 互相引用的扁平表（MasterBar → Bar → Voice → Beat → Note / Rhythm），
//! 弦号翻回「从最低音弦、0 起」，调弦从低音弦排，推弦幅度 ×50、位置 ×100，速度写进主音轨的自动化（`Value` 记「BPM 2」= 四分音符）。
//!
//! 与二进制 GP5 写法不同、这里就地翻译的：
//! - 音上的倚音（GP3–5 的写法）拆成主拍之前的一个**倚音拍**（`GraceNotes` BeforeBeat），过渡是击勾的两头记 Hopo、滑的记滑音；
//! - 击弦 / 勾弦、延音线在 GPIF 里两头都记（`HopoOrigin` / `HopoDestination`、`Tie origin` / `destination`），
//!   这里顺着同一声部往后找同弦的下一个音补上另一头；
//! - 延音线后的音：二进制版里它的品不作数（软件取前音的），GPIF 里照记的品发音，所以写前一个同弦音的品；
//! - 音上的快速拨弦记到拍上（GPIF 只有拍级的 `Tremolo`）；
//! - 空拍（GP5 第二声部的占位）没有写法：整个声部都是空拍的写 -1，夹在有音的声部里的按休止写。
//!
//! 一条 [`GpTrack`] 写一个 Track（一条谱表）；钢琴等两条谱表的声部写成两个音轨。
//! 软件另存的版面、回放、音色等文件（`BinaryStylesheet`、`PartConfiguration`…）不写，打开时由软件按缺省补。

use super::song::*;
use crate::doc::SlideKind;
use crate::xml::escape_text as esc;
use std::collections::HashMap;
use std::fmt::Write;

/// 打成 `.gp`
pub fn write_gp(s: &GpScore) -> Vec<u8> {
    super::zip::write_zip(&[("VERSION".into(), b"7.0".to_vec()), ("Content/score.gpif".into(), write_gpif(s).into_bytes())])
}

fn note_value(d: u32) -> &'static str {
    match d {
        1 => "Whole",
        2 => "Half",
        4 => "Quarter",
        8 => "Eighth",
        16 => "16th",
        32 => "32nd",
        64 => "64th",
        _ => "128th",
    }
}

fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    format!("{r}")
}

const DIRECTIONS: [(&str, &str); 14] = [
    ("D.C.", "DaCapo"),
    ("D.C. al Coda", "DaCapoAlCoda"),
    ("D.C. al Double Coda", "DaCapoAlDoubleCoda"),
    ("D.C. al Fine", "DaCapoAlFine"),
    ("D.S.", "DaSegno"),
    ("D.S. al Coda", "DaSegnoAlCoda"),
    ("D.S. al Double Coda", "DaSegnoAlDoubleCoda"),
    ("D.S. al Fine", "DaSegnoAlFine"),
    ("D.S.S.", "DaSegnoSegno"),
    ("D.S.S. al Coda", "DaSegnoSegnoAlCoda"),
    ("D.S.S. al Double Coda", "DaSegnoSegnoAlDoubleCoda"),
    ("D.S.S. al Fine", "DaSegnoSegnoAlFine"),
    ("To Coda", "DaCoda"),
    ("To Double Coda", "DaDoubleCoda"),
];

/// 节奏表的键：音符种类、附点数、连音比
type RhythmKey = (u32, u8, Option<(u32, u32)>);

/// 按 id 编号的各张表（写成 XML 片段）
#[derive(Default)]
struct Tables {
    bars: String,
    voices: String,
    beats: String,
    notes: String,
    rhythms: String,
    n_bars: usize,
    n_voices: usize,
    n_beats: usize,
    n_notes: usize,
    rhythm_ids: HashMap<RhythmKey, usize>,
}

impl Tables {
    fn rhythm(&mut self, d: u32, dots: u8, tuplet: Option<(u32, u32)>) -> usize {
        let n = self.rhythm_ids.len();
        let id = *self.rhythm_ids.entry((d, dots, tuplet)).or_insert(n);
        if id == n {
            let _ = write!(self.rhythms, "<Rhythm id=\"{id}\"><NoteValue>{}</NoteValue>", note_value(d));
            if dots > 0 {
                let _ = write!(self.rhythms, "<AugmentationDot count=\"{dots}\"/>");
            }
            if let Some((a, b)) = tuplet {
                let _ = write!(self.rhythms, "<PrimaryTuplet num=\"{a}\" den=\"{b}\"/>");
            }
            self.rhythms.push_str("</Rhythm>");
        }
        id
    }
}

/// 一个音在 GPIF 里另要补的两头
#[derive(Default, Clone, Copy)]
struct Links {
    hopo_dest: bool,
    tie_origin: bool,
    /// 延音线后的音：前一个同弦音的品
    tie_fret: Option<i32>,
}

pub fn write_gpif(s: &GpScore) -> String {
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<GPIF>\n<GPVersion>7</GPVersion>\n<Score>");
    for (tag, v) in [
        ("Title", &s.title),
        ("SubTitle", &s.subtitle),
        ("Artist", &s.artist),
        ("Album", &s.album),
        ("Words", &s.words),
        ("Music", &s.music),
        ("Copyright", &s.copyright),
        ("Tabber", &s.tab_author),
        ("Instructions", &s.instructions),
    ] {
        let _ = write!(x, "<{tag}>{}</{tag}>", esc(v));
    }
    let _ = writeln!(x, "<Notices>{}</Notices></Score>", esc(&s.notices.join("\n")));

    // 主音轨：音轨表与速度自动化
    let ids: Vec<String> = (0..s.tracks.len()).map(|i| i.to_string()).collect();
    let _ = write!(x, "<MasterTrack><Tracks>{}</Tracks><Automations>", ids.join(" "));
    let mut automation = |bar: usize, pos: f64, bpm: f64| {
        let _ = write!(x, "<Automation><Type>Tempo</Type><Linear>false</Linear><Bar>{bar}</Bar><Position>{}</Position><Visible>true</Visible><Value>{} 2</Value></Automation>", num(pos), num(bpm));
    };
    automation(0, 0.0, s.tempo);
    for (bi, mb) in s.bars.iter().enumerate() {
        if let Some(t) = mb.tempo {
            automation(bi, 0.0, t);
        }
        // 拍上的速度（GP5 混音表）：位置按第一条音轨第一声部的拍位算
        let Some(beats) = s.tracks.first().and_then(|t| t.bars.get(bi)).and_then(|b| b.voices.first()) else { continue };
        let bar_len = mb.num as f64 / mb.den.max(1) as f64;
        let mut at = 0.0;
        for b in beats {
            if let Some(t) = b.tempo {
                automation(bi, if bar_len > 0.0 { (at / bar_len).min(1.0) } else { 0.0 }, t);
            }
            at += beat_len(b);
        }
    }
    x.push_str("</Automations></MasterTrack>\n<Tracks>");
    for (ti, t) in s.tracks.iter().enumerate() {
        track(&mut x, ti, t, s.lyrics.as_ref().filter(|l| l.track == ti));
    }
    x.push_str("</Tracks>\n");

    let mut tb = Tables::default();
    let diagrams: Vec<Vec<GpChord>> = s.tracks.iter().map(chords_of).collect();
    let links: Vec<HashMap<(usize, usize, usize, u32), Links>> = s.tracks.iter().map(links_of).collect();
    x.push_str("<MasterBars>");
    for (bi, mb) in s.bars.iter().enumerate() {
        let mut bar_ids = vec![];
        for (ti, t) in s.tracks.iter().enumerate() {
            let empty = GpBar::default();
            let bar = t.bars.get(bi).unwrap_or(&empty);
            bar_ids.push(write_bar(&mut tb, t, bar, bi, &diagrams[ti], &links[ti]).to_string());
        }
        master_bar(&mut x, mb, &bar_ids.join(" "));
    }
    x.push_str("</MasterBars>\n");
    let _ = write!(x, "<Bars>{}</Bars>\n<Voices>{}</Voices>\n<Beats>{}</Beats>\n<Notes>{}</Notes>\n<Rhythms>{}</Rhythms>\n</GPIF>\n", tb.bars, tb.voices, tb.beats, tb.notes, tb.rhythms);
    x
}

/// 一拍占几个全音符
fn beat_len(b: &GpBeat) -> f64 {
    if b.empty || b.grace {
        return 0.0;
    }
    let mut v = 1.0 / b.duration.max(1) as f64;
    v *= 2.0 - 0.5f64.powi(b.dots as i32);
    if let Some((n, m)) = b.tuplet.filter(|t| t.0 > 0) {
        v *= m as f64 / n as f64;
    }
    v
}

/// 音轨里出现过的和弦图（去重，下标即 id）
fn chords_of(t: &GpTrack) -> Vec<GpChord> {
    let mut out: Vec<GpChord> = vec![];
    for c in t.bars.iter().flat_map(|b| &b.voices).flatten().filter_map(|b| b.chord.as_ref()) {
        if !out.contains(c) {
            out.push(c.clone());
        }
    }
    out
}

/// 击勾弦的终点、延音线的起点与品：同一声部里往后找同弦的下一个音。键（小节，声部，拍，弦）
fn links_of(t: &GpTrack) -> HashMap<(usize, usize, usize, u32), Links> {
    let mut out: HashMap<(usize, usize, usize, u32), Links> = HashMap::new();
    let n_voices = t.bars.iter().map(|b| b.voices.len()).max().unwrap_or(0);
    for vi in 0..n_voices {
        let seq: Vec<(usize, usize, &GpBeat)> =
            t.bars.iter().enumerate().flat_map(|(bi, b)| b.voices.get(vi).into_iter().flatten().enumerate().map(move |(k, beat)| (bi, k, beat))).collect();
        // 延音线连起来的一串都取串头的品
        let mut fret_now: HashMap<u32, i32> = HashMap::new();
        for (bi, k, b) in &seq {
            for n in b.notes.iter().filter(|n| n.midi.is_none()) {
                let f = if n.tie { *fret_now.get(&n.string).unwrap_or(&n.fret) } else { n.fret };
                if n.tie && f != n.fret {
                    out.entry((*bi, vi, *k, n.string)).or_default().tie_fret = Some(f);
                }
                fret_now.insert(n.string, f);
            }
        }
        for (i, (bi, k, b)) in seq.iter().enumerate() {
            for n in b.notes.iter().filter(|n| n.midi.is_none()) {
                let next = seq[i + 1..].iter().find_map(|(nb, nk, beat)| beat.notes.iter().find(|m| m.string == n.string).map(|m| (*nb, *nk, m)));
                let Some((nb, nk, m)) = next else { continue };
                if n.hammer {
                    out.entry((nb, vi, nk, n.string)).or_default().hopo_dest = true;
                }
                if m.tie {
                    out.entry((*bi, vi, *k, n.string)).or_default().tie_origin = true;
                }
            }
        }
    }
    out
}

fn track(x: &mut String, ti: usize, t: &GpTrack, lyrics: Option<&GpLyrics>) {
    let kind = if t.percussion {
        "drumKit"
    } else if t.show_tab {
        "electricGuitar"
    } else {
        "other"
    };
    let _ = write!(x, "<Track id=\"{ti}\"><Name>{}</Name><ShortName>{}</ShortName>", esc(&t.name), esc(&t.name.chars().take(6).collect::<String>()));
    let _ = write!(x, "<InstrumentSet><Name>{}</Name><Type>{kind}</Type><LineCount>5</LineCount></InstrumentSet>", esc(&t.name));
    // 主、副通道各一个，避开打击乐的第 10 通道（下标 9）
    let (a, b) = if t.percussion { (9, 9) } else { [(0, 1), (2, 3), (4, 5), (6, 7), (10, 11), (12, 13), (14, 15)][ti % 7] };
    let _ = write!(x, "<MidiConnection><Port>{}</Port><PrimaryChannel>{a}</PrimaryChannel><SecondaryChannel>{b}</SecondaryChannel></MidiConnection>", ti / 7);
    x.push_str("<Staves><Staff><Properties>");
    // 只画五线谱的音轨（人声、钢琴…）不写调弦，音直接记 MIDI 音高（读法据调弦有无定画不画六线谱）
    if !t.tuning.is_empty() && !pitch_only(t) {
        let low_first: Vec<String> = t.tuning.iter().rev().map(|v| v.to_string()).collect();
        let _ = write!(x, "<Property name=\"Tuning\"><Pitches>{}</Pitches></Property>", low_first.join(" "));
    }
    let _ = write!(x, "<Property name=\"CapoFret\"><Fret>{}</Fret></Property><Property name=\"FretCount\"><Number>{}</Number></Property>", t.capo.max(0), t.frets.max(1));
    let chords = chords_of(t);
    if !chords.is_empty() {
        x.push_str("<Property name=\"DiagramCollection\"><Items>");
        for (id, c) in chords.iter().enumerate() {
            diagram(x, id, c);
        }
        x.push_str("</Items></Property>");
    }
    x.push_str("</Properties></Staff></Staves>");
    let _ = write!(x, "<Transpose><Chromatic>{}</Chromatic><Octave>{}</Octave></Transpose>", t.transpose_chromatic, t.transpose_octave);
    if let Some(l) = lyrics {
        x.push_str("<Lyrics dispatched=\"true\">");
        for i in 0..5 {
            let (off, text) = l.lines.get(i).map_or((0, ""), |(o, t)| (*o, t.as_str()));
            let _ = write!(x, "<Line><Text>{}</Text><Offset>{off}</Offset></Line>", esc(text));
        }
        x.push_str("</Lyrics>");
    }
    x.push_str("</Track>");
}

/// 只画五线谱、不是打击乐的音轨：音记 MIDI 音高
fn pitch_only(t: &GpTrack) -> bool {
    !t.show_tab && !t.percussion
}

/// 和弦图：`baseFret` 是图顶上面那一品（读法 `first_fret = base + 1`），各弦的品相对它记，弦号从低音弦、0 起
fn diagram(x: &mut String, id: usize, c: &GpChord) {
    let _ = write!(x, "<Item id=\"{id}\" name=\"{}\">", crate::xml::escape_attr(&c.name));
    if !c.frets.is_empty() {
        let base = (c.first_fret - 1).max(0);
        let count = c.frets.len();
        let _ = write!(x, "<Diagram stringCount=\"{count}\" fretCount=\"5\" baseFret=\"{base}\">");
        for (i, &f) in c.frets.iter().enumerate() {
            if f >= 0 {
                let _ = write!(x, "<Fret string=\"{}\" fret=\"{}\"/>", count - 1 - i, f - base);
            }
        }
        x.push_str("</Diagram>");
    }
    x.push_str("</Item>");
}

fn master_bar(x: &mut String, b: &GpMasterBar, bars: &str) {
    x.push_str("<MasterBar>");
    let _ = write!(x, "<Key><AccidentalCount>{}</AccidentalCount><Mode>{}</Mode></Key><Time>{}/{}</Time>", b.key.0, if b.key.1 { "Minor" } else { "Major" }, b.num, b.den);
    if b.repeat_start || b.repeat_end.is_some() {
        let _ = write!(x, "<Repeat start=\"{}\" end=\"{}\" count=\"{}\"/>", b.repeat_start, b.repeat_end.is_some(), b.repeat_end.unwrap_or(0));
    }
    if b.alternates != 0 {
        let ns: Vec<String> = (0..32).filter(|k| b.alternates & (1 << k) != 0).map(|k| (k + 1).to_string()).collect();
        let _ = write!(x, "<AlternateEndings>{}</AlternateEndings>", ns.join(" "));
    }
    if let Some(m) = &b.marker {
        let _ = write!(x, "<Section><Letter></Letter><Text>{}</Text></Section>", esc(m));
    }
    if b.double_bar {
        x.push_str("<DoubleBar/>");
    }
    match b.triplet_feel {
        8 => x.push_str("<TripletFeel>Triplet8th</TripletFeel>"),
        16 => x.push_str("<TripletFeel>Triplet16th</TripletFeel>"),
        _ => {}
    }
    if !b.jumps.is_empty() {
        x.push_str("<Directions>");
        for j in &b.jumps {
            match j {
                GpJump::Mark(m) => {
                    let tag = match *m {
                        "segno" => "Segno",
                        "fine" => "Fine",
                        _ => "Coda",
                    };
                    let _ = write!(x, "<Target>{tag}</Target>");
                }
                GpJump::Direction(d) => {
                    if let Some((_, j)) = DIRECTIONS.iter().find(|(k, _)| k == d) {
                        let _ = write!(x, "<Jump>{j}</Jump>");
                    }
                }
            }
        }
        x.push_str("</Directions>");
    }
    let _ = write!(x, "<Bars>{bars}</Bars></MasterBar>");
}

/// 一条音轨的一小节 → Bar id
fn write_bar(tb: &mut Tables, t: &GpTrack, bar: &GpBar, bi: usize, chords: &[GpChord], links: &HashMap<(usize, usize, usize, u32), Links>) -> usize {
    let mut vids: Vec<i64> = vec![];
    for (vi, beats) in bar.voices.iter().enumerate().take(4) {
        if beats.iter().all(|b| b.empty) {
            vids.push(-1);
            continue;
        }
        let mut beat_ids = vec![];
        for (k, b) in beats.iter().enumerate() {
            write_beat(tb, t, b, (bi, vi, k), chords, links, &mut beat_ids);
        }
        let vid = tb.n_voices;
        tb.n_voices += 1;
        let ids: Vec<String> = beat_ids.iter().map(|i: &usize| i.to_string()).collect();
        let _ = write!(tb.voices, "<Voice id=\"{vid}\"><Beats>{}</Beats></Voice>", ids.join(" "));
        vids.push(vid as i64);
    }
    // 第一声部没有任何拍的，补一个全休止（GPIF 不许整小节空着）
    if vids.iter().all(|v| *v < 0) {
        let r = tb.rhythm(1, 0, None);
        let beat = tb.n_beats;
        tb.n_beats += 1;
        let _ = write!(tb.beats, "<Beat id=\"{beat}\"><Rhythm ref=\"{r}\"/></Beat>");
        let vid = tb.n_voices;
        tb.n_voices += 1;
        let _ = write!(tb.voices, "<Voice id=\"{vid}\"><Beats>{beat}</Beats></Voice>");
        if vids.is_empty() {
            vids.push(vid as i64);
        } else {
            vids[0] = vid as i64;
        }
    }
    while vids.len() < 4 {
        vids.push(-1);
    }
    let id = tb.n_bars;
    tb.n_bars += 1;
    let low = t.tuning.iter().copied().min().unwrap_or(40);
    let clef = if t.percussion {
        "Neutral"
    } else if low < 36 {
        "F4"
    } else {
        "G2"
    };
    let v: Vec<String> = vids.iter().map(|v| v.to_string()).collect();
    let _ = write!(tb.bars, "<Bar id=\"{id}\"><Clef>{clef}</Clef><Voices>{}</Voices></Bar>", v.join(" "));
    id
}

fn dynamic_tag(d: &str) -> String {
    d.to_ascii_uppercase()
}

fn write_beat(tb: &mut Tables, t: &GpTrack, b: &GpBeat, at: (usize, usize, usize), chords: &[GpChord], links: &HashMap<(usize, usize, usize, u32), Links>, out: &mut Vec<usize>) {
    let n_strings = t.tuning.len();
    // 音上的倚音 → 前面一个倚音拍
    let graced: Vec<&GpNote> = b.notes.iter().filter(|n| n.grace.is_some()).collect();
    if let Some(g0) = graced.first().and_then(|n| n.grace.as_ref()) {
        let r = tb.rhythm(g0.duration.clamp(8, 128), 0, None);
        let mut note_ids = vec![];
        for n in &graced {
            let g = n.grace.as_ref().expect("filtered");
            let mut gn = GpNote { string: n.string, fret: g.fret, dead: g.dead, hammer: g.transition == 3, slides: if g.transition == 1 { vec![SlideKind::Shift] } else { vec![] }, ..GpNote::default() };
            if pitch_only(t) {
                gn.midi = Some(t.tuning.get((n.string as usize).wrapping_sub(1)).copied().unwrap_or(40) + t.capo + g.fret);
            }
            note_ids.push(write_note(tb, &gn, n_strings, Links::default()));
        }
        let id = tb.n_beats;
        tb.n_beats += 1;
        let ids: Vec<String> = note_ids.iter().map(|i| i.to_string()).collect();
        let _ = write!(tb.beats, "<Beat id=\"{id}\"><GraceNotes>BeforeBeat</GraceNotes><Rhythm ref=\"{r}\"/><Notes>{}</Notes></Beat>", ids.join(" "));
        out.push(id);
    }
    let r = tb.rhythm(b.duration, b.dots, b.tuplet);
    let mut note_ids = vec![];
    for n in &b.notes {
        let mut l = links.get(&(at.0, at.1, at.2, n.string)).copied().unwrap_or_default();
        let as_pitch;
        let n = if pitch_only(t) && n.midi.is_none() {
            let open = t.tuning.get((n.string as usize).wrapping_sub(1)).copied().unwrap_or(40);
            as_pitch = GpNote { midi: Some(open + t.capo + l.tie_fret.unwrap_or(n.fret)), ..n.clone() };
            &as_pitch
        } else {
            n
        };
        // 倚音是击勾过来的：主音是 Hopo 的终点
        if n.grace.as_ref().is_some_and(|g| g.transition == 3) {
            l.hopo_dest = true;
        }
        note_ids.push(write_note(tb, n, n_strings, l));
    }
    let id = tb.n_beats;
    tb.n_beats += 1;
    let mut x = format!("<Beat id=\"{id}\">");
    if b.grace {
        x.push_str("<GraceNotes>BeforeBeat</GraceNotes>");
    }
    if let Some(d) = b.dynamic {
        let _ = write!(x, "<Dynamic>{}</Dynamic>", dynamic_tag(d));
    }
    if let Some(c) = b.chord.as_ref().and_then(|c| chords.iter().position(|k| k == c)) {
        let _ = write!(x, "<Chord>{c}</Chord>");
    }
    if let Some(tx) = &b.text {
        let _ = write!(x, "<FreeText>{}</FreeText>", esc(tx));
    }
    let tremolo = b.tremolo_picking.or_else(|| b.notes.iter().find_map(|n| n.tremolo_picking));
    if let Some(tr) = tremolo {
        let _ = write!(
            x,
            "<Tremolo>{}</Tremolo>",
            match tr {
                8 => "1/2",
                32 => "1/8",
                _ => "1/4",
            }
        );
    }
    if b.wide_vibrato {
        x.push_str("<Vibrato>Wide</Vibrato>");
    }
    let _ = write!(x, "<Rhythm ref=\"{r}\"/>");
    if !note_ids.is_empty() {
        let ids: Vec<String> = note_ids.iter().map(|i| i.to_string()).collect();
        let _ = write!(x, "<Notes>{}</Notes>", ids.join(" "));
    }
    let mut props = String::new();
    if let Some(up) = b.stroke_up {
        let _ = write!(props, "<Property name=\"Brush\"><Direction>{}</Direction></Property>", if up { "Up" } else { "Down" });
    }
    if let Some(up) = b.pick {
        let _ = write!(props, "<Property name=\"PickStroke\"><Direction>{}</Direction></Property>", if up { "Up" } else { "Down" });
    }
    for (on, name) in [(b.slap, "Slapped"), (b.pop, "Popped"), (b.tap, "Tapped")] {
        if on {
            let _ = write!(props, "<Property name=\"{name}\"><Enable/></Property>");
        }
    }
    if let Some(c) = &b.whammy {
        props.push_str("<Property name=\"WhammyBar\"><Enable/></Property>");
        curve(&mut props, "WhammyBar", c);
    }
    if !props.is_empty() {
        let _ = write!(x, "<Properties>{props}</Properties>");
    }
    x.push_str("</Beat>");
    tb.beats.push_str(&x);
    out.push(id);
}

/// 曲线 → 起点 / 中段 / 终点几项（读法见 `gpif::curve`）。GPIF 只有四个点：中段取幅度最大的那一段，
/// 第一个中段位置是最早到顶的点、第二个是最晚还在顶上的点（推—停—放的形状不丢）
fn curve(x: &mut String, prefix: &str, pts: &[(f64, f64)]) {
    let Some(&(o_pos, o_val)) = pts.first() else { return };
    let &(d_pos, d_val) = pts.last().expect("非空");
    let mut prop = |k: &str, v: f64| {
        let _ = write!(x, "<Property name=\"{prefix}{k}\"><Float>{}</Float></Property>", num(v));
    };
    prop("OriginValue", o_val * 50.0);
    prop("OriginOffset", o_pos * 100.0);
    if pts.len() > 2 {
        let inner = &pts[1..pts.len() - 1];
        let peak = inner.iter().map(|p| p.1).fold(0.0f64, |a, v| if v.abs() > a.abs() { v } else { a });
        let at_peak: Vec<f64> = inner.iter().filter(|p| p.1 == peak).map(|p| p.0).collect();
        prop("MiddleValue", peak * 50.0);
        prop("Middle1Offset", at_peak[0] * 100.0);
        if at_peak.len() > 1 {
            prop("Middle2Offset", at_peak[at_peak.len() - 1] * 100.0);
        }
    }
    prop("DestinationValue", d_val * 50.0);
    prop("DestinationOffset", d_pos * 100.0);
}

const FINGERS: [&str; 5] = ["P", "I", "M", "A", "C"];

fn write_note(tb: &mut Tables, n: &GpNote, n_strings: usize, l: Links) -> usize {
    let id = tb.n_notes;
    tb.n_notes += 1;
    let mut x = format!("<Note id=\"{id}\">");
    if n.tie || l.tie_origin {
        let _ = write!(x, "<Tie origin=\"{}\" destination=\"{}\"/>", l.tie_origin, n.tie);
    }
    if n.ghost {
        x.push_str("<AntiAccent>Normal</AntiAccent>");
    }
    let accent = n.staccato as u32 | if n.accent == 2 { 4 } else { 0 } | if n.accent == 1 { 8 } else { 0 };
    if accent != 0 {
        let _ = write!(x, "<Accent>{accent}</Accent>");
    }
    if n.let_ring {
        x.push_str("<LetRing/>");
    }
    if n.vibrato {
        x.push_str("<Vibrato>Slight</Vibrato>");
    }
    if n.trill {
        let _ = write!(x, "<Trill>{}</Trill>", n.fret + 2);
    }
    if let Some(f) = n.left_finger.and_then(|f| FINGERS.get(f as usize)) {
        let _ = write!(x, "<LeftFingering>{f}</LeftFingering>");
    }
    if let Some(f) = n.right_finger.and_then(|f| FINGERS.get(f as usize)) {
        let _ = write!(x, "<RightFingering>{f}</RightFingering>");
    }
    x.push_str("<Properties>");
    match n.midi {
        Some(m) => {
            let _ = write!(x, "<Property name=\"Midi\"><Number>{m}</Number></Property>");
        }
        None => {
            let s = n_strings.saturating_sub(n.string as usize);
            let _ = write!(x, "<Property name=\"String\"><String>{s}</String></Property><Property name=\"Fret\"><Fret>{}</Fret></Property>", l.tie_fret.unwrap_or(n.fret));
        }
    }
    if n.dead {
        x.push_str("<Property name=\"Muted\"><Enable/></Property>");
    }
    if n.palm_mute {
        x.push_str("<Property name=\"PalmMuted\"><Enable/></Property>");
    }
    if n.hammer {
        x.push_str("<Property name=\"HopoOrigin\"><Enable/></Property>");
    }
    if l.hopo_dest {
        x.push_str("<Property name=\"HopoDestination\"><Enable/></Property>");
    }
    if !n.slides.is_empty() {
        let flags: u32 = n
            .slides
            .iter()
            .map(|k| match k {
                SlideKind::Shift | SlideKind::Other(_) => 0x01,
                SlideKind::Legato => 0x02,
                SlideKind::OutDown => 0x04,
                SlideKind::OutUp => 0x08,
                SlideKind::InFromBelow => 0x10,
                SlideKind::InFromAbove => 0x20,
            })
            .fold(0, |a, b| a | b);
        let _ = write!(x, "<Property name=\"Slide\"><Flags>{flags}</Flags></Property>");
    }
    if let Some(c) = &n.bend {
        x.push_str("<Property name=\"Bended\"><Enable/></Property>");
        curve(&mut x, "Bend", c);
    }
    if let Some(artificial) = n.harmonic {
        let _ = write!(
            x,
            "<Property name=\"HarmonicType\"><HType>{}</HType></Property><Property name=\"HarmonicFret\"><HFret>{}</HFret></Property>",
            if artificial { "Artificial" } else { "Natural" },
            if artificial { 12 } else { n.fret }
        );
    }
    x.push_str("</Properties></Note>");
    tb.notes.push_str(&x);
    id
}
