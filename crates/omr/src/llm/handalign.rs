//! 手写简谱：把转写稿的音与本机识别的音对上，借它的坐标（点音符跳原图），并报出两边音级不同的地方。
//!
//! 转写稿管「是什么」，本机识别管「在哪里」。本机认手写误读、漏认都多，所以对齐只求**不指错**：
//! - 先整行对整行（保序），一行里对上的音不到一半就整行不给位置；
//! - 行内按音级、时值做序列对齐，**所有最优对齐都把这个音配给同一个框**才算准（连着几个同音里漏了一个，配哪个都行，就不算准）；
//! - 音级不同的一对，还要左右两邻都是对准的同音（行首行尾缺一邻，改看时值），才当成「同一个音、本机误读」；
//! - 其余的音只给夹在两侧准框之间的大概范围。
use dolce_model::doc::{Element, ElementId, ScoreDoc};
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::jianpu::RecognizedScore;
use serde::Serialize;

/// 转写稿的一个音在本机识别里的位置。
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    #[serde(skip_serializing)]
    pub id: ElementId,
    /// 音在 123 稿里的位置（0 基行、UTF-16 列）：编辑器自己再解析一遍稿子，元素 id 对不上，按位置认。
    pub at: (u32, u32),
    /// 对准的：本机识别的第几个音（全曲各行拍平，与 `todoc::jianpu::Built::num_of` 同口径）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num: Option<usize>,
    /// 没对准的：大概范围（识别结果坐标）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub near: Option<Rect>,
}

/// 同一个音两边读成不同的音级（音级 0 是休止、9 是节奏音 X）。
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub at: NoteAt,
    pub ours: u8,
    pub local: u8,
}

/// 转写稿里一个音在谱面上的说法：第几行、这行第几小节、小节里第几个音（都从 1 数）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteAt {
    pub row: usize,
    pub bar: usize,
    pub nth: usize,
}

/// 转写稿的一个音（不含倚音）。
#[derive(Clone, Debug)]
pub struct Sung {
    pub id: ElementId,
    pub at: NoteAt,
    /// 123 稿里的位置（0 基行、UTF-16 列与长度）
    pub line: u32,
    pub col: u32,
    pub len: u32,
    pub digit: u8,
    /// 时值（四分音符为 1）
    pub quarters: f64,
}

#[derive(Clone, Debug)]
struct Seen {
    num: usize,
    digit: u8,
    quarters: f64,
    rect: Rect,
    doubt: bool,
}

/// 转写稿的音，按谱行分好（一行 = 123 里有音的一个文本行，提示词要求它对应谱面一行）。
pub fn sung_rows(doc: &ScoreDoc) -> Vec<Vec<Sung>> {
    let mut rows: Vec<Vec<Sung>> = vec![];
    let mut line = None;
    for m in doc.songs.iter().flat_map(|s| s.parts.first()).flat_map(|p| &p.measures) {
        // 小节在新的一行里开了头（跨行的后半截）也从第几小节数起
        let (mut bar_open, mut nth) = (false, 0);
        for el in &m.elements {
            let Element::Chord(c) = el else { continue };
            if c.grace.is_some() || c.continued == Some(true) {
                continue;
            }
            let Some(src) = &c.source else { continue };
            if line != Some(src.line) {
                line = Some(src.line);
                rows.push(vec![]);
                bar_open = false;
                nth = 0;
            }
            let k = rows.len();
            let row = rows.last_mut().unwrap();
            let bar = row.last().map_or(0, |s| s.at.bar) + usize::from(!bar_open);
            bar_open = true;
            nth += 1;
            let digit = match (&c.rest, c.rhythm, c.notes.first().and_then(|n| n.degree.as_ref())) {
                (Some(_), ..) => 0,
                (_, Some(true), _) => 9,
                (.., Some(d)) => d.number as u8,
                _ => 9,
            };
            row.push(Sung { id: c.id, at: NoteAt { row: k, bar, nth }, line: src.line, col: src.column, len: src.length, digit, quarters: c.duration.divisions / dolce_model::doc::SIMPLE_DIVISIONS });
        }
    }
    rows
}

fn seen_rows(score: &RecognizedScore) -> Vec<Vec<Seen>> {
    let mut num = 0;
    score
        .rows
        .iter()
        .map(|r| {
            r.nums
                .iter()
                .map(|n| {
                    num += 1;
                    let base = if n.div > 0 { 0.5f64.powi(n.div as i32) } else { 1.0 + n.augment as f64 };
                    let quarters = base * (2.0 - 0.5f64.powi(n.dot as i32));
                    Seen { num: num - 1, digit: n.digit, quarters, rect: n.bbox, doubt: !n.doubt.is_empty() }
                })
                .collect()
        })
        .collect()
}

const GAP: i32 = -2;

/// 一对音的得分：音级为主，时值为辅（整数，好判「是不是同样好」）。
/// 音级不同时不看时值：漏了几个音的地方，碰巧时值一样的一对会把后面整段带错一格。
/// 不看歌词：本机漏认了音，那里的字就挂到邻近的音上，正好在最需要旁证的地方把配对带偏。
fn pair(a: &Sung, b: &Seen) -> i32 {
    if a.digit != b.digit {
        return -2;
    }
    4 + i32::from((a.quarters - b.quarters).abs() < 1e-6)
}

/// 行内对齐：回转写稿每个音配到本机第几个（行内下标），只留所有最优对齐都一致的。
fn align_row(a: &[Sung], b: &[Seen]) -> Vec<Option<usize>> {
    let (n, m) = (a.len(), b.len());
    let mut f = vec![vec![0i32; m + 1]; n + 1];
    let mut r = f.clone();
    for i in 0..=n {
        for j in 0..=m {
            f[i][j] = match (i, j) {
                (0, _) => j as i32 * GAP,
                (_, 0) => i as i32 * GAP,
                _ => (f[i - 1][j - 1] + pair(&a[i - 1], &b[j - 1])).max(f[i - 1][j] + GAP).max(f[i][j - 1] + GAP),
            };
        }
    }
    for i in (0..=n).rev() {
        for j in (0..=m).rev() {
            r[i][j] = match (n - i, m - j) {
                (0, k) | (k, 0) => k as i32 * GAP,
                _ => (r[i + 1][j + 1] + pair(&a[i], &b[j])).max(r[i + 1][j] + GAP).max(r[i][j + 1] + GAP),
            };
        }
    }
    let best = f[n][m];
    let mut only: Vec<Option<usize>> = (0..n)
        .map(|i| {
            if (0..=m).any(|j| f[i][j] + GAP + r[i + 1][j] == best) {
                return None;
            }
            let mut on = (0..m).filter(|&j| f[i][j] + pair(&a[i], &b[j]) + r[i + 1][j + 1] == best);
            match (on.next(), on.next()) {
                (Some(j), None) => Some(j),
                _ => None,
            }
        })
        .collect();
    drop_loose(a, b, &mut only);
    let same = |i: usize| only[i].is_some_and(|j| a[i].digit == b[j].digit);
    (0..n)
        .map(|i| {
            let j = only[i]?;
            if same(i) {
                return Some(j);
            }
            // 行首行尾那一侧没有邻音作证，光「都是头一个 / 末一个」靠不住：本机漏了行末两个音里的一个，
            // 剩下那个就会被末一个音占去。要时值也对得上
            let edge = (a[i].quarters - b[j].quarters).abs() < 1e-6;
            let left = if i == 0 { j == 0 && edge } else { same(i - 1) && only[i - 1].unwrap() + 1 == j };
            let right = if i + 1 == n { j + 1 == m && edge } else { same(i + 1) && only[i + 1].unwrap() == j + 1 };
            (left && right).then_some(j)
        })
        .collect()
}

/// 去掉只有音级对得上、站不稳的配对（从 `only` 里抹成没对准）：
/// - 本机漏了音的地方，两旁的同音会滑进空当里配错（`2 1 | 2 - -` 漏了前两个，后一个 2 就被前一个 2 占去）；
/// - `1` 与小节线同形，漏了真的 1、又把旁边的小节线读成 1，次序上看不出破绽。
///
/// 这两种都要时值也对得上才留。抹掉一个，它的邻居就挨着空当了，所以反复做到不再变。
fn drop_loose(a: &[Sung], b: &[Seen], only: &mut [Option<usize>]) {
    let (n, m) = (a.len(), b.len());
    loop {
        let loose: Vec<usize> = (0..n)
            .filter(|&i| {
                let Some(j) = only[i] else { return false };
                let (x, y) = (&a[i], &b[j]);
                if x.digit != y.digit || (x.quarters - y.quarters).abs() < 1e-6 {
                    return false;
                }
                let left = if i == 0 { j == 0 } else { j > 0 && only[i - 1] == Some(j - 1) };
                let right = if i + 1 == n { j + 1 == m } else { only[i + 1] == Some(j + 1) };
                x.digit == 1 || !left || !right
            })
            .collect();
        if loose.is_empty() {
            return;
        }
        for i in loose {
            only[i] = None;
        }
    }
}

/// 两行像不像：对准的同音占较长一行的几成。
fn likeness(a: &[Sung], b: &[Seen], on: &[Option<usize>]) -> f64 {
    let hit = on.iter().enumerate().filter(|(i, j)| j.is_some_and(|j| a[*i].digit == b[j].digit)).count();
    hit as f64 / a.len().max(b.len()).max(1) as f64
}

/// 一行里对上的不到一半，就当没认出这一行。
const ROW_MATCH: f64 = 0.5;

/// 对齐整首：每个音的位置，与两边音级不同的地方（本机那边没有存疑标记的才报）。
pub fn align(rows: &[Vec<Sung>], score: &RecognizedScore) -> (Vec<Place>, Vec<Conflict>) {
    let seen = seen_rows(score);
    let table: Vec<Vec<(f64, Vec<Option<usize>>)>> = rows
        .iter()
        .map(|a| {
            seen.iter()
                .map(|b| {
                    let on = align_row(a, b);
                    (likeness(a, b, &on), on)
                })
                .collect()
        })
        .collect();
    // 行对行：保序，像的程度之和最大
    let (n, m) = (rows.len(), seen.len());
    let gain = |i: usize, j: usize| if table[i][j].0 >= ROW_MATCH { table[i][j].0 } else { f64::NEG_INFINITY };
    let mut best = vec![vec![0.0f64; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            best[i][j] = (best[i + 1][j + 1] + gain(i, j)).max(best[i + 1][j]).max(best[i][j + 1]);
        }
    }
    let (mut i, mut j) = (0, 0);
    let (mut places, mut conflicts) = (vec![], vec![]);
    while i < n && j < m {
        if gain(i, j) > 0.0 && best[i][j] == best[i + 1][j + 1] + gain(i, j) {
            place_row(&rows[i], &seen[j], &table[i][j].1, &mut places, &mut conflicts);
            i += 1;
            j += 1;
        } else if best[i][j] == best[i + 1][j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    (places, conflicts)
}

fn place_row(a: &[Sung], b: &[Seen], on: &[Option<usize>], places: &mut Vec<Place>, conflicts: &mut Vec<Conflict>) {
    let area = b.iter().map(|s| s.rect).reduce(|p, q| p.union(&q)).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
    let mut i = 0;
    while i < a.len() {
        if let Some(j) = on[i] {
            places.push(Place { id: a[i].id, at: (a[i].line, a[i].col), num: Some(b[j].num), near: None });
            if a[i].digit != b[j].digit && !b[j].doubt {
                conflicts.push(Conflict { at: a[i].at, ours: a[i].digit, local: b[j].digit });
            }
            i += 1;
            continue;
        }
        let e = (i..a.len()).find(|&k| on[k].is_some()).unwrap_or(a.len());
        let x0 = if i > 0 { on[i - 1].map(|j| b[j].rect.x + b[j].rect.w) } else { None }.unwrap_or(area.x);
        let x1 = on.get(e).copied().flatten().map_or(area.x + area.w, |j| b[j].rect.x);
        // 行首行尾漏认的音在本机认出的范围之外，说不出在哪
        if x1 > x0 {
            // 连着漏了几个就都给整段空当：音距不匀，中间还夹着增时线、小节线，平分成格会指到邻音上
            let near = Some(Rect::new(x0, area.y, x1 - x0, area.h));
            places.extend(a[i..e].iter().map(|s| Place { id: s.id, at: (s.line, s.col), num: None, near }));
        }
        i = e;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dolce_model::formats::abc::parse::parse_123;
    use dolce_omr_core::sheet::jianpu::{JpNum, StaffRow};

    fn score(rows: &[&str]) -> RecognizedScore {
        let rows = rows
            .iter()
            .enumerate()
            .map(|(r, s)| StaffRow {
                nums: s.chars().enumerate().map(|(k, c)| JpNum { digit: c.to_digit(10).unwrap() as u8, bbox: Rect::new(k as f64 * 20.0, r as f64 * 100.0, 10.0, 16.0), ..Default::default() }).collect(),
                ..Default::default()
            })
            .collect();
        RecognizedScore { rows, ..Default::default() }
    }

    fn run(text: &str, local: &[&str]) -> (Vec<Option<usize>>, Vec<Conflict>) {
        let rows = sung_rows(&parse_123(text));
        let ids: Vec<ElementId> = rows.iter().flatten().map(|s| s.id).collect();
        let (p, c) = align(&rows, &score(local));
        (ids.iter().map(|id| p.iter().find(|q| q.id == *id).and_then(|q| q.num)).collect(), c)
    }

    fn some(v: &[usize]) -> Vec<Option<usize>> {
        v.iter().map(|&k| Some(k)).collect()
    }

    #[test]
    fn exact_rows_and_bars() {
        let text = "K:1=C\nM:4/4\n1 2 3 4 | 5 6 $\n7 1' | 2 3 4 5 |]\n";
        let rows = sung_rows(&parse_123(text));
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [6, 6]);
        assert_eq!(rows[0][5].at, NoteAt { row: 1, bar: 2, nth: 2 });
        assert_eq!(rows[1][2].at, NoteAt { row: 2, bar: 2, nth: 1 });
        assert_eq!(run(text, &["123456", "712345"]), (some(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]), vec![]));
    }

    /// 本机误读一个：位置照借，报不同；漏认一个：后面的不错位，漏的那个只有大概范围
    #[test]
    fn misread_and_missing() {
        let text = "K:1=C\nM:4/4\n1 2 3 4 | 5 6 7 1 |]\n";
        let (on, c) = run(text, &["12345671".replace('4', "6").as_str()]);
        assert_eq!(on, some(&[0, 1, 2, 3, 4, 5, 6, 7]));
        assert_eq!(c, [Conflict { at: NoteAt { row: 1, bar: 1, nth: 4 }, ours: 4, local: 6 }]);
        let (on, c) = run(text, &["1235671"]);
        assert_eq!(on, [Some(0), Some(1), Some(2), None, Some(3), Some(4), Some(5), Some(6)]);
        assert!(c.is_empty());
    }

    /// 行首行尾音级不同的一对：少一侧邻音作证，时值也不同就不收（多半是漏了一个、剩下的被占去）
    #[test]
    fn edge_needs_duration() {
        let (on, c) = run("K:1=C\nM:4/4\n1 2 3 4 | 5 6 7 1 |]\n", &["12345672"]);
        assert_eq!((on[7], c.len()), (Some(7), 1));
        let (on, c) = run("K:1=C\nM:4/4\n1 2 3 4 | 5 6 7 - |]\n", &["1234562"]);
        assert_eq!((on[5], on[6], c.len()), (Some(5), None, 0));
        let (on, c) = run("K:1=C\nM:4/4\n7 - 1 2 | 3 4 5 6 |]\n", &["2123456"]);
        assert_eq!((on[0], on[1], c.len()), (None, Some(1), 0));
    }

    /// 行末漏了几个、最后一个又误读：碰巧时值一样的一对不给准位置，免得把后面整段带错一格
    #[test]
    fn duration_alone_does_not_pair() {
        // 图上是 7 1 7 6，本机只认出 7 7 7（末一个是 6 的误读）
        let text = "K:1=C\nM:4/4\n1 2 3 4 | 7 1' 7 6 |]\n";
        let (on, _) = run(text, &["1234777"]);
        assert_eq!(on[..5], some(&[0, 1, 2, 3, 4])[..]);
        assert_ne!(on[6], Some(6), "7 指到了 6 上");
    }

    /// 本机多认一个不带歪后面的；连着的同音漏了一个，配哪个都行的就不算准
    #[test]
    fn extra_and_ambiguous() {
        let (on, _) = run("K:1=C\nM:4/4\n1 2 3 4 | 5 6 7 1 |]\n", &["123045671"]);
        assert_eq!(on, some(&[0, 1, 2, 4, 5, 6, 7, 8]));
        let (on, _) = run("K:1=C\nM:4/4\n1 5 5 5 | 2 3 4 6 |]\n", &["1552346"]);
        assert_eq!(on, [Some(0), None, None, None, Some(3), Some(4), Some(5), Some(6)]);
    }

    /// 整行没认出：那一行没有位置，下一行照对
    #[test]
    fn missing_row() {
        let text = "K:1=C\nM:4/4\n1 2 3 4 | 5 6 7 1 | $\n3 3 2 1 | 6 5 6 1 | $\n5 4 3 2 | 1 7 1 2 |]\n";
        let rows = sung_rows(&parse_123(text));
        let (p, _) = align(&rows, &score(&["12345671", "54321712"]));
        assert!(rows[1].iter().all(|s| p.iter().all(|q| q.id != s.id)));
        assert_eq!(p.iter().find(|q| q.id == rows[2][0].id).unwrap().num, Some(8));
    }

    /// 只有音级对得上的站不稳配对抹掉：本机时值都是四分，稿里写二分的就是「时值不同」
    #[test]
    fn loose_pairs_dropped() {
        // 本机漏了前两个音，只剩一个四分的 2：不许稿里二分的那个 2 占去，也不许配给前一个之外的音
        let (on, _) = run("K:1=C\nM:4/4\n5 6 3 4 | 2 1 2 - | 3 4 5 6 |]\n", &["563423456"]);
        assert_eq!(on[..4], some(&[0, 1, 2, 3])[..]);
        assert_eq!(on[6], None);
        assert_eq!(on[7..], some(&[5, 6, 7, 8])[..]);
        // 时值不同的 1 可能是小节线，左右都紧接着对上也不收；换成别的音级就收
        let (on, _) = run("K:1=C\nM:4/4\n5 6 1 - | 3 4 5 6 |]\n", &["5613456"]);
        assert_eq!(on, [Some(0), Some(1), None, Some(3), Some(4), Some(5), Some(6)]);
        let (on, _) = run("K:1=C\nM:4/4\n5 6 2 - | 3 4 5 6 |]\n", &["5623456"]);
        assert_eq!(on, some(&[0, 1, 2, 3, 4, 5, 6]));
    }
}
