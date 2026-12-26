//! 乐句分析：综合歌词标点 + 音乐信号（延长号/终止线/长音/休止/连线）与「重复旋律」结构，
//! 在小节边界上找乐句断点，并凑成不太稀疏也不太密的行长。
//!
//! 产物 `measure_breaks`（作为「新行起点」的小节下标，与 `Measure.newSystem` 同义）与 `mid_breaks`
//! （弱起谱里乐句尾——休止/长音——被并进下一小节时，改在该「行内」和弦后换行）。
//! 引用和弦一律用**拍平下标**（[`PhrasePart::flat_chords`] 的次序），门面按同样次序认回对象。
//!
//! 判据、常数、算式次序都是拿具体曲子调定的，改了先回归；注释里的曲目是病例、不是定阈值的依据。
// `!(x > 0)` 是有意的（NaN 也走否定分支）；下标循环保留，判据按下标前后看的地方多。
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::play::phraseinput::{PhraseChord, PhrasePart};
use crate::base::{js, Fraction};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const INF: f64 = f64::INFINITY;

// ───────────────────────── JS 数值口径的小工具 ─────────────────────────

/// `Math.max(a, b)`：有 NaN 就是 NaN（Rust 的 `f64::max` 会忽略 NaN）。
fn jmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if b > a {
        b
    } else {
        a
    }
}

/// `Math.min(a, b)`
fn jmin(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if b < a {
        b
    } else {
        a
    }
}

/// `Math.max(...xs)`（空为 -Infinity）
fn max_all(xs: impl IntoIterator<Item = f64>) -> f64 {
    xs.into_iter().fold(-INF, jmax)
}

/// `Math.min(...xs)`（空为 Infinity）
fn min_all(xs: impl IntoIterator<Item = f64>) -> f64 {
    xs.into_iter().fold(INF, jmin)
}

/// 数的 `a || b`：a 为 0 或 NaN 时取 b。
fn jor(a: f64, b: f64) -> f64 {
    if a != 0.0 && !a.is_nan() {
        a
    } else {
        b
    }
}

/// 按插入次序的 `Set<number>`（删除后再加会排到末尾，同 JS）。
#[derive(Default, Clone)]
struct OSet(Vec<usize>);

impl OSet {
    fn add(&mut self, v: usize) {
        if !self.0.contains(&v) {
            self.0.push(v);
        }
    }
    fn delete(&mut self, v: usize) {
        self.0.retain(|&x| x != v);
    }
}

/// 按插入次序的 `Map<number, V>`（`set` 已有的键原地改值，同 JS）。
struct OMap<K, V>(Vec<(K, V)>);

impl<K: PartialEq + Copy, V: Copy> OMap<K, V> {
    fn new() -> Self {
        OMap(Vec::new())
    }
    fn get(&self, k: K) -> Option<V> {
        self.0.iter().find(|e| e.0 == k).map(|e| e.1)
    }
    fn set(&mut self, k: K, v: V) {
        if let Some(e) = self.0.iter_mut().find(|e| e.0 == k) {
            e.1 = v;
        } else {
            self.0.push((k, v));
        }
    }
}

// ───────────────────────── 对外类型 ─────────────────────────

/// 一个和弦的自然横向区间。`x1b`：后面紧跟小节线时含这条线的右缘——引擎折行量到行末小节线，
/// **只在与版心宽比「放不放得下」时用它**（`fitSpan`），行长匀度、行宽比、过短判据照旧量到音为止（`x1`）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub x0: f64,
    pub x1: f64,
    #[serde(default)]
    pub x1b: Option<f64>,
}

/// **「一行放不放得下」的真实判据**（`dolce_layout::book::scenedraw::measure_book_spans` 量出来的）。
///
/// 用户口径：**「不要算格数，真实坐标排一遍，放不下再补刀」**。格数是近似——同样 30 格，歌词字多的行、
/// 带八度点与附点的行都更宽；照它判，排版器会在断点之外**又折一刀**，而成书重排（`dolce_layout::book::rebuild`）的容量收敛循环
/// 随后把容量越收越小（064《啊！圣善夜》本来 7 行的方案被一路收成 9 行 13 格）。
/// `spans` 与排版器折行用的是同一把尺子，且**与断点无关**，所以整首量一次，补刀/合并反复试都能用。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(deny_unknown_fields)]
pub struct FitMetric {
    /// 版心宽度。
    pub width: f64,
    /// 按拍平下标：每个和弦的自然横向区间（量不到为 None）。
    #[serde(default)]
    pub spans: Vec<Option<Span>>,
}

impl FitMetric {
    /// 拍平下标 `i` 处和弦的区间：越界或没量到都是 None。
    pub(crate) fn span(&self, i: i64) -> Option<Span> {
        if i < 0 {
            return None;
        }
        self.spans.get(i as usize).copied().flatten()
    }
}

/// 一个**可落刀的乐句子句断点**（`PhraseBreaks.cuts` 的元素）。断句本身选哪些断点由 DP 做完了，
/// 这张表是给**补刀层**看的：「一行排不下、非得在它内部再切一刀」时，哪些位置有乐句凭据、各值多少分。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[serde(deny_unknown_fields)]
pub struct CutCandidate {
    /// 在该和弦（拍平下标）**之后**断行。
    pub chord: usize,
    pub mi: usize,
    /// 收在小节线上（写 `measure_breaks`）；否则是行内断点（写 `mid_breaks`）。
    pub is_last: bool,
    /// 断点强度 − 行首罚（`scoreAt` − `headPenalty`），**可以是负的**。
    pub score: f64,
    /// 在这里断，下一行的开头与前面某一行的开头是同一段旋律吗——是的话公共前缀有多长（比到 12 个音封顶）。0 = 不是。
    /// 原书的分行大量是「平行乐句各自成行、对齐着排」，而强度分里平行只值 2 分（144《求圣灵吹我》、168《爱喜乐生命》）。
    pub parallel: f64,
    /// 这里是不是**句末**（`isSentenceEnd` 的口径，不受「短分句减半」影响）。强度分分不出句号与逗号
    /// （168「忧愁不再。」的句号被折成 3，输给了「心底，」的 10 分），补刀那一层要的正是「落在句号上」。
    pub end: bool,
}

/// 断句结果。各集合按插入次序（同 JS 的 `Set`）；`capacityCuts` 由补刀层写，这里不产（留空）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[serde(deny_unknown_fields)]
pub struct PhraseBreaks {
    /// 小节边界换行：在该下标小节前起新行
    pub measure_breaks: Vec<usize>,
    /// 行内换行：在该和弦（拍平下标；乐句尾休止/长音）之后换行，不加小节线
    pub mid_breaks: Vec<usize>,
    /// 段落（Intro/Verse/Chorus/Coda…）起点的小节下标：这些小节前不但换行，还**另起一页**。`measure_breaks` 是其超集。
    pub section_starts: Vec<usize>,
    /// 段界落在小节内部（弧闭合处）时的断点和弦：在该和弦后换行**并另起一页**。`mid_breaks` 是其超集。
    pub section_cut_chords: Vec<usize>,
    /// 是否已为「副歌起点」安排了段界（含弱起顺延）。
    pub refrain_cut: bool,
    /// **全部候选断点**（按位置升序，含落在小节中间的那些），给容量补刀用（`play::applybreaks`）。
    pub cuts: Vec<CutCandidate>,
    /// **不许删的断点**（小节下标）：跳转记号（Fine / D.C. / D.S. / To Coda）所在的小节末、转调与前奏之后。
    pub forced: Vec<usize>,
    /// **容量补刀落下的断点**（`applybreaks::apply_capacity_cuts` 写，两种键按插入次序混排）：
    /// 小节前（`measure`）或和弦后（`chord`）。断句本身不产，`describe_lines` 据此给 `LineInfo.from_cut` 打记号。
    #[serde(default)]
    pub capacity_cuts: Vec<CapKey>,
}

/// `PhraseBreaks.capacity_cuts` 的键：小节下标（在它之前起新行）或和弦拍平下标（在它之后起新行）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CapKey {
    Measure(usize),
    Chord(usize),
}

/// 行长参数。默认值是拿具体曲子调出来的，**别随手改默认**；成书排版按需收紧。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase", default)]
pub struct PhraseOptions {
    pub target_meas: Option<f64>,
    pub min_meas: Option<f64>,
    pub max_meas: Option<f64>,
    pub max_sentence_meas: Option<f64>,
    /// 一行最多几格。**成书排版按纸张宽度算**（版心宽 ÷ 音符步距）。
    pub max_cells: Option<f64>,
    pub max_sentence_cells: Option<f64>,
    /// 断点强度的权重。调大 = 更看重「断在乐句真正收尾的地方」。
    pub break_weight: Option<f64>,
    /// 「很短的分句」的字数上限：从上一个标点起唱了这么几个字以内，句末标点的分**减半**（默认 0 = 关；成书传 5）。
    pub short_sentence_words: Option<f64>,
    /// 重复段边界是否**按重复长度加分**（默认 false = 一律 +8；成书打开，015《赞美真神》）。
    pub repeat_len_bonus: Option<bool>,
    /// `maxCells` 的单位是不是**排版器数出来的「个数」**（音符与增时线各算一个；成书那条路，378《主耶稣我爱祢》）。
    pub cells_are_items: Option<bool>,
    /// 「别把一句话的最后一小截甩到下一行开头」的权重（0 = 关；成书打开，419《人生崎岖路》）。
    pub tail_weight: Option<f64>,
    /// **摊匀行长**的权重（0 = 关）。开着时出几种方案再评分选优（成书打开）。
    pub even_weight: Option<f64>,
    /// 多排一行的代价（`evenWeight > 0` 时的方案评分用）。默认 20。
    pub row_cost: Option<f64>,
    /// **「放得下」当平局裁判的容差**（070《天使歌唱》的 0.85 分之差）。默认 0 = 关。
    pub fit_slack: Option<f64>,
    /// **行数多的方案优先**：与最优方案差在这个数以内就选行数最多的那套（0 = 关）。
    pub more_rows_slack: Option<f64>,
    /// **平行乐句开头**在断点强度里值多少分（默认 8：平行句更优先于标点）。
    pub parallel_score: Option<f64>,
    /// **真实坐标**；给了就按真实宽度判放不放得下，没给退回按格数估。
    pub fit: Option<FitMetric>,
    /// 「末两行别一长一短」的权重（125《主名至宝》、404）。默认 1；0 = 关。
    pub last_pair_weight: Option<f64>,
    /// **断句只看内容**（成书那条路开着）：与纸张有关的分都不算，版心宽度只剩「超容量是硬约束」。
    pub content_only: Option<bool>,
    /// 跳转记号（Fine / D.C. / D.S. / To Coda）所在的小节下标：这些地方**要高优先级断开**（096）。
    pub jump_measures: Option<Vec<usize>>,
    /// **平行乐句开头**的加分（0 = 关；成书传 6）。
    pub parallel_weight: Option<f64>,
    /// **行末收在长音上**的加分（0 = 关；成书传 4，061《坚固保障》）。
    pub tail_long_weight: Option<f64>,
    /// 行长代价的权重（默认 1；成书由容量折算目标时调小）。
    pub len_weight: Option<f64>,
    /// **一页排几行**（0 = 不管分页；编辑器/PPT 传 4）：第一遍 DP 之后补一道「把末页排满」（001《圣哉，圣哉，圣哉》）。
    pub page_lines: Option<f64>,
}

mod choose;
mod ctx;
mod prep;
mod signals;
#[cfg(test)]
mod tests;

use ctx::*;
pub use signals::*;

// ───────────────────────── 断句 ─────────────────────────

/// 计算乐句断点（wasm 导出 `computePhraseBreaks`）。
///
/// 次序：前处理建 `Ctx`（`prep`）→ 重复边界、平行乐句 → 候选断点与段界 → DP 前缀量 → 强制断行 → 按段界切段 →
/// 第一遍 DP → 末页排满 → 多方案选优（`choose`）→ 回溯。各步读写的中间量都在 `Ctx` 上，次序不能换。
pub fn compute_phrase_breaks(part: &PhrasePart, opts: &PhraseOptions) -> PhraseBreaks {
    let mut out = PhraseBreaks::default();
    let Some((mut cx, repeat_edges)) = prep::build_ctx(part, opts) else { return out };
    cx.set_repeat_breaks(&repeat_edges);
    cx.find_parallel_heads();

    let mut cand = cx.candidates();
    let (section_cut_idx, refrain_cut) = cx.section_cut_idx();
    prep::add_section_cands(&mut cand, &section_cut_idx);
    let mut section_starts = OSet::default();
    let mut section_cut_chords = OSet::default();
    let section_cuts = cx.section_cuts(&cand, &section_cut_idx, &mut section_starts, &mut section_cut_chords);
    cx.set_prefix(cand);

    let mut forced = OSet::default();
    let forced_cuts = cx.forced_cuts(&mut forced);
    cx.set_seg_cuts(&section_cuts, &forced_cuts);
    let cx = cx; // 往下只读

    // 第一遍：contentOnly 下 `lenW = 0`，纯按内容断
    let mut next_b = cx.run_dp(&|_| cx.target_meas, if cx.content_only { 0.0 } else { cx.len_weight });
    let page_lines = opts.page_lines.unwrap_or(0.0);
    if page_lines > 0.0 {
        next_b = cx.fill_last_page(next_b, page_lines);
    }
    if cx.even_weight > 0.0 {
        next_b = cx.pick_plan(next_b, &section_cuts, opts.fit_slack.unwrap_or(0.0), opts.more_rows_slack.unwrap_or(0.0));
    }

    if cx.content_only {
        next_b = cx.with_double_bar_cuts(next_b, &mut forced);
    }

    out.cuts = cx.cut_candidates();
    let (measure_breaks, mid_breaks) = cx.line_breaks(&next_b);
    out.measure_breaks = measure_breaks.0;
    out.mid_breaks = mid_breaks.0;
    out.section_starts = section_starts.0;
    out.section_cut_chords = section_cut_chords.0;
    out.refrain_cut = refrain_cut;
    out.forced = forced.0;
    out
}
