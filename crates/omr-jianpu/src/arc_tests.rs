use super::{arc_chains, implied_ties, spans};
use crate::notes::RowNotes;
use crate::result::JpNum;
use spans::Halves;

fn row(digits: &[u8]) -> RowNotes {
    let nums = digits.iter().map(|&digit| JpNum { digit, ..Default::default() }).collect();
    RowNotes { nums, ..Default::default() }
}

const DUET: [Option<(u32, u32)>; 4] = [Some((0, 0)), Some((0, 1)), Some((1, 0)), Some((1, 1))];
const OPEN: Halves = Halves { open: Some(1), head: None, weak_head: None };
const HEAD: Halves = Halves { open: None, head: Some(0), weak_head: None };

#[test]
fn duet_continues_each_voice_in_the_next_system() {
    // 高声部 1 (2 | 3) 4，低声部 3 (5 | 5) 6。两条弧同时跨行，一条圆滑线、一条延音线。
    let mut notes = [row(&[1, 2]), row(&[3, 5]), row(&[3, 4]), row(&[5, 6])];
    let halves = [OPEN, OPEN, HEAD, HEAD];
    for chain in arc_chains(&DUET) {
        spans::pair_chain(&mut notes, &halves, &chain);
    }
    assert_eq!(notes[0].nums[1].slur_start, 1);
    assert_eq!(notes[2].nums[0].slur_stop, 1);
    assert!(notes[1].nums[1].tie_start && notes[3].nums[0].tie_stop);
    assert_eq!(notes[1].nums[1].slur_start, 0);
}

#[test]
fn unrelated_halves_do_not_pair() {
    let mut notes = vec![row(&[1, 2]); 4];
    for chain in arc_chains(&DUET) {
        spans::pair_chain(&mut notes, &[OPEN, HEAD, HEAD, OPEN], &chain);
    }
    assert_eq!(notes[0].nums[1].slur_start, 1);
    assert_eq!(notes[1].nums[0].slur_stop, 0);
    assert_eq!(notes[2].nums[0].slur_stop, 1);
    assert_eq!(notes[3].nums[1].slur_start, 0);
}

#[test]
fn changing_voice_count_breaks_continuity() {
    let sys = [None, Some((0, 0)), Some((0, 1)), Some((1, 0)), Some((1, 1)), Some((1, 2)), None];
    assert!(arc_chains(&sys).iter().all(|chain| chain.len() == 1));
}

#[test]
fn single_voice_keeps_weak_head_and_checks_octave() {
    let mut notes = [row(&[1, 2]), row(&[2, 3])];
    notes[1].nums[0].octave = 1;
    spans::pair_chain(&mut notes, &[OPEN, Halves { weak_head: Some(0), ..Default::default() }], &[0, 1]);
    assert_eq!(notes[0].nums[1].slur_start, 1);
    assert_eq!(notes[1].nums[0].slur_stop, 1);
    assert!(!notes[0].nums[1].tie_start);
}

#[test]
fn upper_slur_does_not_suppress_lower_tie() {
    let mut notes = [row(&[1, 2]), row(&[5, 5]), row(&[3, 4]), row(&[6, 7])];
    notes[1].nums[0].lyrics.push("啊".into());
    notes[0].nums[1].slur_start = 1;
    notes[2].nums[0].slur_stop = 1;
    for chain in arc_chains(&DUET) {
        implied_ties(&mut notes, &chain);
    }
    assert!(notes[1].nums[0].tie_start && notes[1].nums[1].tie_stop);
}

#[test]
fn missing_middle_voice_does_not_skip_a_system() {
    let sys = [Some((0, 0)), Some((0, 1)), None, Some((1, 0)), Some((1, 1))];
    assert!(arc_chains(&sys).iter().all(|chain| chain.len() == 1));
}

#[test]
fn equal_digits_far_apart_are_not_a_tie() {
    let mut notes = [row(&[1, 2, 3]), row(&[2, 4])];
    spans::pair_chain(&mut notes, &[OPEN, HEAD], &[0, 1]);
    assert_eq!(notes[0].nums[1].slur_start, 1);
    assert_eq!(notes[1].nums[0].slur_stop, 1);
    assert!(!notes[1].nums[0].tie_stop);
}

#[test]
fn no_implied_tie_to_another_voice() {
    let mut notes = [row(&[1, 2]), row(&[2, 3]), row(&[4, 5]), row(&[6, 7])];
    notes[1].nums[1].lyrics.push("啦".into());
    for chain in arc_chains(&DUET) {
        implied_ties(&mut notes, &chain);
    }
    assert!(!notes[0].nums[1].tie_start && !notes[1].nums[0].tie_stop);
}

#[test]
fn rest_is_not_an_arc_endpoint() {
    let mut notes = [row(&[1, 2]), row(&[0, 3])];
    spans::pair_chain(&mut notes, &[OPEN, HEAD], &[0, 1]);
    assert_eq!(notes[0].nums[1].slur_start, 0);
    assert_eq!(notes[1].nums[0].slur_stop, 0);
}

#[test]
fn accidental_change_is_not_a_tie() {
    let mut notes = [row(&[1, 2]), row(&[2, 3])];
    notes[1].nums[0].accidental = Some("sharp");
    spans::pair_chain(&mut notes, &[OPEN, HEAD], &[0, 1]);
    assert_eq!(notes[1].nums[0].slur_stop, 1);
    assert!(!notes[1].nums[0].tie_stop);
}

#[test]
fn accidental_omitted_after_barline_is_still_a_tie() {
    // ♯4 | 4：延音过小节线，后一个音不再印升号
    let mut notes = [row(&[1, 4]), row(&[4, 3])];
    notes[0].nums[1].accidental = Some("sharp");
    spans::pair_chain(&mut notes, &[OPEN, HEAD], &[0, 1]);
    assert!(notes[0].nums[1].tie_start && notes[1].nums[0].tie_stop);
    assert_eq!(notes[0].nums[1].slur_start, 0);
}

#[test]
fn missing_word_alone_does_not_bridge_choir_systems() {
    let mut notes = [row(&[1, 2]), row(&[3, 4]), row(&[2, 5]), row(&[6, 7])];
    notes[2].nums[1].lyrics.push("啦".into());
    for chain in arc_chains(&DUET) {
        implied_ties(&mut notes, &chain);
    }
    assert!(!notes[0].nums[1].tie_start && !notes[2].nums[0].tie_stop);
}
