//! `score.gpif`（GP6 的 GPX 与 GP7/8 的 .gp 里都是它）→ [`GpScore`]。
//!
//! GPIF 是**按 id 互相引用的扁平表**，不是嵌套树：
//!
//! `MasterBars/MasterBar`（所有音轨共用的小节头，`Bars` 列出各谱表在这一小节的 Bar id）
//! → `Bars/Bar`（`Voices`：最多 4 个 Voice id，-1 为空）→ `Voices/Voice`（`Beats`：Beat id 序列）
//! → `Beats/Beat`（`Rhythm ref`、`Notes`：Note id 序列）→ `Notes/Note`、`Rhythms/Rhythm`。
//!
//! 口径与二进制版不同、读入时翻过来的：
//! - 弦号 `String` 从**最低音弦**数起且从 0 起，调弦 `Pitches` 也从低音弦排起；
//! - 一条音轨可以有几条谱表（GP7 钢琴两条），`MasterBar/Bars` 按「音轨 × 谱表」铺开，各拆成一个 [`GpTrack`]；
//! - 推弦 / 摇把的幅度 100 为一个全音、位置 0–100；
//! - 速度在主音轨的自动化里（`Automation` 类型 Tempo，`Value` 是「BPM 拍单位」）。
//!
//! 不认的元素一律跳过（GPIF 各版本加过不少回放、版面用的字段）。

use super::song::*;
use crate::base::js;
use crate::doc::SlideKind;
use crate::xml::{NodeId, Tree};
use crate::xmlsurface::{child, child_text, children, finite};
use std::collections::HashMap;

fn text(t: &Tree, el: NodeId, tag: &str) -> String {
    child_text(t, el, tag).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn num(t: &Tree, el: NodeId, tag: &str) -> Option<f64> {
    let s = child_text(t, el, tag)?;
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    finite(js::number(s))
}

/// 空格分隔的整数表
fn ints(s: &str) -> Vec<i64> {
    s.split_whitespace().filter_map(|x| x.parse().ok()).collect()
}

fn attr<'a>(t: &'a Tree, el: NodeId, name: &str) -> Option<&'a str> {
    t.get_attribute(el, name)
}

/// 按 `id` 属性建表
fn by_id(t: &Tree, root: NodeId, list: &str, item: &str) -> HashMap<i64, NodeId> {
    let mut m = HashMap::new();
    if let Some(l) = child(t, root, list) {
        for c in children(t, l, item) {
            if let Some(id) = attr(t, c, "id").and_then(|v| v.trim().parse().ok()) {
                m.insert(id, c);
            }
        }
    }
    m
}

/// `<Properties><Property name=…>` 里名为 `name` 的那条
fn property(t: &Tree, el: NodeId, name: &str) -> Option<NodeId> {
    let props = child(t, el, "Properties")?;
    children(t, props, "Property").into_iter().find(|&p| attr(t, p, "name") == Some(name))
}

fn prop_enabled(t: &Tree, el: NodeId, name: &str) -> bool {
    property(t, el, name).is_some()
}

fn prop_num(t: &Tree, el: NodeId, name: &str, tag: &str) -> Option<f64> {
    property(t, el, name).and_then(|p| num(t, p, tag))
}

fn prop_text(t: &Tree, el: NodeId, name: &str, tag: &str) -> Option<String> {
    property(t, el, name).map(|p| text(t, p, tag))
}

/// 后代里第一个名为 `name` 的 Property（GP6 记在音轨上、GP7 记在谱表上）
fn find_property(t: &Tree, el: NodeId, name: &str) -> Option<NodeId> {
    t.get_elements_by_tag_name(el, "Property").into_iter().find(|&p| attr(t, p, "name") == Some(name))
}

fn duration_of(v: &str) -> u32 {
    match v {
        "Whole" => 1,
        "Half" => 2,
        "Quarter" => 4,
        "Eighth" => 8,
        "16th" => 16,
        "32nd" => 32,
        "64th" => 64,
        "128th" => 128,
        _ => 4,
    }
}

fn dynamic_of(v: &str) -> Option<&'static str> {
    Some(match v {
        "PPP" => "ppp",
        "PP" => "pp",
        "P" => "p",
        "MP" => "mp",
        "MF" => "mf",
        "F" => "f",
        "FF" => "ff",
        "FFF" => "fff",
        _ => return None,
    })
}

/// 推弦 / 摇把：起点、中段两处、终点的幅度与位置（缺的按惯例位置补）
fn curve(t: &Tree, el: NodeId, prefix: &str) -> Vec<(f64, f64)> {
    let v = |k: &str| prop_num(t, el, &format!("{prefix}{k}Value"), "Float");
    let o = |k: &str| prop_num(t, el, &format!("{prefix}{k}Offset"), "Float");
    let origin = v("Origin").unwrap_or(0.0);
    let dest = v("Destination").unwrap_or(origin);
    let mut pts = vec![(o("Origin").unwrap_or(0.0), origin)];
    if let Some(mid) = v("Middle") {
        pts.push((o("Middle1").unwrap_or(50.0), mid));
        if let Some(o2) = o("Middle2") {
            pts.push((o2, mid));
        }
    }
    pts.push((o("Destination").unwrap_or(100.0), dest));
    pts.into_iter().map(|(p, val)| ((p / 100.0).clamp(0.0, 1.0), val / 50.0)).collect()
}

/// 和弦图表：id → 图
fn diagrams(t: &Tree, track: NodeId, n_strings: usize) -> HashMap<i64, GpChord> {
    let mut out = HashMap::new();
    for name in ["DiagramCollection", "DiagramWorkingSet"] {
        let Some(p) = find_property(t, track, name) else { continue };
        for item in t.get_elements_by_tag_name(p, "Item") {
            let Some(id) = attr(t, item, "id").and_then(|v| v.trim().parse::<i64>().ok()) else { continue };
            let mut c = GpChord { name: attr(t, item, "name").unwrap_or("").trim().to_string(), ..GpChord::default() };
            if let Some(d) = child(t, item, "Diagram") {
                let count = attr(t, d, "stringCount").and_then(|v| v.parse().ok()).unwrap_or(n_strings);
                let base: i32 = attr(t, d, "baseFret").and_then(|v| v.parse().ok()).unwrap_or(0);
                c.first_fret = base + 1;
                c.frets = vec![-1; count];
                for f in children(t, d, "Fret") {
                    let s: usize = attr(t, f, "string").and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
                    let fret: i32 = attr(t, f, "fret").and_then(|v| v.parse().ok()).unwrap_or(-1);
                    if s < count && fret >= 0 {
                        // 弦号从低音弦、0 起 → 从高音弦排
                        c.frets[count - 1 - s] = fret + base;
                    }
                }
            }
            out.entry(id).or_insert(c);
        }
    }
    out
}

/// 一条 GPIF 音轨的谱表数与公共信息
struct TrackInfo {
    track: GpTrack,
    staves: usize,
    diagrams: HashMap<i64, GpChord>,
}

fn track_info(t: &Tree, tr: NodeId) -> TrackInfo {
    let mut g = GpTrack { name: text(t, tr, "Name"), show_standard: true, ..GpTrack::default() };
    if let Some(p) = find_property(t, tr, "Tuning") {
        let mut pitches: Vec<i32> = ints(&text(t, p, "Pitches")).into_iter().map(|v| v as i32).collect();
        pitches.reverse();
        g.tuning = pitches;
    }
    g.capo = find_property(t, tr, "CapoFret").and_then(|p| num(t, p, "Fret")).unwrap_or(0.0).max(0.0) as i32;
    g.frets = find_property(t, tr, "FretCount").and_then(|p| num(t, p, "Number")).map_or(24, |v| v.clamp(1.0, 99.0) as i32);
    let itype = child(t, tr, "InstrumentSet").map(|s| text(t, s, "Type").to_ascii_lowercase()).unwrap_or_default();
    let channel9 = t.get_elements_by_tag_name(tr, "PrimaryChannel").into_iter().any(|c| t.text_content(c).trim() == "9");
    g.percussion = itype.contains("drum") || itype.contains("percussion") || channel9;
    g.show_tab = !g.tuning.is_empty() && !g.percussion;
    if let Some(tp) = child(t, tr, "Transpose") {
        g.transpose_chromatic = num(t, tp, "Chromatic").unwrap_or(0.0) as i32;
        g.transpose_octave = num(t, tp, "Octave").unwrap_or(0.0) as i32;
    }
    let staves = child(t, tr, "Staves").map_or(1, |s| children(t, s, "Staff").len().max(1));
    let n = g.tuning.len();
    TrackInfo { diagrams: diagrams(t, tr, n.max(6)), track: g, staves }
}

fn master_bar(t: &Tree, mb: NodeId) -> GpMasterBar {
    let mut b = GpMasterBar { num: 4, den: 4, ..GpMasterBar::default() };
    if let Some(k) = child(t, mb, "Key") {
        b.key = (num(t, k, "AccidentalCount").unwrap_or(0.0) as i32, text(t, k, "Mode").eq_ignore_ascii_case("minor"));
    }
    if let Some((n, d)) = text(t, mb, "Time").split_once('/') {
        b.num = n.trim().parse().unwrap_or(4);
        b.den = d.trim().parse().unwrap_or(4);
    }
    if let Some(r) = child(t, mb, "Repeat") {
        b.repeat_start = attr(t, r, "start") == Some("true");
        if attr(t, r, "end") == Some("true") {
            b.repeat_end = Some(attr(t, r, "count").and_then(|v| v.parse().ok()).unwrap_or(2u32).max(2));
        }
    }
    for n in ints(&text(t, mb, "AlternateEndings")) {
        if (1..=31).contains(&n) {
            b.alternates |= 1 << (n - 1);
        }
    }
    if let Some(sec) = child(t, mb, "Section") {
        let (letter, txt) = (text(t, sec, "Letter"), text(t, sec, "Text"));
        let m = if txt.is_empty() { letter } else { txt };
        b.marker = (!m.is_empty()).then_some(m);
    }
    b.double_bar = child(t, mb, "DoubleBar").is_some();
    b.triplet_feel = match text(t, mb, "TripletFeel").as_str() {
        "Triplet8th" | "Dotted8th" | "Scottish8th" => 8,
        "Triplet16th" | "Dotted16th" | "Scottish16th" => 16,
        _ => 0,
    };
    if let Some(d) = child(t, mb, "Directions") {
        for tg in children(t, d, "Target") {
            let m = match t.text_content(tg).trim() {
                "Coda" | "DoubleCoda" => "coda",
                "Segno" | "SegnoSegno" => "segno",
                "Fine" => "fine",
                _ => continue,
            };
            b.jumps.push(GpJump::Mark(m));
        }
        for j in children(t, d, "Jump") {
            let s = match t.text_content(j).trim() {
                "DaCapo" => "D.C.",
                "DaCapoAlCoda" => "D.C. al Coda",
                "DaCapoAlDoubleCoda" => "D.C. al Double Coda",
                "DaCapoAlFine" => "D.C. al Fine",
                "DaSegno" => "D.S.",
                "DaSegnoAlCoda" => "D.S. al Coda",
                "DaSegnoAlDoubleCoda" => "D.S. al Double Coda",
                "DaSegnoAlFine" => "D.S. al Fine",
                "DaSegnoSegno" => "D.S.S.",
                "DaSegnoSegnoAlCoda" => "D.S.S. al Coda",
                "DaSegnoSegnoAlDoubleCoda" => "D.S.S. al Double Coda",
                "DaSegnoSegnoAlFine" => "D.S.S. al Fine",
                "DaCoda" => "To Coda",
                "DaDoubleCoda" => "To Double Coda",
                _ => continue,
            };
            b.jumps.push(GpJump::Direction(s.into()));
        }
    }
    b
}

/// 表：Beat / Note / Rhythm 按 id 查
struct Tables {
    voices: HashMap<i64, NodeId>,
    beats: HashMap<i64, NodeId>,
    notes: HashMap<i64, NodeId>,
    rhythms: HashMap<i64, NodeId>,
}

fn note(t: &Tree, el: NodeId, n_strings: usize) -> GpNote {
    let mut n = GpNote::default();
    let string = prop_num(t, el, "String", "String");
    let fret = prop_num(t, el, "Fret", "Fret");
    match (string, fret) {
        (Some(s), Some(f)) if n_strings > 0 && (s as usize) < n_strings => {
            n.string = (n_strings - s as usize) as u32;
            n.fret = f as i32;
        }
        _ => {
            n.midi = prop_num(t, el, "Midi", "Number").map(|v| v as i32).or_else(|| {
                let p = property(t, el, "ConcertPitch").or_else(|| property(t, el, "Pitch"))?;
                let p = child(t, p, "Pitch")?;
                let step = match text(t, p, "Step").as_str() {
                    "C" => 0,
                    "D" => 2,
                    "E" => 4,
                    "F" => 5,
                    "G" => 7,
                    "A" => 9,
                    "B" => 11,
                    _ => return None,
                };
                let acc = match text(t, p, "Accidental").as_str() {
                    "#" => 1,
                    "##" | "x" => 2,
                    "b" => -1,
                    "bb" => -2,
                    _ => 0,
                };
                Some((num(t, p, "Octave")? as i32 + 1) * 12 + step + acc)
            });
        }
    }
    if let Some(tie) = child(t, el, "Tie") {
        n.tie = attr(t, tie, "destination") == Some("true");
    }
    n.vibrato = child(t, el, "Vibrato").is_some();
    n.let_ring = child(t, el, "LetRing").is_some();
    n.ghost = child(t, el, "AntiAccent").is_some();
    n.trill = child(t, el, "Trill").is_some();
    let accent = num(t, el, "Accent").unwrap_or(0.0) as u32;
    n.staccato = accent & 1 != 0;
    n.accent = if accent & 4 != 0 {
        2
    } else if accent & 8 != 0 {
        1
    } else {
        0
    };
    let finger = |v: &str| -> Option<u8> {
        Some(match v {
            "P" => 0,
            "I" => 1,
            "M" => 2,
            "A" => 3,
            "C" => 4,
            _ => return None,
        })
    };
    n.left_finger = finger(&text(t, el, "LeftFingering"));
    n.right_finger = finger(&text(t, el, "RightFingering"));
    n.dead = prop_enabled(t, el, "Muted");
    n.palm_mute = prop_enabled(t, el, "PalmMuted");
    n.hammer = prop_enabled(t, el, "HopoOrigin");
    if let Some(flags) = prop_num(t, el, "Slide", "Flags") {
        let f = flags as u32;
        for (bit, k) in [
            (0x01, SlideKind::Shift),
            (0x02, SlideKind::Legato),
            (0x04, SlideKind::OutDown),
            (0x08, SlideKind::OutUp),
            (0x10, SlideKind::InFromBelow),
            (0x20, SlideKind::InFromAbove),
        ] {
            if f & bit != 0 {
                n.slides.push(k);
            }
        }
    }
    if prop_enabled(t, el, "Bended") {
        n.bend = Some(curve(t, el, "Bend"));
    }
    if let Some(h) = prop_text(t, el, "HarmonicType", "HType") {
        n.harmonic = Some(h != "Natural");
    }
    n
}

fn beat(t: &Tree, el: NodeId, tb: &Tables, n_strings: usize, diagrams: &HashMap<i64, GpChord>) -> GpBeat {
    let mut b = GpBeat { duration: 4, ..GpBeat::default() };
    if let Some(r) = child(t, el, "Rhythm").and_then(|r| attr(t, r, "ref")).and_then(|v| v.trim().parse::<i64>().ok()).and_then(|id| tb.rhythms.get(&id)) {
        b.duration = duration_of(&text(t, *r, "NoteValue"));
        b.dots = child(t, *r, "AugmentationDot").and_then(|d| attr(t, d, "count")).and_then(|v| v.parse().ok()).unwrap_or(0);
        if let Some(tp) = child(t, *r, "PrimaryTuplet") {
            let n: u32 = attr(t, tp, "num").and_then(|v| v.parse().ok()).unwrap_or(1);
            let m: u32 = attr(t, tp, "den").and_then(|v| v.parse().ok()).unwrap_or(1);
            if n > 1 && m > 0 && n != m {
                b.tuplet = Some((n, m));
            }
        }
    }
    for id in ints(&text(t, el, "Notes")) {
        if let Some(&ne) = tb.notes.get(&id) {
            b.notes.push(note(t, ne, n_strings));
        }
    }
    b.rest = b.notes.is_empty();
    b.grace = child(t, el, "GraceNotes").is_some();
    b.dynamic = dynamic_of(&text(t, el, "Dynamic"));
    let ft = text(t, el, "FreeText");
    b.text = (!ft.is_empty()).then_some(ft);
    if let Some(c) = num(t, el, "Chord").and_then(|id| diagrams.get(&(id as i64))) {
        b.chord = Some(c.clone());
    }
    b.tremolo_picking = match text(t, el, "Tremolo").as_str() {
        "1/2" => Some(8),
        "1/4" => Some(16),
        "1/8" => Some(32),
        _ => None,
    };
    b.wide_vibrato = text(t, el, "Vibrato") == "Wide";
    let dir = |name: &str| prop_text(t, el, name, "Direction");
    b.stroke_up = dir("Brush").map(|d| d == "Up");
    b.pick = dir("PickStroke").map(|d| d == "Up");
    b.slap = prop_enabled(t, el, "Slapped");
    b.pop = prop_enabled(t, el, "Popped");
    b.tap = prop_enabled(t, el, "Tapped");
    if prop_enabled(t, el, "WhammyBar") {
        b.whammy = Some(curve(t, el, "WhammyBar"));
    }
    b
}

/// 一拍占几个全音符（倚音拍不占）
fn beat_whole(b: &GpBeat) -> f64 {
    if b.grace {
        return 0.0;
    }
    let mut v = (2.0 - 0.5f64.powi(b.dots as i32)) / b.duration.max(1) as f64;
    if let Some((n, m)) = b.tuplet {
        v *= m as f64 / n as f64;
    }
    v
}

/// 解析 `score.gpif` 文本。不是 GPIF 回 None
pub fn read_gpif(text_src: &str) -> Option<GpScore> {
    let doc = crate::xml::parse(text_src).ok()?;
    let t = &doc.tree;
    let root = doc.root;
    if t.tag(root) != "GPIF" {
        return None;
    }
    let mut s = GpScore { tempo: 120.0, ..GpScore::default() };
    if let Some(sc) = child(t, root, "Score") {
        s.title = text(t, sc, "Title");
        s.subtitle = text(t, sc, "SubTitle");
        s.artist = text(t, sc, "Artist");
        s.album = text(t, sc, "Album");
        s.words = text(t, sc, "Words");
        s.music = text(t, sc, "Music");
        s.copyright = text(t, sc, "Copyright");
        s.tab_author = text(t, sc, "Tabber");
        s.instructions = text(t, sc, "Instructions");
        let notices = text(t, sc, "Notices");
        if !notices.is_empty() {
            s.notices.push(notices);
        }
    }
    let tb = Tables {
        voices: by_id(t, root, "Voices", "Voice"),
        beats: by_id(t, root, "Beats", "Beat"),
        notes: by_id(t, root, "Notes", "Note"),
        rhythms: by_id(t, root, "Rhythms", "Rhythm"),
    };
    let bars = by_id(t, root, "Bars", "Bar");
    let infos: Vec<TrackInfo> = child(t, root, "Tracks").map(|ts| children(t, ts, "Track").into_iter().map(|tr| track_info(t, tr)).collect()).unwrap_or_default();
    // 「音轨 × 谱表」铺开
    let mut staves: Vec<(usize, GpTrack)> = vec![];
    for (ti, info) in infos.iter().enumerate() {
        for k in 0..info.staves {
            let mut g = info.track.clone();
            if info.staves > 1 {
                g.name = format!("{} ({})", g.name, k + 1);
            }
            staves.push((ti, g));
        }
    }
    // 歌词：第一条带词的音轨
    if let Some(ts) = child(t, root, "Tracks") {
        for (ti, tr) in children(t, ts, "Track").into_iter().enumerate() {
            let Some(l) = child(t, tr, "Lyrics") else { continue };
            let lines: Vec<(usize, String)> = children(t, l, "Line")
                .into_iter()
                .map(|ln| (num(t, ln, "Offset").unwrap_or(0.0).max(0.0) as usize, text(t, ln, "Text")))
                .filter(|(_, x)| !x.is_empty())
                .collect();
            if !lines.is_empty() {
                // 歌词挂在这条音轨的第一条谱表上
                let track = staves.iter().position(|(i, _)| *i == ti).unwrap_or(0);
                s.lyrics = Some(GpLyrics { track, lines });
                break;
            }
        }
    }
    let mbs: Vec<NodeId> = child(t, root, "MasterBars").map(|m| children(t, m, "MasterBar")).unwrap_or_default();
    for &mb in &mbs {
        s.bars.push(master_bar(t, mb));
        let ids = ints(&text(t, mb, "Bars"));
        for (k, (ti, g)) in staves.iter_mut().enumerate() {
            let n_strings = g.tuning.len();
            let mut bar = GpBar::default();
            if let Some(&be) = ids.get(k).and_then(|id| bars.get(id)) {
                for vid in ints(&text(t, be, "Voices")) {
                    let Some(&ve) = tb.voices.get(&vid) else {
                        bar.voices.push(vec![]);
                        continue;
                    };
                    let beats: Vec<GpBeat> = ints(&text(t, ve, "Beats"))
                        .into_iter()
                        .filter_map(|id| tb.beats.get(&id))
                        .map(|&b| beat(t, b, &tb, n_strings, &infos[*ti].diagrams))
                        .collect();
                    bar.voices.push(beats);
                }
            }
            // 空着的声部当「空拍」，导入时跳过
            for v in &mut bar.voices {
                if v.is_empty() {
                    v.push(GpBeat { empty: true, duration: 1, ..GpBeat::default() });
                }
            }
            while bar.voices.last().is_some_and(|v| v.iter().all(|b| b.empty)) && bar.voices.len() > 1 {
                bar.voices.pop();
            }
            g.bars.push(bar);
        }
    }
    // 速度自动化：`Position` 是小节里的位置（0–1）。小节开头的记在小节上；小节中间的落到第一条音轨第一声部那一刻起的拍上
    let mut mid_bar: Vec<(usize, f64, f64)> = vec![];
    if let Some(mt) = child(t, root, "MasterTrack") {
        for a in t.get_elements_by_tag_name(mt, "Automation") {
            if text(t, a, "Type") != "Tempo" {
                continue;
            }
            let Some(bpm) = text(t, a, "Value").split_whitespace().next().and_then(|v| v.parse::<f64>().ok()) else { continue };
            let bar = num(t, a, "Bar").unwrap_or(0.0).max(0.0) as usize;
            let pos = num(t, a, "Position").unwrap_or(0.0).clamp(0.0, 1.0);
            if pos > 0.0 {
                mid_bar.push((bar, pos, bpm));
            } else if bar == 0 && s.bars.first().is_none_or(|b| b.tempo.is_none()) && s.tempo == 120.0 {
                s.tempo = bpm;
            } else if let Some(b) = s.bars.get_mut(bar) {
                b.tempo = Some(bpm);
            }
        }
    }
    if let Some((_, first)) = staves.first_mut() {
        for (bar, pos, bpm) in mid_bar {
            let Some(mb) = s.bars.get(bar) else { continue };
            let bar_len = mb.num as f64 / mb.den.max(1) as f64;
            let Some(beats) = first.bars.get_mut(bar).and_then(|b| b.voices.first_mut()) else { continue };
            let mut at = 0.0;
            for b in beats.iter_mut() {
                // 位置写出时取到千分位
                if at >= (pos - 1e-3) * bar_len && !b.grace {
                    b.tempo = Some(bpm);
                    break;
                }
                at += beat_whole(b);
            }
        }
    }
    s.tracks = staves.into_iter().map(|(_, g)| g).collect();
    (!s.bars.is_empty() && !s.tracks.is_empty()).then_some(s)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 最小 GPIF：一条六弦吉他、一小节 4/4、两拍（C 和弦图 + 3 弦 2 品四分音符击弦到 4 品，再一个二分休止…）
    pub const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<GPIF>
  <Score><Title><![CDATA[Test Song]]></Title><Artist>Someone</Artist></Score>
  <MasterTrack><Automations><Automation><Type>Tempo</Type><Bar>0</Bar><Position>0</Position><Value>96 2</Value></Automation></Automations></MasterTrack>
  <Tracks>
    <Track id="0"><Name>Guitar</Name>
      <Staves><Staff><Properties>
        <Property name="Tuning"><Pitches>40 45 50 55 59 64</Pitches></Property>
        <Property name="CapoFret"><Fret>2</Fret></Property>
        <Property name="DiagramCollection"><Items><Item id="0" name="C"><Diagram stringCount="6" fretCount="5" baseFret="0"><Fret string="1" fret="3"/><Fret string="2" fret="2"/><Fret string="3" fret="0"/><Fret string="4" fret="1"/><Fret string="5" fret="0"/></Diagram></Item></Items></Property>
      </Properties></Staff></Staves>
      <Transpose><Chromatic>0</Chromatic><Octave>-1</Octave></Transpose>
    </Track>
  </Tracks>
  <MasterBars><MasterBar><Key><AccidentalCount>-1</AccidentalCount><Mode>Major</Mode></Key><Time>3/4</Time><Bars>0</Bars><Section><Letter>A</Letter><Text>Intro</Text></Section></MasterBar></MasterBars>
  <Bars><Bar id="0"><Voices>0 -1 -1 -1</Voices></Bar></Bars>
  <Voices><Voice id="0"><Beats>0 1 2</Beats></Voice></Voices>
  <Beats>
    <Beat id="0"><Rhythm ref="0"/><Notes>0</Notes><Chord>0</Chord><Dynamic>MP</Dynamic></Beat>
    <Beat id="1"><Rhythm ref="0"/><Notes>1</Notes></Beat>
    <Beat id="2"><Rhythm ref="0"/></Beat>
  </Beats>
  <Notes>
    <Note id="0"><Properties><Property name="String"><String>3</String></Property><Property name="Fret"><Fret>2</Fret></Property><Property name="HopoOrigin"><Enable/></Property></Properties></Note>
    <Note id="1"><Properties><Property name="String"><String>3</String></Property><Property name="Fret"><Fret>4</Fret></Property><Property name="HopoDestination"><Enable/></Property></Properties></Note>
  </Notes>
  <Rhythms><Rhythm id="0"><NoteValue>Quarter</NoteValue></Rhythm></Rhythms>
</GPIF>"#;

    #[test]
    fn reads_sample() {
        let s = read_gpif(SAMPLE).unwrap();
        assert_eq!(s.title, "Test Song");
        assert_eq!(s.tempo, 96.0);
        assert_eq!((s.bars[0].num, s.bars[0].den, s.bars[0].key), (3, 4, (-1, false)));
        assert_eq!(s.bars[0].marker.as_deref(), Some("Intro"));
        let tr = &s.tracks[0];
        assert_eq!(tr.tuning, vec![64, 59, 55, 50, 45, 40]);
        assert_eq!((tr.capo, tr.transpose_octave), (2, -1));
        let beats = &tr.bars[0].voices[0];
        assert_eq!(beats.len(), 3);
        // 从低音弦 0 起的 3 号弦 = 从高音弦数的 3 弦
        assert_eq!((beats[0].notes[0].string, beats[0].notes[0].fret, beats[0].notes[0].hammer), (3, 2, true));
        assert_eq!(beats[0].chord.as_ref().unwrap().frets, vec![0, 1, 0, 2, 3, -1]);
        assert_eq!(beats[0].dynamic, Some("mp"));
        assert!(beats[2].rest);
    }
}
