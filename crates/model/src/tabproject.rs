//! 六线谱的**两种形状**互投：模型里一份音、外部 MusicXML 里两条谱表。
//!
//! 模型口径（`doc.rs` 的 `StringedInstrument`）：弦乐器声部的音只存一份，弦品挂在音上（`Note.tab`），「五线谱下挂六线谱」
//! 只是 `display = both`。改了五线谱上的音高，六线谱跟着变；编辑、简谱档、试听都不用管第二条谱表。
//!
//! 外部软件写 MusicXML 吉他谱的惯例是**同一个 part 两条谱表**：第 1 条普通谱号，第 2 条 TAB 谱号、`<staff-details>` 记调弦，
//! 音在两条谱表上各写一遍（第 2 条的音带 `<technical><string><fret>`）。所以：
//! - 读入后 [`merge_tab_staves`]：把 TAB 谱表上的弦品并到第 1 条谱表同一时刻、同一音高的音上，删掉 TAB 谱表的音。
//!   有对不上的（两条谱表节奏不同、TAB 上多出音）就整个声部不并，照原样两条谱表留着（排版照样认 TAB 谱号画六线谱）。
//! - 写出与五线谱排版前 [`expand_tab_staves`]：反过来把音复制一份到第 2 条谱表；复制件的 `src_id` 指回原和弦，
//!   点选、播放高亮按原 id 走。纯六线谱（`display = tab`）只把谱号换成 TAB。
//!
//! 展开前先跑自动指法（`fingering::assign_song`），没有弦品的音补上。
//!
//! 并回后原 TAB 谱表那些 `<note>` 的表层（坐标等）不再有主，重写时按模型重新生成——带 TAB 谱表的 MusicXML 不保证逐字节稳定。

use crate::doc::*;
use crate::edit::midi_of_pitch;
use crate::fingering::{assign_song, part_transpose};
use crate::innervoice::max_id;

/// TAB 谱表上的音（复制件）的声部号 = 原声部号 + 这个数（外部软件的惯例：第 2 条谱表用 5–8 声部）
pub const TAB_VOICE_OFFSET: f64 = 4.0;

/// 小节里每个元素的起点（divisions）：缺省接前一个元素的终点
pub fn element_onsets(m: &Measure) -> Vec<f64> {
    let mut cursor = 0.0;
    m.elements
        .iter()
        .map(|e| {
            let start = e.onset().unwrap_or(cursor);
            cursor = start + e.span();
            start
        })
        .collect()
}

fn first_clefs(part: &Part) -> Vec<Clef> {
    part.measures.first().and_then(|m| m.attrs.as_ref()).and_then(|a| a.clefs.clone()).unwrap_or_default()
}

/// 已经是两条谱表、第几条是 TAB 谱号（按第一小节的谱号）
pub fn tab_staff_of(part: &Part) -> Option<f64> {
    first_clefs(part).iter().find(|c| c.sign == ClefSign::Tab).map(|c| c.staff.unwrap_or(1.0))
}

/// 读入后：两条谱表的弦乐器声部并成一份（见模块头）
pub fn merge_tab_staves(doc: &mut ScoreDoc) {
    for song in &mut doc.songs {
        let mut dropped: Vec<ElementId> = vec![];
        for part in &mut song.parts {
            if let Some(d) = merge_part(part) {
                dropped.extend(d);
            }
        }
        if !dropped.is_empty() {
            song.marks.retain(|m| !dropped.contains(&m.start) && !dropped.contains(&m.end));
        }
    }
}

fn merge_part(part: &mut Part) -> Option<Vec<ElementId>> {
    let inst = part.strings.as_ref()?;
    if inst.display != TabDisplay::Both || part.staff_count.unwrap_or(1.0) != 2.0 {
        return None;
    }
    let tab_staff = tab_staff_of(part)?;
    let main_staff = if tab_staff == 1.0 { 2.0 } else { 1.0 };
    let tr = part_transpose(part);
    // 先全量核对：每个 TAB 谱表上的音都要在另一条谱表同一时刻找到同音高的音
    let mut plan: Vec<Vec<(usize, usize, TabNote)>> = vec![];
    for m in &part.measures {
        let onsets = element_onsets(m);
        let mut hits = vec![];
        for (ti, te) in m.elements.iter().enumerate() {
            let Element::Chord(tc) = te else { continue };
            if tc.staff != tab_staff || tc.rest.is_some() {
                continue;
            }
            for tn in &tc.notes {
                let (Some(tp), Some(tab)) = (&tn.pitch, &tn.tab) else { continue };
                let want = midi_of_pitch(tp) + tr;
                let found = m.elements.iter().enumerate().find_map(|(mi, me)| {
                    let Element::Chord(mc) = me else { return None };
                    if mc.staff != main_staff || onsets[mi] != onsets[ti] || mc.grace.is_some() != tc.grace.is_some() {
                        return None;
                    }
                    let ni = mc.notes.iter().position(|n| n.pitch.as_ref().is_some_and(|p| midi_of_pitch(p) + tr == want))?;
                    Some((mi, ni))
                });
                let (mi, ni) = found?;
                hits.push((mi, ni, tab.clone()));
            }
        }
        plan.push(hits);
    }
    // 对得上：落弦品、删 TAB 谱表的元素，顺带改好排在后面的元素的起点与 after_elements 下标
    let mut dropped = vec![];
    for (m, hits) in part.measures.iter_mut().zip(plan) {
        for (mi, ni, tab) in hits {
            if let Element::Chord(mc) = &mut m.elements[mi] {
                let n = &mut mc.notes[ni];
                if n.tab.is_none() {
                    n.tab = Some(tab);
                }
            }
        }
        let onsets = element_onsets(m);
        let keep: Vec<bool> = m.elements.iter().map(|e| e.staff() != tab_staff).collect();
        // 原第 k 个元素之后 → 保留下来的第几个之后
        let kept_before: Vec<f64> = (0..=keep.len()).map(|k| keep[..k].iter().filter(|x| **x).count() as f64).collect();
        let remap = |k: f64| kept_before[(k.max(0.0) as usize).min(keep.len())];
        for d in m.directions.iter_mut().flatten() {
            if let Some(a) = d.after_elements {
                d.after_elements = Some(remap(a));
            }
        }
        for la in m.later_attrs.iter_mut().flatten() {
            la.after_elements = remap(la.after_elements);
        }
        let mut cursor = 0.0;
        let old = std::mem::take(&mut m.elements);
        for ((e, start), k) in old.into_iter().zip(onsets).zip(keep) {
            if !k {
                dropped.push(e.id());
                continue;
            }
            let mut e = e;
            let explicit = (start != cursor).then_some(start);
            match &mut e {
                Element::Chord(c) => {
                    c.onset = explicit;
                    if main_staff != 1.0 {
                        c.staff = 1.0;
                    }
                }
                Element::Space(s) => {
                    s.onset = explicit;
                    if main_staff != 1.0 {
                        s.staff = 1.0;
                    }
                }
            }
            cursor = start + e.span();
            m.elements.push(e);
        }
        if let Some(a) = &mut m.attrs {
            if a.staves == Some(2.0) {
                a.staves = None;
            }
            if let Some(cl) = &mut a.clefs {
                cl.retain(|c| c.staff.unwrap_or(1.0) != tab_staff);
                for c in cl.iter_mut() {
                    c.staff = None;
                }
                if cl.is_empty() {
                    a.clefs = None;
                }
            }
        }
    }
    part.staff_count = None;
    Some(dropped)
}

/// 写出 MusicXML、排五线谱前：弦乐器声部展开成外部软件惯例的形状（见模块头）。没有要改的回 None
pub fn expand_tab_staves(song: &Song) -> Option<Song> {
    if !song.parts.iter().any(|p| p.strings.as_ref().is_some_and(|s| !s.tuning.is_empty())) {
        return None;
    }
    let mut out = song.clone();
    let mut next = max_id(song) + 1;
    assign_song(&mut out);
    for part in &mut out.parts {
        let Some(display) = part.strings.as_ref().filter(|s| !s.tuning.is_empty()).map(|s| s.display.clone()) else { continue };
        match display {
            TabDisplay::Standard => {}
            TabDisplay::Tab => {
                if tab_staff_of(part).is_none() {
                    set_tab_clef(part, None);
                }
            }
            TabDisplay::Both => {
                if part.staff_count.unwrap_or(1.0) != 1.0 || tab_staff_of(part).is_some() {
                    continue;
                }
                set_tab_clef(part, Some(2.0));
                part.staff_count = Some(2.0);
                for m in &mut part.measures {
                    let onsets = element_onsets(m);
                    let mut copies = vec![];
                    for (e, start) in m.elements.iter().zip(onsets) {
                        let Element::Chord(c) = e else { continue };
                        if c.rest.is_some() || c.notes.iter().all(|n| n.tab.is_none()) {
                            continue;
                        }
                        let mut d = tab_copy(c, next);
                        next += 1;
                        d.onset = Some(start);
                        copies.push(Element::Chord(d));
                    }
                    m.elements.extend(copies);
                }
            }
            TabDisplay::Other(_) => {}
        }
    }
    Some(out)
}

/// 第一小节的谱号：`staff = Some(n)` 加一个第 n 条谱表的 TAB 谱号（原有谱号标成第 1 条）；None 把唯一的谱号换成 TAB
fn set_tab_clef(part: &mut Part, staff: Option<f64>) {
    let Some(m) = part.measures.first_mut() else { return };
    let a = m.attrs.get_or_insert_with(MeasureAttrs::default);
    let tab = Clef { sign: ClefSign::Tab, line: Some(5.0), octave_change: None, staff };
    match staff {
        Some(n) => {
            let cl = a.clefs.get_or_insert_with(Vec::new);
            if cl.is_empty() {
                cl.push(Clef { sign: ClefSign::G, line: Some(2.0), octave_change: None, staff: Some(1.0) });
            }
            for c in cl.iter_mut() {
                c.staff.get_or_insert(1.0);
            }
            cl.push(tab);
            a.staves = Some(n);
        }
        None => a.clefs = Some(vec![tab]),
    }
}

/// TAB 谱表上的复制件：只留音高、弦品、时值、符杠与连音，歌词和弦记号都不跟过去
fn tab_copy(c: &Chord, id: ElementId) -> Chord {
    Chord {
        id,
        src_id: Some(c.src_id.unwrap_or(c.id)),
        notes: c
            .notes
            .iter()
            .filter(|n| n.tab.is_some())
            .map(|n| Note { pitch: n.pitch.clone(), tie: n.tie.clone(), tab: n.tab.clone(), ..Note::default() })
            .collect(),
        rest: None,
        grace: c.grace.clone(),
        duration: c.duration.clone(),
        sustains: None,
        voice: c.voice + TAB_VOICE_OFFSET,
        staff: 2.0,
        beams: c.beams.clone(),
        beam_group: None,
        harmony: None,
        later_harmonies: None,
        lyrics: None,
        notations: None,
        section_word: None,
        section_word_below: None,
        rhythm: None,
        print_object: c.print_object,
        placeholder: None,
        lyric_anchor: None,
        ornaments: None,
        continued: None,
        before: None,
        line_break_after: None,
        cue: c.cue,
        type_size: c.type_size.clone(),
        onset: None,
        attached_sources: None,
        source: None,
        oid: Oid::NONE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fromxml::load_score_doc;
    use crate::toxml::{score_doc_to_music_xml, ToXmlOptions};

    const TWO_STAVES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="3.1">
  <part-list><score-part id="P1"><part-name>Guitar</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>1</divisions>
        <time><beats>2</beats><beat-type>4</beat-type></time>
        <staves>2</staves>
        <clef number="1"><sign>G</sign><line>2</line><clef-octave-change>-1</clef-octave-change></clef>
        <clef number="2"><sign>TAB</sign><line>5</line></clef>
        <staff-details number="2">
          <staff-lines>6</staff-lines>
          <staff-tuning line="1"><tuning-step>E</tuning-step><tuning-octave>2</tuning-octave></staff-tuning>
          <staff-tuning line="2"><tuning-step>A</tuning-step><tuning-octave>2</tuning-octave></staff-tuning>
          <staff-tuning line="3"><tuning-step>D</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
          <staff-tuning line="4"><tuning-step>G</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
          <staff-tuning line="5"><tuning-step>B</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
          <staff-tuning line="6"><tuning-step>E</tuning-step><tuning-octave>4</tuning-octave></staff-tuning>
        </staff-details>
      </attributes>
      <note><pitch><step>A</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><staff>1</staff></note>
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><staff>1</staff></note>
      <backup><duration>2</duration></backup>
      <note><pitch><step>A</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type><staff>2</staff>
        <notations><technical><string>3</string><fret>2</fret><hammer-on type="start">H</hammer-on></technical></notations></note>
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type><staff>2</staff>
        <notations><technical><string>2</string><fret>1</fret><hammer-on type="stop"/></technical></notations></note>
    </measure>
  </part>
</score-partwise>"#;

    fn notes(doc: &ScoreDoc) -> Vec<(f64, Option<TabNote>)> {
        doc.songs[0].parts[0].measures[0]
            .elements
            .iter()
            .filter_map(|e| if let Element::Chord(c) = e { Some(c) } else { None })
            .flat_map(|c| c.notes.iter().map(move |n| (c.staff, n.tab.clone())))
            .collect()
    }

    #[test]
    fn merge_then_expand_roundtrip() {
        let mut doc = load_score_doc(TWO_STAVES).unwrap().doc;
        let inst = doc.songs[0].parts[0].strings.clone().unwrap();
        assert_eq!(inst.display, TabDisplay::Both);
        assert_eq!(inst.tuning[0], Pitch { step: Step::E, alter: 0.0, octave: 4.0 });
        merge_tab_staves(&mut doc);
        let ns = notes(&doc);
        assert_eq!(ns.len(), 2, "TAB 谱表的音并掉了");
        let t0 = ns[0].1.clone().unwrap();
        assert_eq!((t0.string, t0.fret), (3.0, 2.0));
        assert_eq!(t0.techniques.unwrap()[0].kind, TechKind::HammerOn);
        assert_eq!(doc.songs[0].parts[0].staff_count, None);

        let xml = score_doc_to_music_xml(&doc, None, &ToXmlOptions::default()).unwrap();
        assert!(xml.contains("<sign>TAB</sign>"), "{xml}");
        assert!(xml.contains("<string>3</string>") && xml.contains("<fret>2</fret>"), "{xml}");
        assert!(xml.contains("<staff-tuning line=\"6\">"), "{xml}");
        assert!(xml.contains("<hammer-on type=\"start\">H</hammer-on>"), "{xml}");

        // 读回再并，弦品不丢
        let mut back = load_score_doc(&xml).unwrap().doc;
        merge_tab_staves(&mut back);
        assert_eq!(notes(&back), notes(&doc));
    }

    const TAB_ONLY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="3.1">
  <part-list><score-part id="P1"><part-name>Gtr</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <harmony><root><root-step>C</root-step></root><kind>major</kind>
        <frame><frame-strings>6</frame-strings><frame-frets>4</frame-frets>
          <frame-note><string>5</string><fret>3</fret><fingering>3</fingering></frame-note>
          <frame-note><string>4</string><fret>2</fret></frame-note>
          <frame-note><string>3</string><fret>0</fret></frame-note>
          <frame-note><string>2</string><fret>1</fret></frame-note>
          <frame-note><string>1</string><fret>0</fret></frame-note>
        </frame></harmony>
      <attributes>
        <divisions>1</divisions>
        <time><beats>3</beats><beat-type>4</beat-type></time>
        <clef print-object="no"><sign>TAB</sign><line>5</line></clef>
        <staff-details>
          <staff-lines>6</staff-lines>
          <staff-tuning line="1"><tuning-step>D</tuning-step><tuning-octave>2</tuning-octave></staff-tuning>
          <staff-tuning line="2"><tuning-step>A</tuning-step><tuning-octave>2</tuning-octave></staff-tuning>
          <staff-tuning line="3"><tuning-step>D</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
          <staff-tuning line="4"><tuning-step>G</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
          <staff-tuning line="5"><tuning-step>B</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
          <staff-tuning line="6"><tuning-step>E</tuning-step><tuning-octave>4</tuning-octave></staff-tuning>
          <capo>2</capo>
        </staff-details>
      </attributes>
      <note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type>
        <notations><technical><string>3</string><fret>7</fret><bend><bend-alter>2</bend-alter><release/></bend></technical></notations></note>
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type>
        <notations><slide type="start" line-type="solid"/><technical><string>2</string><fret>5</fret><other-technical>vibrato</other-technical></technical></notations></note>
      <note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><notehead>x</notehead>
        <notations><slide type="stop" line-type="solid"/><technical><string>2</string><fret>6</fret><other-technical>dead</other-technical></technical></notations></note>
    </measure>
  </part>
</score-partwise>"#;

    #[test]
    fn tab_only_frame_techniques_roundtrip() {
        let doc = load_score_doc(TAB_ONLY).unwrap().doc;
        let part = &doc.songs[0].parts[0];
        let inst = part.strings.clone().unwrap();
        assert_eq!(inst.display, TabDisplay::Tab);
        assert_eq!(inst.capo, Some(2.0));
        assert_eq!(inst.hide_tab_clef, Some(true));
        assert_eq!(inst.tuning[5], Pitch { step: Step::D, alter: 0.0, octave: 2.0 }, "Drop D：6 弦 D2");
        let Element::Chord(c0) = &part.measures[0].elements[0] else { panic!() };
        let frame = c0.harmony.as_ref().unwrap().frame.clone().unwrap();
        assert_eq!(frame.notes.len(), 5);
        assert_eq!(frame.notes[0].fingering.as_deref(), Some("3"));
        let bend = &c0.notes[0].tab.as_ref().unwrap().techniques.as_ref().unwrap()[0];
        assert_eq!((bend.kind.clone(), bend.value, bend.release), (TechKind::Bend, Some(2.0), Some(true)));
        // 弦乐器音上的技巧不进和弦级 technical 名字表
        assert!(c0.notations.as_ref().and_then(|n| n.technical.as_ref()).is_none());

        let xml = score_doc_to_music_xml(&doc, None, &ToXmlOptions::default()).unwrap();
        let back = load_score_doc(&xml).unwrap().doc;
        let bp = &back.songs[0].parts[0];
        assert_eq!(bp.strings, part.strings, "{xml}");
        let tabs = |p: &Part| -> Vec<Option<TabNote>> {
            p.measures[0].elements.iter().filter_map(|e| if let Element::Chord(c) = e { Some(c) } else { None }).flat_map(|c| c.notes.iter().map(|n| n.tab.clone())).collect()
        };
        assert_eq!(tabs(bp), tabs(part), "{xml}");
        let Element::Chord(b0) = &bp.measures[0].elements[0] else { panic!() };
        assert_eq!(b0.harmony.as_ref().unwrap().frame, Some(frame));
        // 再写一遍逐字节稳定
        let xml2 = score_doc_to_music_xml(&back, None, &ToXmlOptions::default()).unwrap();
        assert_eq!(xml, xml2);
    }

    #[test]
    fn plain_xml_untouched() {
        // 没有弦乐器的声部不展开、不写 staff-details
        let plain = TWO_STAVES.replace("<staff-details number=\"2\">", "<staff-details number=\"2\" x=\"1\">");
        let mut doc = load_score_doc(&plain).unwrap().doc;
        doc.songs[0].parts[0].strings = None;
        assert!(expand_tab_staves(&doc.songs[0]).is_none());
    }
}
