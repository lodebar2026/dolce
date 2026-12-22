//! 123 / 标准 ABC 的吉他谱语法（`docs/格式/123格式.md` §7.1）：声部参数、逐音弦号与技巧装饰、`%%chordframe`。
//!
//! 读：
//! - `V:` 行的 `tab=` 等参数在解析时就记到 `Part.strings`（[`voice_strings`]）；没有 `V:` 的单声部文件用头部 `%%tablature`。
//! - 单音前的装饰照常进和弦级 `notations.articulations`；和音括号里逐音写的装饰解析时记成 `Note.tab` 占位
//!   （弦号未定记 0、品位未定记 NaN）。整首读完由 [`apply`] 归拢：吉他声部把认得的名字从记号表挪进 `Note.tab`，
//!   补上击勾弦 / 滑音的终点，再跑自动指法；不是吉他声部的，弦号报诊断丢掉、技巧名放回记号表照普通装饰。
//! - 和音括号**前**写的技巧对括号里每个音都算（扫弦、P.M. 这类本来就是整个和音的）；括号前写的弦号只给第一个音。
//!
//! 写：声部参数见 [`voice_params`]；逐音装饰见 [`note_decos`]，弦号只在与自动指法读回的结果不同时写
//! （判定在 `fingering::strings_to_write`）。和音里大家都有的技巧写在括号前，其余写在括号里各音前。
//!
//! **八度**：吉他、贝斯照惯例比实际高八度记谱。`tuning=` / `highest=` 按记谱音高写（规范 §7.1），读进来减一个八度存实际音高。
//! 谱面的音也是记谱音高：声部谱号不带八度（不是 `treble-8`）时，读完给声部补 `<transpose>` 低八度，
//! 回放与指法都按实际音高走；写成 `treble-8` 的，123 的唱名补音高时本就按谱号降了八度，不再补。
//! 123 / ABC 不写 `<transpose>`，所以写出端不用管它，读回又按同一规则补上。

use crate::base::{js, Msg, SourceSpan};
use crate::doc::*;
use crate::edit::midi_of_pitch;
use crate::fingering::{assign_song, standard_tuning, DEFAULT_FRETS};
use crate::jianpu::harmony_text;
use std::collections::HashMap;

/// 认得的乐器名（`tab=`），各自的缺省调弦在 `fingering::standard_tuning`
pub const INSTRUMENTS: [&str; 6] = ["guitar", "bass", "bass5", "ukulele", "mandolin", "violin"];

/// 记谱比实际高几个八度（吉他、贝斯按惯例高八度记谱）
fn written_octaves(instrument: &str) -> f64 {
    if matches!(instrument, "guitar" | "bass" | "bass5") {
        1.0
    } else {
        0.0
    }
}

/// 声部行 / 指令的参数：`k=v` 或 `k="带 空格"`，空白分开；不是 `k=` 形的词回 (词, "")
fn params(value: &str) -> Vec<(String, String)> {
    let cs: Vec<char> = value.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < cs.len() {
        if js::is_space(cs[i]) {
            i += 1;
            continue;
        }
        let ks = i;
        while i < cs.len() && !js::is_space(cs[i]) && cs[i] != '=' {
            i += 1;
        }
        let key: String = cs[ks..i].iter().collect();
        if i < cs.len() && cs[i] == '=' {
            i += 1;
            let v: String = if i < cs.len() && cs[i] == '"' {
                let vs = i + 1;
                let ve = (vs..cs.len()).find(|&k| cs[k] == '"').unwrap_or(cs.len());
                i = (ve + 1).min(cs.len());
                cs[vs..ve].iter().collect()
            } else {
                let vs = i;
                while i < cs.len() && !js::is_space(cs[i]) {
                    i += 1;
                }
                cs[vs..i].iter().collect()
            };
            out.push((key, v));
        } else {
            out.push((key, String::new()));
        }
    }
    out
}

/// ABC 音名（`^F,` `e'` `_B`）→ 记谱音高
fn abc_pitch(s: &str) -> Option<Pitch> {
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut alter = 0.0;
    while i < cs.len() && matches!(cs[i], '^' | '_' | '=') {
        alter += match cs[i] {
            '^' => 1.0,
            '_' => -1.0,
            _ => 0.0,
        };
        i += 1;
    }
    let c = *cs.get(i)?;
    let step = Step::known(&c.to_ascii_uppercase().to_string())?;
    let mut octave = if c.is_ascii_lowercase() { 5.0 } else { 4.0 };
    for &m in &cs[i + 1..] {
        match m {
            '\'' => octave += 1.0,
            ',' => octave -= 1.0,
            _ => return None,
        }
    }
    Some(Pitch { step, alter, octave })
}

/// 记谱音高 → ABC 音名
fn abc_name(p: &Pitch) -> String {
    let mut s = String::new();
    let a = p.alter.round();
    if a > 0.0 {
        s.push_str(&"^".repeat(a as usize));
    } else if a < 0.0 {
        s.push_str(&"_".repeat((-a) as usize));
    }
    let step = p.step.as_str();
    if p.octave >= 5.0 {
        s.push_str(&step.to_lowercase());
        s.push_str(&"'".repeat((p.octave - 5.0) as usize));
    } else {
        s.push_str(step);
        s.push_str(&",".repeat((4.0 - p.octave).max(0.0) as usize));
    }
    s
}

fn shift_octave(p: &Pitch, by: f64) -> Pitch {
    Pitch { octave: p.octave + by, ..p.clone() }
}

/// `tab=` 等参数 → 弦乐器；`instrument` 是 `tab=`（`%%tablature` 的第一个词）
fn strings_from(instrument: &str, ps: &[(String, String)]) -> Option<StringedInstrument> {
    let mut inst = StringedInstrument {
        tuning: standard_tuning(instrument)?,
        capo: None,
        frets: None,
        display: TabDisplay::Both,
        instrument: Some(instrument.to_string()),
        label: None,
        tab_rhythm: None,
        hide_tab_clef: None,
    };
    let down = written_octaves(instrument);
    let mut highest: Option<Pitch> = None;
    for (k, v) in ps {
        match k.as_str() {
            "tuning" => {
                let low_first: Option<Vec<Pitch>> = v.split_whitespace().map(abc_pitch).collect();
                if let Some(t) = low_first.filter(|t| !t.is_empty()) {
                    inst.tuning = t.iter().rev().map(|p| shift_octave(p, -down)).collect();
                }
            }
            "capo" => inst.capo = Some(js::number(v)).filter(|c| c.is_finite() && *c > 0.0),
            "label" => inst.label = Some(v.clone()).filter(|l| !l.is_empty()),
            "highest" => highest = abc_pitch(v).map(|p| shift_octave(&p, -down)),
            "tabsym" => inst.hide_tab_clef = (v == "no").then_some(true),
            "tabrhythm" => inst.tab_rhythm = (v == "yes").then_some(true),
            "clef" if v == "tab" => inst.display = TabDisplay::Tab,
            _ => {}
        }
    }
    if let (Some(h), Some(top)) = (highest, inst.tuning.first()) {
        let f = midi_of_pitch(&h) - midi_of_pitch(top);
        if f > 0.0 {
            inst.frets = Some(f);
        }
    }
    Some(inst)
}

/// `V:` 行的吉他谱参数（没有 `tab=` 或乐器名认不得回 None）
pub fn voice_strings(value: &str) -> Option<StringedInstrument> {
    let ps = params(value);
    let name = ps.iter().find(|(k, _)| k == "tab")?.1.clone();
    strings_from(&name, &ps)
}

/// 头部 `%%tablature guitar tuning=… capo=…`
fn tablature_strings(value: &str) -> Option<StringedInstrument> {
    let ps = params(value);
    let (name, _) = ps.first().filter(|(_, v)| v.is_empty())?;
    strings_from(name, &ps[1..])
}

/// 写出时的乐器名：记着的照写，没记的（MusicXML、GP 来源）按调弦认：与哪种乐器的缺省调弦一样就是哪种，
/// 都不一样的按弦数与最低弦猜（四弦里最低弦低于 E2 的是贝斯）
fn instrument_of(inst: &StringedInstrument) -> String {
    if let Some(n) = inst.instrument.as_deref().filter(|n| INSTRUMENTS.contains(n)) {
        return n.to_string();
    }
    if let Some(n) = INSTRUMENTS.iter().find(|n| standard_tuning(n).as_ref() == Some(&inst.tuning)) {
        return n.to_string();
    }
    let lowest = inst.tuning.iter().map(midi_of_pitch).fold(f64::INFINITY, f64::min);
    match inst.tuning.len() {
        5 => "bass5",
        4 if lowest < 40.0 => "bass",
        4 => "mandolin",
        _ => "guitar",
    }
    .to_string()
}

/// 声部的吉他谱参数（写在声部首次出现的 `V:` 上），与缺省相同的不写
pub fn voice_params(inst: &StringedInstrument) -> Vec<String> {
    let name = instrument_of(inst);
    let up = written_octaves(&name);
    let mut out = vec![format!("tab={name}")];
    if standard_tuning(&name).as_ref() != Some(&inst.tuning) {
        let t: Vec<String> = inst.tuning.iter().rev().map(|p| abc_name(&shift_octave(p, up))).collect();
        out.push(format!("tuning=\"{}\"", t.join(" ")));
    }
    if let Some(c) = inst.capo.filter(|c| *c > 0.0) {
        out.push(format!("capo={}", js::num_to_string(c)));
    }
    if let Some(l) = inst.label.as_deref().filter(|l| !l.is_empty()) {
        out.push(format!("label=\"{}\"", l.replace('"', "'")));
    }
    if let (Some(f), Some(top)) = (inst.frets.filter(|f| *f != DEFAULT_FRETS), inst.tuning.first()) {
        let mut h = top.clone();
        let midi = midi_of_pitch(top) + f;
        // 按半音数折回音名：取升号拼法
        const NAMES: [(Step, f64); 12] = [
            (Step::C, 0.0),
            (Step::C, 1.0),
            (Step::D, 0.0),
            (Step::D, 1.0),
            (Step::E, 0.0),
            (Step::F, 0.0),
            (Step::F, 1.0),
            (Step::G, 0.0),
            (Step::G, 1.0),
            (Step::A, 0.0),
            (Step::A, 1.0),
            (Step::B, 0.0),
        ];
        let (step, alter) = NAMES[(midi.rem_euclid(12.0)) as usize].clone();
        h.step = step;
        h.alter = alter;
        h.octave = (midi / 12.0).floor() - 1.0;
        out.push(format!("highest={}", abc_name(&shift_octave(&h, up))));
    }
    if inst.hide_tab_clef == Some(true) {
        out.push("tabsym=no".into());
    }
    if inst.tab_rhythm == Some(true) {
        out.push("tabrhythm=yes".into());
    }
    if inst.display == TabDisplay::Tab {
        out.push("clef=tab".into());
    }
    out
}

// ───────────────────────── 技巧装饰 ─────────────────────────

/// 一个吉他谱装饰读成什么
enum Deco {
    String(f64),
    Tech(Technique),
    /// `!release!`：并进同一音上的推弦，没有就单记一个「放」
    Release,
}

/// 照原样当技巧名的装饰（与 `TechKind` 同名）
const PLAIN: [TechKind; 14] = [
    TechKind::Tap,
    TechKind::Harmonic,
    TechKind::ArtificialHarmonic,
    TechKind::PalmMute,
    TechKind::LetRing,
    TechKind::Vibrato,
    TechKind::WideVibrato,
    TechKind::Ghost,
    TechKind::Slap,
    TechKind::Pop,
    TechKind::TremoloPicking,
    TechKind::Whammy,
    TechKind::StrokeUp,
    TechKind::StrokeDown,
];

/// 推弦幅度：`full` = 一个全音，`1/2`、`3/2`、`2`… 按全音计 → 半音数
fn bend_semis(v: &str) -> Option<f64> {
    if v == "full" {
        return Some(2.0);
    }
    let w = match v.split_once('/') {
        Some((a, b)) => js::number(a) / js::number(b),
        None => js::number(v),
    };
    (w.is_finite() && w > 0.0).then_some(w * 2.0)
}

/// 半音数 → 推弦幅度写法（[`bend_semis`] 的反向）
fn bend_text(semis: f64) -> String {
    if semis == 2.0 {
        "full".into()
    } else if semis % 2.0 == 0.0 {
        js::num_to_string(semis / 2.0)
    } else if semis.fract() == 0.0 {
        format!("{}/2", js::num_to_string(semis))
    } else if (semis * 2.0).fract() == 0.0 {
        format!("{}/4", js::num_to_string(semis * 2.0))
    } else {
        js::num_to_string(semis / 2.0)
    }
}

fn spanned(kind: TechKind, slide: Option<SlideKind>) -> Technique {
    Technique { span: Some(SpanType::Start), slide, ..Technique::of(kind) }
}

fn slid(kind: SlideKind) -> Technique {
    Technique { slide: Some(kind), ..Technique::of(TechKind::Slide) }
}

fn deco_of(name: &str) -> Option<Deco> {
    if let Some(n) = name.strip_prefix("string=") {
        let n = js::number(n);
        return (n.is_finite() && n >= 1.0 && n.fract() == 0.0).then_some(Deco::String(n));
    }
    if let Some(v) = name.strip_prefix("bend=") {
        return bend_semis(v).map(|s| Deco::Tech(Technique { value: Some(s), ..Technique::of(TechKind::Bend) }));
    }
    if let Some(v) = name.strip_prefix("prebend=") {
        return bend_semis(v).map(|s| Deco::Tech(Technique { value: Some(s), pre: Some(true), ..Technique::of(TechKind::Bend) }));
    }
    Some(Deco::Tech(match name {
        "hammer-on" => spanned(TechKind::HammerOn, None),
        "pull-off" => spanned(TechKind::PullOff, None),
        "slide-to" => spanned(TechKind::Slide, Some(SlideKind::Shift)),
        "slide" => slid(SlideKind::InFromBelow),
        "slide-in-above" => slid(SlideKind::InFromAbove),
        "slide-out-down" => slid(SlideKind::OutDown),
        "slide-out-up" => slid(SlideKind::OutUp),
        "bend" => Technique::of(TechKind::Bend),
        "release" => return Some(Deco::Release),
        _ => Technique::of(PLAIN.iter().find(|k| k.as_str() == name)?.clone()),
    }))
}

/// 一个技巧的装饰名（不带 `!`）。跨音技巧的终点不写（读回时由起点补）；指法类、闷音另有写法，不在这里
fn tech_names(t: &Technique) -> Vec<String> {
    if t.span == Some(SpanType::Stop) {
        return vec![];
    }
    match t.kind {
        TechKind::HammerOn | TechKind::PullOff => vec![t.kind.as_str().into()],
        TechKind::Slide => vec![match t.slide {
            Some(SlideKind::InFromBelow) => "slide",
            Some(SlideKind::InFromAbove) => "slide-in-above",
            Some(SlideKind::OutDown) => "slide-out-down",
            Some(SlideKind::OutUp) => "slide-out-up",
            _ => "slide-to",
        }
        .into()],
        TechKind::Bend => {
            let mut v = vec![];
            match (t.value, t.pre == Some(true)) {
                (Some(s), true) => v.push(format!("prebend={}", bend_text(s))),
                (None, true) => v.push("prebend=full".into()),
                (Some(s), false) => v.push(format!("bend={}", bend_text(s))),
                (None, false) if t.release != Some(true) => v.push("bend".into()),
                _ => {}
            }
            if t.release == Some(true) {
                v.push("release".into());
            }
            v
        }
        TechKind::Dead | TechKind::Fingering | TechKind::Pluck => vec![],
        _ => vec![t.kind.as_str().into()],
    }
}

/// 一个音的技巧装饰名（不含弦号）。闷音的符头没画成 x 时写 `head-x`（读回时 x 符头即闷音）
pub fn note_decos(n: &Note) -> Vec<String> {
    let Some(t) = &n.tab else { return vec![] };
    let mut out: Vec<String> = t.techniques.iter().flatten().flat_map(tech_names).collect();
    if t.techniques.iter().flatten().any(|x| x.kind == TechKind::Dead) && n.notehead.as_deref() != Some("x") {
        out.push("head-x".into());
    }
    out
}

/// 加一个技巧到音上（没有弦品占位就建一个）
fn push_tech(n: &mut Note, d: &Deco) {
    let tab = n.tab.get_or_insert(TabNote { string: 0.0, fret: f64::NAN, explicit: None, techniques: None });
    match d {
        Deco::String(s) => {
            tab.string = *s;
            tab.fret = f64::NAN;
            tab.explicit = Some(true);
        }
        Deco::Tech(t) => tab.techniques.get_or_insert_with(Vec::new).push(t.clone()),
        Deco::Release => {
            let ts = tab.techniques.get_or_insert_with(Vec::new);
            match ts.iter_mut().find(|x| x.kind == TechKind::Bend) {
                Some(b) => b.release = Some(true),
                None => ts.push(Technique { release: Some(true), ..Technique::of(TechKind::Bend) }),
            }
        }
    }
}

/// 解析时：和音括号里一个音前的装饰。吉他谱认得的进 `Note.tab` 占位，其余回给调用方当和弦级装饰
pub fn note_level_decos(n: &mut Note, decos: &[String]) -> Vec<String> {
    let mut rest = vec![];
    for d in decos {
        match deco_of(d) {
            Some(x) => push_tech(n, &x),
            None => rest.push(d.clone()),
        }
    }
    rest
}

// ───────────────────────── 和弦指法图 ─────────────────────────

/// 图上至少画几格
const FRAME_MIN_FRETS: f64 = 4.0;

/// `%%chordframe 名 各弦品位（低音弦起） [first=n] [barre=n]` → (名, 图)
fn parse_frame(value: &str) -> Option<(String, ChordFrame)> {
    let ps = params(value);
    let (name, _) = ps.first().filter(|(_, v)| v.is_empty())?;
    let mut frets: Vec<Option<f64>> = vec![];
    let mut first: Option<f64> = None;
    let mut barre: Option<f64> = None;
    for (k, v) in &ps[1..] {
        match (k.as_str(), v.is_empty()) {
            ("x" | "X", true) => frets.push(None),
            (f, true) => {
                let n = js::number(f);
                if !(n.is_finite() && n >= 0.0 && n.fract() == 0.0) {
                    return None;
                }
                frets.push(Some(n));
            }
            ("first", false) => first = Some(js::number(v)).filter(|n| n.is_finite() && *n >= 1.0),
            ("barre", false) => barre = Some(js::number(v)).filter(|n| n.is_finite() && *n >= 1.0),
            _ => return None,
        }
    }
    if frets.len() < 2 {
        return None;
    }
    let strings = frets.len() as f64;
    // 低音弦起 → 弦号（1 = 高音弦）
    let mut notes: Vec<FrameNote> = frets
        .iter()
        .enumerate()
        .filter_map(|(i, f)| f.map(|f| FrameNote { string: strings - i as f64, fret: f, fingering: None, barre: None }))
        .collect();
    if let Some(b) = barre {
        let on: Vec<f64> = notes.iter().filter(|n| n.fret == b).map(|n| n.string).collect();
        if on.len() >= 2 {
            let (lo, hi) = (on.iter().cloned().fold(f64::INFINITY, f64::min), on.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
            for n in notes.iter_mut().filter(|n| n.fret == b) {
                if n.string == hi {
                    n.barre = Some(SpanType::Start);
                } else if n.string == lo {
                    n.barre = Some(SpanType::Stop);
                }
            }
        }
    }
    let top = notes.iter().map(|n| n.fret).fold(0.0, f64::max);
    let low = notes.iter().map(|n| n.fret).filter(|f| *f > 0.0).fold(f64::INFINITY, f64::min);
    let first = first.or_else(|| (top > FRAME_MIN_FRETS).then_some(low)).filter(|f| *f > 1.0);
    let span = top - first.unwrap_or(1.0) + 1.0;
    Some((name.clone(), ChordFrame { strings, frets: span.max(FRAME_MIN_FRETS), first_fret: first, notes }))
}

/// 和弦指法图 → `%%chordframe` 的值
pub fn frame_line(name: &str, f: &ChordFrame) -> String {
    let mut s = name.to_string();
    for i in 0..f.strings.max(0.0) as usize {
        let string = f.strings - i as f64;
        match f.notes.iter().find(|n| n.string == string) {
            Some(n) => s.push_str(&format!(" {}", js::num_to_string(n.fret))),
            None => s.push_str(" x"),
        }
    }
    let top = f.notes.iter().map(|n| n.fret).fold(0.0, f64::max);
    let low = f.notes.iter().map(|n| n.fret).filter(|f| *f > 0.0).fold(f64::INFINITY, f64::min);
    let auto = (top > FRAME_MIN_FRETS).then_some(low).filter(|f| *f > 1.0);
    if let Some(ff) = f.first_fret.filter(|ff| *ff > 1.0 && Some(*ff) != auto) {
        s.push_str(&format!(" first={}", js::num_to_string(ff)));
    }
    if let Some(b) = f.notes.iter().find(|n| n.barre == Some(SpanType::Start)) {
        s.push_str(&format!(" barre={}", js::num_to_string(b.fret)));
    }
    s
}

/// 曲中各和弦名第一次出现时带的指法图（名 → 图），写 `%%chordframe` 用
pub fn song_frames(song: &Song) -> Vec<(String, ChordFrame)> {
    let mut out: Vec<(String, ChordFrame)> = vec![];
    for p in &song.parts {
        for m in &p.measures {
            for el in &m.elements {
                let Some(h) = el.harmony() else { continue };
                let Some(f) = &h.frame else { continue };
                let name = harmony_text(h);
                if !name.is_empty() && !out.iter().any(|(n, _)| *n == name) {
                    out.push((name, f.clone()));
                }
            }
        }
    }
    out
}

// ───────────────────────── 读完整首后归拢 ─────────────────────────

/// 一条诊断：（代码，文案，位置）
pub type Diag = (&'static str, Msg, SourceSpan);

fn take_raw(song: &mut Song, key: &str) -> Vec<String> {
    let Some(raw) = song.style.as_mut().and_then(|s| s.raw.as_mut()) else { return vec![] };
    let mut out = vec![];
    raw.retain(|r| {
        if r.key == key {
            out.push(r.value.clone());
            false
        } else {
            true
        }
    });
    if raw.is_empty() {
        song.style.as_mut().unwrap().raw = None;
    }
    out
}

fn first_clef_octave(part: &Part) -> f64 {
    crate::jianpu::written_octave_of(part)
}

/// 整首读完后：头部指令落到声部、装饰归进弦品、补跨音技巧终点、自动指法、挂和弦指法图。见模块头
pub fn apply(song: &mut Song) -> Vec<Diag> {
    let mut diags: Vec<Diag> = vec![];
    if let Some(v) = take_raw(song, "tablature").pop() {
        if let [p] = song.parts.as_mut_slice() {
            if p.strings.is_none() {
                p.strings = tablature_strings(&v);
            }
        }
    }
    let mut frames: HashMap<String, ChordFrame> = HashMap::new();
    for v in take_raw(song, "chordframe") {
        match parse_frame(&v) {
            Some((name, f)) => {
                frames.insert(name, f);
            }
            None => diags.push(("bad-chordframe", Msg::new("diag.guitar.badFrame").arg("v", v.as_str()), ZERO)),
        }
    }
    let mut any_guitar = false;
    for part in &mut song.parts {
        let Some(inst) = part.strings.clone() else {
            revert_part(part, &mut diags);
            continue;
        };
        any_guitar = true;
        let down = written_octaves(&instrument_of(&inst));
        if down > 0.0 && first_clef_octave(part) == 0.0 {
            if let Some(m) = part.measures.first_mut() {
                let a = m.attrs.get_or_insert_with(MeasureAttrs::default);
                if a.transpose.is_none() {
                    a.transpose = Some(Transpose { diatonic: None, chromatic: 0.0, octave_change: Some(-down) });
                }
            }
        }
        collect_part(part);
        close_spans(part);
    }
    if any_guitar {
        let sources: HashMap<ElementId, SourceSpan> = song
            .parts
            .iter()
            .flat_map(|p| p.measures.iter().flat_map(|m| m.elements.iter()))
            .filter_map(|el| el.as_chord().and_then(|c| c.source.map(|s| (c.id, s))))
            .collect();
        for (id, i) in assign_song(song) {
            let src = sources.get(&id).copied().unwrap_or(ZERO);
            diags.push(("string-unreachable", Msg::new("diag.guitar.stringUnreachable").arg("n", (i + 1).to_string().as_str()), src));
        }
        for p in &mut song.parts {
            for m in &mut p.measures {
                for el in &mut m.elements {
                    let Element::Chord(c) = el else { continue };
                    for n in &mut c.notes {
                        if n.tab.as_ref().is_some_and(|t| t.string < 1.0 || !t.fret.is_finite()) {
                            n.tab = None;
                        }
                    }
                }
            }
        }
    }
    if !frames.is_empty() {
        for p in &mut song.parts {
            for m in &mut p.measures {
                for el in &mut m.elements {
                    let h = match el {
                        Element::Chord(c) => c.harmony.as_mut(),
                        Element::Space(s) => s.harmony.as_mut(),
                    };
                    if let Some(h) = h {
                        if let Some(f) = frames.get(&harmony_text(h)) {
                            h.frame = Some(f.clone());
                        }
                    }
                }
            }
        }
    }
    diags
}

const ZERO: SourceSpan = crate::helpers::ZERO_SPAN;

/// 吉他声部：和弦级记号表里认得的名字挪进各音的弦品，x 符头记闷音
fn collect_part(part: &mut Part) {
    for m in &mut part.measures {
        for el in &mut m.elements {
            let Element::Chord(c) = el else { continue };
            if c.rest.is_some() || c.notes.is_empty() {
                continue;
            }
            let mut taken: Vec<Deco> = vec![];
            if let Some(arts) = c.notations.as_mut().and_then(|n| n.articulations.as_mut()) {
                // `!head-x!` 是换符头的装饰，还没落到音上：落下去，下面按 x 符头记闷音
                let n = arts.len();
                arts.retain(|a| crate::deconames::notehead_of(a).as_deref() != Some("x"));
                if arts.len() < n {
                    c.notes.iter_mut().for_each(|n| n.notehead = Some("x".into()));
                }
                arts.retain(|a| match deco_of(a) {
                    Some(d) => {
                        taken.push(d);
                        false
                    }
                    None => true,
                });
            }
            if let Some(nt) = &mut c.notations {
                if nt.articulations.as_ref().is_some_and(|a| a.is_empty()) {
                    nt.articulations = None;
                }
                if *nt == Notations::default() {
                    c.notations = None;
                }
            }
            for d in &taken {
                match d {
                    Deco::String(_) => push_tech(&mut c.notes[0], d),
                    _ => {
                        for n in &mut c.notes {
                            push_tech(n, d);
                        }
                    }
                }
            }
            for n in &mut c.notes {
                if n.notehead.as_deref() == Some("x") {
                    let has = n.tab.as_ref().and_then(|t| t.techniques.as_ref()).is_some_and(|ts| ts.iter().any(|x| x.kind == TechKind::Dead));
                    if !has {
                        push_tech(n, &Deco::Tech(Technique::of(TechKind::Dead)));
                    }
                }
            }
        }
    }
}

/// 击勾弦、滑到下一音：起点之后同声部下一个和弦上同位置的音（位置超出取最后一个）补终点
fn close_spans(part: &mut Part) {
    let mut open: HashMap<js::NumKey, Vec<(usize, Technique)>> = HashMap::new();
    for m in &mut part.measures {
        for el in &mut m.elements {
            let Element::Chord(c) = el else { continue };
            if c.rest.is_some() || c.notes.is_empty() {
                continue;
            }
            let key = js::NumKey::new(c.voice);
            if let Some(pend) = open.remove(&key) {
                let last = c.notes.len() - 1;
                for (i, t) in pend {
                    let stop = Technique { span: Some(SpanType::Stop), ..t };
                    push_tech(&mut c.notes[i.min(last)], &Deco::Tech(stop));
                }
            }
            let starts: Vec<(usize, Technique)> = c
                .notes
                .iter()
                .enumerate()
                .flat_map(|(i, n)| {
                    n.tab
                        .iter()
                        .flat_map(|t| t.techniques.iter().flatten())
                        .filter(|x| x.span == Some(SpanType::Start) && matches!(x.kind, TechKind::HammerOn | TechKind::PullOff | TechKind::Slide))
                        .map(move |x| (i, Technique { span: None, ..x.clone() }))
                })
                .collect();
            if !starts.is_empty() {
                open.insert(key, starts);
            }
        }
    }
}

/// 不是吉他声部：解析时记下的逐音弦品占位撤掉，技巧名放回和弦级记号表，弦号报诊断
fn revert_part(part: &mut Part, diags: &mut Vec<Diag>) {
    for m in &mut part.measures {
        for el in &mut m.elements {
            let Element::Chord(c) = el else { continue };
            let mut back: Vec<String> = vec![];
            let mut had_string = false;
            for n in &mut c.notes {
                let Some(t) = n.tab.take() else { continue };
                had_string |= t.explicit == Some(true);
                for x in t.techniques.iter().flatten() {
                    for name in tech_names(x) {
                        if !back.contains(&name) {
                            back.push(name);
                        }
                    }
                }
            }
            let string_arts = c.notations.as_ref().and_then(|n| n.articulations.as_ref()).is_some_and(|a| a.iter().any(|a| a.starts_with("string=")));
            if had_string || string_arts {
                diags.push(("string-not-guitar", Msg::new("diag.guitar.notGuitar"), c.source.unwrap_or(ZERO)));
            }
            if !(had_string || string_arts || !back.is_empty()) {
                continue;
            }
            if let Some(arts) = c.notations.as_mut().and_then(|n| n.articulations.as_mut()) {
                arts.retain(|a| !a.starts_with("string="));
            }
            if !back.is_empty() {
                c.notations.get_or_insert_with(Notations::default).articulations.get_or_insert_with(Vec::new).extend(back);
            }
            if let Some(nt) = &mut c.notations {
                if nt.articulations.as_ref().is_some_and(|a| a.is_empty()) {
                    nt.articulations = None;
                }
                if *nt == Notations::default() {
                    c.notations = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_params_roundtrip() {
        let inst = voice_strings("tab=guitar tuning=\"D, A, D G B e\" capo=2 label=\"Guitar (%T)\" highest=a' tabsym=no").unwrap();
        assert_eq!(inst.tuning.len(), 6);
        assert_eq!(midi_of_pitch(inst.tuning.last().unwrap()), 38.0); // 实际 D2
        assert_eq!(inst.capo, Some(2.0));
        assert_eq!(inst.frets, Some(17.0)); // a' 记谱 A6 = 实际 A5（81），第一弦 E4（64）
        let back = voice_params(&inst).join(" ");
        assert_eq!(back, "tab=guitar tuning=\"D, A, D G B e\" capo=2 label=\"Guitar (%T)\" highest=a' tabsym=no");
        let std = voice_strings("tab=guitar clef=tab").unwrap();
        assert_eq!(voice_params(&std), vec!["tab=guitar", "clef=tab"]);
    }

    #[test]
    fn bend_amounts() {
        for (t, s) in [("full", 2.0), ("1/2", 1.0), ("3/2", 3.0), ("2", 4.0), ("1/4", 0.5)] {
            assert_eq!(bend_semis(t), Some(s));
            assert_eq!(bend_text(s), t);
        }
    }

    #[test]
    fn frame_roundtrip() {
        for line in ["G 3 2 0 0 0 3", "Bm x 2 4 4 3 2 barre=2", "A7 x 0 2 0 2 0", "Cm x 3 5 5 4 3 first=2 barre=3"] {
            let (name, f) = parse_frame(line).unwrap();
            assert_eq!(frame_line(&name, &f), line);
        }
        let (_, f) = parse_frame("C x 3 5 5 5 3 barre=3").unwrap();
        assert_eq!(f.first_fret, Some(3.0));
    }

    fn tabs(doc: &ScoreDoc) -> Vec<Vec<(f64, f64, Vec<String>)>> {
        doc.songs[0].parts[0]
            .measures
            .iter()
            .flat_map(|m| m.elements.iter())
            .filter_map(|el| el.as_chord())
            .filter(|c| c.rest.is_none())
            .map(|c| {
                c.notes
                    .iter()
                    .filter_map(|n| n.tab.as_ref())
                    .map(|t| (t.string, t.fret, t.techniques.iter().flatten().map(|x| format!("{}{:?}", x.kind.as_str(), x.span)).collect()))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn j123_roundtrip() {
        let src = "X:1\nT:t\nK:C\nM:4/4\nV:1 tab=guitar capo=2\n%%chordframe G 3 2 0 0 0 3\n\
G !string=5!5 !hammer-on!6 7 [!string=6!1!string=4!3] | !bend=full!!release!1' !slide-to!2' 3' !stroke-down![135] |";
        let doc = crate::formats::abc::parse::parse_123(src);
        assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
        let part = &doc.songs[0].parts[0];
        assert_eq!(part.strings.as_ref().unwrap().capo, Some(2.0));
        let t = tabs(&doc);
        // 5（G4 记谱 → 实际 G3）指定第 5 弦：A2 弦上 G3 = 10 品，减变调夹 2 品 → 8
        assert_eq!((t[0][0].0, t[0][0].1), (5.0, 8.0));
        assert!(t[1][0].2.contains(&"hammer-onSome(Start)".to_string()));
        assert!(t[2][0].2.contains(&"hammer-onSome(Stop)".to_string()));
        assert_eq!(t[3].iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(), vec![(6.0, 6.0), (4.0, 0.0)]);
        assert!(t[7].iter().all(|x| x.2.contains(&"stroke-downNone".to_string())));
        let h = doc.songs[0].parts[0].measures[0].elements.iter().find_map(|e| e.harmony()).unwrap();
        assert!(h.frame.is_some());
        let out = crate::formats::abc::emit::emit_123(&doc);
        assert!(out.contains("V:1 tab=guitar capo=2"), "{out}");
        assert!(out.contains("%%chordframe G 3 2 0 0 0 3"), "{out}");
        assert!(out.contains("!string=5!5"), "{out}");
        // 第二个音自动就落在第 4 弦，不写
        assert!(out.contains("[!string=6!13]"), "{out}");
        assert!(out.contains("!stroke-down![135]"), "{out}");
        assert!(out.contains("!bend=full!!release!1'"), "{out}");
        let back = crate::formats::abc::parse::parse_123(&out);
        assert_eq!(tabs(&back), t);
        assert_eq!(crate::formats::abc::emit::emit_123(&back), out);
    }

    /// 倚音也带弦号：写在倚音括号里的音前，读回同一根弦（不写时读回按前一音的把位挑弦，会挑到别的弦）
    #[test]
    fn grace_string_roundtrip() {
        let src = "X:1\nK:1=E\nM:4/4\nV:1 clef=treble-8 tab=guitar\n!string=1!5'_ {!string=1!3'__} 4' 3' 2' 0_ |";
        let doc = crate::formats::abc::parse::parse_123(src);
        let t = tabs(&doc);
        assert_eq!((t[1][0].0, t[1][0].1), (1.0, 4.0));
        let out = crate::formats::abc::emit::emit_123(&doc);
        assert!(out.contains("{!string=1!3'__}"), "{out}");
        assert_eq!(tabs(&crate::formats::abc::parse::parse_123(&out)), t);
    }

    #[test]
    fn abc_roundtrip_and_non_guitar() {
        let src = "X:1\nT:t\nM:4/4\nL:1/4\nK:G\nV:1 tab=guitar tuning=\"D, A, D G B e\" clef=tab\nD, !ghost!F !slide!G [!string=3!B!string=2!d] |";
        let doc = crate::formats::abc::parse::parse_abc(src);
        assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
        let t = tabs(&doc);
        // D,（记谱 D3 → 实际 D2）落在调成 D 的第 6 弦空弦
        assert_eq!((t[0][0].0, t[0][0].1), (6.0, 0.0));
        // F 在 G 调是升 F
        assert!(t[1][0].2.contains(&"ghostNone".to_string()));
        assert!(t[2][0].2.contains(&"slideNone".to_string()));
        let out = crate::formats::abc::emit::emit_abc(&doc);
        assert!(out.contains("tab=guitar tuning=\"D, A, D G B e\" clef=tab"), "{out}");
        let back = crate::formats::abc::parse::parse_abc(&out);
        assert_eq!(tabs(&back), t);

        let plain = crate::formats::abc::parse::parse_123("X:1\nK:C\n[!string=2!1!tap!3] 5 |");
        assert_eq!(plain.diagnostics.iter().filter(|d| d.code == "string-not-guitar").count(), 1);
        let c = plain.songs[0].parts[0].measures[0].elements[0].as_chord().unwrap();
        assert!(c.notes.iter().all(|n| n.tab.is_none()));
        assert_eq!(c.notations.as_ref().and_then(|n| n.articulations.clone()), Some(vec!["tap".to_string()]));
    }
}
