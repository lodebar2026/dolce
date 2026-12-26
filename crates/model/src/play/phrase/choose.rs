//! 第一遍 DP 之后：把末页排满、出几种方案评分选优、收气休止挪回上一行，最后回溯成小节 / 行内断点。

#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use super::*;

/// 选优时攒下的方案：当前最好的、放得下纸的、全部。
struct Pool<'c, 'a> {
    cx: &'c Ctx<'a>,
    best: Plan,
    fits: Vec<Plan>,
    all: Vec<Plan>,
}

impl Pool<'_, '_> {
    fn consider(&mut self, sc: f64, nb: Vec<i64>) {
        if sc < self.best.score {
            self.best = Plan { score: sc, nb: nb.clone(), rows: 0.0 };
        }
        let rows = self.cx.rows_of(&nb);
        if self.cx.fits_paper(&nb) {
            self.fits.push(Plan { score: sc, nb: nb.clone(), rows });
        }
        self.all.push(Plan { score: sc, nb, rows });
    }

    /// 按每段想要的行数排一遍，排出来的方案入池。
    fn try_want(&mut self, want: &[f64]) {
        let cx = self.cx;
        let (got_nb, got_lines) = cx.run_with(want, RUN_WITH_LEN_WEIGHT);
        // **要几行就真排出几行**（144《求圣灵吹我》）：排不出就加重行长项再排一遍，硬排的不许细成一条线（355）
        if cx.content_only && !got_lines.iter().enumerate().all(|(i, v)| *v == want[i]) {
            let (hard_nb, _) = cx.run_with(want, RUN_WITH_LEN_WEIGHT * 4.0);
            if cx.not_too_thin(&hard_nb, 1.0 / 3.0, false) {
                let q = cx.quality(&hard_nb);
                self.consider(q, hard_nb);
            }
        }
        // **排不出想要的行数也照样评分**（169《全新的你》）
        let q = cx.quality(&got_nb);
        self.consider(q, got_nb);
    }
}

impl<'a> Ctx<'a> {
    /// **把末页排满**（`pageLines > 0`，001《圣哉，圣哉，圣哉》）：要么排满，要么不动。
    pub(super) fn fill_last_page(&self, next_b: Vec<i64>, page_lines: f64) -> Vec<i64> {
        let m = self.m;
        let base = self.lines_per_seg(&next_b);
        let total = base.iter().fold(0.0, |x, y| x + y);
        let want = (total / page_lines).ceil() * page_lines;
        if !(total > 0.0 && want > total) {
            return next_b;
        }
        // 缺的行加给「平均行最长」的那一段
        let mut plan = base.clone();
        let span_of = |i: usize| self.ends[self.cuts[i + 1]] - self.ends[self.cuts[i]];
        let mut d = want - total;
        while d > 0.0 {
            let mut bi = 0;
            for i in 1..plan.len() {
                if span_of(i) / plan[i] > span_of(bi) / plan[bi] {
                    bi = i;
                }
            }
            plan[bi] += 1.0;
            d -= 1.0;
        }
        let alt = self.run_dp(
            &|s| {
                let span = self.ends[self.cuts[s]] - self.ends[self.cuts[s - 1]];
                let kk = plan[s - 1];
                if kk > 0.0 {
                    span / kk
                } else {
                    self.target_meas
                }
            },
            self.len_weight * 4.0,
        );
        let got = self.lines_per_seg(&alt);
        let mut ok = got.iter().fold(0.0, |x, y| x + y) == want;
        let mut a: i64 = 0;
        while ok && a < m as i64 {
            let b = alt[a as usize];
            if b <= a {
                ok = false;
                break;
            }
            let (au, bu) = (a as usize, b as usize);
            if self.ends[bu] - self.ends[au] < self.min_meas && self.cells_between(au, bu) < self.min_cells {
                ok = false;
            }
            a = b;
        }
        if ok {
            alt
        } else {
            next_b
        }
    }

    /// 候选的「每段几行」表：第一遍那套、两档倍数，再在第一遍上逐段加减几行。
    fn plan_options(&self, base: &[f64]) -> Vec<Vec<f64>> {
        let segs = self.cuts.len() - 1;
        let deltas: &[f64] = if self.content_only { &[-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0] } else { &[0.0, 1.0, 2.0] };
        let mut options: Vec<Vec<f64>> = Vec::new();
        let add = |options: &mut Vec<Vec<f64>>, w: Vec<f64>| {
            if w.iter().any(|&v| v < 1.0) {
                return;
            }
            if !options.iter().any(|o| o.iter().enumerate().all(|(i, v)| *v == w[i])) {
                options.push(w);
            }
        };
        add(&mut options, base.to_vec());
        // 另加两档倍数：「一行一句」与「一行两句」（169《全新的你》）
        add(&mut options, base.iter().map(|v| (v * 1.5).ceil()).collect());
        add(&mut options, base.iter().map(|v| v * 2.0).collect());
        // base 很小时两倍也够不着（139《主爱有多少》）
        if self.content_only {
            add(&mut options, base.iter().map(|v| v * 3.0).collect());
            add(&mut options, base.iter().map(|v| v * 4.0).collect());
        }
        if segs <= 3 {
            fn grid(i: usize, acc: &mut Vec<f64>, segs: usize, base: &[f64], deltas: &[f64], out: &mut Vec<Vec<f64>>, add: &AddOption) {
                if i == segs {
                    add(out, acc.clone());
                    return;
                }
                for &d in deltas {
                    acc.push(base[i] + d);
                    grid(i + 1, acc, segs, base, deltas, out, add);
                    acc.pop();
                }
            }
            grid(0, &mut Vec::new(), segs, base, deltas, &mut options, &add);
        } else {
            for i in 0..segs {
                for &d in deltas {
                    if d == 0.0 {
                        continue;
                    }
                    let mut w = base.to_vec();
                    w[i] += d;
                    add(&mut options, w);
                }
            }
        }
        options
    }

    /// **出几种方案再评分选优**（`evenWeight > 0`；051、378）。
    pub(super) fn pick_plan(&self, next_b: Vec<i64>, section_cuts: &[usize], fit_slack: f64, more_rows_slack: f64) -> Vec<i64> {
        let m = self.m;
        let base = self.lines_per_seg(&next_b);
        let section_edges: Vec<usize> = {
            let mut v: Vec<f64> = section_cuts.iter().map(|&c| c as f64).collect();
            js::sort_num(&mut v);
            v.into_iter().map(|c| c as usize).collect()
        };
        let quality = |nb: &[i64]| self.quality(nb);
        let options = self.plan_options(&base);

        let mut pool = Pool { cx: self, best: Plan { score: INF, nb: next_b.clone(), rows: 0.0 }, fits: Vec::new(), all: Vec::new() };
        for want in &options {
            pool.try_want(want);
        }
        // **一套放得下的都没有 → 往行数多的方向再找**（139《主爱有多少》）
        if fit_slack > 0.0 && pool.fits.is_empty() && self.max_cells > 0.0 {
            let cap = self.paper_cap();
            let need: Vec<f64> = (0..base.len())
                .map(|i| {
                    let lo = self.cuts[i];
                    let hi = self.cuts.get(i + 1).copied().unwrap_or(m);
                    jmax(1.0, (self.fit_span(lo, hi) / cap).ceil())
                })
                .collect();
            for d in 0..=2 {
                let w: Vec<f64> = need.iter().enumerate().map(|(i, &v)| jmax(base[i], v) + d as f64).collect();
                pool.try_want(&w);
            }
        }
        // 第一遍那套也要参与评分
        if quality(&next_b) <= pool.best.score {
            pool.best = Plan { score: quality(&next_b), nb: next_b.clone(), rows: 0.0 };
        }
        pool.consider(quality(&next_b), next_b.clone());
        // **让平行的两行一样长**（061《坚固保障》）
        let snapshot = pool.all.clone();
        for o in &snapshot {
            if let Some(v) = self.align_parallel(&o.nb) {
                // 补出来的那套不许有碎行（403）
                if self.not_too_thin(&v, 1.0 / 3.0, false) {
                    let q = quality(&v);
                    pool.consider(q, v);
                }
            }
        }
        // **只爬有希望的那些**
        let mut sorted = pool.all.clone();
        js::sort_by(&mut sorted, |a, b| a.score - b.score);
        for o in sorted.iter().take(HILL_PLANS) {
            if let Some(v) = self.improve(&o.nb, &section_edges) {
                if self.not_too_thin(&v, 1.0 / 3.0, false) {
                    let q = quality(&v);
                    pool.consider(q, v);
                }
            }
        }
        let Pool { mut best, fits, all, .. } = pool;
        // **行数多的方案优先**（066《普世欢腾》）；多出来的那一行得是一整行（355、096、103）
        if more_rows_slack > 0.0 {
            let mut ok: Vec<Plan> = all.iter().filter(|f| f.score <= best.score + more_rows_slack && self.not_too_thin(&f.nb, 0.35, true)).cloned().collect();
            js::sort_by(&mut ok, |a, b| jor(b.rows - a.rows, a.score - b.score));
            if let Some(o) = ok.first() {
                best = Plan { score: o.score, nb: o.nb.clone(), rows: 0.0 };
            }
        }
        // **纸张只当平局的裁判**（070《天使歌唱》）；「撂挑子」那一档与 `FIT_SLACK` 无关（297、066、459、034）
        let abdicated = self.content_only && self.over_ratio(&best.nb) >= ABDICATE_RATIO;
        if fit_slack > 0.0 || abdicated {
            let slack = if abdicated { INF } else { fit_slack };
            let mut ok: Vec<Plan> = fits.iter().filter(|f| f.score <= best.score + slack).cloned().collect();
            if abdicated {
                js::sort_by(&mut ok, |a, b| jor(a.score - b.score, b.rows - a.rows));
            } else {
                js::sort_by(&mut ok, |a, b| jor(b.rows - a.rows, a.score - b.score));
            }
            if let Some(o) = ok.first() {
                best = Plan { score: o.score, nb: o.nb.clone(), rows: 0.0 };
            } else if abdicated {
                // 一套放得下的都没有 → 在不碎的方案里挑超得最少的那一套（034《用我一生》）
                let mut near: Vec<Plan> = all.iter().filter(|f| self.not_too_thin(&f.nb, 0.35, false)).cloned().collect();
                js::sort_by(&mut near, |a, b| jor(self.over_ratio(&a.nb) - self.over_ratio(&b.nb), a.score - b.score));
                if let Some(o) = near.first() {
                    if self.over_ratio(&o.nb) < self.over_ratio(&best.nb) {
                        best = Plan { score: o.score, nb: o.nb.clone(), rows: 0.0 };
                    }
                }
            }
        }
        if self.content_only {
            best = self.keep_breath_rest(best, &section_edges);
        }
        best.nb
    }

    /// **收气休止留在上一行**（D5，019《拥戴祂为王》）：试着挪到那串休止之后。
    fn keep_breath_rest(&self, mut best: Plan, section_edges: &[usize]) -> Plan {
        let k = self.k;
        let mut bs = self.bounds_of(&best.nb);
        let mut q = self.quality(&best.nb);
        let mut kk = 1;
        while kk + 1 < bs.len() {
            if self.cuts.contains(&bs[kk]) {
                kk += 1;
                continue;
            }
            let idx = self.cand[bs[kk] - 1];
            if !self.breath_thrown(idx) {
                kk += 1;
                continue;
            }
            let from = bs[kk];
            let mut pick: i64 = -1;
            let mut pick_q = q + HILL_MIN_GAIN;
            let mut j = idx + 1;
            while j < k && self.flat[j].mi == self.flat[idx].mi && self.flat[j].chord.rest {
                let b = self.cand.iter().position(|&c| c == j).map(|p| p + 1).unwrap_or(0);
                if b <= from || b >= bs[kk + 1] || self.breath_thrown(j) || !self.decent_cut(b) {
                    j += 1;
                    continue;
                }
                bs[kk] = b;
                let nb = self.nb_of(&bs);
                let qb = self.quality(&nb);
                if qb < pick_q
                    && self.seg_ratio(&nb, section_edges) >= jmin(D8_RATIO, self.seg_ratio(&best.nb, section_edges))
                    && self.overflows(&nb) <= self.overflows(&best.nb)
                {
                    pick = b as i64;
                    pick_q = qb;
                }
                bs[kk] = from;
                j += 1;
            }
            if pick > 0 {
                bs[kk] = pick as usize;
                best = Plan { score: pick_q, nb: self.nb_of(&bs), rows: 0.0 };
                q = pick_q;
            }
            kk += 1;
        }
        best
    }

    /// **双纵线处恰好唱完一句，必断**（回候选边界，= 候选下标 + 1）：标点与双纵线两样凭据互证，就是一段的收尾，行长再匀也不跨过去。
    /// 下一段的弱起常写在双纵线之前（「…的人。快‖来，…」），这时断在弱起之前——与段落标题错开同一口径（`section_pickup_at`）。
    /// 只加分不够：双纵线分落在弱起那个字上，而句号处的断点代价本来就是 0，选方案时仍会为行长匀跨过去。
    /// 双纵线旁没有句末标点的不管（线可能只是转拍号、分乐句用），两侧剩不下半行的也不强制。
    fn double_bar_cuts(&self) -> Vec<usize> {
        let (k, m) = (self.k, self.m);
        let mut out = Vec::new();
        for bar in 0..k.saturating_sub(1) {
            let f = self.flat[bar];
            if !f.is_last || self.measures[f.mi].barline.as_deref() != Some("light-light") {
                continue;
            }
            let at = self.section_pickup_at(bar);
            if !self.ends_sentence_at(at) {
                continue;
            }
            let idx = self.past_breath_rest(at);
            let Some(c) = (0..m).find(|&c| self.cand[c] == idx) else { continue };
            let b = c + 1;
            if self.cells_between(0, b) >= FORCED_CUT_TAIL_CELLS && self.cells_between(b, m) >= FORCED_CUT_TAIL_CELLS {
                out.push(b);
            }
        }
        out
    }

    /// 选好的方案里**补上双纵线断点**（见 `double_bar_cuts`），其余断点原样留着。
    /// 不放进 `cuts` 当段界：那样两边各自重新摊行长，原来断得好好的几行会跟着变（两行并成一长行）。
    /// 紧挨着补的这一刀、只隔得下不到半行的旧断点让位；旧断点是段界的不动，这一刀就不补了。
    /// 只有被这一刀切碎的那半行例外：并进隔壁一行、重选那一处断点（见 `absorb_fragment`）。
    pub(super) fn with_double_bar_cuts(&self, nb: Vec<i64>, forced: &mut OSet) -> Vec<i64> {
        let mut bs = self.bounds_of(&nb);
        let mut changed = false;
        for b in self.double_bar_cuts() {
            let last = self.flat[self.cand[b - 1]];
            if bs.contains(&b) {
                if last.is_last {
                    forced.add(last.mi + 1);
                }
                continue;
            }
            let near = |x: usize| self.cells_between(x.min(b), x.max(b)) < FORCED_CUT_TAIL_CELLS;
            // 旁边已有动不得的断点（段落标题），或与已有断点之间只隔着休止：就算断过了，再补一刀会把那个「0」单独断成一行
            let only_rests = |x: usize| self.flat[self.cand[x.min(b) - 1] + 1..=self.cand[x.max(b) - 1]].iter().all(|f| f.chord.rest);
            if bs.iter().any(|&x| x > 0 && x < self.m && near(x) && (self.cuts.contains(&x) || only_rests(x))) {
                continue;
            }
            bs.retain(|&x| x == 0 || x == self.m || !near(x));
            let at = bs.partition_point(|&x| x < b);
            let whole = self.dur_between(bs[at - 1], bs[at]);
            bs.insert(at, b);
            // 先右后左：右侧增删断点不影响左侧的下标
            for right in [true, false] {
                let (from, to) = if right { (at, at + 1) } else { (at - 1, at) };
                if self.dur_between(bs[from], bs[to]) < whole * D8_RATIO {
                    if let Some(v) = self.absorb_fragment(&bs, at, right) {
                        bs = v;
                    }
                }
            }
            if last.is_last {
                forced.add(last.mi + 1);
            }
            changed = true;
        }
        if changed {
            self.nb_of(&bs)
        } else {
            nb
        }
    }

    /// 双纵线那一刀（`bs[at]`）把一行切成一长一短，短的那半行（在右侧或左侧）并进隔壁一行：去掉两者之间的断点，
    /// 隔壁那行另一头的断点在两边之间重选一处（并过来一截，原来的落点多半就不合适了）。
    /// 「…的人。｜快来，你两手空空；｜来，…大工。主基督，｜已降生…」→「快来，…大工。｜主基督，已降生…」。
    /// 整套评分变好才算；更远的行不动，段界不跨。
    fn absorb_fragment(&self, bs: &[usize], at: usize, right: bool) -> Option<Vec<usize>> {
        // 朝外第 `n` 处断点的下标
        let outward = |n: usize| if right { Some(at + n).filter(|&k| k < bs.len()) } else { at.checked_sub(n) };
        let fixed = |k: usize| k == 0 || k == bs.len() - 1 || self.cuts.contains(&bs[k]);
        let gone = outward(1).filter(|&k| !fixed(k))?;
        let next = outward(2)?;
        let mut out = bs.to_vec();
        let mut best = (self.quality(&self.nb_of(bs)), None);
        let mut consider = |v: Vec<usize>| {
            let q = self.quality(&self.nb_of(&v));
            if q < best.0 {
                best = (q, Some(v));
            }
        };
        out.remove(gone);
        consider(out.clone());
        if !fixed(next) {
            let far = bs[outward(3)?];
            let k = if right { next - 1 } else { next };
            for c in bs[at].min(far) + 1..bs[at].max(far) {
                if self.decent_cut(c) {
                    out[k] = c;
                    consider(out.clone());
                }
            }
        }
        best.1
    }

    /// 全部候选断点连同凭据（见 `PhraseBreaks.cuts`）。
    pub(super) fn cut_candidates(&self) -> Vec<CutCandidate> {
        self.cand
            .iter()
            .map(|&idx| CutCandidate {
                chord: idx,
                mi: self.flat[idx].mi,
                is_last: self.flat[idx].is_last,
                score: self.score_at(idx) - self.head_penalty(idx),
                end: self.end_after[idx],
                parallel: jmin(self.parallel_at(idx), 12.0),
            })
            .collect()
    }

    /// 回溯：小节末→小节边界换行，否则→行内换行。回（新行起点小节，行内换行的和弦）。
    pub(super) fn line_breaks(&self, next_b: &[i64]) -> (OSet, OSet) {
        let (n, m) = (self.n, self.m);
        let mut measure_breaks = OSet::default();
        let mut mid_breaks = OSet::default();
        let mut a: i64 = 0;
        while a < m as i64 {
            let b = next_b[a as usize];
            if b <= a {
                break;
            }
            if (b as usize) < m {
                let ci = self.flat[self.cand[b as usize - 1]];
                if ci.is_last {
                    measure_breaks.add(ci.mi + 1);
                } else {
                    mid_breaks.add(self.cand[b as usize - 1]);
                }
            }
            a = b;
        }
        // 行首不留一个孤零零的休止（193《主恩更多》）：并到上一行去；整小节都是休止的同理
        for c in mid_breaks.0.clone() {
            let Some(nx) = self.flat.get(c + 1) else { continue };
            if !nx.chord.rest || !nx.is_last {
                continue;
            }
            mid_breaks.delete(c);
            if nx.is_last {
                measure_breaks.add(nx.mi + 1);
            } else {
                mid_breaks.add(c + 1);
            }
        }
        for mi in measure_breaks.0.clone() {
            if mi >= n || self.chords_per[mi].is_empty() {
                continue;
            }
            if !self.chords_per[mi].iter().all(|c| c.rest) {
                continue;
            }
            measure_breaks.delete(mi);
            if mi + 1 < n {
                measure_breaks.add(mi + 1);
            }
        }
        (measure_breaks, mid_breaks)
    }
}
