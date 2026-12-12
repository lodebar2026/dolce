//! 断句前处理：重复段、和弦拍平、括号配对、标点顺延、反复房，建 `Ctx`；
//! 再在 `Ctx` 上定候选断点、段界、强制断行与 DP 前缀量。各步次序即 [`compute_phrase_breaks`] 的调用次序，不能换。

#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use super::*;
use crate::play::phraseinput::PhraseMeasure;

/// 读选项、做全部前处理，建好 `Ctx`（候选断点与 DP 前缀量还空着）；另回重复段边界（小节下标 → 重复段长）。
/// 不到两小节、或一个和弦都没有，回 `None`（不断）。
pub(super) fn build_ctx<'a>(part: &'a PhrasePart, opts: &'a PhraseOptions) -> Option<(Ctx<'a>, OMap<i64, f64>)> {
    let target_meas = opts.target_meas.unwrap_or(DEF_TARGET_MEAS);
    let min_meas = opts.min_meas.unwrap_or(DEF_MIN_MEAS);
    // 目标行长由容量折算过来时，上限跟着目标走
    let scaled = matches!(opts.target_meas, Some(t) if t > DEF_TARGET_MEAS);
    let max_meas = opts.max_meas.unwrap_or(if scaled { js::round(target_meas * 1.3) } else { DEF_MAX_MEAS });
    let max_sentence_meas = opts.max_sentence_meas.unwrap_or(if scaled { js::round(target_meas * 1.4) } else { DEF_MAX_SENTENCE_MEAS });
    let max_cells = opts.max_cells.unwrap_or(DEF_MAX_CELLS);
    let max_sentence_cells = opts.max_sentence_cells.unwrap_or(jmax(DEF_MAX_SENTENCE_CELLS, max_cells));
    let len_weight = opts.len_weight.unwrap_or(1.0);
    let short_words = opts.short_sentence_words.unwrap_or(0.0);
    let content_only = opts.content_only.unwrap_or(false);
    let even_weight = opts.even_weight.unwrap_or(0.0);
    // 行长下限跟着上限走：版心窄时 14 格的下限会把断点全顶掉
    let min_cells = jmin(DEF_MIN_CELLS, js::round(max_cells * 0.6));

    let measures = &part.measures[..];
    let n = measures.len();
    if n <= 1 {
        return None;
    }

    let chords_per: Vec<Vec<&PhraseChord>> = measures.iter().map(|m| m.chords.iter().collect()).collect();
    let fp_per: Vec<String> = chords_per.iter().map(|cs| measure_fp(cs)).collect();
    // 每小节的歌词指纹（第 1 段/副歌词）：**重复的歌词**同样是段落信号
    let lyr_per: Vec<String> = chords_per.iter().map(|cs| cs.iter().map(|c| main_lyric_text(c)).collect::<String>()).collect();
    let repeat_edges = repeat_edges(n, [&fp_per, &lyr_per]);

    // 每小节实际时值（各和弦时值之和）；用于把绝对位置换算成「小节数」。
    let measure_dur: Vec<f64> = chords_per.iter().map(|cs| jor(cs.iter().fold(0.0, |s, c| s + dur_of(c)), 1.0)).collect();
    let flat = flatten(&chords_per, &measure_dur);
    let k_len = flat.len();
    if k_len == 0 {
        return None;
    }

    let (ok_start, ok_end, tie_from) = pair_brackets(&flat);
    let sig = lyric_signals(&flat, &ok_start, &ok_end, content_only, short_words);
    let (in_ending, ending_last) = ending_marks(measures, max_meas);
    let ending_groups = ending_groups(&chords_per, &in_ending, &ending_last);

    // 「本曲的弱起有多长」：首小节不完整时就是它的时值（372《跟随耶稣》）
    let full_measure = max_all(measure_dur.iter().copied());
    let pickup_std = if measure_dur[0] < full_measure - 1e-6 { measure_dur[0] } else { 0.0 };
    // **本曲的起唱样式**：没有弱起、整首却从小节头上的一个短休止起唱（144《求圣灵吹我》）
    let opening_rest = if pickup_std == 0.0 && flat[0].chord.rest { dur_of(flat[0].chord) } else { 0.0 };

    let cx = Ctx {
        target_meas,
        min_meas,
        max_meas,
        max_sentence_meas,
        max_cells,
        max_sentence_cells,
        len_weight,
        repeat_len_bonus: opts.repeat_len_bonus.unwrap_or(false),
        break_weight: opts.break_weight.unwrap_or(1.0),
        last_pair_weight: opts.last_pair_weight.unwrap_or(1.0),
        even_weight,
        tail_weight: opts.tail_weight.unwrap_or(0.0),
        cells_are_items: opts.cells_are_items.unwrap_or(false),
        content_only,
        jump_meas: opts.jump_measures.clone().unwrap_or_default(),
        parallel_weight: opts.parallel_weight.unwrap_or(0.0),
        tail_long_weight: opts.tail_long_weight.unwrap_or(0.0),
        row_cost: opts.row_cost.unwrap_or(20.0),
        parallel_score: opts.parallel_score.unwrap_or(8.0),
        fit: opts.fit.as_ref(),
        min_cells,
        measures,
        n,
        k: k_len,
        chords_per,
        lyr_per,
        flat,
        ok_end,
        ok_start,
        tie_from,
        depth_after: sig.depth_after,
        punct_after: sig.punct_after,
        end_after: sig.end_after,
        carried_from: sig.carried_from,
        carried_away: sig.carried_away,
        repeat_break_idx: HashMap::new(),
        in_ending,
        ending_last,
        ending_groups,
        pickup_std,
        opening_rest,
        parallel_len: vec![0.0; k_len],
        cand: Vec::new(),
        m: 0,
        ends: Vec::new(),
        idx_at: Vec::new(),
        cells_upto: Vec::new(),
        cells_int_upto: Vec::new(),
        dur_upto: Vec::new(),
        end_punct_upto: Vec::new(),
        cuts: Vec::new(),
    };
    Some((cx, repeat_edges))
}

/// 重复旋律/歌词：按位移 d 扫出**极大**重复连续段（长度 ≥2 小节），其两端加为断点边界；值是该重复段的长度（015）。
/// 先扫旋律指纹、再扫歌词指纹，同一边界取较长的。
fn repeat_edges(n: usize, fps: [&[String]; 2]) -> OMap<i64, f64> {
    let mut repeat_edges: OMap<i64, f64> = OMap::new();
    for fp in fps {
        let mut mark = |i: i64, len: f64| {
            let v = jmax(repeat_edges.get(i).unwrap_or(0.0), len);
            repeat_edges.set(i, v);
        };
        for d in 1..n {
            let mut i = 0;
            while i + d < n {
                if fp[i].is_empty() || fp[i] != fp[i + d] {
                    i += 1;
                    continue;
                }
                let mut j = i;
                while j + d < n && !fp[j].is_empty() && fp[j] == fp[j + d] {
                    j += 1; // [i,j) 与 [i+d,j+d) 逐节相同
                }
                if j - i >= 2 {
                    let len = (j - i) as f64;
                    mark(i as i64 - 1, len);
                    mark(j as i64 - 1, len);
                    mark((i + d) as i64 - 1, len);
                    mark((j + d) as i64 - 1, len);
                }
                i = j;
            }
        }
    }
    repeat_edges
}

/// 全曲和弦拍平（断句里引用和弦一律用这个下标）；`pos` 是「第几小节 + 在本小节里走到的比例」。
fn flatten<'a>(chords_per: &[Vec<&'a PhraseChord>], measure_dur: &[f64]) -> Vec<CInfo<'a>> {
    let mut flat: Vec<CInfo> = Vec::new();
    for i in 0..chords_per.len() {
        let cs = &chords_per[i];
        for (k, c) in cs.iter().enumerate() {
            let within = c.position.plus(&c.duration.unwrap_or(Fraction::int(0.0))).to_float() / measure_dur[i];
            flat.push(CInfo { chord: c, mi: i, is_last: k == cs.len() - 1, is_first: k == 0, pos: i as f64 + jmin(1.0, within) });
        }
    }
    flat
}

/// slur/tie 括号**先做栈式配对**：不成对的一端不计深度（「主祢真伟大」）。同一和弦先收尾后起始。
/// 回（每个和弦配上的起始数、收尾数、收尾配到的最长那个起点）。
fn pair_brackets(flat: &[CInfo]) -> (Vec<i64>, Vec<i64>, Vec<i64>) {
    let k_len = flat.len();
    let mut ok_start = vec![0i64; k_len];
    let mut ok_end = vec![0i64; k_len];
    let mut tie_from = vec![-1i64; k_len];
    let mut stack: Vec<usize> = Vec::new();
    for idx in 0..k_len {
        let c = flat[idx].chord;
        let nt = c.notes.first();
        let n_e = (if nt.is_some_and(|x| x.tie_end) { 1.0 } else { 0.0 }) + c.slur_ends;
        let n_s = (if nt.is_some_and(|x| x.tie_start) { 1.0 } else { 0.0 }) + (if c.slur_start { 1.0 } else { 0.0 });
        let mut kk = 0.0;
        while kk < n_e {
            let Some(s) = stack.pop() else { break }; // 孤立收尾：无视
            ok_start[s] += 1;
            ok_end[idx] += 1;
            if tie_from[idx] < 0 || flat[s].chord.beats > flat[tie_from[idx] as usize].chord.beats {
                tie_from[idx] = s as i64;
            }
            kk += 1.0;
        }
        let mut kk = 0.0;
        while kk < n_s {
            stack.push(idx);
            kk += 1.0;
        }
    }
    (ok_start, ok_end, tie_from)
}

/// [`lyric_signals`] 的产物（逐和弦）。
struct LyricSignals {
    depth_after: Vec<i64>,
    punct_after: Vec<f64>,
    end_after: Vec<bool>,
    carried_from: Vec<i64>,
    carried_away: Vec<bool>,
}

/// 逐和弦：括号深度（>0 不可断）；歌词标点分「顺延」到其所在 slur/tie 组收尾、并越过紧随的休止（基督更美的 `1 0`）。
fn lyric_signals(flat: &[CInfo], ok_start: &[i64], ok_end: &[i64], content_only: bool, short_words: f64) -> LyricSignals {
    let k_len = flat.len();
    let mut depth_after = vec![0i64; k_len];
    let mut punct_after = vec![0.0f64; k_len];
    let mut end_after = vec![false; k_len];
    let mut carried_from = vec![-1i64; k_len];
    let mut carried_away = vec![false; k_len];
    let mut depth = 0i64;
    let mut pending = 0.0;
    let mut pending_from: i64 = -1;
    let mut pending_end = false;
    let mut since_last_punct = 0.0;
    for idx in 0..k_len {
        let c = flat[idx].chord;
        depth += ok_start[idx];
        let txt = main_lyric_text(c);
        if !txt.is_empty() {
            since_last_punct += 1.0;
        }
        // 多段歌词一起看**只在成书那条路**（编辑器 15 首基线按「只看第 1 段」调出来）
        let mut p = if content_only { lyric_punct_score(c) } else { punct_score(txt) };
        let p_is_end = if content_only { lyric_is_sentence_end(c) } else { is_sentence_end(txt) };
        // **很短的分句减半**（015「哈利路亚！」）
        if p > 0.0 && since_last_punct <= short_words {
            p = js::round(p / 2.0);
        }
        if !txt.is_empty() && p > 0.0 {
            since_last_punct = 0.0;
        }
        if p > pending {
            pending = p;
            pending_from = idx as i64;
            pending_end = p_is_end;
        }
        depth -= ok_end[idx];
        depth_after[idx] = depth;
        // 顺延规则：本音符其后紧跟本小节内的休止时继续顺延（八分休止也顺延，372《跟随耶稣》）
        let next = flat.get(idx + 1);
        let carry_on = !c.rest && next.is_some_and(|nx| nx.chord.rest && nx.mi == flat[idx].mi);
        if depth == 0 && !carry_on {
            punct_after[idx] = pending;
            end_after[idx] = pending_end;
            if pending > 0.0 && pending_from >= 0 && pending_from != idx as i64 {
                carried_from[idx] = pending_from;
                carried_away[pending_from as usize] = true;
            }
            pending = 0.0;
            pending_from = -1;
            pending_end = false;
        }
    }
    LyricSignals { depth_after, punct_after, end_after, carried_from, carried_away }
}

/// 反复房（ending / volta）**整体不可拆**（010《愿祢崇高》）；没闭合的、长得离谱的不算房。
/// 回（每小节在不在房里、是不是一房的末小节）。
fn ending_marks(measures: &[PhraseMeasure], max_meas: f64) -> (Vec<bool>, Vec<bool>) {
    let n = measures.len();
    let mut in_ending = vec![false; n];
    let mut ending_last = vec![false; n];
    let mut i = 0;
    while i < n {
        if !measures[i].ending_left {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && measures[j].ending_right.is_none() && (j == i || !measures[j].ending_left) {
            j += 1;
        }
        if j >= n || measures[j].ending_right.is_none() {
            i += 1;
            continue;
        }
        if (j - i) as f64 > max_meas {
            i += 1;
            continue;
        }
        for e in in_ending.iter_mut().take(j + 1).skip(i) {
            *e = true;
        }
        ending_last[j] = true;
        i = j + 1;
    }
    (in_ending, ending_last)
}

/// **行长要认识反复房**（158《一件礼物》）：一行完整包含一组房时，把第一房之后那几房的量减掉。
fn ending_groups(chords_per: &[Vec<&PhraseChord>], in_ending: &[bool], ending_last: &[bool]) -> Vec<EndingGroup> {
    let n = in_ending.len();
    let mut ending_groups: Vec<EndingGroup> = Vec::new();
    let mut i = 0;
    while i < n {
        if !in_ending[i] {
            i += 1;
            continue;
        }
        let start_mi = i;
        let mut first = true;
        let (mut dur, mut cells, mut cells_int) = (0.0, 0.0, 0.0);
        let mut end_mi = i;
        while i < n && in_ending[i] {
            let from = i;
            while i < n && in_ending[i] && !ending_last[i] {
                i += 1;
            }
            let to = i.min(n - 1);
            i = to + 1;
            end_mi = to;
            if !first {
                for cs in chords_per.iter().take(to + 1).skip(from) {
                    for c in cs {
                        dur += dur_of(c);
                        cells += cells_of(c);
                        cells_int += cells_int_of(c);
                    }
                }
            }
            first = false;
        }
        if dur > 0.0 {
            ending_groups.push(EndingGroup { start_mi, end_mi, dur, cells, cells_int });
        }
    }
    ending_groups
}

/// 顺延后的段界位置不一定在候选里 → 补进去（只对段界破例）。
pub(super) fn add_section_cands(cand: &mut Vec<usize>, section_cut_idx: &OMap<usize, usize>) {
    let mut seen: Vec<usize> = Vec::new();
    for &(_, idx) in &section_cut_idx.0 {
        if seen.contains(&idx) {
            continue;
        }
        seen.push(idx);
        if cand.contains(&idx) {
            continue;
        }
        let at = cand.iter().position(|&c| c > idx).unwrap_or(cand.len());
        cand.insert(at, idx);
    }
}

impl<'a> Ctx<'a> {
    /// 重复边界（小节下标）→ 实际断点的 flat 下标。
    pub(super) fn set_repeat_breaks(&mut self, repeat_edges: &OMap<i64, f64>) {
        let mut rbi: HashMap<usize, f64> = HashMap::new();
        for &(mi, len) in &repeat_edges.0 {
            let Some(idx) = self.flat.iter().position(|f| f.is_last && f.mi as i64 == mi) else { continue };
            let at = self.retreat_to_punct(self.advance_past_long_tie(idx));
            let v = jmax(rbi.get(&at).copied().unwrap_or(0.0), len);
            rbi.insert(at, v);
        }
        self.repeat_break_idx = rbi;
    }

    /// **平行乐句开头**：潜在行首 = 上一个音符是个乐句落点的那些位置（363）；两两比最长公共前缀（072）。
    pub(super) fn find_parallel_heads(&mut self) {
        if !(self.parallel_weight > 0.0) {
            return;
        }
        let k = self.k;
        let mut heads: Vec<(usize, Vec<String>)> = Vec::new();
        for i in 0..k {
            if i > 0 {
                let pv = self.flat[i - 1];
                if !(pv.is_last || self.punct_after[i - 1] > 0.0 || pv.chord.beats >= 2.0 || pv.chord.rest) {
                    continue;
                }
            }
            let keys = self.head_keys_from(i as i64);
            if keys.len() as f64 >= PARALLEL_MIN {
                heads.push((i, keys));
            }
        }
        let mut pl = vec![0.0; k];
        for a in 0..heads.len() {
            for b in a + 1..heads.len() {
                let nn = Ctx::common_prefix(&heads[a].1, &heads[b].1);
                if nn < PARALLEL_MIN {
                    continue;
                }
                pl[heads[a].0] = jmax(pl[heads[a].0], nn);
                pl[heads[b].0] = jmax(pl[heads[b].0], nn);
            }
        }
        self.parallel_len = pl;
    }

    /// 候选断点：括号闭合（depth 0）且「小节末」或「带乐句信号」的和弦；末音强制入选（曲末）。
    pub(super) fn candidates(&self) -> Vec<usize> {
        let k = self.k;
        let mut cand: Vec<usize> = Vec::new();
        for idx in 0..k {
            if self.depth_after[idx] != 0 {
                continue;
            }
            let mi = self.flat[idx].mi;
            if self.in_ending[mi] && !(self.flat[idx].is_last && self.ending_last[mi]) {
                continue;
            }
            if self.flat[idx].is_last || self.score_base(idx) > 0.0 {
                cand.push(idx);
            }
        }
        if cand.last() != Some(&(k - 1)) {
            cand.push(k - 1);
        }
        cand
    }

    /// 段落标记：段首必起新行，且**每段独立排行长**。回（段首小节 → 断点的 flat 下标（在其后换行），按插入次序；有没有按副歌切）。
    pub(super) fn section_cut_idx(&self) -> (OMap<usize, usize>, bool) {
        let (n, k) = (self.n, self.k);
        let measures = self.measures;
        let mut refrain_cut = false;
        let section_mi: Vec<usize> = (0..n).filter(|&mi| mi > 0 && measures[mi].section_mark.as_deref().is_some_and(|s| !s.is_empty())).collect();
        let mut section_cut_idx: OMap<usize, usize> = OMap::new();
        for &mi in &section_mi {
            let Some(at) = self.flat.iter().position(|f| f.is_last && f.mi + 1 == mi) else { continue };
            let mut idx = at;
            while idx < k && self.depth_after[idx] != 0 {
                idx += 1;
            }
            // 段首小节的头一个音若是上一乐句的**长音收尾**（「立定心志」），顺延到弧闭合之后
            idx = self.advance_past_long_tie(idx);
            idx = self.around_section_pickup(idx);
            if idx < k {
                section_cut_idx.set(mi, idx);
            }
        }
        // 副歌（refrain）起点同样是段界（「从前所珍爱」）
        let mut saw_verse = false;
        let mut refrain_idx: i64 = -1;
        'outer: for idx in 0..k {
            for nt in &self.flat[idx].chord.notes {
                for lrc in &nt.lyrics {
                    if lrc.text.is_empty() {
                        continue;
                    }
                    if !lrc.refrain {
                        saw_verse = true;
                        continue;
                    }
                    if !saw_verse {
                        continue; // ① 须在主歌之后
                    }
                    if (k - idx) as f64 >= jmax(8.0, k as f64 / 8.0) {
                        refrain_idx = idx as i64; // ② 副歌须有份量
                    }
                    break 'outer;
                }
            }
        }
        if refrain_idx > 0 {
            let ri = refrain_idx as usize;
            section_cut_idx.set(self.flat[ri].mi, self.around_section_pickup(ri - 1));
            refrain_cut = true;
        }
        (section_cut_idx, refrain_cut)
    }

    /// 段界在 DP 里的下标（= 候选下标 + 1）；顺手记下段首小节（小节末断）与行内段界和弦。
    pub(super) fn section_cuts(&self, cand: &[usize], section_cut_idx: &OMap<usize, usize>, section_starts: &mut OSet, section_cut_chords: &mut OSet) -> Vec<usize> {
        let mut section_cuts: Vec<usize> = Vec::new();
        for &(_, idx) in &section_cut_idx.0 {
            let Some(b) = cand.iter().position(|&c| c == idx) else { continue };
            section_cuts.push(b + 1); // dp 下标 = cand 下标 + 1
            if self.flat[idx].is_last {
                section_starts.add(self.flat[idx].mi + 1);
            } else {
                section_cut_chords.add(idx);
            }
        }
        section_cuts
    }

    /// 定下候选断点，算全局 DP（类 Knuth-Plass）的前缀量。
    pub(super) fn set_prefix(&mut self, cand: Vec<usize>) {
        let k = self.k;
        let mut ends = vec![0.0];
        ends.extend(cand.iter().map(|&i| self.flat[i].pos));
        let mut idx_at = vec![-1i64];
        idx_at.extend(cand.iter().map(|&i| i as i64));
        let mut cells_upto = vec![0.0; k + 1];
        let mut cells_int_upto = vec![0.0; k + 1];
        let mut dur_upto = vec![0.0; k + 1];
        let mut end_punct_upto = vec![0.0; k + 1];
        for i in 0..k {
            let c = self.flat[i].chord;
            cells_upto[i + 1] = cells_upto[i] + cells_of(c);
            cells_int_upto[i + 1] = cells_int_upto[i] + cells_int_of(c);
            dur_upto[i + 1] = dur_upto[i] + dur_of(c);
            let e = if self.content_only { self.end_after[i] } else { self.punct_after[i] == 6.0 };
            end_punct_upto[i + 1] = end_punct_upto[i] + if e { 1.0 } else { 0.0 };
        }
        self.m = cand.len();
        self.cand = cand;
        self.ends = ends;
        self.idx_at = idx_at;
        self.cells_upto = cells_upto;
        self.cells_int_upto = cells_int_upto;
        self.dur_upto = dur_upto;
        self.end_punct_upto = end_punct_upto;
    }

    /// **跳转记号、转调、前奏之后强制断行**（096、144、028）；后面剩不下半行内容的不强制（018、497）。
    /// 回 DP 下标；小节末断的另记进 `forced`（新行起点小节）。
    pub(super) fn forced_cuts(&self, forced: &mut OSet) -> Vec<usize> {
        let (n, k, m) = (self.n, self.k, self.m);
        let measures = self.measures;
        let mut forced_cuts: Vec<usize> = Vec::new();
        let mut key_change_meas: Vec<usize> = Vec::new();
        let add_kc = |v: &mut Vec<usize>, x: usize| {
            if !v.contains(&x) {
                v.push(x);
            }
        };
        if self.content_only {
            for mi in 1..n {
                if measures[mi].key_change {
                    add_kc(&mut key_change_meas, mi - 1);
                }
            }
            let mut mi = INTRO_MIN_MEAS - 1;
            while mi + 1 < n {
                if self.lyr_per[mi].is_empty() && !self.lyr_per[mi + 1].is_empty() {
                    let mut run = 0;
                    let mut j = mi as i64;
                    while j >= 0 && self.lyr_per[j as usize].is_empty() && run < INTRO_MIN_MEAS {
                        run += 1;
                        j -= 1;
                    }
                    if run >= INTRO_MIN_MEAS {
                        add_kc(&mut key_change_meas, mi);
                    }
                }
                mi += 1;
            }
        }
        for i in 0..m {
            let idx = self.cand[i];
            if idx == k - 1 || !self.flat[idx].is_last {
                continue;
            }
            let fmi = self.flat[idx].mi;
            let is_jump = self.jump_meas.contains(&fmi);
            if !is_jump && !key_change_meas.contains(&fmi) {
                continue;
            }
            if self.cells_upto[k] - self.cells_upto[idx + 1] < FORCED_CUT_TAIL_CELLS {
                continue;
            }
            // **前奏的收尾长音留在前奏那一行**（028）：挪到「第一个有词的音」之前
            let mut at = i;
            if !is_jump {
                let mut sung = idx + 1;
                while sung < k && main_lyric_text(self.flat[sung].chord).is_empty() {
                    sung += 1;
                }
                let mut j = i + 1;
                while j < m && self.cand[j] < sung {
                    at = j;
                    j += 1;
                }
            }
            forced_cuts.push(at + 1);
            let fi = self.flat[self.cand[at]];
            if fi.is_last {
                forced.add(fi.mi + 1);
            }
        }
        forced_cuts
    }

    /// 按段界（段落标记、强制断行）把 [0,M] 切成若干闭区间，逐段跑同一套 DP。
    pub(super) fn set_seg_cuts(&mut self, section_cuts: &[usize], forced_cuts: &[usize]) {
        let mut cs: Vec<usize> = Vec::new();
        for &c in section_cuts.iter().chain(forced_cuts.iter()) {
            if !cs.contains(&c) {
                cs.push(c);
            }
        }
        let mut cuts_f: Vec<f64> = std::iter::once(0.0).chain(cs.iter().map(|&c| c as f64)).collect();
        js::sort_num(&mut cuts_f);
        let mut cuts: Vec<usize> = cuts_f.into_iter().map(|c| c as usize).collect();
        if cuts.last() != Some(&self.m) {
            cuts.push(self.m);
        }
        self.cuts = cuts;
    }
}
