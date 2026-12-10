//! **分谱合订**：一个 PDF 里各乐器的分谱一份接一份排（每份从新的一页起，首页重印整套页眉），
//! 按页眉把页分组，整曲照常拼成一条后按组把小节切开，各组成一个声部（名字取谱表左边或页眉上印的乐器名）。
use super::*;
use dolce_omr_core::text::header::{Credit, CreditType, Justify};
use std::ops::Range;

fn norm(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn heads(p: &Page, k: CreditType) -> Vec<String> {
    p.text.credits.iter().filter(|c| c.kind == Some(k)).map(|c| norm(&c.text)).collect()
}

/// 各份分谱的页（下标区间，按页序）。首页的曲名与作曲署名两样都在后面某页的页眉里重印，那一页起另一份；
/// 只重印曲名的是逐页书眉，不算。不是合订的整份一组。
pub(super) fn groups(pages: &[Page]) -> Vec<Range<usize>> {
    let Some(first) = pages.first() else { return Vec::new() };
    let (t0, c0) = (heads(first, CreditType::Title), heads(first, CreditType::Composer));
    let mut starts = vec![0];
    if !t0.is_empty() && !c0.is_empty() {
        starts.extend((1..pages.len()).filter(|&i| heads(&pages[i], CreditType::Title).iter().any(|t| t0.contains(t)) && heads(&pages[i], CreditType::Composer).iter().any(|c| c0.contains(c))));
    }
    starts.iter().enumerate().map(|(k, &s)| s..starts.get(k + 1).copied().unwrap_or(pages.len())).collect()
}

/// 一份分谱的乐器名：首页第一个系统左边印的；没有就取续页页眉都印着、首页页眉里也有的那条；
/// 再没有（只一页）取首页页眉里最靠上的靠左一条（曲名下、署名旁）。
fn name(pages: &[Page]) -> Option<String> {
    let p0 = pages.first()?;
    if let Some(l) = p0.layout.systems.first().and_then(|sys| sys.staves.iter().find_map(|&i| p0.text.labels.get(i).cloned().flatten())) {
        return Some(l);
    }
    let texts = |p: &Page| p.text.credits.iter().map(|c| norm(&c.text)).collect::<Vec<_>>();
    if pages.len() > 1 {
        if let Some(t) = texts(p0).into_iter().find(|t| pages[1..].iter().all(|p| texts(p).contains(t))) {
            return Some(t);
        }
    }
    p0.text.credits.iter().filter(|c| c.justify == Justify::Left && c.kind != Some(CreditType::Title)).min_by(|a, b| a.rect.1.total_cmp(&b.rect.1)).map(|c| norm(&c.text))
}

/// 一份分谱自己的页眉：首页印的（乐器名那条归声部名，不记），加各页的页脚、续页书眉里的页码与乐器名（记 `PartName`），页号按这一份里的页序。
fn own_credits(pages: &[Page], name: Option<&str>) -> Vec<Credit> {
    let is_name = |c: &Credit| name == Some(norm(&c.text).as_str());
    let mut out: Vec<Credit> = pages.first().map_or(Vec::new(), |p| p.text.credits.iter().filter(|c| !is_name(c)).cloned().collect());
    for (j, p) in pages.iter().enumerate() {
        // 书眉只留页码与乐器名（其余是首行谱上方的文字指示）
        let running = p.text.running.iter().filter(|c| j > 0 && (is_name(c) || c.kind == Some(CreditType::PageNumber))).map(|c| Credit { kind: if is_name(c) { Some(CreditType::PartName) } else { c.kind }, ..c.clone() });
        out.extend(running.chain(p.text.footer.iter().cloned()).map(|c| Credit { page: j as u32, ..c }));
    }
    out
}

/// 照分组把整曲的各声部切开：第 g 组第 p 声部成新的一个声部（组内次序不变），系统的行改指新声部、小节号改成新声部里的下标；
/// 各声部记下自己那一组首页的页眉（`Part::credits`，写出时另成一份谱）。
/// 切开处起头没印的谱号、调号、拍号照前面现行的补上（各份分谱在 MusicXML 里要自带）。原声部是别组合出来的大谱表、这一组只用上谱表的，
/// 切开后去掉下谱表。关联表（`assignment`）仍是原来的槽位。
pub(super) fn split(song: &mut Song, pages: &[Page], gs: &[Range<usize>]) {
    let group_of = |page1: usize| gs.iter().position(|g| g.contains(&(page1 - 1))).unwrap_or(0);
    let nslot = song.slot_at.len();
    let nparts = song.score.parts.len();
    // (组, 原声部) → 小节区间
    let mut span: Vec<Vec<Option<(usize, usize)>>> = vec![vec![None; nparts]; gs.len()];
    // 别的组的大谱表（扬琴）会把这个声部合成两谱表、低音谱号的行又多半指派到下谱表槽位。一组里没有哪个系统上下两行都印着的，
    // 这份分谱就是一个谱表：(组, 原声部) → 有没有同系统的上下两行、落在下谱表的行的小节区间
    let mut both = vec![vec![false; nparts]; gs.len()];
    let mut lower: Vec<Vec<Vec<(usize, usize)>>> = vec![vec![Vec::new(); nparts]; gs.len()];
    for s in &song.systems {
        let g = group_of(s.page);
        let at = |r: &RowLayout| song.slot_at.get(r.part).copied().unwrap_or((r.part, 1));
        for r in &s.rows {
            let (p, st) = at(r);
            if st == 2 && p < nparts {
                lower[g][p].push((r.from, r.to));
                if s.rows.iter().any(|q| at(q) == (p, 1)) {
                    both[g][p] = true;
                }
            }
            if let Some(x) = span[g].get_mut(p) {
                *x = Some(x.map_or((r.from, r.to), |(a, b)| (a.min(r.from), b.max(r.to))));
            }
        }
    }
    let old = std::mem::take(&mut song.score.parts);
    let mut new_idx: Vec<Vec<Option<usize>>> = vec![vec![None; nparts]; gs.len()];
    let mut lo_of: Vec<Vec<usize>> = vec![vec![0; nparts]; gs.len()];
    let mut next_lo = vec![0usize; nparts];
    for (g, range) in gs.iter().enumerate() {
        let nm = name(&pages[range.clone()]);
        let own = own_credits(&pages[range.clone()], nm.as_deref());
        for (p, part) in old.iter().enumerate() {
            let Some((a, b)) = span[g][p] else { continue };
            let lo = a.max(next_lo[p]);
            let hi = b.min(part.measures.len().saturating_sub(1));
            if lo > hi {
                continue;
            }
            next_lo[p] = hi + 1;
            let mut measures = part.measures[lo..=hi].to_vec();
            let single = part.staves == 2 && !both[g][p];
            if single {
                let is_lower = |i: usize| lower[g][p].iter().any(|&(a, b)| (a..=b).contains(&i));
                measures = one_staff(&part.measures[..=hi], lo, is_lower);
            }
            let staves = if single { 1 } else { part.staves };
            carry_attrs(&part.measures[..lo], &mut measures[0], staves == 2);
            new_idx[g][p] = Some(song.score.parts.len());
            lo_of[g][p] = lo;
            song.score.parts.push(Part { measures, staves, name: nm.clone(), credits: Some(own.clone()), tuning: None });
        }
    }
    let mut slot_at = vec![(0usize, 1u8); nslot * gs.len()];
    for g in 0..gs.len() {
        for (s, &(p, st)) in song.slot_at.iter().enumerate() {
            if let Some(np) = new_idx[g].get(p).copied().flatten() {
                slot_at[g * nslot + s] = (np, if song.score.parts[np].staves == 1 { 1 } else { st });
            }
        }
    }
    for s in song.systems.iter_mut() {
        let g = group_of(s.page);
        for r in s.rows.iter_mut() {
            let p = song.slot_at.get(r.part).map_or(r.part, |a| a.0);
            let lo = lo_of[g].get(p).copied().unwrap_or(0);
            r.from = r.from.saturating_sub(lo);
            r.to = r.to.saturating_sub(lo);
            r.part += g * nslot;
        }
    }
    song.slot_at = slot_at;
    // 页眉里印的乐器名已归声部，不再当署名
    if let Some(n) = song.score.parts.first().and_then(|p| p.name.clone()) {
        song.score.credits.retain(|c| norm(&c.text) != n);
    }
}

/// 两谱表声部的第 `lo` 小节起收成一个谱表：`is_lower` 的小节取下谱表、其余取上谱表。拼接时谱号、调号、拍号按槽位只在变了时记，
/// 谱号、调号上下两谱表各自跟着走（下谱表接在别组同谱号的大谱表后面就没印），拍号全曲一个；换到另一谱表取的小节、与已写出的不同就照现行的补上，相同的去掉。
/// 上谱表的调号、拍号合大谱表时掺了下谱表的（上面没读出取下面的），只在上谱表那几小节是拼接补的空小节时才会掺，不另分。
fn one_staff(all: &[Measure], lo: usize, is_lower: impl Fn(usize) -> bool) -> Vec<Measure> {
    #[derive(Clone, Copy, Default, PartialEq)]
    struct Now {
        clef: Option<Clef>,
        key: Option<Key>,
        time: Option<dolce_omr_core::sheet::music::Time>,
    }
    let step = |now: Now, a: Option<&Attrs>| match a {
        Some(a) => Now { clef: a.clef.or(now.clef), key: a.key.or(now.key), time: a.time.or(now.time) },
        None => now,
    };
    let (mut up, mut low, mut written) = (Now::default(), Now::default(), Now::default());
    let mut time_now = None;
    let mut prev: Option<bool> = None;
    let mut out = Vec::new();
    for (i, m) in all.iter().enumerate() {
        let start_up = step(up, Some(&m.attrs));
        let start_low = step(low, m.staff_attrs.iter().find(|a| a.staff == 2));
        // 拍号拼接时是全曲一个现行值（只在变了时记、哪个槽位记都行），上下谱表合起来跟
        let time_start = m.attrs.time.or(m.staff_attrs.iter().find_map(|a| a.time)).or(time_now);
        time_now = m.mid.iter().filter_map(|a| a.time).last().or(time_start);
        up = m.mid.iter().filter(|a| a.staff <= 1).fold(start_up, |n, a| step(n, Some(a)));
        low = m.mid.iter().filter(|a| a.staff == 2).fold(start_low, |n, a| step(n, Some(a)));
        if i < lo {
            continue;
        }
        let mut n = m.clone();
        let from_low = is_lower(i);
        if from_low {
            lift_lower(&mut n);
        } else {
            n.events.retain(|e| e.staff != 2);
            n.staff_attrs.retain(|a| a.staff != 2);
            n.mid.retain(|a| a.staff != 2);
        }
        let want = if from_low { start_low } else { start_up };
        // 换谱表的那一小节：与已写出的相同的不再记（那一谱表自己按槽位记的，接在另一谱表后面成了重复）；没记、又与已写出的不同的照现行补上
        let switched = prev != Some(from_low);
        prev = Some(from_low);
        macro_rules! settle {
            ($f:ident, $want:expr) => {
                if switched && n.attrs.$f.is_some() && n.attrs.$f == written.$f {
                    n.attrs.$f = None;
                } else if n.attrs.$f.is_none() && $want != written.$f {
                    n.attrs.$f = $want;
                }
            };
        }
        settle!(clef, want.clef);
        settle!(key, want.key);
        settle!(time, time_start);
        written = Now { time: time_now, ..if from_low { low } else { up } };
        out.push(n);
    }
    out
}

/// 收成一个谱表的分谱里原在下谱表的小节：上谱表那份是拼接时补的空小节，丢掉；下谱表的音、谱号、调号、拍号挪上来（还原合大谱表时加的声部号、弧号）。
fn lift_lower(m: &mut Measure) {
    m.events.retain(|e| e.staff == 2);
    for e in &mut m.events {
        e.staff = 1;
        e.voice = e.voice.saturating_sub(4).max(1);
        for s in e.spans.iter_mut().filter(|s| s.kind == SpanKind::Slur && s.number > super::spans::SLUR_NUMBERS) {
            s.number -= super::spans::SLUR_NUMBERS;
        }
    }
    let l = m.staff_attrs.iter().find(|a| a.staff == 2).cloned().unwrap_or_default();
    (m.attrs.clef, m.attrs.key, m.attrs.time) = (l.clef, l.key, l.time);
    m.staff_attrs.retain(|a| a.staff != 2);
    m.mid.retain(|a| a.staff == 2 || a.clef.is_none());
    for a in &mut m.mid {
        if a.staff == 2 {
            a.staff = 1;
        }
    }
}

/// 切开处的第一小节：前面现行的谱号（各谱表；`grand` 才补下谱表的）、调号、拍号，起头没印的补上。
fn carry_attrs(before: &[Measure], first: &mut Measure, grand: bool) {
    let mut cur = Attrs::default();
    let mut lower: Option<Attrs> = None;
    for m in before {
        for a in std::iter::once(&m.attrs).chain(m.mid.iter().filter(|a| a.staff <= 1)) {
            cur.clef = a.clef.or(cur.clef);
            cur.key = a.key.or(cur.key);
            cur.time = a.time.or(cur.time);
        }
        for a in m.staff_attrs.iter().chain(m.mid.iter().filter(|a| a.staff == 2)) {
            if a.clef.is_some() {
                lower = Some(a.clone());
            }
        }
    }
    first.attrs.clef = first.attrs.clef.or(cur.clef);
    first.attrs.key = first.attrs.key.or(cur.key);
    first.attrs.time = first.attrs.time.or(cur.time);
    if let Some(l) = lower.filter(|_| grand) {
        if !first.staff_attrs.iter().any(|a| a.staff == 2 && a.clef.is_some()) {
            first.staff_attrs.push(l);
        }
    }
}
