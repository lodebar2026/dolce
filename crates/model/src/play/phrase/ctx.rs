//! 断句一次运行的中间量（`Ctx`）与 DP、方案评分、爬山等读这些中间量的方法。

#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use super::*;


#[derive(Clone, Copy)]
pub(super) struct CInfo<'a> {
    pub(super) chord: &'a PhraseChord,
    pub(super) mi: usize,
    pub(super) is_last: bool,
    /// 是小节里的第一个和弦
    pub(super) is_first: bool,
    pub(super) pos: f64,
}

pub(super) struct EndingGroup {
    pub(super) start_mi: usize,
    pub(super) end_mi: usize,
    pub(super) dur: f64,
    pub(super) cells: f64,
    pub(super) cells_int: f64,
}

#[derive(Clone, Copy)]
pub(super) enum CutKey {
    Dur,
    Cells,
    CellsInt,
}

/// 往候选行数表里加一档（去重、不收 < 1 的）。
pub(super) type AddOption = dyn Fn(&mut Vec<Vec<f64>>, Vec<f64>);

/// 一套方案：分、断点表、行数。
#[derive(Clone)]
pub(super) struct Plan {
    pub(super) score: f64,
    pub(super) nb: Vec<i64>,
    pub(super) rows: f64,
}

/// 方案评分里的一行（见 `quality`）。
pub(super) struct Row {
    pub(super) keys: Vec<String>,
    pub(super) dur: f64,
    pub(super) tonic: bool,
    pub(super) fits: bool,
    pub(super) par: f64,
}

/// 平行乐句：比到第几个音为止。
pub(super) const PARALLEL_MAX: usize = 16;
/// 至少这么多个音一样才算平行。
pub(super) const PARALLEL_MIN: f64 = 4.0;
/// **够当「乐句在此收尾」的凭据**要重合这么多个音（169《全新的你》的 `m14·` 只重合 7 个音、不够）。
pub(super) const PARALLEL_STRONG: f64 = 8.0;
pub(super) const BASE_BREAK: f64 = 8.0;
/// contentOnly 下把断点强度归一化到 `[0, BASE_BREAK]` 的分母（要盖得住最强的断点，实测 24 分上下）。
pub(super) const CONTENT_BASE_BREAK: f64 = 24.0;
pub(super) const CROSSED_END_PUNCT_COST: f64 = 4.0;
pub(super) const SPLIT_SHORT_SENTENCE_COST: f64 = 24.0;
/// 后面剩不下这么多格的不强制断（018、497 的 Fine 临近曲末）。
pub(super) const FORCED_CUT_TAIL_CELLS: f64 = 8.0;
/// 最长的一行超过版心这么多倍 = 断句层撂挑子了。
pub(super) const ABDICATE_RATIO: f64 = 1.5;
/// 方案评分里「断点弱度」相对「行长匀度」的权重（contentOnly）。
pub(super) const BREAK_QUALITY_WEIGHT: f64 = 8.0;
/// 末两行「短的 ÷ 长的」低于此就开始罚（与 line-check 的 D8 同一个 0.6）。
pub(super) const LAST_PAIR_QUALITY_RATIO: f64 = 0.6;
pub(super) const LAST_PAIR_QUALITY_WEIGHT: f64 = 60.0;
/// 最短的那一行（末行除外）不到中位数的这个比例就开始罚。
pub(super) const SHORT_OUTLIER_RATIO: f64 = 0.6;
pub(super) const OUTLIER_WEIGHT: f64 = 60.0;
/// 逐点爬山：最多爬几轮、爬前几套方案。
pub(super) const HILL_ROUNDS: usize = 2;
pub(super) const HILL_PLANS: usize = 8;
/// 爬山至少要赚这么多分才认（355、020 只赚了不到 1 分就被挪坏；171 是 16.7 → 2.0）。
pub(super) const HILL_MIN_GAIN: f64 = 10.0;
/// 段内最短行 ÷ 最长行的下限，爬山的硬闸（与 line-check 的 D8 同一个 0.5）。
pub(super) const D8_RATIO: f64 = 0.5;
/// **行末收在主音上**的加分（次要；061《坚固保障》）。
pub(super) const TAIL_TONIC_WEIGHT: f64 = 2.0;
/// 候选方案那几遍 DP 的行长权重（不是评分，只是「让 DP 真能排出指定的行数」；374《跟随救主》、070《天使歌唱》）。
pub(super) const RUN_WITH_LEN_WEIGHT: f64 = 2.0;

/// 断句一次运行（[`compute_phrase_breaks`]）的全部中间量。
pub(super) struct Ctx<'a> {
    // 选项
    pub(super) target_meas: f64,
    pub(super) min_meas: f64,
    pub(super) max_meas: f64,
    pub(super) max_sentence_meas: f64,
    pub(super) max_cells: f64,
    pub(super) max_sentence_cells: f64,
    pub(super) len_weight: f64,
    pub(super) repeat_len_bonus: bool,
    pub(super) break_weight: f64,
    pub(super) last_pair_weight: f64,
    pub(super) even_weight: f64,
    pub(super) tail_weight: f64,
    pub(super) cells_are_items: bool,
    pub(super) content_only: bool,
    pub(super) jump_meas: Vec<usize>,
    pub(super) parallel_weight: f64,
    pub(super) tail_long_weight: f64,
    pub(super) row_cost: f64,
    pub(super) parallel_score: f64,
    pub(super) fit: Option<&'a FitMetric>,
    pub(super) min_cells: f64,

    pub(super) measures: &'a [crate::play::phraseinput::PhraseMeasure],
    pub(super) n: usize,
    pub(super) k: usize,
    pub(super) chords_per: Vec<Vec<&'a PhraseChord>>,
    pub(super) lyr_per: Vec<String>,
    pub(super) flat: Vec<CInfo<'a>>,
    pub(super) ok_end: Vec<i64>,
    pub(super) ok_start: Vec<i64>,
    pub(super) tie_from: Vec<i64>,
    pub(super) depth_after: Vec<i64>,
    pub(super) punct_after: Vec<f64>,
    pub(super) end_after: Vec<bool>,
    pub(super) carried_from: Vec<i64>,
    pub(super) carried_away: Vec<bool>,
    pub(super) repeat_break_idx: HashMap<usize, f64>,
    pub(super) in_ending: Vec<bool>,
    pub(super) ending_last: Vec<bool>,
    pub(super) ending_groups: Vec<EndingGroup>,
    pub(super) pickup_std: f64,
    pub(super) opening_rest: f64,
    pub(super) parallel_len: Vec<f64>,

    // 候选与 DP
    pub(super) cand: Vec<usize>,
    pub(super) m: usize,
    pub(super) ends: Vec<f64>,
    pub(super) idx_at: Vec<i64>,
    pub(super) cells_upto: Vec<f64>,
    pub(super) cells_int_upto: Vec<f64>,
    pub(super) dur_upto: Vec<f64>,
    pub(super) end_punct_upto: Vec<f64>,
    pub(super) cuts: Vec<usize>,
}

impl<'a> Ctx<'a> {
    /// 重复边界之后若紧跟一个**长音 tie/slur 组**（`…3 5 |(5--- |5) 0…`），那是上一乐句的延音收尾 → 顺延到该弧闭合之后。
    pub(super) fn advance_past_long_tie(&self, from: usize) -> usize {
        let k = self.k;
        let mut idx = from;
        while idx + 1 < k && self.ok_start[idx + 1] > 0 && self.flat[idx + 1].chord.beats >= 2.0 {
            let mut j = idx + 1;
            while j < k && self.depth_after[j] != 0 {
                j += 1;
            }
            if j >= k || j == idx {
                break;
            }
            idx = j;
        }
        idx
    }

    /// 重复段的起句常是**弱起**（009《荣耀归与至高神》的「天上众军」）：往前找最多两个短音，那里若有句读标点就把边界移过去。
    pub(super) fn retreat_to_punct(&self, from: usize) -> usize {
        let mut j = from as i64 - 1;
        while j >= 0 && from as i64 - j <= 2 {
            let ju = j as usize;
            if self.depth_after[ju] != 0 {
                break;
            }
            if self.punct_after[ju] > 0.0 {
                return ju;
            }
            if self.flat[ju].chord.beats > 1.0 {
                break;
            }
            j -= 1;
        }
        from
    }

    /// 一行（flat 下标区间 `[i0, i1]`）里要减掉的「后几房」的量（158《一件礼物》末行含两个房）。
    pub(super) fn ending_cut(&self, i0: i64, i1: i64, key: CutKey) -> f64 {
        if self.ending_groups.is_empty() || i0 > i1 {
            return 0.0;
        }
        let a = self.flat[i0 as usize].mi;
        let b = self.flat[i1 as usize].mi;
        let mut v = 0.0;
        for g in &self.ending_groups {
            if a <= g.start_mi && b >= g.end_mi {
                v += match key {
                    CutKey::Dur => g.dur,
                    CutKey::Cells => g.cells,
                    CutKey::CellsInt => g.cells_int,
                };
            }
        }
        v
    }

    /// 断点之后那一行是不是「照本曲的起唱样式」起头（144《求圣灵吹我》六句全从小节头上的短休止起唱）。
    pub(super) fn starts_like_song(&self, idx: usize) -> bool {
        if !(self.opening_rest > 0.0) {
            return false;
        }
        let Some(nx) = self.flat.get(idx + 1) else { return false };
        if !nx.chord.rest || !nx.is_first {
            return false;
        }
        (dur_of(nx.chord) - self.opening_rest).abs() < 0.01
    }

    /// 在 idx 之后换行的话，下一行的**行首残小节**有多长（时值）。
    pub(super) fn head_dur_after(&self, idx: usize) -> f64 {
        let Some(nx) = self.flat.get(idx + 1) else { return 0.0 };
        let mut head = 0.0;
        let mut j = idx + 1;
        while j < self.k && self.flat[j].mi == nx.mi {
            head += dur_of(self.flat[j].chord);
            if self.flat[j].is_last {
                break;
            }
            j += 1;
        }
        head
    }

    /// 往前最近一个有词的和弦（含 idx 本身）；没有为 -1。
    pub(super) fn prev_word(&self, idx: usize) -> i64 {
        let mut j = idx as i64;
        while j >= 0 && main_lyric_text(self.flat[j as usize].chord).is_empty() {
            j -= 1;
        }
        j
    }

    /// **断点之后那一行的行首长什么样**——不好看就罚（罚而不是禁）：
    ///   (a) 行首残小节里一个音符都没有（020）；(b) 行首残小节与本曲的弱起不一样长（372/402）；
    ///   (c) 行首是「带句读标点的长音」（373《跟随我》）；以及 (b2)(b3)(d)(e)(g)，见各条。
    pub(super) fn head_penalty(&self, idx: usize) -> f64 {
        let k = self.k;
        let Some(nx) = self.flat.get(idx + 1).copied() else { return 0.0 };
        let head = self.head_dur_after(idx);
        let mut has_note = false;
        let mut j = idx + 1;
        while j < k && self.flat[j].mi == nx.mi {
            if !self.flat[j].chord.rest {
                has_note = true;
            }
            if self.flat[j].is_last {
                break;
            }
            j += 1;
        }
        let partial = !nx.is_first;
        let mut s = 0.0;
        if !has_note && partial {
            s += 12.0;
        }
        // (b) 行首是**半拍及以下的休止**：与本曲的弱起一样长就不罚。凑成整拍的也不罚（403，只在成书那条路）。
        let head_rest = if nx.chord.rest { dur_of(nx.chord) } else { 0.0 };
        let song_open = self.starts_like_song(idx);
        let head_whole = self.content_only && head_rest > 0.0 && head_rest <= 0.5 && (head - js::round(head)).abs() < 0.01;
        if head_rest > 0.0 && head_rest <= 0.5 && (head - self.pickup_std).abs() > 0.01 && !song_open && !head_whole {
            s += 8.0;
        }
        // (b3) **各行的行首残小节要一样长**（363《倾听我的心》）：只罚比标准弱起短的；断点本身是句读落点时挪不动、不罚
        // （459《让我们在主里常喜乐》；拖腔也算挪不动，J29；休止挪得动，363 的 `0_`）。
        let fc = self.flat[idx].chord;
        let tail_stuck = lyric_punct_score(fc) > 0.0 || (self.punct_after[idx] > 0.0 && !fc.rest && main_lyric_text(fc).is_empty());
        if self.content_only && self.pickup_std > 0.0 && head > 0.0 && head < self.pickup_std - 0.01 && !tail_stuck {
            s += 12.0;
        }
        // (b2) **句末标点之后的那个休止是上一句唱完的收气，该留在上一行**（077「历风霜；」）；
        // 正好凑成本曲标准弱起的除外（363）。
        if self.content_only
            && nx.chord.rest
            && lyric_punct_score(fc) > 0.0
            && !(self.pickup_std > 0.0 && (head - self.pickup_std).abs() < 0.01)
            && !song_open
            && !head_whole
        {
            s += 8.0;
        }
        // (g) **断点落在「无词的拖腔」上、而拖腔所属的那个字没有标点收尾** → 词被劈开（077「殷｜勤」）。
        if self.content_only && !nx.chord.rest && main_lyric_text(fc).is_empty() && !fc.rest {
            let j = self.prev_word(idx);
            if j >= 0 && lyric_punct_score(self.flat[j as usize].chord) == 0.0 {
                s += 8.0;
            }
        }
        // (c) **行首那个字带着句读标点**而上一行自己没收尾（077「厌弃难当；」）；长音起头再加重。
        // 断点落在拖腔上时往前追到真正的字（131、142：两个标点之间只有一个字的不罚）。
        let prev_word_punct = {
            let j = self.prev_word(idx);
            if j < 0 {
                0.0
            } else {
                lyric_punct_score(self.flat[j as usize].chord)
            }
        };
        if self.content_only && lyric_punct_score(nx.chord) > 0.0 && prev_word_punct == 0.0 {
            s += 8.0;
        }
        if nx.chord.beats >= 2.0 && lyric_punct_score(nx.chord) > 0.0 && prev_word_punct == 0.0 {
            s += 10.0;
        }
        // (e) **行末别只挂着下一句的头一两个字**（062《神的保护》）。
        if self.tail_weight > 0.0 {
            let mut words = 0;
            let mut j = idx as i64;
            while j >= 0 {
                let ju = j as usize;
                if self.punct_after[ju] == 6.0 {
                    if words >= 1 {
                        s += self.tail_weight * 8.0;
                    }
                    break;
                }
                let c = self.flat[ju].chord;
                // 断点本身落在长音上不算数；再往前遇上长音就停——那是乐句真正的落点。
                if ju < idx && c.beats >= 2.0 {
                    break;
                }
                if !c.rest && !main_lyric_text(c).is_empty() {
                    words += 1;
                }
                if words > 2 {
                    break;
                }
                j -= 1;
            }
        }
        let tail_max = self.max_cells * 0.35;
        // (d) **别把一句话的最后一小截甩到下一行开头**（419「却成了祝福。」）。断点落在「带标点的长音」上不成立
        // （068「兴起！」），断点本身就是句末也不成立（020「啊！」）。距离量到最后那个字为止、不算拖腔（158「机会难留。」）。
        let strong_end = self.punct_after[idx] > 0.0 && fc.beats >= 2.0;
        let sentence_end_here = if self.content_only { self.end_after[idx] } else { self.punct_after[idx] == 6.0 };
        if self.tail_weight > 0.0 && !strong_end && !sentence_end_here {
            let mut run = 0.0;
            let mut run_word = 0.0;
            for j in idx + 1..k {
                run += cells_of(self.flat[j].chord);
                if !main_lyric_text(self.flat[j].chord).is_empty() {
                    run_word = run;
                }
                if run_word > tail_max {
                    break;
                }
                // 「是不是句末」要问 `endAfter`（158 的短句分被折半）
                let is_end = if self.content_only { self.end_after[j] } else { self.punct_after[j] == 6.0 };
                if is_end && j < k - 1 {
                    // 分量跟着 `punctAfter` 走（短呼语句只罚一半，020）
                    let w = if self.content_only { self.punct_after[j] / 6.0 } else { 1.0 };
                    s += self.tail_weight * 10.0 * (1.0 - run_word / tail_max) * w;
                    break;
                }
            }
        }
        s
    }

    /// 从 flat 的第 i 个音起头的旋律键（先跳掉行首的休止，最多取 `PARALLEL_MAX` 个）。
    pub(super) fn head_keys_from(&self, i: i64) -> Vec<String> {
        let k = self.k as i64;
        let mut j = i;
        while j < k && self.flat[j as usize].chord.rest {
            j += 1;
        }
        let mut keys = Vec::new();
        let mut t = j;
        while t < k && keys.len() < PARALLEL_MAX {
            keys.push(note_key_of(self.flat[t as usize].chord));
            t += 1;
        }
        keys
    }

    /// 在 idx 之后断行的话，下一行的开头与别处重合了几个音（0 = 不平行）。
    /// **要求断点本身先是个像样的乐句收尾**（096「哈利｜路亚」的坑）。
    pub(super) fn parallel_at(&self, idx: usize) -> f64 {
        if !(self.parallel_weight > 0.0) || idx + 1 >= self.k {
            return 0.0;
        }
        let c = self.flat[idx].chord;
        if !(self.punct_after[idx] > 0.0 || c.beats >= 2.0 || c.rest || c.fermata) {
            return 0.0;
        }
        self.parallel_len[idx + 1]
    }

    pub(super) fn starts_parallel(&self, idx: usize) -> bool {
        self.parallel_at(idx) >= PARALLEL_MIN
    }

    pub(super) fn strong_parallel(&self, idx: usize) -> bool {
        self.parallel_at(idx) >= PARALLEL_STRONG
    }

    /// **这里像不像一个乐句落点**（不含平行奖励）。候选池按它收人，见 `score_at`。
    pub(super) fn score_base(&self, idx: usize) -> f64 {
        let n = self.n;
        let ci = self.flat[idx];
        let c = ci.chord;
        let mut s = self.punct_after[idx]; // 句号 6 / 逗号 4（已顺延到 slur/tie/休止 收尾）
        if c.fermata {
            s += 5.0;
        }
        if c.beats >= 2.0 {
            s += 4.0; // 长音收尾
        }
        // 标点是从前面那个长音顺延过来的（`5--- 0_`）：长音的分要带过来（372《跟随耶稣》第 2/4 行）
        if self.carried_from[idx] >= 0 && self.flat[self.carried_from[idx] as usize].chord.beats >= 2.0 {
            s += 4.0;
        }
        // **休止本身就是乐句的气口**：成书那条路按长短给分、八分休止也算；编辑器那条路维持 +1。
        if c.rest {
            s += if self.content_only {
                if c.beams == 0.0 {
                    4.0
                } else {
                    2.0
                }
            } else if c.beams == 0.0 {
                1.0
            } else {
                0.0
            };
        }
        // **前奏/间奏与唱段的交界**（028《全然向祢》）：无词段够长（≥2 个整小节）
        if ci.is_last && self.lyr_per[ci.mi].is_empty() && ci.mi + 1 < n && !self.lyr_per[ci.mi + 1].is_empty() {
            let mut run = 0;
            let mut j = ci.mi as i64;
            while j >= 0 && self.lyr_per[j as usize].is_empty() && run < INTRO_MIN_MEAS {
                run += 1;
                j -= 1;
            }
            if run >= INTRO_MIN_MEAS {
                s += 6.0;
            }
        }
        // 圆滑线/连音线刚收尾：弱信号；收的是长音就把长音的分带过来。
        if self.ok_end[idx] > 0 {
            s += 1.0;
            let st = self.tie_from[idx];
            if st >= 0 && self.flat[st as usize].chord.beats >= 2.0 {
                s += 4.0;
            }
        }
        // **转调之前断开**（144《求圣灵吹我》）
        if ci.is_last && ci.mi + 1 < n && self.measures[ci.mi + 1].key_change {
            s += 10.0;
        }
        // **反复段的开头也尽量断开**（009《荣耀归与至高神》）
        if ci.is_last && ci.mi + 1 < n && self.measures[ci.mi + 1].repeat_forward {
            s += 8.0;
        }
        if ci.is_last {
            let m = &self.measures[ci.mi];
            let bl = m.barline.as_deref();
            if m.repeat_backward || bl == Some("light-heavy") || bl == Some("light-light") {
                s += 5.0;
            }
            // 房收尾：房整体不可拆，房的末尾就是天然的换行处
            if self.ending_last[ci.mi] {
                s += 6.0;
            }
        }
        // 重复段边界**优先作行首/行末**（封顶 10；成书那条路要求先是个真正的乐句收尾，299）
        let rep = self.repeat_break_idx.get(&idx).copied();
        let rep_is_end = self.punct_after[idx] > 0.0 || c.rest || c.fermata || self.ok_end[idx] > 0;
        if let Some(rep) = rep {
            let full = if self.repeat_len_bonus { jmin(10.0, 6.0 + rep) } else { 8.0 };
            s += if self.content_only && !rep_is_end { 2.0 } else { full };
        }
        // 跳转记号所在小节末**高优先级断开**（+10）
        if ci.is_last && self.jump_meas.contains(&ci.mi) {
            s += 10.0;
        }
        s
    }

    /// **断在这里有多好**（= 乐句凭据 + 平行奖励）。平行分只影响「在几个候选之间挑谁」，不影响「有哪些候选」。
    pub(super) fn score_at(&self, idx: usize) -> f64 {
        self.score_base(idx) + if self.starts_parallel(idx) { self.parallel_score } else { 0.0 }
    }

    /// 段界断点若落在**八分及更短的休止**上（新段弱起的起拍留白）→ 回退到休止之前。
    pub(super) fn retreat_past_pickup_rest(&self, at: usize) -> usize {
        // 休止本身就收在小节线上时**不回退**（020《向主歌唱》第 4 行）
        if self.flat[at].is_last {
            return at;
        }
        let mut idx = at as i64;
        while idx >= 0 && self.flat[idx as usize].chord.rest && self.flat[idx as usize].chord.beams > 0.0 {
            idx -= 1;
        }
        if !(idx >= 0 && idx != at as i64 && self.depth_after[idx as usize] == 0) {
            return at;
        }
        let idx = idx as usize;
        // 回退之后的行首残小节要与本曲的弱起一样长，否则不退（337《活着为耶稣》）
        if self.content_only
            && self.pickup_std > 0.0
            && (self.head_dur_after(idx) - self.pickup_std).abs() > 0.01
            && (self.head_dur_after(at) - self.pickup_std).abs() < 0.01
        {
            return at;
        }
        idx
    }

    /// 这个音收了句：句末分记在它身上，或顺延到了紧跟的休止上（446《迦勒看见主》「虑？」）。
    pub(super) fn ends_sentence_at(&self, i: usize) -> bool {
        self.punct_after[i] == 6.0
            || (self.carried_away[i]
                && self.carried_from.get(i + 1).copied() == Some(i as i64)
                && self.punct_after.get(i + 1).copied() == Some(6.0))
    }

    /// 段界落在句末字上时，同一小节里紧跟的四分及以上休止是这一句的收气，一并留在上一段（446）。
    pub(super) fn past_breath_rest(&self, idx: usize) -> usize {
        if self.flat[idx].chord.rest || !self.ends_sentence_at(idx) {
            return idx;
        }
        let k = self.k;
        let mut end = idx;
        while end + 1 < k
            && self.flat[end + 1].mi == self.flat[idx].mi
            && self.flat[end + 1].chord.rest
            && self.flat[end + 1].chord.beams == 0.0
            && self.depth_after[end + 1] == 0
        {
            end += 1;
        }
        end
    }

    pub(super) fn around_section_pickup(&self, at0: usize) -> usize {
        self.past_breath_rest(self.section_pickup_at(at0))
    }

    /// 段落标题/反复线与真实歌词段界错开 1~2 个短音：向两侧找最近句号（「脚步」、135、491、446、「立定心志」）。
    pub(super) fn section_pickup_at(&self, at0: usize) -> usize {
        let k = self.k;
        let at = self.retreat_past_pickup_rest(at0);
        let mut leading = 0;
        let mut idx = at + 1;
        while idx < k && idx <= at + 3 {
            let c = self.flat[idx].chord;
            if !c.rest {
                leading += 1;
            }
            if self.ends_sentence_at(idx) && leading > 0 && leading <= 2 {
                return idx;
            }
            if c.beats > 1.0 || leading > 2 {
                break;
            }
            idx += 1;
        }
        let mut pickup = 0;
        let mut idx = at as i64;
        while idx >= 0 && at as i64 - idx <= 3 {
            let iu = idx as usize;
            if self.punct_after[iu] == 6.0 && pickup > 0 && pickup <= 3 {
                return iu;
            }
            let c = self.flat[iu].chord;
            if c.beats > 1.0 {
                break;
            }
            if !c.rest {
                pickup += 1;
            }
            if pickup > 3 {
                break;
            }
            idx -= 1;
        }
        at
    }

    pub(super) fn cells_between(&self, a: usize, b: usize) -> f64 {
        let ia = self.idx_at[a];
        let ib = self.idx_at[b];
        self.cells_upto[(ib + 1) as usize] - self.cells_upto[(ia + 1) as usize] - self.ending_cut(ia + 1, ib, CutKey::Cells)
    }

    /// **容量那一档要按「整格」数**（378《主耶稣我爱祢》）。
    pub(super) fn cells_int_between(&self, a: usize, b: usize) -> f64 {
        if self.cells_are_items {
            let ia = self.idx_at[a];
            let ib = self.idx_at[b];
            self.cells_int_upto[(ib + 1) as usize] - self.cells_int_upto[(ia + 1) as usize] - self.ending_cut(ia + 1, ib, CutKey::CellsInt)
        } else {
            self.cells_between(a, b)
        }
    }

    /// 一行有多长，**按时值算**（Σ `Chord.duration`）。
    pub(super) fn dur_between(&self, a: usize, b: usize) -> f64 {
        let ia = self.idx_at[a];
        let ib = self.idx_at[b];
        self.dur_upto[(ib + 1) as usize] - self.dur_upto[(ia + 1) as usize] - self.ending_cut(ia + 1, ib, CutKey::Dur)
    }

    /// **「是不是句末」要问 `endAfter`**（成书那条路；374《跟随救主》段 2 的短句）。
    pub(super) fn is_sentence_end_at(&self, i: usize) -> bool {
        if self.content_only {
            self.end_after[i]
        } else {
            self.punct_after[i] == 6.0
        }
    }

    pub(super) fn crossed_end_punct(&self, a: usize, b: usize) -> f64 {
        self.end_punct_upto[self.idx_at[b] as usize] - self.end_punct_upto[(self.idx_at[a] + 1) as usize]
    }

    /// 在 b 处断行要付的代价（不含行长）：乐句信号越强越便宜，段末（b == hi）不付；一律非负（068、175、355）。
    pub(super) fn break_cost(&self, b: usize, hi: usize) -> f64 {
        if b == hi {
            return 0.0;
        }
        let ci = self.cand[b - 1];
        let sc = self.score_at(ci);
        let base = if self.content_only {
            jmax(0.0, BASE_BREAK * (1.0 - sc / CONTENT_BASE_BREAK))
        } else {
            jmax(0.0, BASE_BREAK - sc * self.break_weight)
        };
        // 连一点乐句信号都没有的小节线也不该白拿（355《你已否祷告》）
        let no_evidence = if self.content_only && sc < 1.0 { 3.0 } else { 0.0 };
        base + no_evidence + (if self.flat[ci].is_last || sc >= 4.0 { 0.0 } else { 6.0 }) + self.head_penalty(ci)
    }

    /// 行长代价（软惩罚）。contentOnly 下只剩行长目标那一项（由调用方决定 `len_w`）。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn len_cost(&self, meas: f64, cells: f64, seg_end: bool, max_cells: f64, max_meas: f64, target: f64, len_w: f64, cells_int: f64) -> f64 {
        let co = self.content_only;
        len_w * (meas - target).powi(2)
            + (if !co && meas > max_meas { (meas - max_meas).powi(2) * 40.0 } else { 0.0 })
            + (if !co && cells_int > max_cells { (cells_int - max_cells).powi(2) * 8.0 } else { 0.0 })
            + (if !co && seg_end && meas < self.min_meas { (self.min_meas - meas).powi(2) * 10.0 } else { 0.0 })
            + (if !co && seg_end && cells < self.min_cells { (self.min_cells - cells).powi(2) } else { 0.0 })
    }

    /// 跑一遍 DP。`target_for(s)` 给第 s 段的行长目标（小节数），`len_w` 是行长代价的权重。回 `nextB`。
    pub(super) fn run_dp(&self, target_for: &dyn Fn(usize) -> f64, len_w: f64) -> Vec<i64> {
        let m = self.m;
        let cuts = &self.cuts;
        let ends = &self.ends;
        let mut dp = vec![INF; m + 1];
        let mut next_b = vec![-1i64; m + 1];
        dp[m] = 0.0;
        let mut s = cuts.len() - 1;
        while s >= 1 {
            let lo = cuts[s - 1];
            let hi = cuts[s];
            let target = target_for(s);
            let mut a = hi as i64 - 1;
            while a >= lo as i64 {
                let au = a as usize;
                for b in au + 1..=hi {
                    let meas = ends[b] - ends[au];
                    let cells = self.cells_between(au, b);
                    // 扫描上界：放到软限的两倍，超出必然亏本
                    if b > au + 1 && (meas > self.max_meas * 2.0 || cells > self.max_cells * 2.0) {
                        break;
                    }
                    // 只有段末/曲末行可短；contentOnly 下放宽，但不许只剩一小节的碎行
                    if b < hi
                        && (if self.content_only {
                            meas < 2.0 && self.score_at(self.cand[b - 1]) < 4.0
                        } else {
                            meas < self.min_meas && cells < self.min_cells
                        })
                    {
                        continue;
                    }
                    let bc = self.break_cost(b, hi);
                    let crossed = self.crossed_end_punct(au, b);
                    let ends_at_sentence = self.is_sentence_end_at(self.idx_at[b] as usize);
                    // 若从本行起点到下一个句号仍放得下整句，就不要在逗号/弱信号处拆开（169《全新的你》、215《同心合意》）
                    let mut split_sentence = 0.0;
                    if b < hi && !ends_at_sentence {
                        let bi = self.idx_at[b] as usize;
                        let bc_ = self.flat[bi].chord;
                        let soft_cut = bc_.beats < LONG_NOTE_BEATS && !bc_.fermata && !bc_.rest && !self.strong_parallel(bi);
                        let mut p = self.idx_at[b] + 1;
                        while p <= self.idx_at[hi] {
                            let pu = p as usize;
                            if self.punct_after[pu] != 6.0 {
                                p += 1;
                                continue;
                            }
                            let start = (self.idx_at[au] + 1) as usize;
                            let sentence_cells = if self.cells_are_items {
                                self.cells_int_upto[pu + 1] - self.cells_int_upto[start]
                            } else {
                                self.cells_upto[pu + 1] - self.cells_upto[start]
                            };
                            let sentence_meas = self.flat[pu].pos - ends[au];
                            if soft_cut && sentence_cells <= self.max_sentence_cells && sentence_meas <= self.max_sentence_meas {
                                split_sentence = SPLIT_SHORT_SENTENCE_COST;
                            }
                            break;
                        }
                    }
                    // 「整句独占一行」可比普通行宽一些、长一些
                    let whole_sentence = ends_at_sentence && crossed == 0.0 && meas <= self.max_sentence_meas && cells <= self.max_sentence_cells;
                    let line_max_cells = if whole_sentence { self.max_sentence_cells } else { self.max_cells };
                    let line_max_meas = if whole_sentence { self.max_sentence_meas } else { self.max_meas };
                    // **末两行别一长一短**（前瞻：`nextB[b]` 已定；125/404）
                    let last_pair = if b < hi && next_b[b] == hi as i64 {
                        jmin(40.0, self.last_pair_weight * (meas - (ends[hi] - ends[b])).powi(2))
                    } else {
                        0.0
                    };
                    let cost = self.len_cost(meas, cells, b == hi, line_max_cells, line_max_meas, target, len_w, self.cells_int_between(au, b))
                        + bc
                        + split_sentence
                        + last_pair
                        + crossed * CROSSED_END_PUNCT_COST
                        + dp[b];
                    if cost < dp[au] {
                        dp[au] = cost;
                        next_b[au] = b as i64;
                    }
                }
                // 无解 → 退到最近的候选断点，宁可短行也别整段一行
                if dp[au] == INF {
                    let b = (au + 1).min(hi);
                    let cells = self.cells_between(au, b);
                    dp[au] = dp[b] + self.len_cost(ends[b] - ends[au], cells, b == hi, self.max_cells, self.max_meas, target, len_w, cells);
                    next_b[au] = b as i64;
                }
                a -= 1;
            }
            s -= 1;
        }
        next_b
    }

    /// 一段里排了几行（从回溯链上数）。
    pub(super) fn lines_per_seg(&self, nb: &[i64]) -> Vec<f64> {
        let mut out = vec![0.0; self.cuts.len() - 1];
        let mut a: i64 = 0;
        while a < self.m as i64 {
            let b = nb[a as usize];
            if b <= a {
                break;
            }
            if let Some(s) = self.cuts.iter().position(|&c| c as i64 >= b) {
                if s >= 1 {
                    out[s - 1] += 1.0;
                }
            }
            a = b;
        }
        out
    }

    /// 回溯链上的各条边界 `[0, b1, b2, …]`。
    pub(super) fn bounds_of(&self, nb: &[i64]) -> Vec<usize> {
        let mut bs = vec![0usize];
        let mut a: i64 = 0;
        while a < self.m as i64 {
            let b = nb[a as usize];
            if b <= a {
                break;
            }
            bs.push(b as usize);
            a = b;
        }
        bs
    }

    pub(super) fn nb_of(&self, bs: &[usize]) -> Vec<i64> {
        let mut nb = vec![0i64; self.m + 1];
        for i in 0..bs.len().saturating_sub(1) {
            nb[bs[i]] = bs[i + 1] as i64;
        }
        nb
    }

    pub(super) fn rows_of(&self, nb: &[i64]) -> f64 {
        (self.bounds_of(nb).len() - 1) as f64
    }

    /// 这一行（断点 a→b）按**真实坐标**放得下吗（没有真实坐标时一律当放得下）。
    pub(super) fn line_fits(&self, a: usize, b: usize) -> bool {
        let Some(fit) = self.fit else { return true };
        let p0 = fit.span(self.idx_at[a] + 1);
        let p1 = fit.span(self.idx_at[b]);
        match (p0, p1) {
            (Some(p0), Some(p1)) => p1.x1b.unwrap_or(p1.x1) - p0.x0 < fit.width,
            _ => true,
        }
    }

    pub(super) fn paper_cap(&self) -> f64 {
        match self.fit {
            Some(f) => f.width,
            None => self.max_cells,
        }
    }

    /// 一行有多宽：有真实坐标就用真实坐标，没有就退回格数。
    pub(super) fn line_span(&self, a: usize, b: usize) -> f64 {
        let Some(fit) = self.fit else { return self.cells_int_between(a, b) };
        match (fit.span(self.idx_at[a] + 1), fit.span(self.idx_at[b])) {
            (Some(p0), Some(p1)) => p1.x1 - p0.x0,
            _ => self.cells_int_between(a, b),
        }
    }

    /// 同 `line_span`，但量到行末小节线：与版心宽比「放不放得下」用这把。
    pub(super) fn fit_span(&self, a: usize, b: usize) -> f64 {
        let Some(fit) = self.fit else { return self.cells_int_between(a, b) };
        match (fit.span(self.idx_at[a] + 1), fit.span(self.idx_at[b])) {
            (Some(p0), Some(p1)) => p1.x1b.unwrap_or(p1.x1) - p0.x0,
            _ => self.cells_int_between(a, b),
        }
    }

    /// 两个行首重合几个音。**允许一个音的出入**（158《一件礼物》），差的那个音不计入长度、前后各至少 2 个音。
    pub(super) fn common_prefix(ka: &[String], kb: &[String]) -> f64 {
        let mut n = 0;
        while n < ka.len() && n < kb.len() && ka[n] == kb[n] {
            n += 1;
        }
        if n >= 2 && n + 1 < ka.len() && n + 1 < kb.len() {
            let mut m = n + 1;
            while m < ka.len() && m < kb.len() && ka[m] == kb[m] {
                m += 1;
            }
            if m - n > 2 {
                return (m - 1) as f64;
            }
        }
        n as f64
    }

    /// 一套方案的分：越小越好。
    ///
    /// **contentOnly 下这把尺子是无量纲的、与行数无关的**（见 [`PhraseOptions::content_only`]）：
    /// - 行长不匀按**变异系数**（标准差 ÷ 均值）算，不用方差——方差随格数量纲变化，等于又把版心宽度请了回来。
    /// - 断点弱度取**均值**而不是总和。这一条是要害：去掉「每多一行 rowCost 分」之后，总和会让「多断几刀」平白变好
    ///   （每一刀都挑最强的断点，总弱度反而降），于是每首都摊成一堆短行。
    /// - **平行乐句开头**按行数占比给负分（越多行对得齐越好）。
    /// - 行数、短行（稀疏）都不算分；超容量仍是硬伤（排版器会照宽度硬折，甩出个两三格的尾巴）。
    pub(super) fn quality(&self, nb: &[i64]) -> f64 {
        let m = self.m;
        let mut cells: Vec<f64> = Vec::new();
        let mut durs: Vec<f64> = Vec::new();
        let mut by_seg: OMap<i64, usize> = OMap::new();
        let mut seg_vals: Vec<Vec<f64>> = Vec::new();
        let mut weak = 0.0;
        let mut parallel = 0.0;
        let mut tail_long = 0.0;
        let mut tail_tonic = 0.0;
        let mut rows: Vec<Row> = Vec::new();
        let mut a: usize = 0;
        while a < m {
            let bi = nb[a];
            if bi <= a as i64 {
                break;
            }
            let b = bi as usize;
            cells.push(self.cells_between(a, b));
            durs.push(self.dur_between(a, b));
            if self.parallel_weight > 0.0 {
                // **收在主音上吗**（简谱的 `1`）——行末那个音；末行不算
                let tc = if b < m { Some(self.flat[self.cand[b - 1]].chord) } else { None };
                rows.push(Row {
                    keys: self.head_keys_from(self.idx_at[a] + 1),
                    dur: self.dur_between(a, b),
                    tonic: tc.is_some_and(|tc| !tc.rest && tc.notes.first().is_some_and(|n| n.number == "1")),
                    // **放不下的行不给奖励**（139《主爱有多少》）
                    fits: self.fit.is_none() || self.line_fits(a, b),
                    par: 0.0,
                });
            }
            // 按**段**归组（主歌一组、副歌一组）
            let seg_no = self.cuts.iter().position(|&c| c >= b).map(|p| p as i64).unwrap_or(-1);
            let slot = match by_seg.get(seg_no) {
                Some(s) => s,
                None => {
                    seg_vals.push(Vec::new());
                    by_seg.set(seg_no, seg_vals.len() - 1);
                    seg_vals.len() - 1
                }
            };
            seg_vals[slot].push(self.dur_between(a, b));
            let hi = self.cuts.iter().copied().find(|&c| c >= b).unwrap_or(m);
            weak += self.break_cost(b, hi);
            // **容量不卡断句**：非 contentOnly 那条路的老硬伤保留
            if !self.content_only {
                let over = self.cells_int_between(a, b) - self.max_cells;
                if over > 0.0 {
                    weak += 100.0 + over.powi(2) * 8.0;
                }
            }
            if !self.content_only {
                // 短行同样难看（058《耶和华的心》）。末行不算。
                let short = self.min_cells - self.cells_int_between(a, b);
                if short > 0.0 && b < m {
                    weak += short.powi(2);
                }
            }
            // 这一行的**下一行**是不是平行开头（按公共前缀长度给分，12 个音封顶；放不下的行不给，009）
            if b < m && (self.fit.is_none() || self.line_fits(a, b)) && !rows.is_empty() {
                let last = rows.len() - 1;
                rows[last].par = jmin(self.parallel_at(self.cand[b - 1]), 12.0) / 12.0;
            }
            // **这一行收在长音上吗**（标点被顺延走、后面就是收气休止的不给分，139）
            if b < m && (self.fit.is_none() || self.line_fits(a, b)) {
                let ti = self.cand[b - 1];
                let tc = self.flat[ti].chord;
                let carried = if self.carried_from[ti] >= 0 { Some(self.flat[self.carried_from[ti] as usize].chord) } else { None };
                let breath = self.punct_after[ti] > 0.0 && self.flat.get(ti + 1).is_some_and(|f| f.chord.rest);
                let long = if self.carried_away[ti] || breath { false } else { tc.beats >= 2.0 || tc.fermata };
                if long || carried.is_some_and(|c| c.beats >= 2.0) {
                    tail_long += 1.0;
                }
            }
            a = b;
        }
        if cells.is_empty() {
            return INF;
        }
        let len = cells.len() as f64;
        let mean = cells.iter().fold(0.0, |x, y| x + y) / len;
        let variance = cells.iter().fold(0.0, |x, c| x + (c - mean).powi(2)) / len;
        if !self.content_only {
            return variance + weak + self.row_cost * len;
        }
        let seg_cv = |xs: &[f64]| -> f64 {
            if xs.len() < 2 {
                return 0.0;
            }
            let mu = xs.iter().fold(0.0, |x, y| x + y) / xs.len() as f64;
            if !(mu > 0.0) {
                return 0.0;
            }
            (xs.iter().fold(0.0, |x, c| x + (c - mu).powi(2)) / xs.len() as f64).sqrt() / mu
        };
        // 行长匀度**按段各算各的**，再按行数加权平均（070《天使歌唱》）
        let cv = if self.content_only {
            let mut acc = 0.0;
            let mut cnt = 0.0;
            for (_, slot) in &by_seg.0 {
                let xs = &seg_vals[*slot];
                acc += seg_cv(xs) * xs.len() as f64;
                cnt += xs.len() as f64;
            }
            if cnt != 0.0 {
                acc / cnt
            } else {
                0.0
            }
        } else if mean > 0.0 {
            variance.sqrt() / mean
        } else {
            0.0
        };
        let median = |xs: &[f64]| -> f64 {
            let mut s = xs.to_vec();
            js::sort_num(&mut s);
            jor(s[xs.len() / 2], 1.0)
        };
        // **有一行明显比同曲其它行长就罚**（374《跟随救主》），看全曲
        let seg_outlier = |xs: &[f64]| -> f64 {
            if xs.len() < 2 {
                return 0.0;
            }
            let m = median(xs);
            jmax(0.0, max_all(xs.iter().copied()) / m - 1.4)
        };
        let outlier = seg_outlier(&durs);
        // **别有哪一行短到只剩别人一半**（末行不算）
        let seg_short_outlier = |xs: &[f64]| -> f64 {
            if xs.len() < 3 {
                return 0.0;
            }
            let m = median(xs);
            jmax(0.0, SHORT_OUTLIER_RATIO - min_all(xs[..xs.len() - 1].iter().copied()) / m)
        };
        let short_outlier = if self.content_only { seg_short_outlier(&durs) } else { 0.0 };
        // **末两行别一长一短**（方案之间比）
        let last_pair = if durs.len() >= 2 {
            let x = durs[durs.len() - 1];
            let y = durs[durs.len() - 2];
            jmax(0.0, LAST_PAIR_QUALITY_RATIO - jmin(x, y) / jmax(jmax(x, y), 1e-9))
        } else {
            0.0
        };
        // **平行的两行还得一样长**：给 `parallel` 打折（355《你已否祷告》），看下一行
        let even_of = |k: usize| -> f64 {
            let Some(r) = rows.get(k) else { return 1.0 };
            let mut best = 0.0;
            let mut found = false;
            for (j, rj) in rows.iter().enumerate() {
                if j == k || !rj.fits {
                    continue;
                }
                let n = Self::common_prefix(&r.keys, &rj.keys);
                if n < PARALLEL_MIN {
                    continue;
                }
                let lo = jmin(r.dur, rj.dur);
                let hi2 = jmax(r.dur, rj.dur);
                if !(hi2 > 0.0) {
                    continue;
                }
                found = true;
                best = jmax(best, lo / hi2);
            }
            if found {
                best
            } else {
                1.0
            }
        };
        for i in 0..rows.len() {
            parallel += rows[i].par * even_of(i + 1);
        }
        // **平行的一对句子双双收在主音上**（要求成对；125《主名至宝》）
        for k in 0..rows.len() {
            if !rows[k].tonic || !rows[k].fits {
                continue;
            }
            for j in 0..rows.len() {
                if j == k || !rows[j].tonic || !rows[j].fits {
                    continue;
                }
                if Self::common_prefix(&rows[k].keys, &rows[j].keys) >= PARALLEL_MIN {
                    tail_tonic += 1.0;
                    break;
                }
            }
        }
        let break_w = if self.content_only { BREAK_QUALITY_WEIGHT } else { 1.0 };
        self.even_weight * 100.0 * cv + OUTLIER_WEIGHT * (outlier + short_outlier)
            + (if self.content_only { LAST_PAIR_QUALITY_WEIGHT * last_pair } else { 0.0 })
            + break_w * (weak / len)
            - self.parallel_weight * (parallel / len) * 10.0
            - self.tail_long_weight * (tail_long / len) * 10.0
            - (if self.content_only { TAIL_TONIC_WEIGHT } else { 0.0 }) * (tail_tonic / len) * 10.0
    }

    pub(super) fn run_with(&self, want: &[f64], len_w: f64) -> (Vec<i64>, Vec<f64>) {
        let nb = self.run_dp(
            &|s| {
                let span = self.ends[self.cuts[s]] - self.ends[self.cuts[s - 1]];
                let k = want[s - 1];
                if k > 0.0 {
                    span / k
                } else {
                    self.target_meas
                }
            },
            len_w,
        );
        let lines = self.lines_per_seg(&nb);
        (nb, lines)
    }

    /// 这一套方案里**最长的一行**超出版心多少倍。
    pub(super) fn over_ratio(&self, nb: &[i64]) -> f64 {
        let cap = self.paper_cap();
        if !(cap > 0.0) {
            return 1.0;
        }
        let bs = self.bounds_of(nb);
        let mut mx = 0.0;
        for w in bs.windows(2) {
            mx = jmax(mx, self.fit_span(w[0], w[1]));
        }
        mx / cap
    }

    /// 每一行（末行除外，`with_last` 时也算）都不短于版心的 `frac`（144 的 40%、355 的 34%）。
    pub(super) fn not_too_thin(&self, nb: &[i64], frac: f64, with_last: bool) -> bool {
        let cap = self.paper_cap();
        if !(cap > 0.0) {
            return true;
        }
        let floor = cap * frac;
        let bs = self.bounds_of(nb);
        let segs: Vec<f64> = bs.windows(2).map(|w| self.line_span(w[0], w[1])).collect();
        segs.iter().enumerate().all(|(i, &c)| (!with_last && i == segs.len() - 1) || c >= floor)
    }

    /// 既没有超出版心的行，也没有短到不足版心四成的中间行（与 line-check 的 D7 同口径）。
    pub(super) fn fits_paper(&self, nb: &[i64]) -> bool {
        let cap = self.paper_cap();
        if !(cap > 0.0) {
            return true;
        }
        let floor = cap * 0.4;
        let bs = self.bounds_of(nb);
        let n = bs.len() - 1;
        bs.windows(2).enumerate().all(|(i, w)| self.fit_span(w[0], w[1]) < cap && (i == n - 1 || self.line_span(w[0], w[1]) >= floor))
    }

    /// **挪过去的地方本身得是个像样的乐句落点**（三道闸，照 line-check 的 D4/D6 写）。
    pub(super) fn decent_cut(&self, b: usize) -> bool {
        if !(b > 0 && b <= self.m) {
            return false;
        }
        let idx = self.cand[b - 1];
        if self.score_at(idx) - self.head_penalty(idx) <= 0.0 {
            return false;
        }
        let ends_here = self.punct_after[idx] > 0.0;
        // D4：行首那个字带标点、上一行又没收尾
        if let Some(head) = self.flat.get(idx + 1) {
            if !ends_here && lyric_punct_score(head.chord) > 0.0 {
                return false;
            }
        }
        // D6：行末落在无词的拖腔上，往前最近的那个字没有标点
        let fc = self.flat[idx].chord;
        if !fc.rest && main_lyric_text(fc).is_empty() {
            let j = self.prev_word(idx);
            if j >= 0 && lyric_punct_score(self.flat[j as usize].chord) == 0.0 {
                return false;
            }
        }
        true
    }

    /// 一套方案里有几行放不下（真实坐标；没有 `fit` 时恒为 0）。
    pub(super) fn overflows(&self, nb: &[i64]) -> usize {
        if self.fit.is_none() {
            return 0;
        }
        let bs = self.bounds_of(nb);
        bs.windows(2).filter(|w| !self.line_fits(w[0], w[1])).count()
    }

    /// 一套方案里**最差的那个段**的行长比（段内最短 ÷ 最长，按时值；按段界 `sectionCuts` 分组，034、348）。
    pub(super) fn seg_ratio(&self, nb: &[i64], section_edges: &[usize]) -> f64 {
        let mut by_seg: OMap<usize, usize> = OMap::new();
        let mut vals: Vec<Vec<f64>> = Vec::new();
        let bs = self.bounds_of(nb);
        for w in bs.windows(2) {
            let (a, b) = (w[0], w[1]);
            let s_no = section_edges.iter().filter(|&&c| c < b).count();
            let slot = match by_seg.get(s_no) {
                Some(s) => s,
                None => {
                    vals.push(Vec::new());
                    by_seg.set(s_no, vals.len() - 1);
                    vals.len() - 1
                }
            };
            vals[slot].push(self.dur_between(a, b));
        }
        let mut worst = 1.0;
        for (_, slot) in &by_seg.0 {
            let xs = &vals[*slot];
            if xs.len() < 2 {
                continue;
            }
            let hi = max_all(xs.iter().copied());
            if hi > 0.0 {
                worst = jmin(worst, min_all(xs.iter().copied()) / hi);
            }
        }
        worst
    }

    /// **让平行的两行一样长**（061《坚固保障》）：照平行伙伴补一套候选（行数不变）。
    pub(super) fn align_parallel(&self, nb: &[i64]) -> Option<Vec<i64>> {
        if !(self.parallel_weight > 0.0) {
            return None;
        }
        let mut bs = self.bounds_of(nb);
        // 至少三行才有得挪：末行的差额没处推。
        if bs.len() < 4 {
            return None;
        }
        let keys_at = |a: usize| self.head_keys_from(self.idx_at[a] + 1);
        let mut changed = false;
        let mut k = 1;
        while k + 2 < bs.len() {
            let keys = keys_at(bs[k]);
            let mut best_n = 0.0;
            let mut best_dur = 0.0;
            for j in 0..k {
                let n = Self::common_prefix(&keys_at(bs[j]), &keys);
                if n >= PARALLEL_MIN && n > best_n {
                    best_n = n;
                    best_dur = self.dur_between(bs[j], bs[j + 1]);
                }
            }
            if best_n == 0.0 || !(best_dur > 0.0) {
                k += 1;
                continue;
            }
            let mut pick = bs[k + 1];
            let diff0 = (self.dur_between(bs[k], pick) - best_dur).abs();
            let mut diff = diff0;
            for b in bs[k] + 1..bs[k + 2] {
                // 挪过去的地方本身得是个像样的乐句落点（403《救主子民还在世间》）
                if self.score_at(self.cand[b - 1]) - self.head_penalty(self.cand[b - 1]) <= 0.0 {
                    continue;
                }
                let d = (self.dur_between(bs[k], b) - best_dur).abs();
                if d < diff {
                    diff = d;
                    pick = b;
                }
            }
            // 差距至少砍掉一半、且至少差着一拍才挪
            if pick != bs[k + 1] && diff <= diff0 / 2.0 && diff0 - diff >= 1.0 {
                bs[k + 1] = pick;
                changed = true;
            }
            k += 1;
        }
        if !changed {
            return None;
        }
        let mut out = nb.to_vec();
        for i in 0..bs.len() - 1 {
            out[bs[i]] = bs[i + 1] as i64;
        }
        Some(out)
    }

    /// **逐点爬山**（171《回家吧》）：逐个断点在左右两条边界之间试遍候选，`quality` 变好就挪（段界与强制断点不动）。
    pub(super) fn improve(&self, nb0: &[i64], section_edges: &[usize]) -> Option<Vec<i64>> {
        let mut bs = self.bounds_of(nb0);
        if bs.len() < 3 {
            return None; // 一行到底，没有可挪的断点
        }
        let q0 = self.quality(nb0);
        let mut cur_q = q0;
        let mut moved = false;
        for _ in 0..HILL_ROUNDS {
            let mut changed = false;
            let mut k = 1;
            while k + 1 < bs.len() {
                if self.cuts.contains(&bs[k]) {
                    k += 1;
                    continue;
                }
                let lo = bs[k - 1] + 1;
                let hi = bs[k + 1] - 1;
                let from = bs[k];
                let mut best_b = from;
                let mut best_q = cur_q;
                for b in lo..=hi {
                    if b == from || !self.decent_cut(b) {
                        continue;
                    }
                    bs[k] = b;
                    let q = self.quality(&self.nb_of(&bs));
                    if q < best_q - 1e-9 {
                        best_q = q;
                        best_b = b;
                    }
                }
                bs[k] = best_b;
                if best_b != from {
                    cur_q = best_q;
                    changed = true;
                    moved = true;
                }
                k += 1;
            }
            if !changed {
                break;
            }
        }
        // **爬得值才认**（355、020）；出发那套有放不下的行就不卡这道门槛（169）
        if !moved || (q0 - cur_q < HILL_MIN_GAIN && self.overflows(nb0) == 0) {
            return None;
        }
        let out = self.nb_of(&bs);
        // 两道**绝对**门槛：段内行长比 ≥ 0.5（D8）、每行都放得下（034《用我一生》、348）
        if self.seg_ratio(&out, section_edges) >= D8_RATIO && self.overflows(&out) == 0 {
            Some(out)
        } else {
            None
        }
    }

    /// **收气休止被甩到行首**（line-check 的 D5，019《拥戴祂为王》）的判据。
    pub(super) fn breath_thrown(&self, idx: usize) -> bool {
        let Some(nx) = self.flat.get(idx + 1) else { return false };
        if !nx.chord.rest || nx.is_first {
            return false;
        }
        if !(self.punct_after[idx] > 0.0 || lyric_punct_score(self.flat[idx].chord) > 0.0) {
            return false;
        }
        let head = self.head_dur_after(idx);
        if self.pickup_std > 0.0 && (head - self.pickup_std).abs() < 0.01 {
            return false;
        }
        let head_rest = dur_of(nx.chord);
        !(head_rest <= 0.5 && (head - js::round(head)).abs() < 0.01)
    }
}
