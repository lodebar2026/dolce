//! ABC 的临时记号（§4.2）：音名 + 记号是**绝对**的，记号管到本小节末、只管同音名同八度。
//! 读：音名 + 面上的记号 → 实际音高（`resolve_abc_pitches`），度数再由 `assign_degrees` 从音高推。
//! 写：简谱形状的来源（123 / 文本谱 / `.jpwabc`，只有度数）由 `with_abc_pitches` 在克隆上补实际音高、按 ABC 规则重定记号；
//! MusicXML 来源的面上记号按读回的文字次序重定（`with_abc_accidentals`：`&` 后一段的同名音不被前一段的记号带偏）。
//! 简谱的记号相对调号、按唱名延续（`jianpu::AccidentalCarry`），两边口径不同，换算只在这里；八度口径与 `jppitch` 同源，不另写一份。

use crate::base::js::num_to_string;
use crate::beatcheck::open_line_ends;
use crate::edit::key_alter;
use crate::jianpu::{acc_by_offset, assign_degrees, c_major, continues_measure, offset_by_acc, AccidentalCarry, TieCarry};
use crate::keyshift::key_fifths;
use crate::{Accidental, Element, Key, Measure, Pitch, Song};
use std::collections::HashMap;

/// 一小节里 ABC 记号的延续状态：同音名同八度 → 实际升降（`None` = 记了这个音名、但升降未知）
pub struct AbcCarry {
    alters: HashMap<String, Option<f64>>,
    fifths: f64,
}

fn slot(p: &Pitch) -> String {
    format!("{}{}", p.step.as_str(), num_to_string(p.octave))
}

impl AbcCarry {
    pub fn new(fifths: f64) -> AbcCarry {
        AbcCarry { alters: HashMap::new(), fifths }
    }

    fn expected(&self, p: &Pitch) -> f64 {
        self.alters.get(&slot(p)).copied().flatten().unwrap_or_else(|| key_alter(p.step.as_str(), self.fifths))
    }

    /// 读：面上的记号（没有就沿用本小节前面的，再没有就是调号）→ 实际升降（认不得的记号名给 `None`）
    pub fn sounding(&mut self, p: &Pitch, written: Option<&Accidental>) -> Option<f64> {
        let Some(w) = written else { return Some(self.expected(p)) };
        let alter = offset_by_acc(w);
        self.alters.insert(slot(p), alter);
        alter
    }

    /// 写：实际音高 → 面上要印的记号（与调号、本小节前面的都相同就不印）
    pub fn written(&mut self, p: &Pitch) -> Option<Accidental> {
        if p.alter == self.expected(p) {
            return None;
        }
        self.alters.insert(slot(p), Some(p.alter));
        acc_by_offset(p.alter)
    }
}

/// 逐小节走一首歌，回调收（第几个声部、小节、调号、要不要新起一份延续状态：拆开的后半接着前半）
pub fn each_measure(song: &mut Song, mut f: impl FnMut(usize, &mut Measure, &Key, bool)) {
    let song_key = song.key.clone().unwrap_or_else(c_major);
    // 跨行的小节（行尾没有小节线）写出来是一个小节
    let open_ends: Vec<Vec<bool>> = song.parts.iter().map(|p| open_line_ends(song, p)).collect();
    for (pi, part) in song.parts.iter_mut().enumerate() {
        let mut key = song_key.clone();
        for mi in 0..part.measures.len() {
            if let Some(k) = part.measures[mi].attrs.as_ref().and_then(|a| a.key.clone()) {
                key = k;
            }
            let prev = if mi > 0 { Some(&part.measures[mi - 1]) } else { None };
            let fresh = !continues_measure(prev, &part.measures[mi]) && !(mi > 0 && open_ends[pi][mi - 1]);
            f(pi, &mut part.measures[mi], &key, fresh);
        }
    }
}

/// ABC 读入：把音名 + 面上记号换成实际音高，再按简谱规则推度数
pub fn resolve_abc_pitches(song: &mut Song) {
    let mut carry = AbcCarry::new(0.0);
    each_measure(song, |_, m, key, fresh| {
        if fresh {
            carry = AbcCarry::new(key_fifths(key));
        }
        for el in m.elements.iter_mut() {
            let Element::Chord(c) = el else { continue };
            for n in c.notes.iter_mut() {
                let Some(p) = &n.pitch else { continue };
                let alter = carry.sounding(p, n.accidental.as_ref());
                // 认不得的记号名按 0 记（NaN 过不了 JSON；ABC 词法只产生五种记号，到不了）
                n.pitch.as_mut().unwrap().alter = alter.unwrap_or(0.0);
            }
        }
    });
    let key = song.key.clone().unwrap_or_else(c_major);
    for part in song.parts.iter_mut() {
        assign_degrees(part, &key);
    }
}

/// 有没有只给度数、没有绝对音高的音（简谱形状的来源）
fn has_degree_only(song: &Song) -> bool {
    song.parts.iter().any(|p| {
        p.measures.iter().any(|m| {
            m.elements.iter().any(|el| {
                el.as_chord().is_some_and(|c| c.notes.iter().any(|n| n.pitch.is_none() && n.degree.as_ref().is_some_and(|d| d.number > 0.0)))
            })
        })
    })
}

/// ABC 写出前：简谱形状的歌在克隆上补实际音高（按唱名延续），再按 ABC 规则重定面上的记号。已经带音高的歌原样返回
pub fn with_abc_pitches(src: &Song) -> std::borrow::Cow<'_, Song> {
    if !has_degree_only(src) {
        return std::borrow::Cow::Borrowed(src);
    }
    let mut song = src.clone();
    let mut jp = AccidentalCarry::default();
    let mut abc = AbcCarry::new(0.0);
    let mut ties: Vec<TieCarry> = vec![TieCarry::default(); song.parts.len()];
    each_measure(&mut song, |pi, m, key, fresh| {
        let k = Key { fifths: key_fifths(key), ..key.clone() };
        if fresh {
            jp = AccidentalCarry::default();
            abc = AbcCarry::new(k.fifths);
        }
        for el in m.elements.iter_mut() {
            let Element::Chord(c) = el else { continue };
            for n in c.notes.iter_mut() {
                let from_degree = n.degree.as_ref().filter(|d| d.number > 0.0).map(|d| {
                    let mut p = jp.pitch(d, &k);
                    ties[pi].apply(c.voice, d, n.tie.as_ref(), &mut p);
                    p
                });
                if n.pitch.is_none() {
                    n.pitch = from_degree;
                }
                let Some(p) = &n.pitch else { continue };
                n.accidental = abc.written(p);
            }
        }
    });
    std::borrow::Cow::Owned(song)
}

/// 声部按首次出现的先后归并后的元素下标（写出端 `voiceOrder` 同一个次序）
pub fn voice_grouped(m: &Measure) -> Vec<usize> {
    let mut groups: Vec<(f64, Vec<usize>)> = vec![];
    for (j, el) in m.elements.iter().enumerate() {
        let v = if el.voice() > 1.0 { el.voice() } else { 1.0 };
        match groups.iter_mut().find(|g| g.0 == v) {
            Some(g) => g.1.push(j),
            None => groups.push((v, vec![j])),
        }
    }
    groups.into_iter().flat_map(|g| g.1).collect()
}

/// MusicXML 读进来的歌（已带音高）写 ABC 前：面上的记号按 **ABC 读回的次序**重定（读回会带偏的补上，原有的照留）。在克隆上改
pub fn with_abc_accidentals(src: &Song) -> Song {
    let mut song = src.clone();
    let mut carry = AbcCarry::new(0.0);
    each_measure(&mut song, |_, m, key, fresh| {
        if fresh {
            carry = AbcCarry::new(key_fifths(key));
        }
        for j in voice_grouped(m) {
            let Element::Chord(c) = &mut m.elements[j] else { continue };
            if c.rest.is_some() {
                continue;
            }
            for n in c.notes.iter_mut() {
                let Some(p) = &n.pitch else { continue };
                if let Some(need) = carry.written(p) {
                    n.accidental = Some(need);
                }
            }
        }
    });
    song
}
