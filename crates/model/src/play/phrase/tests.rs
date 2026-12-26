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

/// 成书口径断句（只按内容断，每音一样宽、一行排得下 10 个音）。
fn book_breaks(part: &PhrasePart) -> PhraseBreaks {
    let n = part.measures.iter().map(|m| m.chords.len()).sum::<usize>();
    let opts = PhraseOptions {
        content_only: Some(true),
        even_weight: Some(1.0),
        parallel_weight: Some(6.0),
        tail_weight: Some(1.0),
        short_sentence_words: Some(5.0),
        more_rows_slack: Some(3.0),
        page_lines: Some(4.0),
        fit: Some(FitMetric { width: 200.0, spans: (0..n).map(|i| Some(Span { x0: i as f64 * 10.0, x1: i as f64 * 10.0 + 8.0, x1b: None })).collect() }),
        ..Default::default()
    };
    compute_phrase_breaks(part, &opts)
}

/// 十二小节，第 6 小节末是双纵线、它的末音是下一段的弱起；`tail` 是弱起前那个字。
fn double_bar_song(tail: &str, barline: Option<&str>) -> PhrasePart {
    let mut ms = Vec::new();
    for mi in 0..12 {
        let word = |k: usize| match (mi, k) {
            (5, 2) => tail,
            (11, 3) => "们。",
            (2, 3) | (8, 3) => "恩，",
            _ => "爱",
        };
        let cs = (0..4).map(|k| chord(["1", "2", "3", "5"][(k + mi) % 4], 1.0, 1.0, k as f64, word(k))).collect();
        let mut m = measure(cs);
        if mi == 5 {
            m.barline = barline.map(Into::into);
        }
        ms.push(m);
    }
    PhrasePart { measures: ms }
}

#[test]
fn double_bar_after_sentence_breaks_before_pickup() {
    let broken = |b: &PhraseBreaks| b.mid_breaks.contains(&22);
    let b = book_breaks(&double_bar_song("人。", Some("light-light")));
    assert!(broken(&b), "{:?} {:?}", b.measure_breaks, b.mid_breaks);
    // 没唱完一句的双纵线只是分界，不强制
    let c = book_breaks(&double_bar_song("人", Some("light-light")));
    assert!(!broken(&c), "{:?} {:?}", c.measure_breaks, c.mid_breaks);
}

#[test]
fn double_bar_keeps_break_before_rest() {
    // 句号后先是休止再弱起：不论断在休止哪一侧，都不能两侧各断一刀、把「0」单独留成一行
    let mut part = double_bar_song("爱", Some("light-light"));
    part.measures[5].chords[1] = chord("1", 1.0, 1.0, 1.0, "人。");
    part.measures[5].chords[2] = chord("0", 1.0, 1.0, 2.0, "");
    let b = book_breaks(&part);
    let near = b.mid_breaks.iter().filter(|x| (20..24).contains(*x)).count() + b.measure_breaks.iter().filter(|&&x| x == 6).count();
    assert_eq!(near, 1, "{:?} {:?}", b.measure_breaks, b.mid_breaks);
}

/// 双纵线把一行切成一长一短时，短的那半行并进下一行、下一行的断点跟着重选：
/// 「…人。｜快来，…空；｜来，…工。主基督，｜…」→「快来，…工。｜主基督，…」，不留半行。
#[test]
fn double_bar_fragment_joins_next_line() {
    // 每项：音级、八度（`'` 高 / `.` 低）、连音线起 `(` / 止 `)`、时值（十六分为 1）、字（「爱」只占位，换成各不相同的字，免得整首都算排比句）；行末 `||` 是双纵线
    let src = "\
        3'1 4'1 3'1 2'(1 2')2 3'3 1'(1 1')2\n\
        1'1 5'2 5'(1 5')1 1'1 6'3 3'(1 3')2\n\
        3'1 4'1 3'1 2'(1 2')2 3'3 01 12爱 ||\n\
        06 02 12爱 52爱\n\
        5(6爱， 5)2 42爱 32爱\n\
        24爱 12爱， 06\n\
        5(6爱 5)2 42爱 32爱\n\
        24爱 12爱， 04 12爱\n\
        34爱 4(2爱 4)2 34爱\n\
        26爱 02 1(2爱 3)2\n\
        34爱 4(2爱 4)2 34爱\n\
        2(6爱。 2)4 12爱 ||\n\
        14爱， 02 5.2爱 12爱 22爱\n\
        26爱 36爱；\n\
        14爱， 02 5.2爱 12爱 22爱\n\
        26爱 36爱；\n\
        6.4爱， 02 5.2爱 6.2爱 12爱\n\
        46爱 36爱\n\
        2(6爱。 2)6\n\
        06 13爱 5(1爱 5)2 ||\n\
        5(6爱， 5)6\n\
        06 64爱 22爱\n\
        312爱，\n\
        06 34爱 22爱\n\
        16爱， 06\n\
        3(2爱 2()4 2)6\n\
        1(6爱。 1)6 ||";
    let mut code = 0x4e00;
    let ms = src
        .lines()
        .map(|line| {
            let mut pos = 0.0;
            let cs = line
                .split_whitespace()
                .filter(|t| *t != "||")
                .map(|t| {
                    let body = t[1..].trim_start_matches(['\'', '.', '(', ')']);
                    let w = body.find(|c: char| !c.is_ascii_digit()).unwrap_or(body.len());
                    let dur = body[..w].parse::<f64>().unwrap() / 4.0;
                    let mut c = chord(&t[..1], 1.0, dur, pos, &body[w..].replace('爱', &char::from_u32(code).unwrap().to_string()));
                    code += 1;
                    c.notes[0].jp_octave = f64::from(t.contains('\'')) - f64::from(t.contains('.'));
                    c.slur_start = t.contains('(');
                    c.slur_ends = t.matches(')').count() as f64;
                    pos += dur;
                    c
                })
                .collect();
            let mut m = measure(cs);
            m.barline = line.ends_with("||").then(|| "light-light".into());
            m
        })
        .collect();
    let part = PhrasePart { measures: ms };
    let b = compute_phrase_breaks(&part, &crate::view::phraselines::default_content_options().0);
    assert_eq!((b.measure_breaks, b.mid_breaks), (vec![], vec![22, 41, 56, 81]));
}
