//! MusicXML 里弦乐器（吉他谱）那几样的**读入**：`<staff-details>` 的调弦与变调夹、音上 `<technical>` 的弦品与技巧、
//! `<slide>`、和弦名上的 `<frame>`。写出在 `toxml.rs`（同一套名字，见 [`TECH_ELEMENTS`]）。
//!
//! 口径：
//! - 弦号、调弦都照 MusicXML：`<string>` 从高音弦数起；`<staff-tuning line>` 从**最低那根线**（最粗的弦）数起，
//!   读进 `StringedInstrument.tuning` 时翻成从高音弦排起。
//! - 有 `<technical><string>` 的音才进 `Note.tab`（只有品没有弦的按缺省调弦推不出是哪根弦，照旧当普通技巧名）。
//! - `<technical>` 里认领的子元素不再进和弦级的 `Notations.technical`（那张表只剩弓法等与弦乐器无关的名字），
//!   否则写出时会写两遍。认领表是 [`claims_technical`]。
//! - MusicXML 没有专门元素的技巧（闷音、揉弦、let ring…）写成 `<other-technical>名字</other-technical>`，读回按名字认；
//!   外部软件写的 `<other-technical>` 文字不是我们的名字时照旧当普通技巧名。

use crate::base::js;
use crate::doc::*;
use crate::xml::{NodeId, Tree};
use crate::xmlsurface::{attr_num, child, child_num as num, child_text, children};

/// `<technical>` 里映射到 `TechKind` 的元素名（`string` / `fret` 另记在 `TabNote` 上）
pub const TECH_ELEMENTS: &[(&str, TechKind)] = &[
    ("hammer-on", TechKind::HammerOn),
    ("pull-off", TechKind::PullOff),
    ("bend", TechKind::Bend),
    ("tap", TechKind::Tap),
    ("harmonic", TechKind::Harmonic),
    ("fingering", TechKind::Fingering),
    ("pluck", TechKind::Pluck),
];

fn attr<'a>(t: &'a Tree, el: NodeId, name: &str) -> Option<&'a str> {
    t.get_attribute(el, name)
}

/// 这个 `<technical>` 子元素由 `Note.tab` 认领（`has_string`：这个音带 `<string>`）
pub fn claims_technical(t: &Tree, el: NodeId, has_string: bool) -> bool {
    match t.tag(el) {
        "string" | "fret" => true,
        "other-technical" => {
            let tx = t.text_content(el);
            let tx = js::trim(&tx);
            has_string && (TechKind::known(tx).is_some() || tx == "slide" || tx.starts_with("slide "))
        }
        tag => has_string && TECH_ELEMENTS.iter().any(|(n, _)| *n == tag),
    }
}

/// 音上带不带 `<technical><string>`
pub fn has_string(t: &Tree, note_el: NodeId) -> bool {
    children(t, note_el, "notations").into_iter().any(|n| child(t, n, "technical").is_some_and(|tech| child(t, tech, "string").is_some()))
}

fn span_of(t: &Tree, el: NodeId) -> Option<SpanType> {
    attr(t, el, "type").and_then(SpanType::known)
}

fn text_of(t: &Tree, el: NodeId) -> Option<String> {
    let s = t.text_content(el);
    let s = js::trim(&s);
    (!s.is_empty()).then(|| s.to_owned())
}

/// 读一个音的弦品与技巧（`<notations>` 可能有几个，逐个并）
pub fn read_tab_note(t: &Tree, note_el: NodeId) -> Option<TabNote> {
    let mut tab: Option<TabNote> = None;
    let mut techs: Vec<Technique> = vec![];
    for nots in children(t, note_el, "notations") {
        if let Some(tech) = child(t, nots, "technical") {
            let string = num(t, Some(tech), "string");
            let fret = num(t, Some(tech), "fret");
            if let Some(s) = string.filter(|s| s.is_finite() && *s >= 1.0) {
                tab = Some(TabNote { string: s, fret: fret.filter(|f| f.is_finite()).unwrap_or(0.0), explicit: Some(true), techniques: None });
            }
            for c in t.children(tech) {
                let tag = t.tag(c);
                if tag == "other-technical" {
                    let Some(tx) = text_of(t, c) else { continue };
                    // 不成对的滑音写成 `slide 走法`（toxml.rs::tab_technical_xml）
                    if let Some(kind) = tx.strip_prefix("slide").filter(|r| r.is_empty() || r.starts_with(' ')) {
                        let mut x = Technique::of(TechKind::Slide);
                        x.slide = SlideKind::known(js::trim(kind));
                        techs.push(x);
                    } else if let Some(k) = TechKind::known(&tx) {
                        techs.push(Technique::of(k));
                    }
                    continue;
                }
                let Some((_, kind)) = TECH_ELEMENTS.iter().find(|(n, _)| *n == tag) else { continue };
                let mut x = Technique::of(kind.clone());
                match kind {
                    TechKind::HammerOn | TechKind::PullOff => {
                        x.span = span_of(t, c);
                        x.text = text_of(t, c);
                    }
                    TechKind::Bend => {
                        x.value = num(t, Some(c), "bend-alter");
                        x.pre = child(t, c, "pre-bend").map(|_| true);
                        x.release = child(t, c, "release").map(|_| true);
                    }
                    TechKind::Harmonic => {
                        if child(t, c, "artificial").is_some() {
                            x.kind = TechKind::ArtificialHarmonic;
                        }
                    }
                    TechKind::Fingering | TechKind::Pluck => x.text = text_of(t, c),
                    _ => {}
                }
                techs.push(x);
            }
        }
        for sl in children(t, nots, "slide") {
            let mut x = Technique::of(TechKind::Slide);
            x.span = span_of(t, sl);
            x.slide = Some(SlideKind::Shift);
            x.text = text_of(t, sl);
            techs.push(x);
        }
    }
    let mut tab = tab?;
    if !techs.is_empty() {
        tab.techniques = Some(techs);
    }
    Some(tab)
}

/// `<slide>` 归 `Note.tab`：带弦号的音上才认领（不带的仍由回填保留原节点）
pub fn claims_slide(t: &Tree, note_el: NodeId) -> bool {
    has_string(t, note_el)
}

/// 声部的调弦、变调夹、显示方式：取第一个带 `<staff-tuning>` 的 `<staff-details>`。
/// 显示方式看谱号：TAB 谱号的谱表之外还有别的谱表 = 两者，只有 TAB 谱表 = 六线谱，没有 TAB 谱号 = 五线谱。
pub fn read_strings(t: &Tree, part_el: NodeId) -> Option<StringedInstrument> {
    let mut tuning_el: Option<NodeId> = None;
    let mut tab_staves: Vec<f64> = vec![];
    let mut staves = 1.0f64;
    let mut hide_clef = false;
    for m in children(t, part_el, "measure") {
        for a in children(t, m, "attributes") {
            if let Some(s) = num(t, Some(a), "staves") {
                staves = s;
            }
            for cl in children(t, a, "clef") {
                if child_text(t, cl, "sign").as_deref() == Some("TAB") {
                    let n = attr_num(t, Some(cl), "number").unwrap_or(1.0);
                    if !tab_staves.contains(&n) {
                        tab_staves.push(n);
                    }
                    if attr(t, cl, "print-object") == Some("no") {
                        hide_clef = true;
                    }
                }
            }
            if tuning_el.is_none() {
                tuning_el = children(t, a, "staff-details").into_iter().find(|sd| child(t, *sd, "staff-tuning").is_some());
            }
        }
        if tuning_el.is_some() && !tab_staves.is_empty() {
            break;
        }
    }
    let sd = tuning_el?;
    let mut lines: Vec<(f64, Pitch)> = children(t, sd, "staff-tuning")
        .into_iter()
        .map(|st| {
            let line = attr_num(t, Some(st), "line").unwrap_or(0.0);
            let p = Pitch {
                step: Step::parse(&child_text(t, st, "tuning-step").unwrap_or_else(|| "E".into())),
                alter: num(t, Some(st), "tuning-alter").unwrap_or(0.0),
                octave: num(t, Some(st), "tuning-octave").unwrap_or(4.0),
            };
            (line, p)
        })
        .collect();
    // 线号大的是高音弦
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    let display = if tab_staves.is_empty() {
        TabDisplay::Standard
    } else if staves > tab_staves.len() as f64 {
        TabDisplay::Both
    } else {
        TabDisplay::Tab
    };
    Some(StringedInstrument {
        tuning: lines.into_iter().map(|(_, p)| p).collect(),
        capo: num(t, Some(sd), "capo").filter(|c| *c > 0.0),
        frets: None,
        display,
        instrument: None,
        label: None,
        tab_rhythm: None,
        hide_tab_clef: hide_clef.then_some(true),
    })
}

/// `<harmony><frame>`
pub fn read_frame(t: &Tree, harmony_el: NodeId) -> Option<ChordFrame> {
    let f = child(t, harmony_el, "frame")?;
    let notes = children(t, f, "frame-note")
        .into_iter()
        .map(|n| FrameNote {
            string: num(t, Some(n), "string").unwrap_or(1.0),
            fret: num(t, Some(n), "fret").unwrap_or(0.0),
            fingering: child_text(t, n, "fingering").filter(|s| !s.is_empty()),
            barre: child(t, n, "barre").and_then(|b| span_of(t, b)),
        })
        .collect();
    Some(ChordFrame {
        strings: num(t, Some(f), "frame-strings").unwrap_or(6.0),
        frets: num(t, Some(f), "frame-frets").unwrap_or(4.0),
        first_fret: num(t, Some(f), "first-fret").filter(|v| *v > 1.0),
        notes,
    })
}
