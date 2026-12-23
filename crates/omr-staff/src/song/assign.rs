//! 声部指派与谱号 / 调号沿用：各系统的行配到哪个声部、全曲的调号与谱号读数顺着乐曲定下来。
use super::*;
use dolce_omr_core::geom::mode;

/// 一行谱的特征（声部指派用）：谱号、在花括号的上半 / 下半、有没有词、音域中位、谱面印的声部标签。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StaffProfile {
    pub clef: Option<Clef>,
    pub brace: Option<BraceHalf>,
    /// 在不在行首的方括号里；这一系统没画方括号的为 None。
    pub bracket: Option<bool>,
    pub lyric: bool,
    /// 音域中位（全音阶级数，`C4` = 28）；没有音为 None。
    pub pitch: Option<i32>,
    pub label: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BraceHalf {
    Top,
    Bottom,
}

/// 各页各系统各行谱的特征（按页序、系统序、自上而下）。
pub(super) fn profiles(pages: &[Page]) -> Vec<Vec<StaffProfile>> {
    let mut out = Vec::new();
    for page in pages {
        for sys in &page.layout.systems {
            let mut rows: Vec<StaffProfile> = sys
                .staves
                .iter()
                    .map(|&i| {
                        let clef = page.attrs[i].clef;
                        // 音域：按行首谱号折算各头的全音阶级数取中位（谱号没认出就不量，免得 F 谱号的行按 G 算）
                        let pitch = clef.and_then(|c| median(page.notes[i].chords.iter().flat_map(|ch| ch.heads.iter()).map(|h| c.pitch_at(h.pos)).map(|p| p.octave as i32 * 7 + p.step as i32).collect()));
                        StaffProfile { clef, brace: None, bracket: None, lyric: !page.text.rows[i].lyrics.is_empty(), pitch, label: printed_name(&page.text.rows[i]) }
                    })
                    .collect();
            for &k in &sys.braces {
                rows[k].brace = Some(BraceHalf::Top);
                rows[k + 1].brace = Some(BraceHalf::Bottom);
            }
            if !sys.bracketed.is_empty() {
                for (r, i) in rows.iter_mut().zip(&sys.staves) {
                    r.bracket = Some(sys.bracketed.contains(i));
                }
            }
            out.push(rows);
        }
    }
    out
}

/// 谱行上方印的声部名（「Soprano 1」「Men」，声部进来的那一处印一次）；一行里印了两个不同的（中途换人、分部）说不准，不取。
/// 「间奏」一类不是声部。
fn printed_name(text: &RowText) -> Option<String> {
    let mut names: Vec<String> = text
        .marks
        .iter()
        .filter_map(|m| match &m.dir {
            Dir::Words { text, .. } => dolce_omr_core::text::words::part_name(text),
            _ => None,
        })
        .map(|n| n.to_lowercase())
        .filter(|n| !n.starts_with("inter"))
        .collect();
    names.dedup();
    (names.len() == 1).then(|| names.remove(0))
}

/// 谱号对上 / 对不上的分（对不上要压得住音域那一项：谱号是硬证据）。同为 G 或 F、只差八度记号的不表态（八度小字常读丢）。
const CLEF_HIT: f64 = 2.0;
const CLEF_MISS: f64 = -6.0;
/// 花括号上下半对上 / 对不上的分。这一行在花括号里、槽位不在的也按对不上扣（钢琴大谱表的两行别配给合唱声部的槽位）。
const BRACE_HIT: f64 = 2.0;
const BRACE_MISS: f64 = -6.0;
/// 有没有词对上的分（单行漏认只丢这么多，不否决）。
const LYRIC_HIT: f64 = 1.5;
/// 标签对上 / 对不上（谱面写着的比量出来的硬，要压得过音域）。
const LABEL_HIT: f64 = 4.0;
const LABEL_MISS: f64 = -8.0;
/// 音域每差一级扣多少、最多扣多少。
const PITCH_W: f64 = 0.35;
const PITCH_CAP: f64 = 4.0;

/// 一个槽位（声部）的特征：由「行数最多那一档系统」的同位行众数 / 中位定。
#[derive(Clone, Debug, Default)]
struct Slot {
    clef: Option<Clef>,
    brace: Option<BraceHalf>,
    bracket: Option<bool>,
    lyric: bool,
    pitch: Option<i32>,
    label: Option<String>,
}

fn median(mut v: Vec<i32>) -> Option<i32> {
    v.sort_unstable();
    v.get(v.len() / 2).copied()
}

fn fit(t: &StaffProfile, s: &Slot, labels: bool) -> f64 {
    let mut v = 0.0;
    if let (Some(a), Some(b)) = (t.clef, s.clef) {
        v += if a == b {
            CLEF_HIT
        } else if a.sign == b.sign {
            0.0
        } else {
            CLEF_MISS
        };
    }
    match (t.brace, s.brace) {
        (Some(a), Some(b)) => v += if a == b { BRACE_HIT } else { BRACE_MISS },
        (Some(_), None) => v += BRACE_MISS,
        _ => {}
    }
    match (t.bracket, s.bracket) {
        (Some(a), Some(b)) => v += if a == b { BRACE_HIT } else { BRACE_MISS },
        // 这一系统没画方括号（只剩独唱一行、一行人声的常不画）：不像是括号里的那几个声部，但不否决
        (None, Some(b)) => v += if b { -LYRIC_HIT } else { LYRIC_HIT },
        _ => {}
    }
    v += if t.lyric == s.lyric { LYRIC_HIT } else { -LYRIC_HIT };
    if let (Some(a), Some(b)) = (t.pitch, s.pitch) {
        v -= ((a - b).abs() as f64 * PITCH_W).min(PITCH_CAP);
    }
    if let (true, Some(a), Some(b)) = (labels, &t.label, &s.label) {
        v += if a == b { LABEL_HIT } else { LABEL_MISS };
    }
    v
}

/// 相邻两槽位谱号、花括号、有无词都一样，音域中位只差一级的，量不出区别（中位差一级是选哪几小节的事），音域拉平，
/// 让行数少的系统按 `place` 的打平规矩落到下面那个槽位。不拉平的话差的这一级决定全曲：望十架满档系统多一行女高一部
/// （只在那一系统出现），单行系统的音域中位恰在两槽之间，修好一个系统的谱号、槽位中位挪一级，全曲单行系统就整体翻到女高一部。
fn twin_pitch(slots: &mut [Slot]) {
    for j in 1..slots.len() {
        let (a, b) = (&slots[j - 1], &slots[j]);
        if let (Some(pa), Some(pb)) = (a.pitch, b.pitch) {
            if a.clef == b.clef && a.brace == b.brace && a.lyric == b.lyric && (pa - pb).abs() <= 1 {
                slots[j - 1].pitch = Some(pb);
            }
        }
    }
}

/// 一个系统的 k 行保序落进 n 个槽位（一维 DP，分高者胜；打平时往下面的槽位放——少印的多半是上面的人声行，伴奏在最下）。
fn place(rows: &[StaffProfile], slots: &[Slot], labels: bool) -> Vec<usize> {
    place_but(rows, slots, labels, None).0
}

/// [`place`] 连同总分；`ban` = 第几行不许落进第几个槽位。行数不少于槽位的没得选，分记 0。
fn place_but(rows: &[StaffProfile], slots: &[Slot], labels: bool, ban: Option<(usize, usize)>) -> (Vec<usize>, f64) {
    let (k, n) = (rows.len(), slots.len());
    if k >= n {
        return ((0..k).map(|i| i.min(n.saturating_sub(1))).collect(), 0.0);
    }
    const NEG: f64 = -1e18;
    let mut f = vec![vec![NEG; n + 1]; k + 1];
    let mut take = vec![vec![false; n + 1]; k + 1];
    f[0].iter_mut().for_each(|v| *v = 0.0);
    for i in 1..=k {
        for j in 1..=n {
            let skip = f[i][j - 1];
            let t = if f[i - 1][j - 1] > NEG && ban != Some((i - 1, j - 1)) { f[i - 1][j - 1] + fit(&rows[i - 1], &slots[j - 1], labels) } else { NEG };
            if t >= skip && t > NEG {
                f[i][j] = t;
                take[i][j] = true;
            } else {
                f[i][j] = skip;
            }
        }
    }
    let mut out = vec![0; k];
    let (mut i, mut j) = (k, n);
    while i > 0 && j > 0 {
        if take[i][j] {
            i -= 1;
            out[i] = j - 1;
        }
        j -= 1;
    }
    (out, f[k][n])
}

/// 一个系统配好之后，哪一行归哪个声部拿不准：不让它落进现在这个槽位，另一种配法的总分差不到音域一级的分（[`PITCH_W`]）——
/// 谱号、花括号、有没有词、标签都分不出高下，只凭音域差一级，那是选哪几小节的事（见 [`twin_pitch`]）。取头一行。
fn unsure(rows: &[StaffProfile], slots: &[Slot], labels: bool) -> Option<usize> {
    if rows.is_empty() || rows.len() >= slots.len() {
        return None;
    }
    let (won, best) = place_but(rows, slots, labels, None);
    (0..rows.len()).find(|&i| best - place_but(rows, slots, labels, Some((i, won[i]))).1 < PITCH_W)
}

/// 同一档行数的系统之间把标签、花括号上下半传开（版式规矩：行数一样的系统各行身份也一样；标签只在声部进入处印一次，
/// 管到下一次印名为止，头一次印名之前的系统照头一次的）。只补空着的。
fn propagate(rows: &mut [Vec<StaffProfile>]) {
    let mut counts: Vec<usize> = rows.iter().map(|r| r.len()).filter(|&k| k > 0).collect();
    counts.sort_unstable();
    counts.dedup();
    for k in counts {
        let group: Vec<usize> = (0..rows.len()).filter(|&s| rows[s].len() == k).collect();
        if group.len() < 2 {
            continue;
        }
        for i in 0..k {
            let mut now = group.iter().find_map(|&s| rows[s][i].label.clone());
            for &s in &group {
                now = rows[s][i].label.clone().or(now);
                rows[s][i].label.clone_from(&now);
            }
        }
        let braced: Vec<usize> = group.iter().copied().filter(|&s| rows[s].iter().any(|t| t.brace.is_some())).collect();
        if braced.is_empty() {
            continue;
        }
        for &s in &group {
            if rows[s].iter().any(|t| t.brace.is_some()) {
                continue;
            }
            for i in 0..k {
                let n = |h: BraceHalf| braced.iter().filter(|&&b| rows[b][i].brace == Some(h)).count();
                if n(BraceHalf::Top) * 2 > braced.len() {
                    rows[s][i].brace = Some(BraceHalf::Top);
                } else if n(BraceHalf::Bottom) * 2 > braced.len() {
                    rows[s][i].brace = Some(BraceHalf::Bottom);
                }
            }
        }
    }
}

/// 同一种排法（行数、各行谱号与花括号都一样）的系统，绝大多数配法相同、只有个别凭音域另配的，跟多数：行数少的系统里哪一行歇着
/// 是全曲的排法，个别系统唱得高些不等于换了人（哈利路亚主复活：二十来个四行系统都是女声、男声加钢琴，三处女声偏高的整行配到了会众行）。
/// 除去音域还分得出高下的（谱号、有没有词、标签）不动；多数不到 [`PEERS`] 倍的（独唱与合唱轮着来）也不动。
fn follow_peers(rows: &[Vec<StaffProfile>], slots: &[Slot], labels: bool, out: &mut [Vec<usize>]) {
    let same = |a: &[StaffProfile], b: &[StaffProfile]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.clef == y.clef && x.brace == y.brace);
    // 不算音域的分
    let score = |r: &[StaffProfile], a: &[usize]| r.iter().zip(a).map(|(t, &s)| fit(&StaffProfile { pitch: None, ..t.clone() }, &slots[s], labels)).sum::<f64>();
    let was = out.to_vec();
    for (i, r) in rows.iter().enumerate().filter(|(_, r)| !r.is_empty() && r.len() < slots.len()) {
        let peers: Vec<&Vec<usize>> = rows.iter().zip(&was).filter(|(o, _)| same(o, r)).map(|(_, a)| a).collect();
        let count = |a: &Vec<usize>| peers.iter().filter(|p| **p == a).count();
        let Some(most) = peers.iter().copied().max_by_key(|a| count(a)) else { continue };
        if *most != was[i] && count(most) >= PEERS * (peers.len() - count(most)) && score(r, most) >= score(r, &was[i]) {
            out[i].clone_from(most);
        }
    }
}

/// 见 [`follow_peers`]：多数的配法是其余的几倍。
const PEERS: usize = 4;

/// **全局指派**：各系统各行落进哪个槽位（声部）。槽位数 = 行数最多的那一档系统，槽位特征由那一档的同位行定；
/// 逐系统保序 DP。三遍：不看标签 → 给槽位定名（先认最满那一档同位行读出的，没有才按头一遍投票；一个名字只归一个槽位）后带标签再排 →
/// 按第二遍的结果重估各槽位的音域再排（最满那一档往往是高潮段、整体偏高）。
///
/// 另交回拿不准的（第几个系统, 第几行；见 [`unsure`]）：行数一样、配法也一样的系统各行身份一样，只报头一个。
pub(super) fn auto_slots(profiles: &[Vec<StaffProfile>]) -> (Vec<Vec<usize>>, Vec<(usize, usize)>) {
    let mut rows = profiles.to_vec();
    propagate(&mut rows);
    let n = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if n < 2 {
        return (rows.iter().map(|r| vec![0; r.len()]).collect(), Vec::new());
    }
    // 行数最多的那一档（只有这一个行数）
    let full: Vec<&Vec<StaffProfile>> = rows.iter().filter(|r| r.len() == n).collect();
    let mut slots: Vec<Slot> = (0..n)
        .map(|k| {
            let braces: Vec<BraceHalf> = full.iter().filter_map(|r| r[k].brace).collect();
            Slot {
                clef: mode(full.iter().filter_map(|r| r[k].clef)).map(|c| c.0),
                brace: if braces.len() * 2 > full.len() { mode(braces).map(|b| b.0) } else { None },
                bracket: mode(full.iter().filter_map(|r| r[k].bracket)).map(|b| b.0),
                lyric: full.iter().filter(|r| r[k].lyric).count() * 2 >= full.len(),
                pitch: median(full.iter().filter_map(|r| r[k].pitch).collect()),
                label: None,
            }
        })
        .collect();
    twin_pitch(&mut slots);
    let run = |slots: &[Slot], labels: bool| -> Vec<Vec<usize>> { rows.iter().map(|r| place(r, slots, labels)).collect() };
    let first = run(&slots, false);
    // 槽位定名
    let mut votes_of = vec![0usize; n];
    for k in 0..n {
        let anchor = mode(full.iter().filter_map(|r| r[k].label.clone()));
        let voted = mode(rows.iter().zip(&first).filter_map(|(r, a)| a.iter().position(|&s| s == k).and_then(|i| r[i].label.clone())));
        slots[k].label = match (anchor, voted) {
            (Some((a, _)), _) => Some(a),
            (None, Some((v, c))) => {
                votes_of[k] = c;
                Some(v)
            }
            _ => None,
        };
    }
    for k in 0..n {
        let Some(lb) = slots[k].label.clone() else { continue };
        if votes_of[k] > 0 && (0..n).any(|j| j != k && slots[j].label.as_deref() == Some(&lb) && (votes_of[j] == 0 || votes_of[j] > votes_of[k])) {
            slots[k].label = None;
        }
    }
    let mut named: Vec<String> = slots.iter().filter_map(|s| s.label.clone()).collect();
    named.sort();
    named.dedup();
    let labels = named.len() >= 2;
    let second = if labels { run(&slots, true) } else { first };
    // 按第二遍重估音域
    for (k, slot) in slots.iter_mut().enumerate() {
        let ps: Vec<i32> = rows.iter().zip(&second).filter_map(|(r, a)| a.iter().position(|&s| s == k).and_then(|i| r[i].pitch)).collect();
        if let Some(p) = median(ps) {
            slot.pitch = Some(p);
        }
    }
    twin_pitch(&mut slots);
    let mut out = run(&slots, labels);
    follow_peers(&rows, &slots, labels, &mut out);
    if std::env::var_os("OMR_SYS_DEBUG").is_some() {
        eprintln!("归声部 槽位 {:?}", slots.iter().map(|s| (s.clef.map(|c| c.sign), s.brace, s.bracket, s.lyric, s.pitch, &s.label)).collect::<Vec<_>>());
        for (r, a) in rows.iter().zip(&out) {
            eprintln!("归声部 {a:?} ← {:?}", r.iter().map(|t| (t.brace, t.bracket, t.lyric, t.pitch, &t.label)).collect::<Vec<_>>());
        }
    }
    let mut guesses: Vec<(usize, usize)> = Vec::new();
    for (n, r) in rows.iter().enumerate() {
        if let Some(i) = unsure(r, &slots, labels).filter(|_| !guesses.iter().any(|g| out[g.0] == out[n])) {
            guesses.push((n, i));
        }
    }
    (out, guesses)
}

/// 各系统的调号读数（同系统互证过的）顺着乐曲定下来：没读出的沿用；孤零零一个系统与前后都不同的照前后改；
/// 收得不干净（后面还跟着像升降号的墨）又比邻近系统少几个同种记号的，照邻近的补——少读常见，转调少见且前后系统会一致。
/// `ends`：各系统行中最后换成的调号。行首读数与上一系统行中换成的调号相同的，是换调后的新调（八段锦行末换两升、下一行行首两升、
/// 再下一行又换回一升），照读数留着，不照前后改。
pub(super) fn settle_keys(read: &[Option<(i8, bool)>], ends: &[Option<i8>]) -> Vec<i8> {
    let mut out: Vec<i8> = settle(read, |a, b| a.unsigned_abs() < b.unsigned_abs() && (a == 0 || (a > 0) == (b > 0))).into_iter().map(|v| v.unwrap_or(0)).collect();
    for i in 1..out.len() {
        if let (Some((v, _)), Some(e)) = (read[i], ends.get(i - 1).copied().flatten()) {
            if v == e {
                out[i] = v;
            }
        }
    }
    out
}

/// 一串按乐曲次序的读数（值, 把握大）定下来：没读出的沿用前一个（开头的取后面第一个）；一段读数夹在两段相同的读数之间、
/// 自己又只有一个或没把握的，照两边改；没把握又是邻段「少读」（`prefix(本段, 邻段)`）的照邻段补；开头结尾孤零零一个没把握的照邻段改。
pub(super) fn settle<T: Copy + PartialEq>(read: &[Option<(T, bool)>], prefix: impl Fn(T, T) -> bool) -> Vec<Option<T>> {
    let n = read.len();
    let mut k: Vec<Option<T>> = read.iter().map(|r| r.map(|x| x.0)).collect();
    let sure: Vec<bool> = read.iter().map(|r| r.is_some_and(|x| x.1)).collect();
    for i in 1..n {
        if k[i].is_none() {
            k[i] = k[i - 1];
        }
    }
    for i in (0..n.saturating_sub(1)).rev() {
        if k[i].is_none() {
            k[i] = k[i + 1];
        }
    }
    if k.iter().any(|v| v.is_none()) {
        return k;
    }
    let mut k: Vec<T> = k.into_iter().map(|v| v.unwrap()).collect();
    for _ in 0..4 {
        let mut changed = false;
        let mut i = 0;
        while i < n {
            let mut j = i;
            while j + 1 < n && k[j + 1] == k[i] {
                j += 1;
            }
            let prev = (i > 0).then(|| k[i - 1]);
            let next = (j + 1 < n).then(|| k[j + 1]);
            let unsure = (i..=j).all(|t| !sure[t]);
            let single = i == j;
            let to = match (prev, next) {
                (Some(p), Some(q)) if p == q && (single || unsure) => Some(p),
                (Some(p), _) if unsure && prefix(k[i], p) => Some(p),
                (_, Some(q)) if unsure && prefix(k[i], q) => Some(q),
                (Some(p), None) if single && unsure => Some(p),
                (None, Some(q)) if single && unsure => Some(q),
                _ => None,
            };
            if let Some(v) = to {
                for x in k.iter_mut().take(j + 1).skip(i) {
                    *x = v;
                }
                changed = true;
            }
            i = j + 1;
        }
        if !changed {
            break;
        }
    }
    k.into_iter().map(Some).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pf(clef: Clef, lyric: bool, pitch: i32) -> StaffProfile {
        StaffProfile { clef: Some(clef), lyric, pitch: Some(pitch), ..Default::default() }
    }

    #[test]
    fn fewer_rows_follow_clef_lyric_and_range() {
        let (g, f) = (Clef::TREBLE, Clef::BASS);
        // 满档：女高 女低 男 钢右 钢左
        let full = vec![pf(g, true, 36), pf(g, true, 32), pf(f, true, 24), pf(g, false, 31), pf(f, false, 21)];
        // 只印钢琴两行的前奏系统
        let piano = vec![pf(g, false, 30), pf(f, false, 20)];
        // 只印人声三行
        let voice = vec![pf(g, true, 35), pf(g, true, 31), pf(f, true, 25)];
        let got = auto_slots(&[full.clone(), piano, voice, full]).0;
        assert_eq!(got[1], vec![3, 4]);
        assert_eq!(got[2], vec![0, 1, 2]);
        assert_eq!(got[0], vec![0, 1, 2, 3, 4]);
    }

    /// 单独一行：与两个槽位都像（谱号、词一样，音域差不到一级）的报拿不准，只报头一个系统；谱号分得出的不报。
    #[test]
    fn rows_that_fit_two_slots_equally_are_reported() {
        let full = vec![pf(Clef::TREBLE, true, 6), pf(Clef::TREBLE, true, 6), pf(Clef::BASS, true, -6)];
        let (_, g) = auto_slots(&[full.clone(), vec![pf(Clef::TREBLE, true, 6)], vec![pf(Clef::TREBLE, true, 6)], vec![pf(Clef::BASS, true, -6)], full]);
        assert_eq!(g, vec![(1, 0)]);
    }

    #[test]
    fn labels_pull_rows_back() {
        let g = Clef::TREBLE;
        let lb = |p: StaffProfile, l: &str| StaffProfile { label: Some(l.into()), ..p };
        let full = vec![lb(pf(g, true, 36), "S1"), lb(pf(g, true, 34), "S2"), lb(pf(g, true, 30), "A")];
        // 女高一部唱低了，音域更像女低，但印着 S1
        let two = vec![lb(pf(g, true, 31), "S1"), pf(g, true, 30)];
        let got = auto_slots(&[full.clone(), full, two]).0;
        assert_eq!(got[2], vec![0, 2]);
    }

    /// 同一种排法里只有一个系统因为唱得高另配的跟多数；两种配法轮着来的不动。
    #[test]
    fn lone_high_system_follows_its_peers() {
        let (g, f) = (Clef::TREBLE, Clef::BASS);
        // 满档：会众 女声 男声 钢右 钢左；四行的会众歇着
        let full = vec![pf(g, true, 36), pf(g, true, 30), pf(f, true, 24), pf(g, false, 31), pf(f, false, 21)];
        let four = |p: i32| vec![pf(g, true, p), pf(f, true, 24), pf(g, false, 31), pf(f, false, 21)];
        let mut rows = vec![full.clone(), full.clone()];
        rows.extend((0..8).map(|_| four(30)));
        rows.push(four(37));
        let got = auto_slots(&rows).0;
        assert_eq!(got[2], vec![1, 2, 3, 4]);
        assert_eq!(got[10], vec![1, 2, 3, 4]);
        let mut rows = vec![full.clone(), full];
        rows.extend((0..8).map(|i| four(if i % 2 == 0 { 30 } else { 37 })));
        let got = auto_slots(&rows).0;
        assert_eq!((got[2][0], got[3][0]), (1, 0));
    }
}

#[cfg(test)]
mod key_tests {
    use super::settle_keys;

    #[test]
    fn underread_rows_follow_neighbours() {
        // 孤零零一个系统少读
        assert_eq!(settle_keys(&[Some((-3, true)), Some((-2, true)), Some((-3, true))], &[]), vec![-3, -3, -3]);
        // 开头两个系统收得不干净、少读一个
        assert_eq!(settle_keys(&[Some((-1, false)), Some((-1, false)), Some((-2, true))], &[]), vec![-2, -2, -2]);
        // 真转调：前后各成一段、都收得干净
        assert_eq!(settle_keys(&[Some((-1, true)), Some((-1, true)), Some((2, true)), Some((2, true))], &[]), vec![-1, -1, 2, 2]);
        // 没读出的沿用
        assert_eq!(settle_keys(&[None, Some((1, true)), None], &[]), vec![1, 1, 1]);
        // 上一系统行中换成两升，这一系统行首两升、下一系统又是一升：换调后的新调，不照前后改
        assert_eq!(settle_keys(&[Some((1, true)), Some((2, true)), Some((1, true))], &[Some(2), Some(1), None]), vec![1, 2, 1]);
    }
}
