//! 改模型的编辑动作（编辑器经门面 `src/model/edit.ts` 调用）：`.musicxml` 在谱面上改谱走这里，改完经 `toxml` 整份重写。
//!
//! **纯模型**。每个动作返回改完要选中什么（`ModelEdit`，和弦按 id 给），调用方按「位置」（`ChordPos`）认回新读出的模型。
//! 要按对象记的（改过的小节、和弦对应的值）一律按 (曲, 声部, 小节, 下标) 记。
//!
//! 语义对齐文本格式那一路：唱名按调号换算、八度点不变；删音符就是删，不补休止；增时线 = 多一拍；
//! 小节线 = 把这一小节在光标处劈成两节（所有声部一起劈）。

use crate::doc::*;
use crate::jianpu::{degree_from_pitch, pitch_from_degree};
use crate::helpers::voice_length;
use crate::parts::{self, PartProps};
use crate::transcribe::{transcribe_score, TranscriptionOptions};
use crate::xmlsurface::Surface;
use crate::base::{js, Msg};
use std::collections::{HashMap, HashSet};

mod duration;
mod insert;
mod marks;
mod measure;
mod pitch;
#[cfg(test)]
mod tests;
pub use duration::*;
pub use insert::*;
pub use marks::*;
pub use measure::*;
pub use pitch::*;

// ───────────────────────── 定位 ─────────────────────────

/// 和弦的位置：第几首、第几声部、第几小节、`measure.elements` 里第几个
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChordLoc {
    pub si: usize,
    pub pi: usize,
    pub mi: usize,
    pub index: usize,
}

impl ChordLoc {
    pub fn song<'a>(&self, doc: &'a ScoreDoc) -> &'a Song {
        &doc.songs[self.si]
    }
    pub fn part<'a>(&self, doc: &'a ScoreDoc) -> &'a Part {
        &doc.songs[self.si].parts[self.pi]
    }
    pub fn measure<'a>(&self, doc: &'a ScoreDoc) -> &'a Measure {
        &doc.songs[self.si].parts[self.pi].measures[self.mi]
    }
    pub fn measure_mut<'a>(&self, doc: &'a mut ScoreDoc) -> &'a mut Measure {
        &mut doc.songs[self.si].parts[self.pi].measures[self.mi]
    }
    pub fn chord<'a>(&self, doc: &'a ScoreDoc) -> &'a Chord {
        match &self.measure(doc).elements[self.index] {
            Element::Chord(c) => c,
            _ => unreachable!("ChordLoc 指着和弦"),
        }
    }
    pub fn chord_mut<'a>(&self, doc: &'a mut ScoreDoc) -> &'a mut Chord {
        match &mut self.measure_mut(doc).elements[self.index] {
            Element::Chord(c) => c,
            _ => unreachable!("ChordLoc 指着和弦"),
        }
    }
    fn mkey(&self) -> (usize, usize, usize) {
        (self.si, self.pi, self.mi)
    }
}

pub fn locate(doc: &ScoreDoc, id: ElementId) -> Option<ChordLoc> {
    for (si, song) in doc.songs.iter().enumerate() {
        for (pi, part) in song.parts.iter().enumerate() {
            for (mi, measure) in part.measures.iter().enumerate() {
                // `findIndex` 找第一个同 id 的元素，是和弦才算
                if let Some(index) = measure.elements.iter().position(|e| e.id() == id) {
                    if matches!(measure.elements[index], Element::Chord(_)) {
                        return Some(ChordLoc { si, pi, mi, index });
                    }
                }
            }
        }
    }
    None
}

/// 某小节处生效的调号、拍号与每四分音符的 divisions。
#[derive(Clone, Debug)]
pub struct MeasureCtx {
    pub key: Key,
    pub time: Option<Time>,
    pub dpq: f64,
}

fn fifths_key(fifths: f64) -> Key {
    Key { fifths, mode: None, spelling: None, tonic_degree: None, display: None, explicit_accidentals: None, cancel: None }
}

pub fn measure_ctx(song: &Song, part: &Part, mi: usize) -> MeasureCtx {
    let mut key = song.key.clone().unwrap_or_else(|| fifths_key(0.0));
    let mut time = song.time.clone();
    let mut dpq = SIMPLE_DIVISIONS;
    for m in part.measures.iter().take(mi + 1) {
        if let Some(a) = &m.attrs {
            if let Some(k) = &a.key {
                key = k.clone();
            }
            if let Some(t) = &a.time {
                time = Some(t.clone());
            }
            if let Some(d) = a.divisions.filter(|d| *d != 0.0 && !d.is_nan()) {
                dpq = d;
            }
        }
    }
    MeasureCtx { key, time, dpq }
}

pub(crate) fn ctx_of(doc: &ScoreDoc, l: &ChordLoc) -> MeasureCtx {
    measure_ctx(l.song(doc), l.part(doc), l.mi)
}

/// 一个和弦的「位置」：重写再读回之后元素 id 会重编，按位置认回来。`ord` 是它在本小节本声线里是第几个和弦。
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChordPos {
    pub si: usize,
    pub pi: usize,
    pub mi: usize,
    pub voice: f64,
    pub ord: usize,
}

pub fn pos_of(doc: &ScoreDoc, id: ElementId) -> Option<ChordPos> {
    let l = locate(doc, id)?;
    let voice = l.chord(doc).voice;
    let ord =
        l.measure(doc).elements.iter().take(l.index).filter(|e| matches!(e, Element::Chord(c) if c.voice == voice)).count();
    Some(ChordPos { si: l.si, pi: l.pi, mi: l.mi, voice, ord })
}

pub fn chord_at_pos(doc: &ScoreDoc, p: &ChordPos) -> Option<ElementId> {
    let m = doc.songs.get(p.si)?.parts.get(p.pi)?.measures.get(p.mi)?;
    m.elements.iter().filter_map(|e| e.as_chord()).filter(|c| c.voice == p.voice).nth(p.ord).map(|c| c.id)
}

// ───────────────────────── 结果 ─────────────────────────

/// 改完要选中的：一串和弦（编辑模式）或某个和弦前 / 后的插入光标。
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelEdit {
    Select(Vec<ElementId>),
    CaretAfter(ElementId),
    CaretBefore(ElementId),
    Error(Msg),
    /// 挪了记号：选中这些，并告诉调用方挪到了哪
    Moved { select: Vec<ElementId>, moved: MovedMark },
    /// 声部与转记那几样的返回值：新声部下标（-1 = 没做）、成没成（1 / 0）、抄了几个字、转了几个音
    Number(f64),
}

pub(crate) fn err(key: &str) -> ModelEdit {
    ModelEdit::Error(Msg::new(key))
}

/// 动作改了模型之后要作废的表层（`xmlsurface`）
pub trait EditHooks {
    /// 音高变了：原文里这个和弦的符干方向、纵坐标作废
    fn forget_stem(&mut self, _ch: &Chord) {}
    /// 小节的内容变了：整曲的版面坐标作废
    fn forget_layout(&mut self, _song: &Song) {}
    /// 提示按界面语言的文字（缺省声部名等）；没给翻译时给键本身
    fn text(&self, m: &Msg) -> String {
        m.key.clone()
    }
}

/// 不挂表层
pub struct NoHooks;
impl EditHooks for NoHooks {}

impl EditHooks for Surface {
    fn forget_stem(&mut self, ch: &Chord) {
        self.forget_note_layout(ch);
    }
    fn forget_layout(&mut self, song: &Song) {
        self.drop_embedded_layout(song);
    }
}

// ───────────────────────── 动作 ─────────────────────────

pub(crate) fn chords_of(doc: &ScoreDoc, ids: &[ElementId]) -> Vec<ChordLoc> {
    ids.iter().filter_map(|&id| locate(doc, id)).collect()
}

pub(crate) fn ids_of(doc: &ScoreDoc, locs: &[ChordLoc]) -> Vec<ElementId> {
    locs.iter().map(|l| l.chord(doc).id).collect()
}

/// 改完音高的小节：临时记号重算印法，原文的符干方向作废。
pub(crate) fn touched(doc: &mut ScoreDoc, locs: &[ChordLoc], hooks: &mut dyn EditHooks) {
    let mut seen: HashSet<(usize, usize, usize)> = HashSet::new();
    for l in locs {
        hooks.forget_stem(l.chord(doc));
        // 弦乐器：改过音高的音让弦品跟上（`fingering.rs::refret`）
        if let Some(inst) = l.part(doc).strings.clone() {
            let tr = crate::fingering::part_transpose(l.part(doc));
            for n in &mut l.chord_mut(doc).notes {
                crate::fingering::refret(&inst, n, tr);
            }
        }
        if !seen.insert(l.mkey()) {
            continue;
        }
        let key = ctx_of(doc, l).key;
        respell_measure(l.measure_mut(doc), &key);
    }
}

/// 不同的曲（按首次出现的次序）
fn songs_of(locs: &[ChordLoc]) -> Vec<usize> {
    let mut v: Vec<usize> = vec![];
    for l in locs {
        if !v.contains(&l.si) {
            v.push(l.si);
        }
    }
    v
}

// ───────────────────────── 命令 ─────────────────────────

/// 一个编辑动作（JSON `{"op": "setDegree", …}`，`op` 与字段名同编辑器门面 `src/model/edit.ts` 的函数与参数名，改名两边一起改）。编辑器经 wasm `modelEdit` 按它发。
///
/// 反序列化：派生成外部标记的固有函数（`remote = "Self"`），`Deserialize` 手写成「`op` 标记 + 剩下的键」（`crate::base::tagged`）——
/// 派生的内部标记要先把对象读进缓冲，各变体里的 `Measure` 等整棵子树会多编一份反序列化代码。
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(remote = "Self", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EditCmd {
    SetDegree { ids: Vec<ElementId>, degree: f64 },
    ShiftOctave { ids: Vec<ElementId>, delta: f64 },
    ToggleAccidental { ids: Vec<ElementId>, acc: String },
    ToggleDot { ids: Vec<ElementId> },
    ScaleDuration { ids: Vec<ElementId>, factor: f64 },
    AddBeat { id: ElementId },
    InsertChord { anchor: InsertAnchor, degree: f64, dur: NewDuration },
    DeleteChords { ids: Vec<ElementId> },
    AddChordNote { id: ElementId, degree: f64 },
    RemoveChordNote { id: ElementId, index: usize },
    InsertInVoice { at: VoiceAt, voice: f64, degree: f64, dur: NewDuration, shown: Option<f64> },
    StepDegree { ids: Vec<ElementId>, delta: f64 },
    StepSemitone { ids: Vec<ElementId>, delta: f64 },
    ShiftSemitones { ids: Vec<ElementId>, n: f64 },
    TransposeScore { n: f64 },
    SetStep { ids: Vec<ElementId>, letter: String },
    SplitMeasure { after_id: ElementId },
    MergeMeasures { si: usize, mi: usize },
    SetBreakBefore { si: usize, mi: usize, kind: Option<BreakKind> },
    ToggleSlur { first_id: ElementId, last_id: ElementId },
    ToggleTie { id: ElementId },
    ToggleDeco { ids: Vec<ElementId>, kind: String },
    InsertMeasure { si: usize, mi: usize },
    DeleteMeasures { si: usize, from: usize, to: usize },
    SetKeyAt { si: usize, mi: usize, fifths: f64 },
    SetTimeAt { si: usize, mi: usize, beats: f64, beat_type: f64 },
    SetTempoAt { si: usize, mi: usize, bpm: f64 },
    SetBarKind { si: usize, mi: usize, kind: String },
    ToggleEnding { si: usize, from: usize, to: usize, n: f64 },
    ToggleJump { si: usize, mi: usize, kind: String },
    ToggleTuplet { ids: Vec<ElementId> },
    SetLyric { id: ElementId, verse: f64, text: String, hyphen: bool, extend: bool },
    SetHarmony { id: ElementId, text: String },
    SetDirectionText { id: ElementId, kind: String, text: String },
    PasteClip { anchor: InsertAnchor, items: Vec<ClipItem> },
    SetClefAt { si: usize, pi: usize, mi: usize, staff: f64, clef: Clef, reread: bool },
    RereadKeyAt { si: usize, mi: usize, fifths: f64 },
    MoveMarkEnd { kind: MarkType, start_id: ElementId, end_id: ElementId, which: String, delta: f64 },
    MoveDirection { r: DirRef, delta: f64, #[serde(default)] by_measure: bool, pair: Option<DirRef>, guard: Option<DirRef> },
    MoveHarmony { id: ElementId, delta: f64 },
    ShiftLyrics { id: ElementId, verse: f64, delta: f64, count: Option<f64> },
    ToggleGrace { ids: Vec<ElementId> },
    ToggleWedge { first_id: ElementId, last_id: ElementId, kind: WedgeType },
    ToggleOctaveShift { first_id: ElementId, last_id: ElementId, kind: String },
    RemoveNotation { id: ElementId, name: String },
    DeleteDirection { r: DirRef },
    InsertPitch { anchor: InsertAnchor, pitch: StepOctave, dur: NewDuration },
    SetPartProps { si: usize, pi: usize, props: PartProps },
    AddPart { si: usize, #[serde(default)] props: PartProps, at: Option<f64> },
    DuplicatePart { si: usize, pi: usize },
    DeletePart { si: usize, pi: usize },
    MovePart { si: usize, from: usize, to: usize },
    SplitByVoice { si: usize, pi: usize, #[serde(default)] props: PartProps },
    SplitByChord { si: usize, pi: usize, #[serde(default)] props: PartProps },
    MergeInto { si: usize, pi: usize, pj: usize },
    CopyLyrics { si: usize, from: usize, to: usize },
    SetFret { ids: Vec<ElementId>, fret: f64, index: Option<usize> },
    ShiftString { ids: Vec<ElementId>, delta: f64, index: Option<usize> },
    ToggleTechnique { ids: Vec<ElementId>, kind: String, index: Option<usize> },
    Transcribe { options: TranscriptionOptions },
}

impl crate::base::tagged::TaggedDe for EditCmd {
    const TAG: &'static str = "op";
    const NAME: &'static str = "EditCmd";
    fn fast<'de, D: serde::Deserializer<'de>>(tag: &str, d: D) -> Result<Self, D::Error> {
        EditCmd::deserialize(crate::base::tagged::TagEnum::new(tag, d))
    }
}

impl<'de> serde::Deserialize<'de> for EditCmd {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        crate::base::tagged::deserialize_tagged(d)
    }
}

/// 执行一个编辑动作
fn index(i: Option<usize>) -> ModelEdit {
    ModelEdit::Number(i.map_or(-1.0, |i| i as f64))
}

fn flag(b: bool) -> ModelEdit {
    ModelEdit::Number(if b { 1.0 } else { 0.0 })
}

pub fn apply(doc: &mut ScoreDoc, cmd: &EditCmd, hooks: &mut dyn EditHooks) -> ModelEdit {
    use EditCmd as C;
    match cmd {
        C::SetDegree { ids, degree } => set_degree(doc, ids, *degree, hooks),
        C::ShiftOctave { ids, delta } => shift_octave(doc, ids, *delta, hooks),
        C::ToggleAccidental { ids, acc } => toggle_accidental(doc, ids, acc, hooks),
        C::ToggleDot { ids } => toggle_dot(doc, ids, hooks),
        C::ScaleDuration { ids, factor } => scale_duration(doc, ids, *factor, hooks),
        C::AddBeat { id } => add_beat(doc, *id, hooks),
        C::InsertChord { anchor, degree, dur } => insert_chord(doc, anchor, *degree, *dur, hooks),
        C::DeleteChords { ids } => delete_chords(doc, ids, hooks),
        C::AddChordNote { id, degree } => add_chord_note(doc, *id, *degree, hooks),
        C::RemoveChordNote { id, index } => remove_chord_note(doc, *id, *index, hooks),
        C::InsertInVoice { at, voice, degree, dur, shown } => insert_in_voice(doc, at, *voice, *degree, *dur, hooks, shown.unwrap_or(*voice)),
        C::StepDegree { ids, delta } | C::StepSemitone { ids, delta } => {
            if matches!(cmd, C::StepDegree { .. }) {
                step_degree(doc, ids, *delta, hooks)
            } else {
                shift_semitones(doc, ids, *delta, hooks)
            }
        }
        C::ShiftSemitones { ids, n } => shift_semitones(doc, ids, *n, hooks),
        C::TransposeScore { n } => transpose_score(doc, *n, hooks),
        C::SetStep { ids, letter } => set_step(doc, ids, letter, hooks),
        C::SplitMeasure { after_id } => split_measure(doc, *after_id, hooks),
        C::MergeMeasures { si, mi } => merge_measures(doc, *si, *mi, hooks),
        C::SetBreakBefore { si, mi, kind } => set_break_before(doc, *si, *mi, kind.clone()),
        C::ToggleSlur { first_id, last_id } => toggle_slur(doc, *first_id, *last_id),
        C::ToggleTie { id } => toggle_tie(doc, *id),
        C::ToggleDeco { ids, kind } => toggle_deco(doc, ids, kind),
        C::InsertMeasure { si, mi } => insert_measure(doc, *si, *mi, hooks),
        C::DeleteMeasures { si, from, to } => delete_measures(doc, *si, *from, *to, hooks),
        C::SetKeyAt { si, mi, fifths } => set_key_at(doc, *si, *mi, *fifths, hooks),
        C::SetTimeAt { si, mi, beats, beat_type } => set_time_at(doc, *si, *mi, *beats, *beat_type, hooks),
        C::SetTempoAt { si, mi, bpm } => set_tempo_at(doc, *si, *mi, *bpm),
        C::SetBarKind { si, mi, kind } => set_bar_kind(doc, *si, *mi, kind),
        C::ToggleEnding { si, from, to, n } => toggle_ending(doc, *si, *from, *to, *n),
        C::ToggleJump { si, mi, kind } => toggle_jump(doc, *si, *mi, kind),
        C::ToggleTuplet { ids } => toggle_tuplet(doc, ids, hooks),
        C::SetLyric { id, verse, text, hyphen, extend } => set_lyric(doc, *id, *verse, text, *hyphen, *extend),
        C::SetHarmony { id, text } => set_harmony(doc, *id, text),
        C::SetDirectionText { id, kind, text } => set_direction_text(doc, *id, kind, text),
        C::PasteClip { anchor, items } => paste_clip(doc, anchor, items, hooks),
        C::SetClefAt { si, pi, mi, staff, clef, reread } => set_clef_at(doc, *si, *pi, *mi, *staff, clef, *reread, hooks),
        C::RereadKeyAt { si, mi, fifths } => reread_key_at(doc, *si, *mi, *fifths, hooks),
        C::MoveMarkEnd { kind, start_id, end_id, which, delta } => move_mark_end(doc, kind, *start_id, *end_id, which, *delta),
        C::MoveDirection { r, delta, by_measure, pair, guard } => move_direction(doc, *r, *delta, *by_measure, *pair, *guard),
        C::MoveHarmony { id, delta } => move_harmony(doc, *id, *delta),
        C::ShiftLyrics { id, verse, delta, count } => shift_lyrics(doc, *id, *verse, *delta, *count),
        C::ToggleGrace { ids } => toggle_grace(doc, ids, hooks),
        C::ToggleWedge { first_id, last_id, kind } => toggle_wedge(doc, *first_id, *last_id, kind),
        C::ToggleOctaveShift { first_id, last_id, kind } => toggle_octave_shift(doc, *first_id, *last_id, kind),
        C::RemoveNotation { id, name } => remove_notation(doc, *id, name),
        C::DeleteDirection { r } => delete_direction(doc, *r),
        C::InsertPitch { anchor, pitch, dur } => insert_pitch(doc, anchor, pitch, *dur, hooks),
        C::SetPartProps { si, pi, props } => {
            if let Some(song) = doc.songs.get_mut(*si) {
                parts::set_part_props(song, *pi, props);
            }
            ModelEdit::Select(vec![])
        }
        C::AddPart { si, props, at } => index(parts::add_part(doc, *si, props, *at, &*hooks)),
        C::DuplicatePart { si, pi } => index(parts::duplicate_part(doc, *si, *pi, &*hooks)),
        C::DeletePart { si, pi } => flag(parts::delete_part(doc, *si, *pi)),
        C::MovePart { si, from, to } => flag(parts::move_part(doc, *si, *from, *to)),
        C::SplitByVoice { si, pi, props } => index(parts::split_by_voice(doc, *si, *pi, props, &*hooks)),
        C::SplitByChord { si, pi, props } => index(parts::split_by_chord(doc, *si, *pi, props, &*hooks)),
        C::MergeInto { si, pi, pj } => flag(parts::merge_into(doc, *si, *pi, *pj)),
        C::CopyLyrics { si, from, to } => ModelEdit::Number(parts::copy_lyrics(doc, *si, *from, *to)),
        C::Transcribe { options } => ModelEdit::Number(transcribe_score(doc, options, hooks)),
        C::SetFret { ids, fret, index } => crate::tabedit::set_fret(doc, ids, *fret, *index, hooks),
        C::ShiftString { ids, delta, index } => crate::tabedit::shift_string(doc, ids, *delta, *index),
        C::ToggleTechnique { ids, kind, index } => crate::tabedit::toggle_technique(doc, ids, kind, *index),
    }
}
