//! **五线谱 ↔ 六线谱互证**：同一段音印了两遍——五线谱给音高与时值，TAB 给弦与品。
//!
//! - [`pair_row`]（拼接时逐行）：横向同一列（同 x）的几个音（含另一声部的）与这一列的品位配对：低音配低音弦，
//!   数目相同按序一一对上，不同时按「音 − 品」离标准调弦那根弦最近（模八度）保序配
//! - [`settle`]（整曲拼完）：逐声部由配上的对子推调弦——每根弦取「音 − 品」的众数（Drop D 之类的非标准调弦这样推出来）；
//!   整体比标准调弦差整八度的是谱号的小「8」没认出，谱号与音一起挪；剩下对不上的按 TAB 改音高（品位数字印得清楚，
//!   五线谱错在临时记号漏认、加线数错的多）
//!
//! 死音（品位印「X」）只有弦没有品：配对时与哪个音都不冲突，不进推调弦、不拿来改音高；调弦推出来后品位按「音 − 空弦音」补算。
use super::Fret;
use dolce_omr_core::sheet::music::{ClefSign, Key, Pitch};
use dolce_omr_core::sheet::result::{codes, Src};
use dolce_omr_core::sheet::score::{Measure, Score, TabFret};

/// 品位与音横向至多差这么多（相对谱表线距）才算同一列。
const COL_DX: f64 = 1.5;
/// 同一列里几个音的 x 至多差这么多（相对谱表线距；两个声部同时值的音并排印）。
const SAME_COL: f64 = 1.0;
/// 死音补算的品位上限（音高离空弦再远是配错了弦，夹到这里）。
const MAX_DEAD_FRET: i32 = 24;
/// 推出的空弦音离标准调弦至多差这么多半音，再多按标准调弦（只有一两个对子、又都配错的弦）。
const TUNE_DEV: i32 = 5;

/// 标准调弦（高音弦在前、实际音高的 MIDI 号）：六弦吉他；七弦多一根低音 B。
fn standard(n: usize) -> Vec<i32> {
    let mut v = vec![64, 59, 55, 50, 45, 40];
    if n >= 7 {
        v.push(35);
    }
    v
}

/// 两个音程模八度的距离（0–6）。
fn mod12(d: i32) -> i32 {
    let m = d.rem_euclid(12);
    m.min(12 - m)
}

/// 一行谱：`anchors` 是这一行各和弦的 (x, 小节下标, 事件下标)（`ms` 是这一行的小节），`sp` 谱表线距。
pub fn pair_row(frets: &[Fret], anchors: &[(f64, usize, usize)], ms: &mut [Measure], sp: f64) {
    if frets.is_empty() || anchors.is_empty() {
        return;
    }
    let mut a: Vec<(f64, usize, usize)> = anchors.to_vec();
    a.sort_by(|p, q| p.0.total_cmp(&q.0));
    // 并成列
    let mut cols: Vec<Vec<(f64, usize, usize)>> = Vec::new();
    for x in a {
        match cols.last_mut() {
            Some(c) if x.0 - c[0].0 <= sp * SAME_COL => c.push(x),
            _ => cols.push(vec![x]),
        }
    }
    let cx = |c: &Vec<(f64, usize, usize)>| c.iter().map(|v| v.0).sum::<f64>() / c.len() as f64;
    // 每个品位归最近的列
    let mut got: Vec<Vec<&Fret>> = vec![Vec::new(); cols.len()];
    for f in frets {
        if let Some((ci, d)) = cols.iter().enumerate().map(|(i, c)| (i, (cx(c) - f.x).abs())).min_by(|p, q| p.1.total_cmp(&q.1)) {
            if d <= sp * COL_DX {
                got[ci].push(f);
            }
        }
    }
    let n = frets.iter().map(|f| f.string as usize).max().unwrap_or(6).max(6);
    let std = standard(n);
    for (c, fs) in cols.iter().zip(got) {
        if fs.is_empty() {
            continue;
        }
        // 列里的音（自低到高）：(小节, 事件, 音)
        let mut ps: Vec<(usize, usize, Pitch)> = Vec::new();
        for &(_, j, e) in c {
            for p in &ms[j].events[e].pitches {
                if !ps.iter().any(|q| q.0 == j && q.1 == e && q.2 == *p) {
                    ps.push((j, e, *p));
                }
            }
        }
        ps.sort_by_key(|q| q.2.midi());
        // 品位自低音弦到高音弦；同一根弦只留一个
        let mut fs: Vec<&Fret> = fs;
        fs.sort_by(|p, q| q.string.cmp(&p.string).then(p.x.total_cmp(&q.x)));
        fs.dedup_by_key(|f| f.string);
        let cost = |p: &Pitch, f: &Fret| if f.dead { 0 } else { mod12(p.midi() - f.fret as i32 - std.get(f.string as usize - 1).copied().unwrap_or(40)) };
        for (pi, fi) in align(&ps.iter().map(|q| q.2).collect::<Vec<_>>(), &fs, &cost) {
            let (j, e, p) = ps[pi];
            let f = fs[fi];
            ms[j].events[e].frets.push(TabFret { pitch: p, string: f.string, fret: f.fret, dead: f.dead });
        }
    }
}

/// 保序配对（音自低到高、品位自低音弦到高音弦）：数目相同直接一一对上；不同时动态规划取总花费最小的保序配法，配满较短的一边。
fn align<P, F>(ps: &[P], fs: &[&F], cost: &dyn Fn(&P, &F) -> i32) -> Vec<(usize, usize)> {
    let (n, m) = (ps.len(), fs.len());
    if n == m {
        return (0..n).map(|i| (i, i)).collect();
    }
    let k = n.min(m);
    // best[i][j][t]：前 i 个音、前 j 个品位配了 t 对的最小花费
    const INF: i32 = i32::MAX / 4;
    let mut best = vec![vec![vec![INF; k + 1]; m + 1]; n + 1];
    for row in best.iter_mut() {
        for cell in row.iter_mut() {
            cell[0] = 0;
        }
    }
    for i in 1..=n {
        for j in 1..=m {
            for t in 1..=k {
                let mut v = best[i - 1][j][t].min(best[i][j - 1][t]);
                if best[i - 1][j - 1][t - 1] < INF {
                    v = v.min(best[i - 1][j - 1][t - 1] + cost(&ps[i - 1], fs[j - 1]));
                }
                best[i][j][t] = v;
            }
        }
    }
    let (mut i, mut j, mut t) = (n, m, k);
    let mut out = Vec::new();
    while t > 0 && i > 0 && j > 0 {
        if best[i - 1][j - 1][t - 1] < INF && best[i][j][t] == best[i - 1][j - 1][t - 1] + cost(&ps[i - 1], fs[j - 1]) {
            out.push((i - 1, j - 1));
            i -= 1;
            j -= 1;
            t -= 1;
        } else if best[i - 1][j][t] == best[i][j][t] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    out.reverse();
    out
}

/// 众数（并列取小的）。
/// 众数，票数相同取小的（排好序再交给共用的 [`dolce_omr_core::geom::mode`]，先出现的就是小的）。
fn mode(v: &[i32]) -> Option<i32> {
    let mut s = v.to_vec();
    s.sort_unstable();
    dolce_omr_core::geom::mode(s).map(|b| b.0)
}

/// [`settle`] 替用户定下、该请他看一眼的地方：哪个声部、第几小节、那个音的识别出处。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settled {
    /// [`codes::TAB_PITCH`] 或 [`codes::TAB_TUNING`]。
    pub code: &'static str,
    pub part: usize,
    pub measure: usize,
    pub src: Src,
}

/// 整曲：逐声部推调弦、挪八度、按 TAB 改对不上的音高，调弦记到声部上。回改过的音，与推出来不是标准调弦的声部（指到它头一个带品位的音）。
pub fn settle(score: &mut Score) -> Vec<Settled> {
    let mut out = Vec::new();
    for (pi, part) in score.parts.iter_mut().enumerate() {
        let pairs: Vec<(i32, u8, u8)> = part.measures.iter().flat_map(|m| m.events.iter()).flat_map(|e| e.frets.iter()).filter(|f| !f.dead).map(|f| (f.pitch.midi(), f.string, f.fret)).collect();
        if pairs.is_empty() {
            continue;
        }
        let n = pairs.iter().map(|p| p.1 as usize).max().unwrap_or(6).max(6);
        let std = standard(n);
        // 整八度：谱号上的小「8」没认出（或认多了），音与谱号一起挪
        let oct = mode(&pairs.iter().map(|&(m, s, f)| ((m - f as i32 - std[s as usize - 1]) as f64 / 12.0).round() as i32).collect::<Vec<_>>()).unwrap_or(0);
        if oct != 0 {
            shift_octave(&mut part.measures, -oct);
        }
        // 各弦空弦音：「音 − 品」的众数
        let open: Vec<i32> = (0..n)
            .map(|k| {
                let v: Vec<i32> = pairs.iter().filter(|p| p.1 as usize == k + 1).map(|&(m, _, f)| m - 12 * oct - f as i32).collect();
                mode(&v).filter(|o| (o - std[k]).abs() <= TUNE_DEV).unwrap_or(std[k])
            })
            .collect();
        if open != std {
            let first = part.measures.iter().enumerate().find_map(|(mi, m)| m.events.iter().find(|e| e.frets.iter().any(|f| !f.dead)).map(|e| (mi, src_of(e, None))));
            out.extend(first.map(|(measure, src)| Settled { code: codes::TAB_TUNING, part: pi, measure, src }));
        }
        // 对不上的按 TAB 改音高（调号照这一处现行的）
        let mut key = Key::default();
        for (mi, m) in part.measures.iter_mut().enumerate() {
            if let Some(k) = m.attrs.key {
                key = k;
            }
            for e in m.events.iter_mut() {
                for fi in 0..e.frets.len() {
                    let f = e.frets[fi];
                    if f.dead {
                        e.frets[fi].fret = (f.pitch.midi() - open[f.string as usize - 1]).clamp(0, MAX_DEAD_FRET) as u8;
                        continue;
                    }
                    let want = open[f.string as usize - 1] + f.fret as i32;
                    if f.pitch.midi() != want {
                        out.push(Settled { code: codes::TAB_PITCH, part: pi, measure: mi, src: src_of(e, Some(f.pitch)) });
                        let np = Pitch::from_midi(want, key);
                        repitch(e, f.pitch, np, key);
                        e.frets[fi].pitch = np;
                    }
                }
            }
        }
        part.tuning = Some(open.iter().map(|&m| Pitch::from_midi(m, Key::default())).collect());
    }
    out
}

/// 事件里这个音（没给或找不到取第一个头）的识别出处。
fn src_of(e: &dolce_omr_core::sheet::score::Event, p: Option<Pitch>) -> Src {
    e.src.iter().find(|h| p.is_some() && h.pitch == p).or(e.src.first()).map(|h| h.src).unwrap_or_default()
}

/// 一个事件里的音 `old` 改成 `new`：音、出处、明印的临时记号、叉形头、延音线所连的音都跟着改；新音不在调内的补印临时记号。
/// 延音线不跟着改的话写出端按音高找不到它连的头，整条丢掉（两端一起改，仍是同音）。
fn repitch(e: &mut dolce_omr_core::sheet::score::Event, old: Pitch, new: Pitch, key: Key) {
    for p in e.pitches.iter_mut().filter(|p| **p == old) {
        *p = new;
    }
    e.pitches.sort_by_key(|p| p.midi());
    e.pitches.dedup();
    for h in e.src.iter_mut().filter(|h| h.pitch == Some(old)) {
        h.pitch = Some(new);
    }
    for c in e.cross.iter_mut().filter(|c| **c == old) {
        *c = new;
    }
    for p in e.spans.iter_mut().filter_map(|s| s.pitch.as_mut()).filter(|p| **p == old) {
        *p = new;
    }
    e.shown.retain(|s| s.0 != old);
    if new.alter != key.alter_of(new.step) {
        e.shown.push((new, new.alter));
    }
}

/// 整个声部的音挪 `oct` 个八度，G / F / C 谱号的八度标记一起挪（看着的谱面不变，只是记音高低）；延音线所连的音同挪。
fn shift_octave(ms: &mut [Measure], oct: i32) {
    let mv = |p: &mut Pitch| p.octave = (p.octave as i32 + oct) as i8;
    for m in ms.iter_mut() {
        for c in m.attrs.clef.iter_mut().chain(m.mid.iter_mut().filter_map(|a| a.clef.as_mut())) {
            if c.sign != ClefSign::Percussion {
                c.octave = (c.octave as i32 + oct) as i8;
            }
        }
        for e in m.events.iter_mut() {
            e.pitches.iter_mut().for_each(mv);
            e.graces.iter_mut().flatten().for_each(mv);
            e.cross.iter_mut().for_each(mv);
            e.shown.iter_mut().for_each(|s| mv(&mut s.0));
            e.src.iter_mut().filter_map(|h| h.pitch.as_mut()).for_each(mv);
            e.frets.iter_mut().for_each(|f| mv(&mut f.pitch));
            e.spans.iter_mut().filter_map(|s| s.pitch.as_mut()).for_each(mv);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn align_keeps_order_and_picks_cheapest() {
        // 三个音配两个品位：按花费挑中间那个不配
        let ps = [40, 52, 64];
        let fs = [40, 64];
        let fr: Vec<&i32> = fs.iter().collect();
        let got = align(&ps, &fr, &|p: &i32, f: &i32| (p - f).abs());
        assert_eq!(got, vec![(0, 0), (2, 1)]);
        assert_eq!(mode(&[3, 1, 3, 1, 2]), Some(1));
        assert_eq!(mod12(-11), 1);
    }

    /// 标准调弦下三个音：一个与品位对不上，按六线谱改音高并报出来；最低弦整条低一个全音（Drop D），推出调弦、报一次。
    #[test]
    fn settle_reports_what_it_decided() {
        use dolce_omr_core::sheet::score::NoteType;
        use dolce_omr_core::sheet::score::{Event, Part};
        let ev = |midi: i32, string: u8, fret: u8| {
            let p = Pitch::from_midi(midi, Key::default());
            let mut e = Event::new(vec![p], NoteType::Quarter, 0, None);
            e.frets.push(TabFret { pitch: p, string, fret, dead: false });
            e
        };
        let score = |events: Vec<Event>| Score { title: None, credits: vec![], parts: vec![Part { measures: vec![Measure { events, ..Measure::default() }], staves: 1, name: None, credits: None, tuning: None }], layout: None };
        let codes_of = |s: &mut Score| settle(s).iter().map(|x| x.code).collect::<Vec<_>>();
        let mut same = score(vec![ev(64, 1, 0), ev(66, 1, 2), ev(60, 2, 1)]);
        assert_eq!(codes_of(&mut same), Vec::<&str>::new());
        let mut off = score(vec![ev(64, 1, 0), ev(66, 1, 2), ev(67, 1, 2)]);
        assert_eq!(codes_of(&mut off), vec![codes::TAB_PITCH]);
        assert_eq!(off.parts[0].measures[0].events[2].pitches[0].midi(), 66);
        let mut drop_d = score(vec![ev(38, 6, 0), ev(40, 6, 2), ev(64, 1, 0)]);
        assert_eq!(codes_of(&mut drop_d), vec![codes::TAB_TUNING]);
    }
}
