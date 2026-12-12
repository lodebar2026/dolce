//! wasm 绑定。数据过边界一律 JSON 字符串（结构由 ts-rs 生成的类型说明），报错抛 `Error`，`message` 是 JSON：
//! `{"kind":"stale",…}` / `{"kind":"failure",…}`（同 `dolce_layout::EngineError`）。

mod book;
mod formats;
mod jianpu;
mod layout;
mod model;
mod omr;
mod textformats;
mod view;

use dolce_layout::{EngineError, UpdateRequest};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
fn start() {
    console_error_panic_hook::set_once();
}

/// 本 crate 的版本（门面核对载的是哪一份）。
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

fn engine_err(e: EngineError) -> JsValue {
    js_sys_error(&serde_json::to_string(&e).unwrap_or_default())
}

fn js_sys_error(message: &str) -> JsValue {
    // 不引 js-sys：`Error` 构造经 wasm-bindgen 的内建导入
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_name = Error)]
        fn make_error(message: &str) -> JsValue;
    }
    make_error(message)
}

/// 文档会话（`EngineSession` 的 wasm 侧）。
#[wasm_bindgen]
pub struct Session(dolce_layout::Session);

#[wasm_bindgen]
impl Session {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Session {
        Session(dolce_layout::Session::new())
    }

    /// `req` 是 `UpdateRequest` 的 JSON，回 `UpdateReply` 的 JSON。
    pub fn update(&mut self, req: &str) -> Result<String, JsValue> {
        let req: UpdateRequest = serde_json::from_str(req).map_err(|e| js_sys_error(&format!("UpdateRequest：{e}")))?;
        let r = self.0.update(req).map_err(engine_err)?;
        Ok(serde_json::to_string(&r).expect("序列化"))
    }

    pub fn page(&self, rev: u32, index: u32) -> Result<String, JsValue> {
        self.0.page(rev, index).map_err(engine_err)
    }

    pub fn emit(&self, rev: u32, target: &str) -> Result<String, JsValue> {
        self.0.emit(rev, target).map_err(engine_err)
    }
}

// ───────────────────────── 演唱顺序、断句、时间轴、MIDI（dolce-model::play）─────────────────────────
//
// 入参、回值都是 JSON（形状见 dolce-model::play 各输入 / 产物类型；编辑器侧编解码在 `score/play.ts`）。
// 不成立的输入（没有和弦的小节取时值等）抛 `Error`，message 是说明文字。

fn parse<T: serde::de::DeserializeOwned>(what: &str, json: &str) -> Result<T, JsValue> {
    serde_json::from_str(json).map_err(|e| js_sys_error(&format!("{what}：{e}")))
}

fn json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).expect("序列化")
}

fn play_err(e: dolce_model::play::PlayError) -> JsValue {
    js_sys_error(&e.0)
}

use dolce_model::play::{phrase, phraseinput, playorder, timeline};

#[wasm_bindgen(js_name = playOrderOf)]
pub fn play_order_of(parts: &str, jumps: &str) -> Result<String, JsValue> {
    let parts: Vec<playorder::PlayPart> = parse("parts", parts)?;
    let jumps: playorder::PlayJumps = parse("jumps", jumps)?;
    playorder::play_order_of(&parts, &jumps).map(|o| json(&o)).map_err(play_err)
}

/// 回 `PlayOrder` 的 JSON，或 `"null"`（`seq` 里的段落一个都不存在）
#[wasm_bindgen(js_name = sectionPlayOrder)]
pub fn section_play_order(parts: &str, jumps: &str, seq: &str, marks: &str) -> Result<String, JsValue> {
    let parts: Vec<playorder::PlayPart> = parse("parts", parts)?;
    let jumps: playorder::PlayJumps = parse("jumps", jumps)?;
    let seq: Vec<String> = parse("seq", seq)?;
    let marks: Vec<playorder::SectionMark> = parse("marks", marks)?;
    playorder::section_play_order(&parts, &jumps, &seq, &marks).map(|o| json(&o)).map_err(play_err)
}

#[wasm_bindgen(js_name = singPlayOrder)]
pub fn sing_play_order(parts: &str, marks: &str, pages: &str) -> Result<String, JsValue> {
    let parts: Vec<playorder::PlayPart> = parse("parts", parts)?;
    let marks: Vec<playorder::SectionMark> = parse("marks", marks)?;
    let pages: Vec<playorder::SingPassSpec> = parse("pages", pages)?;
    playorder::sing_play_order(&parts, &marks, &pages).map(|o| json(&o)).map_err(play_err)
}

/// `part0` 是 `PlayPart` 的 JSON 或 `"null"`
#[wasm_bindgen(js_name = playOrderFromSpec)]
pub fn play_order_from_spec(items: &str, part0: &str) -> Result<String, JsValue> {
    let items: Vec<playorder::RepeatSpecItem> = parse("items", items)?;
    let part0: Option<playorder::PlayPart> = parse("part0", part0)?;
    Ok(json(&playorder::play_order_from_spec(&items, part0.as_ref())))
}

#[wasm_bindgen(js_name = playOrderByVerses)]
pub fn play_order_by_verses(measure_count: f64, passes: f64) -> String {
    json(&playorder::play_order_by_verses(measure_count, passes))
}

/// `items` 只要各项的 `mid` / `end`
#[wasm_bindgen(js_name = unplayedMeasures)]
pub fn unplayed_measures(items: &str, measure_count: usize) -> Result<String, JsValue> {
    let items: Vec<playorder::PlayItem> = parse("items", items)?;
    Ok(json(&playorder::unplayed_measures(&items, measure_count)))
}

#[wasm_bindgen(js_name = buildTimeline)]
pub fn build_timeline(src: &str) -> Result<String, JsValue> {
    let src: timeline::PlaySource = parse("PlaySource", src)?;
    Ok(json(&timeline::build_timeline(&src)))
}

/// `opts` 是 `PlayOptions` 的 JSON 或 `"null"`
#[wasm_bindgen(js_name = toMidi)]
pub fn to_midi(src: &str, opts: &str, click: bool) -> Result<Vec<u8>, JsValue> {
    let src: timeline::PlaySource = parse("PlaySource", src)?;
    let opts: Option<timeline::PlayOptions> = parse("PlayOptions", opts)?;
    Ok(dolce_model::play::midi::to_midi(&src, opts.as_ref(), click))
}

#[wasm_bindgen(js_name = playTempo)]
pub fn play_tempo(tempo: f64, opts: &str) -> Result<f64, JsValue> {
    let opts: Option<timeline::PlayOptions> = parse("PlayOptions", opts)?;
    Ok(timeline::play_tempo(tempo, opts.as_ref()))
}

#[wasm_bindgen(js_name = partGain)]
pub fn part_gain(opts: &str, part: usize) -> Result<f64, JsValue> {
    let opts: Option<timeline::PlayOptions> = parse("PlayOptions", opts)?;
    Ok(timeline::part_gain(opts.as_ref(), part))
}

#[wasm_bindgen(js_name = computePhraseBreaks)]
pub fn compute_phrase_breaks(part: &str, opts: &str) -> Result<String, JsValue> {
    let part: phraseinput::PhrasePart = parse("PhrasePart", part)?;
    let opts: phrase::PhraseOptions = parse("PhraseOptions", opts)?;
    Ok(json(&phrase::compute_phrase_breaks(&part, &opts)))
}

#[wasm_bindgen(js_name = targetMeasForCells)]
pub fn target_meas_for_cells(part: &str, cells: f64) -> Result<f64, JsValue> {
    let part: phraseinput::PhrasePart = parse("PhrasePart", part)?;
    Ok(phrase::target_meas_for_cells(&part, cells))
}

/// 断句的逐和弦事实（`score/play.ts` 逐和弦取、在那边按和弦缓存）：`[主歌词, 标点分, 旋律键]`
#[wasm_bindgen(js_name = phraseChordFacts)]
pub fn phrase_chord_facts(chord: &str) -> Result<String, JsValue> {
    let c: phraseinput::PhraseChord = parse("PhraseChord", chord)?;
    Ok(json(&(phrase::main_lyric_text(&c), phrase::lyric_punct_score(&c), phrase::note_key_of(&c))))
}

/// 一行开头的旋律指纹（`chords` 是 `PhraseChord[]` 的 JSON）
#[wasm_bindgen(js_name = headFpOf)]
pub fn head_fp_of(chords: &str) -> Result<String, JsValue> {
    let cs: Vec<phraseinput::PhraseChord> = parse("PhraseChord[]", chords)?;
    let refs: Vec<&phraseinput::PhraseChord> = cs.iter().collect();
    Ok(phrase::head_fp_of(&refs))
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct LayoutOpIn {
    use_mid_breaks: Option<bool>,
    cells: f64,
    target_meas: f64,
    avoid_spans: bool,
    allow_pairs: Option<bool>,
    fit: Option<phrase::FitMetric>,
    ranges: Vec<(usize, usize)>,
}

/// 断句之后的那几步（门面 `score/play.ts::phraseLayoutOp`，判据在 `dolce_model::play::applybreaks`）：`op` 选哪一步，`breaks` 原地改后连同结果一起回
/// `{breaks, out}`。`op`：`describeLines` / `measureLines` / `applyCapacityCuts` / `tidyLineHeads` / `tidyLineTails` /
/// `mergePairsUniform` / `mergeSliverLines` / `chooseLineLayout`。
#[wasm_bindgen(js_name = phraseLayoutOp)]
pub fn phrase_layout_op(op: &str, part: &str, breaks: &str, opts: &str) -> Result<String, JsValue> {
    use dolce_model::play::applybreaks as ab;
    let part: phraseinput::PhrasePart = parse("PhrasePart", part)?;
    let mut b: phrase::PhraseBreaks = parse("PhraseBreaks", breaks)?;
    let o: LayoutOpIn = parse("LayoutOp", opts)?;
    let fit = o.fit.as_ref();
    let mid = o.use_mid_breaks.unwrap_or(true);
    // 回值逐个按结构体序列化（字段次序照声明）
    let out = match op {
        "describeLines" => json(&ab::describe_lines(&part, &b, mid)),
        "measureLines" => {
            let (width, widths) = ab::measure_lines(&part, &o.ranges, fit);
            json(&serde_json::json!({ "width": width, "widths": widths }))
        }
        "applyCapacityCuts" => {
            ab::apply_capacity_cuts(&part, &mut b, o.cells, &ab::CapacityOptions { target_meas: o.target_meas, use_mid_breaks: mid, avoid_spans: o.avoid_spans, fit });
            "null".into()
        }
        "tidyLineHeads" => json(&ab::tidy_line_heads(&part, &mut b, mid, o.cells, fit)),
        "tidyLineTails" => json(&ab::tidy_line_tails(&part, &mut b, mid, o.cells, fit)),
        "mergePairsUniform" => json(&ab::merge_pairs_uniform(&part, &mut b, mid)),
        "mergeSliverLines" => json(&ab::merge_sliver_lines(&part, &mut b, mid, o.cells, fit)),
        "chooseLineLayout" => json(&ab::choose_line_layout(&part, &mut b, o.cells, mid, o.allow_pairs.unwrap_or(true), fit)),
        _ => return Err(js_sys_error(&format!("phraseLayoutOp: 没有 {op}"))),
    };
    Ok(format!("{{\"breaks\":{},\"out\":{}}}", json(&b), out))
}

/// 乐句行 → 换页行号（1 基，按插入次序）
#[wasm_bindgen(js_name = pageBreakLines)]
pub fn page_break_lines(lines: usize, section_ends: Vec<u32>, page_lines: usize) -> Vec<u32> {
    let ends: Vec<usize> = section_ends.into_iter().map(|x| x as usize).collect();
    dolce_model::play::applybreaks::page_break_lines(lines, &ends, page_lines).into_iter().map(|x| x as u32).collect()
}

/// 演唱顺序项（每项 8 个数：mid, end, pass, skip, limit, endOfPass, sectionEntry, glueFrom）
fn walk_items(items: &[f64]) -> Vec<dolce_model::play::walk::WalkItem> {
    items
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| dolce_model::play::walk::WalkItem { mid: c[0], end: c[1], pass: c[2], skip: c[3], limit: c[4], end_of_pass: c[5] != 0.0, section_entry: c[6] != 0.0, glue_from: c[7] })
        .collect()
}

/// 逐遍走小节（门面 `jianpu/expand.ts::walkPlay`）：回扁平的步骤——放小节 `0, mid, pass, skip, limit, last, glue, 项下标`、换页 `1`、往回跳只换行 `2`
#[wasm_bindgen(js_name = walkPlay)]
pub fn walk_play(items: &[f64], jump_back: bool) -> Vec<f64> {
    use dolce_model::play::walk::Step;
    let mut out = Vec::new();
    for s in dolce_model::play::walk::walk_play(&walk_items(items), jump_back) {
        match s {
            Step::Measure { mid, pass, skip, limit, last, glue, item } => {
                out.extend([0.0, mid, pass, skip, limit, last as u8 as f64, glue as u8 as f64, item as f64]);
            }
            Step::PassEnd => out.push(1.0),
            Step::JumpBack => out.push(2.0),
        }
    }
    out
}

/// 投影档应有几遍（`countPasses`）
#[wasm_bindgen(js_name = countPasses)]
pub fn count_passes(items: &[f64]) -> usize {
    dolce_model::play::walk::count_passes(&walk_items(items))
}
