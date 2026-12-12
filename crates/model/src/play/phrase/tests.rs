use super::*;
use crate::play::phraseinput::{PhraseLyric, PhraseMeasure, PhraseNote};

fn chord(num: &str, beats: f64, dur: f64, pos: f64, lyric: &str) -> PhraseChord {
    let rest = num == "0";
    PhraseChord {
        notes: vec![PhraseNote {
            number: num.into(),
            jp_octave: 0.0,
            tie_start: false,
            tie_end: false,
            lyrics: if lyric.is_empty() { vec![] } else { vec![PhraseLyric { text: lyric.into(), number: 1.0, refrain: false }] },
        }],
        rest,
        beats,
        beams: 0.0,
        dot: 0.0,
        duration: Some(Fraction::new(dur, 1.0)),
        position: Fraction::new(pos, 1.0),
        fermata: false,
        slur_start: false,
        slur_ends: 0.0,
    }
}

fn measure(chords: Vec<PhraseChord>) -> PhraseMeasure {
    PhraseMeasure {
        chords,
        barline: None,
        repeat_backward: false,
        repeat_forward: false,
        key_change: false,
        ending_left: false,
        ending_right: None,
        section_mark: None,
    }
}

#[test]
fn punct() {
    assert_eq!(punct_score("主。"), 6.0);
    assert_eq!(punct_score("亲，”"), 4.0);
    assert_eq!(punct_score("主"), 0.0);
    assert_eq!(punct_score(""), 0.0);
    assert!(is_sentence_end("哈利路亚！」"));
    assert!(!is_sentence_end("恩，"));
}

#[test]
fn head_fp() {
    let cs: Vec<PhraseChord> = ["0", "1", "2", "3", "4", "5", "6", "7", "1"].iter().map(|n| chord(n, 1.0, 1.0, 0.0, "")).collect();
    let refs: Vec<&PhraseChord> = cs.iter().collect();
    assert_eq!(head_fp_of(&refs), "1:0,2:0,3:0,4:0,5:0,6:0,7:0,1:0");
    assert_eq!(head_fp_of(&refs[..5]), "");
    assert_eq!(note_key_of(&cs[0]), "R");
}

#[test]
fn lyric_median() {
    let mut c = chord("1", 1.0, 1.0, 0.0, "主。");
    c.notes[0].lyrics.push(PhraseLyric { text: "神，".into(), number: 2.0, refrain: false });
    c.notes[0].lyrics.push(PhraseLyric { text: "爱".into(), number: 3.0, refrain: false });
    assert_eq!(lyric_punct_score(&c), 4.0);
    assert!(!lyric_is_sentence_end(&c));
    assert_eq!(main_lyric_text(&c), "主。");
}

fn song() -> PhrasePart {
    let words = ["耶", "稣", "爱", "我，", "我", "知", "道，", "因", "为", "圣", "经", "告", "诉", "我。", "小", "孩", "虽", "软", "弱，", "主", "大", "力", "量。", "啊"];
    let mut ms = Vec::new();
    for (mi, w) in words.chunks(4).enumerate() {
        let cs = w.iter().enumerate().map(|(k, t)| chord(["1", "2", "3", "5"][k], 1.0, 1.0, k as f64, t)).collect();
        let mut m = measure(cs);
        if mi == 5 {
            m.barline = Some("light-heavy".into());
        }
        ms.push(m);
    }
    PhrasePart { measures: ms }
}

#[test]
fn breaks_small_song() {
    let part = song();
    let b = compute_phrase_breaks(&part, &PhraseOptions::default());
    assert!(!b.cuts.is_empty());
    assert!(b.measure_breaks.iter().all(|&mi| mi > 0 && mi <= part.measures.len()));
    let book = PhraseOptions {
        content_only: Some(true),
        even_weight: Some(1.0),
        parallel_weight: Some(6.0),
        tail_weight: Some(1.0),
        short_sentence_words: Some(5.0),
        more_rows_slack: Some(3.0),
        page_lines: Some(4.0),
        fit: Some(FitMetric { width: 100.0, spans: (0..24).map(|i| Some(Span { x0: i as f64 * 10.0, x1: i as f64 * 10.0 + 8.0, x1b: None })).collect() }),
        ..Default::default()
    };
    let b2 = compute_phrase_breaks(&part, &book);
    assert_eq!(b2.cuts.len(), b.cuts.len());
    assert_eq!(target_meas_for_cells(&part, 16.0), 4.0);
    // 单小节、空谱不断
    assert_eq!(compute_phrase_breaks(&PhrasePart { measures: vec![] }, &PhraseOptions::default()), PhraseBreaks::default());
}

#[test]
fn fit_span_lookup() {
    let fit = FitMetric { width: 300.0, spans: vec![None, Some(Span { x0: 1.0, x1: 2.0, x1b: None })] };
    assert!(fit.span(-1).is_none() && fit.span(0).is_none() && fit.span(5).is_none());
    assert_eq!(fit.span(1).unwrap().x1, 2.0);
}
