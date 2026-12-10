//! [`GpScore`] → Guitar Pro 5 二进制（`.gp5`，版本串 `FICHIER GUITAR PRO v5.00`）。
//!
//! 与 `gp345` 的读法**逐字段对称**：同一份顺序流、同一组标志位，这里只写 5.00 版的分支
//! （5.00 每条音轨前一个空字节、音轨之后空两字节、没有主效果器与「不显示速度」）。
//! 读法里只读过不留的字段（页面设置、MIDI 通道表、RSE、混音表的音量声像…）写通行的缺省值。
//!
//! 中间结构里 GP5 装不下的（调用方 `export` 已按能力表提示过）：
//! - 每小节只有两个声部，第三、四声部丢；
//! - 附点只有一个；连音只有 3、5–7、9–13 连音（其余按不带连音写，时值会差）；
//! - 不在弦上的音（`midi` 音高，GP6+ 读来的钢琴、人声）没有写法，不写；
//! - 拍级倚音（GP6+）写成普通拍；
//! - 跳转记号每种只记一个小节；不在 19 种之内的跳转文字不写；
//! - 推弦曲线照点写（GP5 的点位置精度 1/60）。

use super::io::Writer;
use super::song::*;
use crate::doc::SlideKind;

const VERSION: &str = "FICHIER GUITAR PRO v5.00";

/// 力度字节 1–8 对应的名字（与读入同表）
const DYNAMICS: [&str; 8] = ["ppp", "pp", "p", "mp", "mf", "f", "ff", "fff"];

/// 19 个跳转记号槽：前 5 个是记号，后 14 个是跳转指示（与读入的 `apply_directions` 同序）
const MARK_SLOTS: [(&str, usize); 3] = [("coda", 0), ("segno", 2), ("fine", 4)];
const JUMPS: [&str; 14] = [
    "D.C.",
    "D.C. al Coda",
    "D.C. al Double Coda",
    "D.C. al Fine",
    "D.S.",
    "D.S. al Coda",
    "D.S. al Double Coda",
    "D.S. al Fine",
    "D.S.S.",
    "D.S.S. al Coda",
    "D.S.S. al Double Coda",
    "D.S.S. al Fine",
    "To Coda",
    "To Double Coda",
];

/// 每条音轨占一对 MIDI 通道（主、效果），避开打击乐的第 10 通道（下标 9）
const CHANNEL_PAIRS: [(usize, usize); 7] = [(0, 1), (2, 3), (4, 5), (6, 7), (10, 11), (12, 13), (14, 15)];

/// 没有调弦的音轨（GP6+ 读来的打击乐等）写的调弦
const FALLBACK_TUNING: [i32; 6] = [64, 59, 55, 50, 45, 40];

pub fn write_gp5(s: &GpScore) -> Vec<u8> {
    let mut w = Writer::default();
    w.byte_size_string(VERSION, 30);
    info(&mut w, s);
    lyrics(&mut w, s);
    page_setup(&mut w);
    w.int_byte_size_string(&s.tempo_name);
    w.i32(s.tempo.round().max(1.0) as i32);
    let song_key = s.bars.first().map_or(0, |b| b.key.0);
    w.i8(song_key as i8);
    w.zeros(3);
    w.u8(0); // 八度
    midi_channels(&mut w, s);
    directions(&mut w, s);
    w.i32(0); // 混响
    w.i32(s.bars.len() as i32);
    w.i32(s.tracks.len() as i32);
    let mut prev = GpMasterBar { num: 4, den: 4, key: (song_key, false), ..GpMasterBar::default() };
    for (i, b) in s.bars.iter().enumerate() {
        master_bar(&mut w, i, b, &prev);
        prev = b.clone();
    }
    for (i, t) in s.tracks.iter().enumerate() {
        track(&mut w, i, t);
    }
    w.zeros(2);
    let n_tracks = s.tracks.len();
    for bi in 0..s.bars.len() {
        for (ti, t) in s.tracks.iter().enumerate() {
            let n_strings = strings_of(t).len();
            match t.bars.get(bi) {
                Some(bar) => {
                    for vi in 0..2 {
                        let beats = bar.voices.get(vi).map(Vec::as_slice).unwrap_or(&[]);
                        voice(&mut w, beats, n_strings, vi);
                    }
                }
                None => {
                    for vi in 0..2 {
                        voice(&mut w, &[], n_strings, vi);
                    }
                }
            }
            // 换行标志：最后一小节最后一条音轨之后不写（与读法一致）
            if !(bi + 1 == s.bars.len() && ti + 1 == n_tracks) {
                w.u8(s.bars[bi].line_break as u8);
            }
        }
    }
    w.buf
}

fn strings_of(t: &GpTrack) -> Vec<i32> {
    if t.tuning.is_empty() {
        FALLBACK_TUNING.to_vec()
    } else {
        t.tuning.iter().copied().take(7).collect()
    }
}

fn info(w: &mut Writer, s: &GpScore) {
    for v in [&s.title, &s.subtitle, &s.artist, &s.album, &s.words, &s.music, &s.copyright, &s.tab_author, &s.instructions] {
        w.int_byte_size_string(v);
    }
    w.i32(s.notices.len() as i32);
    for n in &s.notices {
        w.int_byte_size_string(n);
    }
}

fn lyrics(w: &mut Writer, s: &GpScore) {
    let l = s.lyrics.as_ref();
    w.i32(l.map_or(0, |l| l.track as i32 + 1));
    for i in 0..5 {
        match l.and_then(|l| l.lines.get(i)) {
            Some((start, text)) => {
                w.i32(*start as i32 + 1);
                w.int_size_string(text);
            }
            None => {
                w.i32(1);
                w.int_size_string("");
            }
        }
    }
}

/// 页面设置：A4、边距（毫米）、比例 100%、页眉页脚全开，10 条模板照软件的缺省
fn page_setup(w: &mut Writer) {
    for v in [210, 297, 10, 10, 15, 10, 100] {
        w.i32(v);
    }
    w.i16(0x01ff);
    for t in [
        "%TITLE%",
        "%SUBTITLE%",
        "%ARTIST%",
        "%ALBUM%",
        "Words by %WORDS%",
        "Music by %MUSIC%",
        "Words & Music by %WORDSMUSIC%",
        "Copyright %COPYRIGHT%",
        "All Rights Reserved - International Copyright Secured",
        "Page %N%/%P%",
    ] {
        w.int_byte_size_string(t);
    }
}

fn channel_of(track: usize) -> (i32, usize, usize) {
    let (a, b) = CHANNEL_PAIRS[track % CHANNEL_PAIRS.len()];
    let port = (track / CHANNEL_PAIRS.len()) % 4;
    (port as i32 + 1, port * 16 + a, port * 16 + b)
}

/// 64 个 MIDI 通道（4 端口 × 16）：音色、音量、声像、合唱、混响、相位、颤音、两个空字节
fn midi_channels(w: &mut Writer, s: &GpScore) {
    let mut program = [25i32; 64]; // 钢弦吉他
    for (i, t) in s.tracks.iter().enumerate() {
        let (_, a, b) = channel_of(i);
        // 只画五线谱的音轨（人声、钢琴…）给钢琴音色
        let p = if t.show_tab { 25 } else { 0 };
        program[a] = p;
        program[b] = p;
    }
    for (c, p) in program.iter().enumerate() {
        w.i32(if c % 16 == 9 { 0 } else { *p });
        w.bytes(&[13, 8, 0, 0, 0, 0, 0, 0]);
    }
}

fn directions(w: &mut Writer, s: &GpScore) {
    let mut slots = [-1i16; 19];
    for (bi, b) in s.bars.iter().enumerate() {
        for j in &b.jumps {
            let slot = match j {
                GpJump::Mark(m) => MARK_SLOTS.iter().find(|(n, _)| n == m).map(|(_, k)| *k),
                GpJump::Direction(d) => JUMPS.iter().position(|x| x == d).map(|k| k + 5),
            };
            if let Some(k) = slot.filter(|k| slots[*k] < 0) {
                slots[k] = bi as i16 + 1;
            }
        }
    }
    for v in slots {
        w.i16(v);
    }
}

fn master_bar(w: &mut Writer, index: usize, b: &GpMasterBar, prev: &GpMasterBar) {
    if index > 0 {
        w.u8(0);
    }
    let mut flags = 0u8;
    let time_changed = b.num != prev.num || b.den != prev.den;
    if time_changed {
        flags |= 0x03;
    }
    if b.repeat_start {
        flags |= 0x04;
    }
    if b.repeat_end.is_some() {
        flags |= 0x08;
    }
    if b.alternates != 0 {
        flags |= 0x10;
    }
    if b.marker.is_some() {
        flags |= 0x20;
    }
    if b.key != prev.key {
        flags |= 0x40;
    }
    if b.double_bar {
        flags |= 0x80;
    }
    w.u8(flags);
    if time_changed {
        w.i8(b.num.clamp(1, 127) as i8);
        w.i8(b.den.clamp(1, 127) as i8);
    }
    if let Some(n) = b.repeat_end {
        w.i8(n.clamp(2, 127) as i8);
    }
    if let Some(m) = &b.marker {
        w.int_byte_size_string(m);
        w.bytes(&[255, 0, 0, 0]); // 红色
    }
    if b.key != prev.key {
        w.i8(b.key.0.clamp(-7, 7) as i8);
        w.i8(b.key.1 as i8);
    }
    if b.alternates != 0 {
        w.u8(b.alternates as u8);
    }
    if time_changed {
        // 符杠分组：按拍号的拍数均分（八分音符计）
        let eighths = (8 * b.num / b.den.max(1)).max(1);
        let per = if b.den >= 8 && b.num.is_multiple_of(3) { 3 } else { 2 };
        let groups: Vec<u8> = (0..4).map(|i| if (i as u32) < eighths.div_ceil(per) { per as u8 } else { 0 }).collect();
        w.bytes(&groups);
    }
    if b.alternates == 0 {
        w.u8(0);
    }
    w.u8(match b.triplet_feel {
        8 => 1,
        16 => 2,
        _ => 0,
    });
}

fn track(w: &mut Writer, index: usize, t: &GpTrack) {
    w.u8(0); // 5.00：每条音轨前一个空字节
    w.u8(t.percussion as u8);
    w.byte_size_string(&t.name, 40);
    let tuning = strings_of(t);
    w.i32(tuning.len() as i32);
    for i in 0..7 {
        w.i32(tuning.get(i).copied().unwrap_or(0));
    }
    let (port, a, b) = channel_of(index);
    w.i32(port);
    if t.percussion {
        w.i32(10);
        w.i32(10);
    } else {
        w.i32((a % 16) as i32 + 1);
        w.i32((b % 16) as i32 + 1);
    }
    w.i32(t.frets.clamp(1, 99));
    w.i32(t.capo.max(0));
    w.bytes(&[255, 0, 0, 0]); // 颜色
    let mut f2 = 0i16;
    if t.show_tab || !t.show_standard {
        f2 |= 0x0001;
    }
    if t.show_standard || !t.show_tab {
        f2 |= 0x0002;
    }
    w.i16(f2);
    w.u8(0); // 自动重音
    w.u8(0); // MIDI 音色库
    // RSE：人性化、3 个未知整数、12 个未知字节；音色（-1 = 不用 RSE）
    w.u8(0);
    w.zeros(12 + 12);
    w.i32(-1);
    w.i32(-1);
    w.i32(-1);
    w.i16(-1);
    w.u8(0);
}

fn voice(w: &mut Writer, beats: &[GpBeat], n_strings: usize, vi: usize) {
    if beats.is_empty() {
        // 空声部：第一声部补一拍休止，第二声部写一个空拍（软件自己存的就是这样）
        w.i32(1);
        let b = if vi == 0 { GpBeat { rest: true, duration: 1, ..GpBeat::default() } } else { GpBeat { empty: true, duration: 4, ..GpBeat::default() } };
        beat(w, &b, n_strings);
        return;
    }
    w.i32(beats.len() as i32);
    for b in beats {
        beat(w, b, n_strings);
    }
}

/// 音符种类 → 时值字节（-2 全音符 … 4 六十四分）
fn duration_byte(d: u32) -> i8 {
    (d.clamp(1, 64).ilog2() as i8) - 2
}

/// GP5 写得下的连音：只记 n，读法按 3→2、5–7→4、9–13→8 补 m
pub fn tuplet_n(t: Option<(u32, u32)>) -> Option<i32> {
    let (n, _) = t?;
    matches!(n, 3 | 5..=7 | 9..=13).then_some(n as i32)
}

fn has_beat_effects(b: &GpBeat) -> bool {
    b.wide_vibrato || b.fade_in || b.tap || b.slap || b.pop || b.whammy.is_some() || b.stroke_up.is_some() || b.pick.is_some()
}

fn beat(w: &mut Writer, b: &GpBeat, n_strings: usize) {
    let notes: Vec<&GpNote> = b.notes.iter().filter(|n| n.midi.is_none() && (1..=n_strings as u32).contains(&n.string)).collect();
    let rest = notes.is_empty();
    let tuplet = tuplet_n(b.tuplet);
    let mut flags = 0u8;
    if b.dots > 0 {
        flags |= 0x01;
    }
    if b.chord.is_some() {
        flags |= 0x02;
    }
    if b.text.is_some() {
        flags |= 0x04;
    }
    if has_beat_effects(b) {
        flags |= 0x08;
    }
    if b.tempo.is_some() {
        flags |= 0x10;
    }
    if tuplet.is_some() {
        flags |= 0x20;
    }
    if rest {
        flags |= 0x40;
    }
    w.u8(flags);
    if rest {
        w.u8(if b.empty { 0 } else { 2 });
    }
    w.i8(duration_byte(b.duration));
    if let Some(n) = tuplet {
        w.i32(n);
    }
    if let Some(c) = &b.chord {
        chord(w, c, n_strings);
    }
    if let Some(t) = &b.text {
        w.int_byte_size_string(t);
    }
    if has_beat_effects(b) {
        beat_effects(w, b);
    }
    if let Some(t) = b.tempo {
        mix_table(w, t);
    }
    let mut mask = 0u8;
    for n in &notes {
        mask |= 1 << (7 - n.string);
    }
    w.u8(mask);
    for s in 1..=7u32 {
        if let Some(n) = notes.iter().find(|n| n.string == s) {
            note(w, n, b);
        }
    }
    w.i16(0);
}

fn beat_effects(w: &mut Writer, b: &GpBeat) {
    let mut f1 = 0u8;
    let mut f2 = 0u8;
    if b.wide_vibrato {
        f1 |= 0x02;
    }
    if b.fade_in {
        f1 |= 0x10;
    }
    let slap = if b.tap {
        1
    } else if b.slap {
        2
    } else if b.pop {
        3
    } else {
        0
    };
    if slap != 0 {
        f1 |= 0x20;
    }
    if b.stroke_up.is_some() {
        f1 |= 0x40;
    }
    if b.whammy.is_some() {
        f2 |= 0x04;
    }
    if b.pick.is_some() {
        f2 |= 0x02;
    }
    w.u8(f1);
    w.u8(f2);
    if slap != 0 {
        w.i8(slap);
    }
    if let Some(c) = &b.whammy {
        bend(w, c);
    }
    if let Some(up) = b.stroke_up {
        // GP5：先「上」后「下」，值是扫弦速度（4 = 十六分）
        w.i8(if up { 4 } else { 0 });
        w.i8(if up { 0 } else { 4 });
    }
    if let Some(up) = b.pick {
        w.i8(if up { 1 } else { 2 });
    }
}

/// 曲线：类型（1 = 推弦）、最大幅度、点数，每点（位置 0–60、幅度 50 = 半音、颤音）
fn bend(w: &mut Writer, pts: &[(f64, f64)]) {
    w.u8(1);
    let peak = pts.iter().map(|p| p.1).fold(0.0f64, |a, v| if v.abs() > a.abs() { v } else { a });
    w.i32((peak * 50.0).round() as i32);
    w.i32(pts.len() as i32);
    for (pos, v) in pts {
        w.i32((pos.clamp(0.0, 1.0) * 60.0).round() as i32);
        w.i32((v * 50.0).round() as i32);
        w.u8(0);
    }
}

/// 只带速度的混音表（其余各项 -1 = 不变）
fn mix_table(w: &mut Writer, tempo: f64) {
    w.i8(-1); // 音色
    // RSE 音色：3 个整数、1 个短整数、1 字节（5.00 共 15 字节），再一个空字节
    w.i32(-1);
    w.i32(-1);
    w.i32(-1);
    w.i16(-1);
    w.u8(0);
    w.u8(0);
    for _ in 0..6 {
        w.i8(-1);
    }
    w.int_byte_size_string("");
    w.i32(tempo.round().max(1.0) as i32);
    w.u8(0); // 速度变化的过渡拍数
    w.u8(0); // 作用于全部音轨的标志
    w.i8(-1); // 哇音
}

fn chord(w: &mut Writer, c: &GpChord, n_strings: usize) {
    w.bool(true); // 新式
    w.u8(1); // 升号拼写
    w.zeros(3);
    w.zeros(3); // 根音、类型、扩展
    w.i32(-1); // 低音
    w.i32(0); // 调性
    w.u8(0); // 加音
    w.byte_size_string(&c.name, 22);
    w.zeros(3); // 五、九、十一度
    w.i32(c.first_fret.max(1));
    for i in 0..7 {
        let f = if i < n_strings { c.frets.get(i).copied().unwrap_or(-1) } else { -1 };
        w.i32(f);
    }
    let barres: Vec<&(i32, u32, u32)> = c.barres.iter().take(5).collect();
    w.u8(barres.len() as u8);
    for k in 0..3 {
        for i in 0..5 {
            let v = barres.get(i).map_or(0, |b| match k {
                0 => b.0,
                1 => b.1 as i32,
                _ => b.2 as i32,
            });
            w.u8(v.clamp(0, 255) as u8);
        }
    }
    w.bytes(&[1; 7]); // 省略音：各音都在
    w.u8(0);
    w.bytes(&[0xfe; 7]); // 指法：不标
    w.u8(0); // 不显示指法
}

fn note(w: &mut Writer, n: &GpNote, b: &GpBeat) {
    let mut flags = 0x20u8;
    if n.ghost {
        flags |= 0x04;
    }
    match n.accent {
        2 => flags |= 0x02,
        1 => flags |= 0x40,
        _ => {}
    }
    let velocity = b.dynamic.and_then(|d| DYNAMICS.iter().position(|x| *x == d));
    if velocity.is_some() {
        flags |= 0x10;
    }
    let fingers = n.left_finger.is_some() || n.right_finger.is_some();
    if fingers {
        flags |= 0x80;
    }
    let tremolo = n.tremolo_picking.or(b.tremolo_picking);
    let effects = n.bend.is_some() || n.hammer || n.let_ring || n.grace.is_some() || n.staccato || n.palm_mute || tremolo.is_some() || !n.slides.is_empty() || n.harmonic.is_some() || n.trill || n.vibrato;
    if effects {
        flags |= 0x08;
    }
    w.u8(flags);
    w.u8(if n.tie {
        2
    } else if n.dead {
        3
    } else {
        1
    });
    if let Some(v) = velocity {
        w.i8(v as i8 + 1);
    }
    w.i8(n.fret.clamp(0, 99) as i8);
    if fingers {
        w.i8(n.left_finger.map_or(-1, |v| v as i8));
        w.i8(n.right_finger.map_or(-1, |v| v as i8));
    }
    w.u8(0); // 第二标志
    if effects {
        note_effects(w, n, tremolo);
    }
}

fn note_effects(w: &mut Writer, n: &GpNote, tremolo: Option<u32>) {
    let mut f1 = 0u8;
    let mut f2 = 0u8;
    if n.bend.is_some() {
        f1 |= 0x01;
    }
    if n.hammer {
        f1 |= 0x02;
    }
    if n.let_ring {
        f1 |= 0x08;
    }
    if n.grace.is_some() {
        f1 |= 0x10;
    }
    if n.staccato {
        f2 |= 0x01;
    }
    if n.palm_mute {
        f2 |= 0x02;
    }
    if tremolo.is_some() {
        f2 |= 0x04;
    }
    if !n.slides.is_empty() {
        f2 |= 0x08;
    }
    if n.harmonic.is_some() {
        f2 |= 0x10;
    }
    if n.trill {
        f2 |= 0x20;
    }
    if n.vibrato {
        f2 |= 0x40;
    }
    w.u8(f1);
    w.u8(f2);
    if let Some(c) = &n.bend {
        bend(w, c);
    }
    if let Some(g) = &n.grace {
        w.u8(g.fret.clamp(0, 99) as u8);
        w.u8(6); // 力度 f
        w.u8(g.transition.min(3));
        // 时值字节 1/2/3 = 六十四分/三十二分/十六分（读法 1 << (7 - v)）
        w.u8((7 - g.duration.clamp(16, 64).ilog2()) as u8);
        w.u8(g.dead as u8);
    }
    if let Some(t) = tremolo {
        w.i8(match t {
            8 => 1,
            32 => 3,
            _ => 2,
        });
    }
    if !n.slides.is_empty() {
        let mut m = 0u8;
        for k in &n.slides {
            m |= match k {
                SlideKind::Shift => 0x01,
                SlideKind::Legato => 0x02,
                SlideKind::OutDown => 0x04,
                SlideKind::OutUp => 0x08,
                SlideKind::InFromBelow => 0x10,
                SlideKind::InFromAbove => 0x20,
                SlideKind::Other(_) => 0x01,
            };
        }
        w.u8(m);
    }
    if let Some(artificial) = n.harmonic {
        if artificial {
            // 人工泛音：类型 2 + 泛音的音级、升降、八度（高八度）
            w.i8(2);
            w.u8(((n.fret + 12).rem_euclid(12)) as u8);
            w.i8(0);
            w.u8(1);
        } else {
            w.i8(1);
        }
    }
    if n.trill {
        w.i8((n.fret + 2).clamp(0, 99) as i8); // 颤音的另一品：上方大二度
        w.i8(1); // 速度：十六分
    }
}
