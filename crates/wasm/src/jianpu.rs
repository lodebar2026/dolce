//! 简谱语义层（`dolce_model::jianpu`、`jppitch`、`harmony`）与 `.ss` 解析（`dolce_engrave::style::ss`）的绑定。
//! 编辑器侧原先各有一份 TS 实现（唱名推算、临时记号延续、和弦原文、`.ss` 解析器），两份一漂移屏幕上的唱名就和写出端对不上；
//! 现在 TS 只留门面（`src/model/jianpu.ts`、`src/score/jppitch.ts`、`src/style/ss.ts`），口径只在 Rust 一份。
//!
//! 改写声部 / 曲子度数的两个函数不回整份文档，只回逐音的度数（按 小节 → 元素 → 和弦音 的次序，不动的音为 `null`），
//! 门面按同样次序写回原对象（对象身份不变：选区、点选都按对象认）。

use dolce_model::doc::{Accidental, Degree, Element, Harmony, Key, Part, Pitch, Song};
use dolce_model::{harmony, jianpu, jppitch};
use serde_json::json;
use wasm_bindgen::prelude::*;

use crate::model::{parse, to_json};

/// 逐和弦音收度数（次序见模块头）。
fn degrees_of<'a>(parts: impl Iterator<Item = &'a Part>, keep: impl Fn(&dolce_model::doc::Note) -> bool) -> Vec<Option<&'a Degree>> {
    let mut out = Vec::new();
    for p in parts {
        for m in &p.measures {
            for el in &m.elements {
                if let Element::Chord(c) = el {
                    out.extend(c.notes.iter().map(|n| if keep(n) { n.degree.as_ref() } else { None }));
                }
            }
        }
    }
    out
}

/// `assignDegrees`：按绝对音高重算一个声部的度数与面上的临时记号。回逐音度数（没有音高的为 null）
#[wasm_bindgen(js_name = jianpuAssignDegrees)]
pub fn jianpu_assign_degrees(part: &str, key: &str) -> Result<String, JsValue> {
    let mut part: Part = parse("Part", part)?;
    let key: Key = parse("Key", key)?;
    jianpu::assign_degrees(&mut part, &key);
    Ok(to_json(&degrees_of(std::iter::once(&part), |n| n.pitch.is_some())))
}

/// `fillDegreesFromPitch`：用绝对音高补出度数（已有度数的不动）。回逐音度数（本来就有、或没有音高的为 null）
#[wasm_bindgen(js_name = jianpuFillDegrees)]
pub fn jianpu_fill_degrees(song: &str) -> Result<String, JsValue> {
    let mut song: Song = parse("Song", song)?;
    let had: Vec<bool> = degrees_of(song.parts.iter(), |_| true).iter().map(Option::is_some).collect();
    jianpu::fill_degrees_from_pitch(&mut song);
    let now = degrees_of(song.parts.iter(), |_| true);
    let out: Vec<Option<&Degree>> = now.into_iter().zip(had).map(|(d, h)| if h { None } else { d }).collect();
    Ok(to_json(&out))
}

fn accidental(s: Option<String>) -> Option<Accidental> {
    s.map(|s| Accidental::parse(&s))
}

/// `degreeFromPitch`
#[wasm_bindgen(js_name = jianpuDegreeFromPitch)]
pub fn jianpu_degree_from_pitch(pitch: &str, key: &str, acc: Option<String>) -> Result<String, JsValue> {
    let p: Pitch = parse("Pitch", pitch)?;
    let k: Key = parse("Key", key)?;
    Ok(to_json(&jianpu::degree_from_pitch(&p, &k, accidental(acc))))
}

/// `pitchFromDegree`：休止（0）回 undefined
#[wasm_bindgen(js_name = jianpuPitchFromDegree)]
pub fn jianpu_pitch_from_degree(degree: &str, key: &str) -> Result<Option<String>, JsValue> {
    let d: Degree = parse("Degree", degree)?;
    let k: Key = parse("Key", key)?;
    Ok(jianpu::pitch_from_degree(&d, &k).map(|p| to_json(&p)))
}

/// `keySpelling`：`modeTonic` 为真时小调取关系小调主音（ABC `K:Am`）
#[wasm_bindgen(js_name = jianpuKeySpelling)]
pub fn jianpu_key_spelling(key: &str, mode_tonic: bool) -> Result<String, JsValue> {
    let k: Key = parse("Key", key)?;
    Ok(jianpu::key_spelling(&k, mode_tonic))
}

/// 结构化和弦 → 文本（`unicode`：升降号印 `♯♭`，否则 `#`/`b`）
#[wasm_bindgen(js_name = harmonyText)]
pub fn harmony_text(h: &str, unicode: bool) -> Result<String, JsValue> {
    let h: Harmony = parse("Harmony", h)?;
    Ok(harmony::harmony_to_text(&h, unicode))
}

/// 一小节里按唱名延续的临时记号状态（`dolce_model::jianpu::AccidentalCarry`）。入参、回值都是 JSON。
#[wasm_bindgen]
#[derive(Default)]
pub struct JpAccidentalCarry(jianpu::AccidentalCarry);

#[wasm_bindgen]
impl JpAccidentalCarry {
    #[wasm_bindgen(constructor)]
    pub fn new() -> JpAccidentalCarry {
        JpAccidentalCarry::default()
    }

    /// 这个音要印的记号（不用印回 undefined）
    pub fn mark(&mut self, pitch: &str, key: &str) -> Result<Option<String>, JsValue> {
        let (p, k): (Pitch, Key) = (parse("Pitch", pitch)?, parse("Key", key)?);
        Ok(self.0.mark(&p, &k).map(|a| a.as_str().to_owned()))
    }

    /// 照面上的记号读回会不会读偏；会就回要改印的记号
    pub fn repair(&mut self, degree: &str, actual: &str, key: &str) -> Result<Option<String>, JsValue> {
        let (d, p, k): (Degree, Pitch, Key) = (parse("Degree", degree)?, parse("Pitch", actual)?, parse("Key", key)?);
        Ok(self.0.repair(&d, &p, &k).map(|a| a.as_str().to_owned()))
    }

    /// 度数（带面上的记号）→ 音高，并更新延续状态
    pub fn pitch(&mut self, degree: &str, key: &str) -> Result<String, JsValue> {
        let (d, k): (Degree, Key) = (parse("Degree", degree)?, parse("Key", key)?);
        Ok(to_json(&self.0.pitch(&d, &k)))
    }
}

/// 简谱数字 → 音高拼写 `{step, alter, octave}`（`step` 认不得时缺）
#[wasm_bindgen(js_name = jpPitch)]
pub fn jp_pitch(digit: f64, jp_octave: f64, fifths: f64) -> String {
    let p = jppitch::jp_pitch(digit, jp_octave, fifths);
    json!({ "step": p.step, "alter": p.alter, "octave": p.octave }).to_string()
}

/// 调号下某音级（C=0…B=6）的升降
#[wasm_bindgen(js_name = jpKeyAlter)]
pub fn jp_key_alter(step_idx: f64, fifths: f64) -> f64 {
    jppitch::key_alter(step_idx, fifths)
}

/// 主音的音级（C=0…B=6）
#[wasm_bindgen(js_name = jpTonicStep)]
pub fn jp_tonic_step(fifths: f64) -> f64 {
    jppitch::tonic_step(fifths)
}

/// 主音字母为 B 的调降一个八度（《简谱通用规范》23–24 页）
#[wasm_bindgen(js_name = jpTonicOctaveShift)]
pub fn jp_tonic_octave_shift(fifths: f64) -> f64 {
    jppitch::jp_tonic_octave_shift(fifths)
}

/// `.ss` → 规则 `[{when?, set}]`；写错抛 `Error`（`message` 是 `行:列 说明`）
#[wasm_bindgen(js_name = ssParse)]
pub fn ss_parse(src: &str) -> Result<String, JsValue> {
    dolce_engrave::style::ss::parse_ss(src).map(|r| to_json(&r)).map_err(|e| crate::js_sys_error(&e.message))
}
