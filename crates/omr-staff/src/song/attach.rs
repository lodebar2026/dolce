//! 挂接：拍点的声部与起拍、歌词与记号按 x 挂到拍点、松叶挂到拍点。
use super::*;

/// 一行谱一个小节里各元素（按 x 排好，`(x, y, 份数, 干朝向)`）的 `(起拍时刻, 声部 1 / 2)`。
///
/// 时间线排得通（两个声部排到同一处）的照时间线：并排的两个各归一个声部，共用的干与休止记在声部 1。
/// 排不通的（漏了音、时值读错）不硬套时刻：横向挨着的算一个拍点，拍点依次往后排（每个占其中最短的时值），
/// 并排的第一个（干朝上的）归声部 1、其余归声部 2——次序与各自的时值都照谱面留着。
/// `beams`：各元素的杠组号（见 [`dolce_omr_core::sheet::meter::same_onset`]）。
pub(super) fn voices(items: &[(f64, f64, u32, Option<bool>)], beams: &[u32], same_dx: f64) -> Vec<(u32, u8)> {
    let line = timeline(items, beams, same_dx);
    if line.even().is_some() {
        return line.place.iter().map(|&(t, v)| (t, if v == SHARED || v == 0 { 1 } else { 2 })).collect();
    }
    let mut out = Vec::with_capacity(items.len());
    let (mut i, mut t) = (0, 0);
    while i < items.len() {
        let mut j = i + 1;
        while j < items.len() && same_onset(items, beams, j, same_dx) {
            j += 1;
        }
        let rank = |e: &(f64, f64, u32, Option<bool>)| match e.3 {
            Some(true) => 0,
            None => 1,
            Some(false) => 2,
        };
        let first = (i..j).min_by(|&a, &b| rank(&items[a]).cmp(&rank(&items[b])).then(items[a].1.total_cmp(&items[b].1))).unwrap();
        // 朝向相同的并排干是一个和弦，同归一个声部
        out.extend((i..j).map(|n| (t, if n == first || (items[n].3.is_some() && items[n].3 == items[first].3) { 1 } else { 2 })));
        t += items[i..j].iter().map(|e| e.2).min().unwrap();
        i = j;
    }
    out
}

/// 接连这么多个音节所占的拍点上第 1 行都没有字，这一截算只印一遍的共用词。
/// 试过按第 1 行的横向跨度判共用词：拖腔下第 2 段的字对了，可小字呼应词退了——要连同把呼应词挪到下一行谱一起做才行。
pub(super) const SHARED_RUN: usize = 3;

/// 文字能挂的一个拍点：和弦的 x 与最上面那个头的 y、所在小节、事件下标、声部。
#[derive(Clone, Copy)]
pub(super) struct Anchor {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) bar: usize,
    pub(super) event: usize,
    pub(super) voice: u8,
}

/// 系统开头的速度提示语后面接着印的节拍器（「欢快 热烈地  ♩=144」基线错开一点、没并成一条的）与它是同一个速度标记，从提示语的左端起管：
/// 节拍器自己的左端常已伸到第 2 小节上方。认「接着印」看三样：上下交叠、节拍器起在提示语收尾的那一小节里、两者之间没有别的记号。回提示语的 x。
fn tempo_head(marks: &[Mark], m: &Mark, bar_of: &dyn Fn(f64) -> usize) -> Option<f64> {
    if !matches!(m.dir, Dir::Metronome { .. }) {
        return None;
    }
    let row = |o: &&Mark| o.rect.y < m.rect.bottom() && o.rect.bottom() > m.rect.y;
    let before = marks.iter().filter(row).filter(|o| o.rect.right() <= m.rect.x).max_by(|a, b| a.rect.right().total_cmp(&b.rect.right()))?;
    (matches!(before.dir, Dir::Words { above: true, jump: None, .. }) && bar_of(before.x) == 0 && bar_of(before.rect.right()) == bar_of(m.x)).then_some(before.x)
}

/// 行首单独的那个音节（[`RowText::tail`]）接不接得上：上一个系统里这个声部最后一个拉丁音节停在连字符上（词没完），
/// 这个音节又正在本行头一个音底下（一格半以内）。接得上回收下它的一行文字。
pub(super) fn close_word(prev: &[Measure], anchors: &[Anchor], text: &RowText, sp: f64) -> Option<RowText> {
    let tail = text.tail.as_ref()?;
    let first = anchors.iter().map(|a| a.x).fold(f64::MAX, f64::min);
    let near = tail.row.syls.len() == 1 && (tail.row.syls[0].x - first).abs() <= 1.5 * sp;
    let last = prev.iter().rev().flat_map(|m| m.events.iter().rev()).find_map(|e| e.lyrics.iter().find(|l| l.text.chars().any(|c| c.is_ascii_alphabetic())))?;
    if !near || !matches!(last.syllabic, Syllabic::Begin | Syllabic::Middle) || text.lyrics.iter().any(|l| l.latin) {
        return None;
    }
    let mut out = text.clone();
    let mut line = tail.clone();
    line.row.syls[0].syllabic = Syllabic::End;
    out.lyrics.push(line);
    Some(out)
}

/// 全曲的框号是不是排版自动印在各系统开头的小节号，而不是排练号：框号全是数字、全在行首（谱号调号那一截的上方）、
/// 逐个增大，而且第一个系统（不印号）之外的系统多半都有。排练号按乐句走，总有落在行中的、也总有没有号的系统。
/// 只看一页分不开（一页里三个乐句都从行首起的常有），所以按全曲。
pub(super) fn system_numbers(pages: &[Page]) -> bool {
    let (mut with, mut last) = (0, 0u32);
    let total: usize = pages.iter().map(|p| p.layout.systems.len()).sum();
    for page in pages {
        for sys in &page.layout.systems {
            let mut here = None;
            for &i in &sys.staves {
                let head = page.attrs[i].lead_end.max(page.layout.staves[i].left) + page.layout.staves[i].space();
                for m in &page.text.rows[i].marks {
                    let Dir::Rehearsal(t) = &m.dir else { continue };
                    let Ok(n) = t.parse::<u32>() else { return false };
                    if m.rect.right() > head {
                        return false;
                    }
                    here = Some(n);
                }
            }
            if let Some(n) = here {
                if n <= last {
                    return false;
                }
                (with, last) = (with + 1, n);
            }
        }
    }
    with >= 2 && with * 4 >= (total - 1) * 3
}

/// 一行谱的歌词与记号按 x 挂到音上。横向挨着（同一拍点）的几个和弦只留声部 1 的那个。
/// `rests`：这一行谱的休止拍点——整行没有音（只有休止，如器乐声部开头空着）时记号挂到它们上，歌词不挂。
/// `bar_of`：页内 x 落在这一系统的第几小节。`bar_nos`：框号是排版自动印的小节号（[`system_numbers`]），不写。
#[allow(clippy::too_many_arguments)]
pub(super) fn attach_text(ms: &mut [Measure], mut anchors: Vec<Anchor>, rests: &[Anchor], (staff, text): (usize, &RowText), same_dx: f64, han_lines: u8, bar_nos: bool, bar_of: &dyn Fn(f64) -> usize, ids: &mut Ids) {
    if anchors.is_empty() {
        let marks_only = RowText { marks: text.marks.clone(), ..Default::default() };
        if rests.is_empty() || marks_only.marks.is_empty() {
            return;
        }
        return attach_text(ms, rests.to_vec(), &[], (staff, &marks_only), same_dx, han_lines, bar_nos, bar_of, ids);
    }
    anchors.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.voice.cmp(&b.voice)));
    let mut pts: Vec<Anchor> = Vec::new();
    for a in anchors {
        match pts.last_mut() {
            Some(p) if a.x - p.x < same_dx && a.bar == p.bar => {
                if a.voice < p.voice {
                    *p = a;
                }
            }
            _ => pts.push(a),
        }
    }
    if pts.is_empty() {
        return;
    }
    let xs: Vec<f64> = pts.iter().map(|p| p.x).collect();
    // 各行词的音节挂到哪个拍点
    let placed: Vec<Vec<usize>> = text.lyrics.iter().map(|l| align(&l.row.syls.iter().map(|s| s.x).collect::<Vec<_>>(), &xs)).collect();
    // 同种文字第 1 行占着的拍点
    let first_at = |latin: bool| -> Vec<bool> {
        let mut v = vec![false; xs.len()];
        for (l, p) in text.lyrics.iter().zip(&placed) {
            if l.latin == latin && l.number == 1 {
                p.iter().for_each(|&n| v[n] = true);
            }
        }
        v
    };
    let first = [first_at(false), first_at(true)];
    for (li, (line, place)) in text.lyrics.iter().zip(&placed).enumerate() {
        // 拉丁词的行号排在全曲汉字词之后
        let base = if line.latin { han_lines } else { 0 };
        // 只印一遍的词（副歌）排在几行主歌的中间那一行的高度上：这一行里接连三个以上音节所占的那一段拍点，
        // 第 1 行一个字都没有的，是共用的一行，记到第 1 行
        let occupied = &first[line.latin as usize];
        let mut shared = vec![false; place.len()];
        if line.number > 1 && !line.above {
            let mut k = 0;
            while k < place.len() {
                let mut e = k;
                while e + 1 < place.len() && !(place[e]..=place[e + 1]).any(|n| occupied[n]) {
                    e += 1;
                }
                if !occupied[place[k]] && e - k + 1 >= SHARED_RUN {
                    shared[k..=e].iter_mut().for_each(|v| *v = true);
                }
                k = e + 1;
            }
        }
        for (k, (syl, &n)) in line.row.syls.iter().zip(place).enumerate() {
            let number = base + if shared[k] { 1 } else { line.number };
            let e = &mut ms[pts[n].bar].events[pts[n].event];
            // 行首印的段号并在首字前（汉字 `1.道`，拉丁 `1 Be`）
            let text = match (&line.row.label, k) {
                (Some(l), 0) if l.ends_with('.') && syl.text.chars().next().is_some_and(dolce_omr_core::text::chars::is_han) => format!("{l}{}", syl.text),
                (Some(l), 0) => format!("{l} {}", syl.text),
                _ => syl.text.clone(),
            };
            match e.lyrics.iter_mut().find(|l| l.number == number) {
                // 音不够：多出来的字并进同一个音
                Some(l) => l.text.push_str(&text),
                None => {
                    let rid = ids.syl(staff, li, k);
                    let src = ids.src(rid, RidKind::Lyric, Rect::new(syl.x - syl.w / 2.0, line.y0, syl.w, line.y1 - line.y0));
                    e.lyrics.push(Lyric { number, text, syllabic: syl.syllabic, above: line.above, src })
                }
            }
        }
    }
    for (mi, m) in text.marks.iter().enumerate() {
        if bar_nos && matches!(m.dir, Dir::Rehearsal(_)) {
            continue;
        }
        let joined = tempo_head(&text.marks, m, bar_of).map(|x| Mark { x, ..m.clone() });
        let m = joined.as_ref().unwrap_or(m);
        let nearest = || (0..xs.len()).min_by(|&a, &b| (xs[a] - m.x).abs().total_cmp(&(xs[b] - m.x).abs())).unwrap();
        let mut post = false;
        let at = match m.dir {
            // 排练号管小节起点：取左端右边一个拍点宽处那一小节的第一个拍点（音或休止）。
            // 它印在小节线上（左端越过小节线一点，或方框骑在小节线上——看右端）或紧挨着小节线、比第一个音略靠右，都落在这一小节
            Dir::Rehearsal(_) if pts.iter().chain(rests).any(|a| bar_of(a.x) == bar_of((m.x + same_dx).max(m.rect.right()))) => {
                let j = bar_of((m.x + same_dx).max(m.rect.right()));
                *pts.iter().chain(rests).filter(|a| bar_of(a.x) == j).min_by(|a, b| a.x.total_cmp(&b.x)).unwrap()
            }
            // 文字指示、节拍器从它的左端起管：取左端右边（容一个拍点宽）第一个音；容差不越过小节线
            // （跨着小节线印的「♩=132」管后一小节，不挂到前一小节末音上）。
            // 比这个音靠左、又在左端右边的休止也算（印在小节头休止上方的速度记号管这一小节），只要它在小节头、
            // 或与这个音同一小节；左端右边没有音的（整小节休止）取小节头的休止。休止也不给左向的容差：左端印得略早的记号不被前一小节末的休止拉回去
            Dir::Words { .. } | Dir::Metronome { .. } | Dir::Rehearsal(_) => {
                let mut k = xs.iter().position(|&x| x >= m.x - same_dx);
                if k.is_some_and(|k| xs[k] < m.x && bar_of(xs[k]) != bar_of(m.x + same_dx)) {
                    k = xs.iter().position(|&x| x >= m.x);
                }
                // 整条文字都印在这一小节里、右边的音却在后面的小节（全音符中途的「rit.」）：管这一小节，不挂到后面小节头上
                let inside = bar_of(m.x + same_dx) == bar_of(m.rect.right()) && bar_of(m.x) == bar_of(m.rect.right());
                let note = k.map(|k| pts[k]).filter(|p| !inside || p.bar == bar_of(m.x));
                let head = |r: &Anchor| ms[r.bar].events[r.event].onset == 0;
                // 声部名管它后面唱的音：从整小节休止的上方起印、越过小节线，管的是右边那小节进来的音，不是休止
                let singer = matches!(&m.dir, Dir::Words { text, .. } if dolce_omr_core::text::words::voice_label(text) || dolce_omr_core::text::words::part_name(text).is_some());
                if let Some(p) = note.filter(|p| singer && p.bar == bar_of(m.rect.right()) && p.bar > bar_of(m.x + same_dx)) {
                    ms[p.bar].events[p.event].pre.push(Placed { dir: m.dir.clone(), src: ids.src(ids.mark(staff, mi), RidKind::Words, m.rect), late: 0 });
                    continue;
                }
                let rest = rests.iter().filter(|r| r.x >= m.x && note.map_or(head(r) && (!inside || r.bar == bar_of(m.x)), |n| (r.bar == n.bar || head(r)) && r.x < n.x)).min_by(|a, b| a.x.total_cmp(&b.x)).copied();
                // 右边什么都没有的（靠右印的「D.S. al Coda」）记在它那一小节最后一个拍点上，这小节可以整个是休止
                let last = || pts.iter().chain(rests).filter(|a| bar_of(a.x) == bar_of(m.x)).max_by(|a, b| a.x.total_cmp(&b.x)).copied();
                rest.or(note).or_else(last).unwrap_or(pts[xs.len() - 1])
            }
            // 𝄋 / ⊕ 管它右边的第一个拍点：印在行中小节线上的（小节线落在字形左端与右端外一个拍点宽之间；双线记的位置偏右）落在后一小节头；
            // 右边没有拍点的（印在行末那道线上）落在本小节末，记在最后一个拍点后
            Dir::Segno | Dir::Coda => {
                let j = bar_of(m.rect.right() + same_dx);
                let first = pts.iter().chain(rests).filter(|a| bar_of(a.x) == j && a.x >= m.x - same_dx).min_by(|a, b| a.x.total_cmp(&b.x));
                let last = pts.iter().chain(rests).filter(|a| bar_of(a.x) == bar_of(m.x)).max_by(|a, b| a.x.total_cmp(&b.x));
                match (first, last) {
                    (Some(a), _) => *a,
                    (None, Some(a)) => {
                        post = true;
                        *a
                    }
                    (None, None) => pts[nearest()],
                }
            }
            // 和弦从印着的那一拍起管：印在休止上方的（右手空半拍才进来）落在休止上，不挪到后面的音上；力度同此。
            // 试过力度左缘对着首拍音头的归首拍（宽字形的中心常离第二个音更近）：同样的摆法两种记法都有，合唱、独唱、新编净得失为零，没留
            Dir::Harmony(_) | Dir::Dynamics(_) => {
                let p = pts[nearest()];
                rests.iter().filter(|r| r.bar == p.bar || bar_of(m.x) == r.bar).min_by(|a, b| (a.x - m.x).abs().total_cmp(&(b.x - m.x).abs())).filter(|r| (r.x - m.x).abs() < (p.x - m.x).abs()).copied().unwrap_or(p)
            }
            _ => pts[nearest()],
        };
        let src = match m.dir {
            Dir::Words { .. } | Dir::Metronome { .. } | Dir::Rehearsal(_) => ids.src(ids.mark(staff, mi), RidKind::Words, m.rect),
            Dir::Dynamics(_) => ids.src(ids.mark(staff, mi), RidKind::Dynamics, m.rect),
            _ => Src { rid: None, at: Some(ids.at(m.rect)) },
        };
        let e = &mut ms[at.bar].events[at.event];
        if post { &mut e.post } else { &mut e.pre }.push(Placed { dir: m.dir.clone(), src, late: 0 });
    }
}

/// 松叶的端点离音头心这么远（相对线距）以内算挂在这个音上。
pub(super) const WEDGE_END: f64 = 0.5;

/// 松叶的右端离谱表右端、左端离行首（谱号调号之后）不过这么多（相对线距），算画到行尾 / 从行首接着画（跨行的一条）。
pub(super) const WEDGE_EDGE: f64 = 1.5;

/// 一行谱上画到行尾、等下一个系统同一槽位接着的松叶：(哪个系统, 渐强)。
pub(super) type OpenWedge = Option<(usize, bool)>;

/// 一行谱的松叶挂到事件上：起端记在离左端最近的音前；止端记在右端处或之后的第一个音前，这个音不在右端所在的小节里
/// （松叶收在小节线前）就记在右端之前最后一个音的后面。
/// 跨行：上一个系统同一槽位画到行尾的（`open`）、这一行行首起的同向的一条是它的续段——删掉上一条的止端（在 `prev` 里，那一槽位已拼好的小节）、
/// 这一条不另起；这一行画到行尾的记进 `open`。
#[allow(clippy::too_many_arguments)]
pub(super) fn row_wedges(wedges: &[&Wedge], anchors: &[Anchor], ms: &mut [Measure], bar_of: &dyn Fn(f64) -> usize, sp: f64, (lead, right): (f64, f64), sys: usize, open: &mut OpenWedge, prev: &mut [Measure], ids: &Ids) {
    let carried = open.take();
    let mut ws: Vec<&&Wedge> = wedges.iter().collect();
    ws.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    for (k, w) in ws.into_iter().enumerate() {
        let Some(i) = (0..anchors.len()).min_by(|&a, &b| (anchors[a].x - w.x0).abs().total_cmp(&(anchors[b].x - w.x0).abs())) else { continue };
        let next = anchors.iter().position(|a| a.x >= w.x1 - WEDGE_END * sp).filter(|&n| anchors[n].bar == bar_of(w.x1));
        let (j, after) = match next {
            Some(n) => (n, false),
            None => match anchors.iter().rposition(|a| a.x < w.x1 - WEDGE_END * sp) {
                // 末音拖得长（全音符），右端收在它的头后不远、离小节末还远的，管到这个音为止，不是管到小节末
                Some(n) => {
                    let a = &anchors[n];
                    let mirror = 2.0 * w.x1 - a.x;
                    (n, n == i || bar_of(w.x1) != a.bar || mirror >= right || bar_of(mirror) != a.bar)
                }
                None => continue,
            },
        };
        if j < i || (j == i && !after) {
            continue;
        }
        let kind = if w.cresc { score::Wedge::Crescendo } else { score::Wedge::Diminuendo };
        let cont = k == 0 && w.x0 <= lead + WEDGE_EDGE * sp && carried.is_some_and(|(s, c)| s + 1 == sys && c == w.cresc) && unstop(prev, &Dir::Wedge(score::Wedge::Stop));
        // 两端都带这一条画的横向范围（判分端看端点在图上是不是两可，见 [`Song::layout_json`]）
        let src = wedge_src(w, ids);
        if !cont {
            ms[anchors[i].bar].events[anchors[i].event].pre.push(Placed { dir: Dir::Wedge(kind), src, late: 0 });
        }
        let e = &mut ms[anchors[j].bar].events[anchors[j].event];
        if after { &mut e.post } else { &mut e.pre }.push(Placed { dir: Dir::Wedge(score::Wedge::Stop), src, late: 0 });
        if w.x1 >= right - WEDGE_EDGE * sp {
            *open = Some((sys, w.cresc));
        }
    }
}

/// 八度线两头各放出去这么多（相对线距）：标签左缘多半对着头一个音的头，钩收在末一个音头的右缘。
const OCTAVE_REACH: f64 = 0.7;

/// 一行谱上画到行尾、没有收口的八度线：(哪个系统, 几个八度)。
pub(super) type OpenOctave = Option<(usize, i8)>;

/// 头心在 `x` 的和弦罩在这条八度线里。
pub(super) fn covers(o: &crate::text::octaves::Octave, x: f64, sp: f64) -> bool {
    x >= o.x0 - OCTAVE_REACH * sp && x <= o.x1 + OCTAVE_REACH * sp
}

/// 一行谱的八度线挂到事件上：起端记在罩着的最早一个音前，止端记在罩着的最晚收的那个音后。音高在 [`covers`] 罩着的音上已挪过。
/// 跨行：上一个系统同一槽位画到行尾、没有收口的（`open`），这一行从头一个音起又印着同向的标签，是同一条——
/// 删掉上一条的止端（在 `prev` 里），这一条不另起；同松叶（[`row_wedges`]）。
#[allow(clippy::too_many_arguments)]
pub(super) fn row_octaves(octaves: &[&crate::text::octaves::Octave], anchors: &[Anchor], ms: &mut [Measure], sp: f64, right: f64, sys: usize, open: &mut OpenOctave, prev: &mut [Measure], ids: &Ids) {
    let mut carried = open.take();
    for o in octaves {
        let on: Vec<&Anchor> = anchors.iter().filter(|a| covers(o, a.x, sp)).collect();
        let ev = |a: &Anchor| &ms[a.bar].events[a.event];
        let first = on.iter().min_by_key(|a| (a.bar, ev(a).onset)).copied().copied();
        let last = on.iter().max_by_key(|a| (a.bar, ev(a).onset + ev(a).divisions())).copied().copied();
        let (Some(a), Some(b)) = (first, last) else { continue };
        let src = Src { rid: None, at: Some(ids.at(o.rect)) };
        let from_start = anchors.iter().all(|x| x.x >= a.x);
        if !(carried.take().is_some_and(|(s, n)| s + 1 == sys && n == o.shift) && from_start && unstop(prev, &Dir::Octave(None))) {
            ms[a.bar].events[a.event].pre.push(Placed { dir: Dir::Octave(Some(o.shift)), src, late: 0 });
        }
        if !o.closed && o.x1 >= right - WEDGE_EDGE * sp {
            *open = Some((sys, o.shift));
        }
        ms[b.bar].events[b.event].post.push(Placed { dir: Dir::Octave(None), src, late: 0 });
    }
}

/// 一条松叶的出处：两端横向范围，没有识别 id。
fn wedge_src(w: &Wedge, ids: &Ids) -> Src {
    Src { rid: None, at: Some(ids.at(Rect::new(w.x0, w.y, w.x1 - w.x0, 0.0))) }
}

/// 松叶左端离另一行谱的拍点比离本行最近的拍点近过这么多（相对线距），才算起在那个拍点上：近不到一格的两边都说得通，照本行的。
const WEDGE_LEND: f64 = 1.0;

/// 大谱表两行之间的松叶两只手共用：左端正对着另一行谱的音、本行那时没有音（长音还响着）的，起在那一刻——
/// 仍记在本行，挂在那时响着的音上、带落后多少（[`Placed::late`]）。`own`、`other`：两行谱的拍点；`ms`：本行这个系统的各小节（`at`：第几小节 → 下标），
/// `onset`：另一行谱的拍点的起拍。只动起端：止端早收晚收，画出来都在下一个音之前。
pub(super) fn lend_beats(wedges: &[&Wedge], own: &[Anchor], other: &[Anchor], ms: &mut [Measure], at: &dyn Fn(usize) -> usize, onset: &dyn Fn(&Anchor) -> Option<u32>, bar_of: &dyn Fn(f64) -> usize, sp: f64, ids: &Ids) {
    for w in wedges {
        let nearest = |v: &[Anchor]| v.iter().min_by(|a, b| (a.x - w.x0).abs().total_cmp(&(b.x - w.x0).abs())).copied();
        let (Some(a), Some(b)) = (nearest(own), nearest(other)) else { continue };
        if b.bar != bar_of(w.x0) || b.x >= w.x1 || (b.x - w.x0).abs() + WEDGE_LEND * sp > (a.x - w.x0).abs() {
            continue;
        }
        let Some(t) = onset(&b) else { continue };
        let Some(host) = ms[at(b.bar)].events.iter().enumerate().filter(|(_, e)| e.onset <= t).max_by_key(|(_, e)| e.onset).map(|(i, e)| (i, t - e.onset)) else { continue };
        let src = wedge_src(w, ids);
        let list = &mut ms[at(a.bar)].events[a.event].pre;
        let Some(n) = list.iter().position(|d| d.src.at == src.at && matches!(d.dir, Dir::Wedge(k) if k != score::Wedge::Stop)) else { continue };
        let d = list.remove(n);
        ms[at(b.bar)].events[host.0].pre.push(Placed { late: host.1, ..d });
    }
}

/// 删掉这一槽位已拼好的小节里最后一个止端 `stop`（上一行画到行尾的那条松叶、八度线，续段接着它）。删到了才回 true。
fn unstop(prev: &mut [Measure], stop: &Dir) -> bool {
    for m in prev.iter_mut().rev() {
        for e in m.events.iter_mut().rev() {
            for list in [&mut e.post, &mut e.pre] {
                if let Some(n) = list.iter().rposition(|d| d.dir == *stop) {
                    list.remove(n);
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use dolce_omr_core::sheet::score::NoteType;

    #[test]
    fn metronome_joins_tempo_words() {
        let words = |x: f64, w: f64| Mark { x, rect: Rect::new(x, 100.0, w, 40.0), dir: Dir::Words { text: "欢快".into(), above: true, jump: None } };
        let beat = |x: f64, y: f64| Mark { x, rect: Rect::new(x, y, 60.0, 30.0), dir: Dir::Metronome { per_minute: 144, upto: None, circa: false, unit: NoteType::Quarter, paren: false } };
        // 每小节宽 100
        let bar = |x: f64| (x / 100.0) as usize;
        let at = |ms: &[Mark]| tempo_head(ms, ms.last().unwrap(), &bar);
        // 提示语伸进第 2 小节，节拍器接在后面、基线错开一点
        assert_eq!(at(&[words(10.0, 100.0), beat(150.0, 80.0)]), Some(10.0));
        // 隔到后面的小节、不在一排、提示语不在系统开头、中间夹着别的提示语的，各管各的
        assert_eq!(at(&[words(10.0, 60.0), beat(150.0, 80.0)]), None);
        assert_eq!(at(&[words(10.0, 100.0), beat(150.0, 20.0)]), None);
        assert_eq!(at(&[words(110.0, 30.0), beat(150.0, 80.0)]), None);
        assert_eq!(at(&[words(10.0, 100.0), words(115.0, 20.0), beat(150.0, 80.0)]), None);
    }
}
