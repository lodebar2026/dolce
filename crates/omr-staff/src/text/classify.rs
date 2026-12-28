//! 文字行的分类与归属：歌词行归上面那行谱、逐行编号；和弦、节拍器归下面那行谱；
//! 力度、跳转、表情术语归近的那行。只定「是什么、在哪一行谱的哪个 x」，挂到哪个音由整曲拼接时按 x 定。
use super::lines::{Band, GeoLine, Seg};
use crate::notes::RowNotes;
use crate::page::Layout;
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::score::{Dir, NoteType};
use dolce_omr_core::text::chars::{han_count, latin_count, script_of, Script};
use dolce_omr_core::text::lyrics::{syllables, LyricRow};
use dolce_omr_core::text::{chars, chords, words, Ch};

/// 第一行歌词离谱表不过这么多格（下面还有谱行的带里，离上面谱表比离下面近的也收、两行谱的系统里两行之间的不限：低音多的谱行下歌词离谱表七格开外，新编 176；
/// 副歌的歌词夹在高低音谱表正中，新编 294）；
/// 之后各行与上一行的空隙不过较矮那行行高的这个比例。
const LYRIC_FIRST: f64 = 7.0;
const LYRIC_GAP: f64 = 0.8;
/// 歌词行至少这么高（相对线距）：再矮的是指法、连音数字、碎墨读出来的字。
const LYRIC_MIN_H: f64 = 1.3;
/// 接不上的上方几行合起来不过这么多个音节，算假行。
const WEAK_SYLS: usize = 6;
/// 一栏的头一行歌词不到这么多个音节的，要再看像不像字。
const LYRIC_START: usize = 3;
/// 一两个音节的头一行离上面那行谱与本页成行歌词的头一行相差不过这么多格，算同一层歌词。
const LYRIC_D_TOL: f64 = 0.5;
/// 两行横向交叠过较窄那行的这个比例，算上下对着。
const XOVER: f64 = 0.3;
/// 汉字歌词相邻两字的中心距（中位）至少是字宽的这么多倍：词按音对位，字距拉开；说明文字一字挨一字（一倍出头）。
const HAN_SPREAD: f64 = 1.5;
/// 音节中心离音不过这么多格（或半个音节宽），算底下有音。
const UNDER: f64 = 1.0;
/// 谱上方的一行词归下面那行谱：上面那行有音的音节不过这么多成（碰巧对上的），下面那行至少这么多成（漏认的除外）。
const OVER_IDLE: f64 = 0.2;
const OVER_SUNG: f64 = 0.6;
/// 上面那行也有音时（器乐助奏、独唱行与合唱行同时走），两行谱比着看：词与下面那行一音不落地对上、与上面那行只对上零散几个，
/// 仍归下面那行。音节少的凑巧对得上，不看；与上面那行连着对上好几个音节的也不算零散——同一高度上前半是上面那行的末段词、
/// 后半是下面那行的插句（「耶稣我主！　　主复活！」），整行搬走就把上面的词带下去了。
const OVER_FULL: f64 = 0.9;
const OVER_PART: f64 = 0.65;
const OVER_ENOUGH: usize = 5;
const OVER_RUN: usize = 3;
/// 和弦记号离下面那行谱的首线不过这么多格（混排谱的和弦印在简谱行上方），且比离上面那行谱近。
const CHORD_REACH: f64 = 9.0;
/// 一页至少读出这么多个和弦记号才算有和弦。
const MIN_CHORDS: usize = 3;
/// 力度、术语、跳转离所归的谱行不过这么多格。
pub(crate) const MARK_REACH: f64 = 7.0;

/// 两个系统之间的跳转文字，离下面不过离上面的这么多倍就归下面。
const JUMP_BELOW: f64 = 2.0;

/// 一行歌词：第几行（1 起，自上而下）与各音节（x 是页内坐标）。
#[derive(Clone, Debug)]
pub struct LyricLine {
    /// 同一行谱下、同一种文字里的第几行（1 起）。汉字词与拉丁词各编各的：主歌五行汉字在两行谱之间、
    /// 副歌一行汉字一行英文上下挨着，按 y 一路数下去副歌的英文就成了第 2 行、接不上主歌的英文。
    /// 写出时拉丁词的行号排在全曲汉字词之后（[`crate::song`]）。
    pub number: u8,
    pub latin: bool,
    /// 印在这行谱的上方（上声部另唱一套词，见 [`over_lyrics`]）。行号排在下方各行之后。
    pub above: bool,
    pub row: LyricRow,
    /// 行的纵向范围（页内坐标）。
    pub y0: f64,
    pub y1: f64,
}

/// 一个要挂到拍点上的记号 / 文字。
#[derive(Clone, Debug)]
pub struct Mark {
    pub x: f64,
    /// 字墨的框（页内工作坐标；源框用）。
    pub rect: Rect,
    pub dir: Dir,
}

/// 一行谱的文字。
#[derive(Clone, Debug, Default)]
pub struct RowText {
    pub lyrics: Vec<LyricLine>,
    pub marks: Vec<Mark>,
    /// 行首单独一个小写音节（「a」）：光看这一页分不清是碎墨还是词尾，拼接时上一个系统的词停在连字符上才收成歌词。
    pub tail: Option<LyricLine>,
    /// 一页最上面那个系统上方的曲名与署名（[`take_title`]）：首页的那处是全曲页眉，装配时不收；续页的是连唱谱换曲，照文字指示挂。
    pub title: Option<Mark>,
}

/// 连唱谱（几首短曲接成一首）换曲处印的曲名与署名（「Open Our Eyes by Bob Cull」，下一行译名与译者）：几行合成一条文字指示，
/// 从左端起管下面那个系统。以「by 姓名」那段为准——歌词里也有 by，但后面跟的不是一串大写开头的姓名；
/// 从它往上一行、往下几行，凡横向与它搭得着、行距不过一行字高的都归进来。取走的字从 `lines` 里去掉，不再当歌词与记号认；
/// 署名后面粘着节拍器的，节拍器留在原处。
fn take_title(lines: &mut Vec<GeoLine>) -> Option<Mark> {
    let (li, si) = lines.iter().enumerate().find_map(|(li, l)| l.segs.iter().position(|s| words::byline(&s.text())).map(|si| (li, si)))?;
    // 粘在后面的节拍器（与它前面的音符字）切出来
    let cs = lines[li].segs[si].chars.clone();
    let mut cut = cs.len();
    if let Some(eq) = cs.iter().position(|c| c.ch == '=' || c.ch == '＝') {
        cut = cs[..eq].iter().rposition(|c| c.ch == ' ').unwrap_or(eq);
    }
    let part = |c: &[Ch], r: Rect| Seg { rect: Rect::new(c[0].x0, r.y, (c[c.len() - 1].x1 - c[0].x0).max(0.0), r.h), chars: c.to_vec(), boxed: false };
    if cut > 0 && cut < cs.len() {
        let r = lines[li].segs[si].rect;
        lines[li].segs.splice(si..=si, [part(&cs[..cut], r), part(&cs[cut..], r)]);
    }
    let mut picked = vec![(li, si)];
    let mut bound = lines[li].segs[si].rect;
    let grow = |bound: &mut Rect, r: Rect| {
        let (x1, y1) = (bound.right().max(r.right()), (bound.y + bound.h).max(r.y + r.h));
        *bound = Rect::new(bound.x.min(r.x), bound.y.min(r.y), 0.0, 0.0);
        bound.w = x1 - bound.x;
        bound.h = y1 - bound.y;
    };
    let h = bound.h;
    let free = |s: &Seg| !s.boxed && s.text().chars().filter(|c| c.is_alphabetic()).count() >= 2 && marks_in(s, true, true, false).is_empty();
    // 同一行里挨着的（词曲分两段印）与下面几行；署名独占一行（「Words by …」）的，曲名在它上面一行
    let own_title = !dolce_omr_core::text::header::is_credit(&lines[li].segs[si].text(), true);
    for (k, l) in lines.iter().enumerate().skip(li.saturating_sub(!own_title as usize)) {
        let gap = if k < li { bound.y - l.y1 } else { l.y0 - (bound.y + bound.h) };
        if gap > h {
            if k < li { continue } else { break }
        }
        for (i, s) in l.segs.iter().enumerate() {
            if (k, i) != (li, si) && s.rect.x < bound.right() + 3.0 * h && s.rect.right() > bound.x - h && free(s) {
                picked.push((k, i));
                grow(&mut bound, s.rect);
            }
        }
    }
    picked.sort();
    let text = picked.iter().map(|&(k, i)| lines[k].segs[i].text().trim().to_string()).collect::<Vec<_>>().join(" ");
    for &(k, i) in picked.iter().rev() {
        lines[k].segs.remove(i);
    }
    lines.retain(|l| !l.segs.is_empty());
    Some(Mark { x: bound.x, rect: bound, dir: Dir::Words { text, above: true, jump: None } })
}

fn line_chars(l: &GeoLine) -> Vec<Ch> {
    let mut out: Vec<Ch> = Vec::new();
    for s in &l.segs {
        if let (Some(p), Some(n)) = (out.last(), s.chars.first()) {
            let sep = Ch { ch: ' ', x0: p.x1, x1: n.x0 };
            out.push(sep);
        }
        out.extend(s.chars.iter().cloned());
    }
    out
}

/// 一行里左边一截汉字词、右边一截拉丁词（主歌的行右边接着副歌的英文行，高度碰巧对上）：拆成两行。
/// 两截都要够长才拆（汉字两个以上、拉丁字母八个以上）。
fn split_scripts(l: &GeoLine) -> Vec<GeoLine> {
    let sc: Vec<Script> = l.segs.iter().map(|s| script_of(&s.text())).collect();
    let han: usize = l.segs.iter().zip(&sc).filter(|(_, s)| **s == Script::Han).map(|(g, _)| han_count(&g.text())).sum();
    let lat: usize = l.segs.iter().zip(&sc).filter(|(_, s)| **s == Script::Latin).map(|(g, _)| latin_count(&g.text())).sum();
    if han < 2 || lat < 8 {
        return vec![l.clone()];
    }
    // 按文字种类连着的归一组（数字、符号跟着前一组）
    let mut groups: Vec<(Script, Vec<Seg>)> = Vec::new();
    for (g, s) in l.segs.iter().zip(sc) {
        match groups.last_mut() {
            Some((cur, v)) if s == Script::Other || s == *cur => v.push(g.clone()),
            Some((cur, v)) if *cur == Script::Other => {
                *cur = s;
                v.push(g.clone());
            }
            _ => groups.push((s, vec![g.clone()])),
        }
    }
    groups
        .into_iter()
        .map(|(_, segs)| {
            let y0 = segs.iter().map(|s| s.rect.y).fold(f64::MAX, f64::min);
            let y1 = segs.iter().map(|s| s.rect.bottom()).fold(f64::MIN, f64::max);
            GeoLine { y0, y1, segs }
        })
        .collect()
}

/// 小节号：纯数字（三位以内）、横向在下面那行谱左端 [`BARNO_X`] 格以内、紧贴着那行谱的上方（[`BARNO_GAP`] 格以内）。
const BARNO_X: f64 = 3.0;
const BARNO_GAP: f64 = 2.5;

/// 行里剔掉小节号那一段（和弦行开头印着小节号，整行就不像和弦行了）；剔完空了回 None。
fn strip_bar_numbers(f: &Layout, b: &Band, l: &GeoLine) -> Option<GeoLine> {
    let Some(z) = b.below else { return Some(l.clone()) };
    let s = &f.staves[z];
    let is_no = |g: &Seg| {
        let t = g.text();
        let t = t.trim();
        !t.is_empty() && t.len() <= 3 && t.chars().all(|c| c.is_ascii_digit()) && (g.rect.x - s.left).abs() <= BARNO_X * s.space() && (s.top(g.rect.cx()) - g.rect.bottom()) / s.space() <= BARNO_GAP
    };
    if !l.segs.iter().any(is_no) {
        return Some(l.clone());
    }
    let segs: Vec<Seg> = l.segs.iter().filter(|g| !is_no(g)).cloned().collect();
    if segs.is_empty() {
        return None;
    }
    let y0 = segs.iter().map(|s| s.rect.y).fold(f64::MAX, f64::min);
    let y1 = segs.iter().map(|s| s.rect.bottom()).fold(f64::MIN, f64::max);
    Some(GeoLine { y0, y1, segs })
}

/// 成行的和弦：整行都是和弦记号、且有两个以上的那些行的上下沿。单独一个字母（碎墨读成的 A、E）不算，
/// 但与这样的一行同高的（同一行和弦按字高切成了两行）跟着算，由调用处比高度。
fn chord_rows(lines: &[GeoLine]) -> Vec<(f64, f64)> {
    lines
        .iter()
        .filter(|l| {
            let t = unspaced(&line_chars(l).iter().map(|c| c.ch).collect::<String>());
            let (cov, n) = chords::coverage(&t);
            n >= 2 && chords::is_chord_coverage(cov, n) && chords::is_annotation_line(&t)
        })
        .map(|l| (l.y0, l.y1))
        .collect()
}

/// 页码：三位以内的纯数字。
fn is_page_no(t: &str) -> bool {
    let t = t.trim();
    (1..=3).contains(&t.len()) && t.chars().all(|c| c.is_ascii_digit())
}

/// 段落标签（`(副歌)`、`【副歌】`、`副歌：`）：不是唱词。
fn section_label(t: &str) -> bool {
    let core: String = t.chars().filter(|c| !"()（）[]【】:：. 　".contains(*c)).collect();
    ["副歌", "和声", "合唱", "齐唱", "独唱", "领唱", "女声", "男声", "重唱", "尾声", "副歌)"].contains(&core.as_str())
}

/// 唱法说明「第二节以后唱」「第一、二节齐唱」：起头点明是第几节（段），收在怎么唱上。与歌词一样按音拉开字距排，
/// 只能认字。
fn verse_note(t: &str) -> bool {
    let core: String = t.chars().filter(|c| !c.is_whitespace() && !"()（）[]【】:：.。".contains(*c)).collect();
    let Some(rest) = core.strip_prefix('第') else { return false };
    let num = rest.trim_start_matches(|c: char| c.is_ascii_digit() || "一二三四五六七八九十、,，至到".contains(c));
    num.len() < rest.len() && (num.starts_with('节') || num.starts_with('節') || num.starts_with('段')) && (num.ends_with('唱') || num.ends_with('奏'))
}

/// 印在下面那行谱上方的歌词行（回 `lines` 里的下标）：一行谱两个声部唱的词不同时，上声部的词印在谱表上方
/// （高声部独唱、男女声错开进来）。只看离下面近、够得着的；花括号里的谱行是伴奏，不看。要三样都对：
///
/// - 照歌词的排法印：同一处也印速度、表情、声部说明、曲名，都读得成一串字。歌词汉字一字对一音，字距拉得比字宽；
///   拉丁词按音节断开、词中带连字符。
/// - 音节底下那行谱有音。
/// - 上面那行也是人声谱、又够得着的（同一系统里，或上一系统的末行），词本来归上面那行；距离拉得开（两行词、低音加线），
///   分不出，看音——上面那行在这些音节处歇着，才是下面那行的词。上面是花括号谱行（诗歌本只有一副大谱表的，词也印在它下面）的，
///   看这行词是不是从上面那行一段段叠下来的。
///
/// 中英对照的两行是一套词：离哪行谱近看靠下的那行（靠上的那行夹在中间，常离上面更近，乘鹰上腾）。
/// 认出一行后，紧挨着它的另一种文字的那行不必再有这些特征，只要上面那行谱唱不了它
/// （副歌里男声的小字插句紧贴在女声的词底下，女声那行不能跟着下去），或者它的音节底下那行谱几乎个个有音。第一页首行谱上方是页眉区，这里不知道是第几页，
/// 装配时去掉。
fn over_lyrics(f: &Layout, b: &Band, lines: &[GeoLine], notes: &[RowNotes]) -> Vec<usize> {
    let Some(z) = b.below else { return Vec::new() };
    let Some((sys, k)) = f.systems.iter().find_map(|s| Some((s, s.staves.iter().position(|&i| i == z)?))) else { return Vec::new() };
    if sys.braces.iter().any(|&u| k == u || k == u + 1) {
        return Vec::new();
    }
    let st = &f.staves[z];
    let sp = st.space();
    // 离下面那行谱、上面那行谱各几格
    let gaps = |l: &GeoLine| {
        let cx = l.cx();
        let above = b.above.map(|a| (l.y0 - f.staves[a].bottom(cx.clamp(f.staves[a].left, f.staves[a].right))) / f.staves[a].space());
        ((st.top(cx.clamp(st.left, st.right)) - l.y1) / sp, above)
    };
    let near = |a: &GeoLine, b: &GeoLine| {
        let (u, d) = if a.y0 < b.y0 { (a, b) } else { (b, a) };
        d.y0 - u.y1 <= LYRIC_GAP * u.h().min(d.h())
    };
    // 紧挨着的两行一行汉字一行拉丁
    let paired = |a: &GeoLine, b: &GeoLine| {
        let han = |l: &GeoLine| line_chars(l).iter().any(|c| dolce_omr_core::text::chars::is_han(c.ch));
        near(a, b) && han(a) != han(b)
    };
    let ok = |l: &GeoLine| {
        let (dz, da) = gaps(l);
        let text: String = line_chars(l).iter().map(|c| c.ch).collect();
        (0.0..=LYRIC_FIRST).contains(&dz)
            && (da.is_none_or(|d| dz < d) || lines.iter().any(|o| o.y0 > l.y0 && paired(l, o) && gaps(o).1.is_none_or(|d| gaps(o).0 < d)))
            && lyric_like(&text)
            && !section_label(&text)
            && !verse_note(&text)
            && !is_term_line(&text)
            && !words::has_staff_term(&text)
            && !chords::is_annotation_line(&unspaced(&text))
            && !l.segs.iter().any(|s| mark_of(s, true, false, false).iter().any(|m| matches!(m.dir, Dir::Metronome { .. })))
    };
    // 往上顺着相邻的歌词行走得到靠近上面那行谱的：上面那行好几段词往下叠，后几段离下面更近
    let stacked = |l: &GeoLine| {
        let mut cur = l;
        loop {
            let (x0, x1) = cur.span();
            let up = lines.iter().filter(|o| o.y0 < cur.y0 && near(o, cur) && o.span().0 < x1 && x0 < o.span().1 && lyric_like(&line_chars(o).iter().map(|c| c.ch).collect::<String>()));
            let Some(o) = up.max_by(|a, b| a.y0.total_cmp(&b.y0)) else { return false };
            let (dz, da) = gaps(o);
            if da.is_some_and(|d| d <= dz) {
                return true;
            }
            cur = o;
        }
    };
    // 上面那行是人声谱、又够得着的，词也可能是它的
    let braced = |a: usize| f.systems.iter().any(|s| s.staves.iter().position(|&i| i == a).is_some_and(|k| s.braces.iter().any(|&u| k == u || k == u + 1)));
    let shared = |l: &GeoLine| {
        b.above.is_some_and(|a| !braced(a)) && gaps(l).1.is_some_and(|d| d <= LYRIC_FIRST)
    };
    let cand: Vec<usize> = (0..lines.len()).filter(|&i| ok(&lines[i])).collect();
    // 各音节底下有没有音；有的占几成
    let hits = |row: &RowNotes, l: &GeoLine| -> Vec<bool> {
        syllables(&line_chars(l)).syls.iter().map(|s| row.chords.iter().any(|c| (c.x - s.x).abs() <= (s.w / 2.0).max(UNDER * sp))).collect()
    };
    let share = |h: &[bool]| h.iter().filter(|&&on| on).count() as f64 / h.len().max(1) as f64;
    let fit = |row: &RowNotes, l: &GeoLine| share(&hits(row, l));
    let up = (k > 0 || cand.iter().any(|&i| shared(&lines[i]))).then_some(b.above).flatten();
    let theirs = |l: &GeoLine| {
        let own = notes.get(z).map_or(0.0, |r| fit(r, l));
        own >= OVER_SUNG && up.and_then(|a| notes.get(a)).map_or_else(|| !stacked(l), |r| {
            let h = hits(r, l);
            let run = h.split(|&on| !on).map(<[bool]>::len).max().unwrap_or(0);
            share(&h) <= OVER_IDLE || own >= OVER_FULL && share(&h) <= OVER_PART && h.len() >= OVER_ENOUGH && run <= OVER_RUN
        })
    };
    let sung = |l: &GeoLine| {
        let chars = line_chars(l);
        let row = syllables(&chars);
        if row.syls.len() < LYRIC_START {
            return false;
        }
        let han: Vec<&Ch> = chars.iter().filter(|c| dolce_omr_core::text::chars::is_han(c.ch)).collect();
        if han.len() >= LYRIC_START {
            let mut gaps: Vec<f64> = han.windows(2).map(|w| (w[1].cx() - w[0].cx()) / (w[0].x1 - w[0].x0).max(w[1].x1 - w[1].x0).max(1.0)).collect();
            gaps.sort_by(f64::total_cmp);
            return gaps[gaps.len() / 2] >= HAN_SPREAD;
        }
        chars.windows(3).any(|w| w[1].ch == '-' && w[0].ch.is_ascii_lowercase() && w[2].ch.is_ascii_lowercase())
    };
    let mut out: Vec<usize> = cand.iter().copied().filter(|&i| sung(&lines[i]) && theirs(&lines[i])).collect();
    let sung_above = |l: &GeoLine| up.and_then(|a| notes.get(a)).is_some_and(|r| fit(r, l) > OVER_PART);
    let full = |l: &GeoLine| notes.get(z).is_some_and(|r| fit(r, l) >= OVER_FULL);
    let extra: Vec<usize> = cand.into_iter().filter(|&i| !out.contains(&i) && out.iter().any(|&k| near(&lines[k], &lines[i]) && (!sung_above(&lines[i]) || paired(&lines[k], &lines[i]) && full(&lines[i])))).collect();
    out.extend(extra);
    out.sort_unstable();
    out
}

fn unspaced(t: &str) -> String {
    t.chars().filter(|c| !c.is_whitespace()).collect()
}

/// 声部名，前面可以连着小节号（行首的「10 Soprano&Alto」，小节号偶尔读成别的符号）：回 (名从第几个字起, 名)。
fn part_in(text: &str) -> Option<(usize, String)> {
    let k = text.chars().position(|c| c.is_ascii_alphabetic())?;
    words::part_name(&text.chars().skip(k).collect::<String>()).map(|n| (k, n))
}

/// 整行都是音乐术语 / 力度 / 跳转记号（不是歌词）。
///
/// OCR 路线上记号行里常混进碎渣：旁边的符头、重音、弧头读成单个字母、标点或一两笔的汉字（「rit. D」「unis. mf 一 1」），
/// 斜体的力度又常与后面的词粘成一个（「mfa little faster」）。所以单字母与碎渣不作数，粘在词头的力度先剥掉；
/// 但其余的词仍要个个是术语或术语里的助词，且至少有一个真术语（助词单独凑成的「to the end」是歌词）。
fn is_term_line(text: &str) -> bool {
    if part_in(text).is_some() || words::instrument(text) || words::cue_track(text) || han_count(text) == 0 && words::sing_direction(text) {
        return true;
    }
    if text.chars().any(|c| chars::is_han(c) && !DEBRIS.contains(c)) || text.chars().count() > 40 {
        return false;
    }
    let sure = |w: &str| words::has_staff_term(w) || words::dynamic(w).is_some() || words::jump(w).is_some();
    let bare = |w: &str| w.chars().filter(|c| c.is_alphabetic() && !DEBRIS.contains(*c)).count() <= 1;
    let known = |w: &str| {
        sure(w)
            || bare(w)
            || matches!(
                w.to_lowercase().as_str(),
                "al" | "dal" | "da" | "con" | "ed" | "et" | "ma" | "non" | "troppo" | "in" | "del" | "alla" | "col" | "senza" | "more" | "less" | "very" | "with" | "and" | "or"
                    | "to" | "the" | "end" | "for" | "all" | "great" | "voice" | "voices" | "alto" | "soprano" | "tenor" | "bass" | "men" | "women" | "little" | "bit" | "slight" | "slightly" | "alfine" | "apoco" | "melody" | "section" | "time" | "only" | "2nd" | "1st" | "3rd" | "second" | "first"
                    | "repeat" | "group" | "intensity" | "notes" | "cue" | "out" | "ahead" | "moving" | "bring" | "tempp" | "optional" | "tagger" | "breathing"
            )
    };
    // 斜体的词头一笔常读丢（「oco rit」）、词间的窄空白读丢（「pocorit」）：补上一个字母、或切成两截，是术语的也算
    let term = |w: &str| words::has_term(w) && w.len() >= 3;
    let worn = |w: &str| w.is_ascii() && (w.eq_ignore_ascii_case("oco") || (3..w.len().saturating_sub(2)).any(|k| (term(&w[..k]) || w[..k].eq_ignore_ascii_case("oco")) && term(&w[k..])));
    let known = |w: &str| known(w) || worn(w);
    let list: Vec<&str> = text.split(|c: char| c.is_whitespace() || ".,;:()/-–".contains(c)).filter(|w| !w.is_empty()).collect();
    // 一整行的术语（「a tempo」）与单个词都算；光有单字母的 f、p 时要整行就是它
    let real = words::has_staff_term(text) || list.iter().any(|w| w.len() > 3 && worn(w)) || words::jump(text).is_some() || words::dynamic(text).is_some() || list.iter().any(|w| w.len() >= 2 && words::dynamic(w).is_some());
    real && list.iter().all(|w| known(w) || glued_dynamic(w).is_some_and(|r| known(r)))
}

/// 力度与后面的词粘成一个（「mfQuicken」「mfa」）：剥掉力度剩下的。只认两个字母以上的力度——单字母的 f、p 是太多词的词头。
fn glued_dynamic(w: &str) -> Option<&str> {
    ["ppp", "fff", "pp", "ff", "mp", "mf", "sf"].iter().find_map(|d| w.strip_prefix(d)).filter(|r| !r.is_empty())
}

/// 歌词行里的一段整段是术语（行尾的「a tempo」、行头的「(unis.)」）。歌词排得疏的谱面上一个词就是一段，
/// 与英文词同形的（`dim`、`solo`）要带着缩写点或连着别的术语才算；带连字符的是词的一截（「sim-」）。
fn term_segment(text: &str) -> bool {
    let t = text.trim();
    han_count(t) == 0 && !t.ends_with('-') && words::has_term(t) && is_term_line(t) && (t.contains('.') || t.contains(' '))
}

/// 像歌词的一行：两个以上汉字，或以拉丁字母为主的一串词。
fn lyric_like(text: &str) -> bool {
    let total = text.chars().filter(|c| !c.is_whitespace()).count();
    let (h, l) = (han_count(text), latin_count(text));
    (h >= 2 && h * 2 >= total.saturating_sub(l)) || (l >= 4 && l * 10 >= total * 6)
}

/// 一行只有一个短词（系统头上延续上一行的「way.」）：字母不够 [`lyric_like`] 的数。只用在文字层的字上，
/// 还要与本页成行歌词离谱表一样远（调用处比），力度、和弦、术语不算。
fn short_word(text: &str) -> bool {
    let t = text.trim();
    let core = t.trim_end_matches(|c: char| c.is_ascii_punctuation() || c == '’');
    (2..4).contains(&core.chars().count()) && core.chars().all(|c| c.is_ascii_alphabetic()) && core.chars().skip(1).all(|c| c.is_ascii_lowercase())
        && words::dynamic(t).is_none() && !words::has_staff_term(t) && !chords::is_annotation_line(&unspaced(t))
}

/// 整行只有一个汉字，后面至多一个句读：行首延续上一行的「人.」；碎墨常读成的那几个不算。
fn single_han(text: &str) -> bool {
    let mut cs = text.trim().chars();
    cs.next().is_some_and(|c| chars::is_han(c) && !DEBRIS.contains(c)) && cs.next().is_none_or(|c| ".,;:!?，。；：！？、".contains(c)) && cs.next().is_none()
}

/// 一行只有一个带连字符的拉丁音节（花腔开头的「Glo-」）：连字符说明它是词的一截，不是碎墨、记号。
fn syllable_bit(text: &str) -> bool {
    let Some(core) = text.trim().strip_suffix('-') else { return false };
    (2..=4).contains(&core.len()) && core.chars().all(|c| c.is_ascii_alphabetic()) && core.chars().skip(1).all(|c| c.is_ascii_lowercase())
}

/// 一行只有一两个小写拉丁字母：可能是上一行那个词的末音节（「Glo - ri -」换行后剩下的「a」），见 [`RowText::tail`]。
fn word_tail(text: &str) -> bool {
    let t = text.trim().trim_end_matches([',', '.', '!', ';']);
    (1..=2).contains(&t.len()) && t.chars().all(|c| c.is_ascii_lowercase())
}

/// 排练号：方头括号 / 方括号里一两个大写字母、或字母接一位数字（`【A】`、`[ B1 ]`），交出去掉空白的写法。
/// 纯数字的方框号（`[20]`）多是框起来的小节号，不收。
fn rehearsal(t: &str) -> Option<String> {
    let t: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    let (open, close) = [('【', '】'), ('[', ']')].into_iter().find(|&(o, c)| t.starts_with(o) && t.ends_with(c))?;
    let inner = t.strip_prefix(open)?.strip_suffix(close)?;
    ((1..=2).contains(&inner.chars().count()) && inner.starts_with(|c: char| c.is_ascii_uppercase()) && inner.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())).then_some(t)
}

/// 碎墨常读成的笔画极少的字（单独一个不当文字）。
const DEBRIS: &str = "〇一二三十丨口日中甲由田曰工上下";

/// 印在谱行上方的中文表情 / 奏法提示（「反竹」「击两边侧板」「欢快 热烈地」）：全是汉字、不长，不是署名（职能词收尾）、段落标签；单个字不能是碎墨常读成的那几个。
fn han_hint(t: &str) -> bool {
    let n = han_count(t);
    (1..=8).contains(&n)
        && t.chars().all(|c| c.is_whitespace() || dolce_omr_core::text::chars::is_han(c))
        && !(n == 1 && t.trim().chars().all(|c| DEBRIS.contains(c)))
        && !section_label(t)
        && !dolce_omr_core::text::header::is_credit(t, true)
        && !dolce_omr_core::text::header::ends_with_role(t)
}

/// 只管一只手的文字：「(r.h.)」「L.H.」「m.d.」「m.s.」。
fn one_hand(text: &str) -> bool {
    let t: String = text.to_lowercase().chars().filter(|c| c.is_alphabetic()).collect();
    matches!(t.as_str(), "rh" | "lh" | "md" | "ms" | "mg")
}

/// 一段字是不是记号 / 文字指示；是的话交出来。`above`：印在所归谱行的上方；`exact`：字取自 PDF 文字层（逐字可信），
/// 只有这时才认单独的中文提示——OCR 读的碎墨、歌词残段同样是几个汉字，分不开。
/// 段首的排练号（`【A】 欢快 热烈地 ♩=144`）单挂一条，其余照常认；行首与小节号连成一段的（`49 【C】`）小节号不要。
pub(crate) fn mark_of(seg: &Seg, above: bool, chord_ok: bool, exact: bool) -> Vec<Mark> {
    let cs = &seg.chars;
    // 方框里的一两个大写字母、数字（字母起头）是排练号
    if seg.boxed {
        let t = seg.text();
        return if t.starts_with(|c: char| c.is_ascii_uppercase()) && t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
            vec![Mark { x: seg.rect.x, rect: seg.rect, dir: Dir::Rehearsal(t) }]
        } else {
            Vec::new()
        };
    }
    // 段首连着小节号（行中每几小节印一个号，与上方的字连成一段：「85 正」）：数字后隔着空白接汉字的，小节号不要
    let lead = cs.iter().take_while(|c| c.ch.is_ascii_digit()).count();
    if (1..=3).contains(&lead) && cs.get(lead).is_some_and(|c| c.ch == ' ') {
        let rest: Vec<Ch> = cs[lead..].iter().skip_while(|c| c.ch == ' ').cloned().collect();
        if let (Some(a), Some(b)) = (rest.first(), rest.last()) {
            if dolce_omr_core::text::chars::is_han(a.ch) {
                let sub = Seg { rect: Rect::new(a.x0, seg.rect.y, (b.x1 - a.x0).max(0.0), seg.rect.h), chars: rest.clone(), boxed: false };
                return mark_of(&sub, above, chord_ok, exact);
            }
        }
    }
    let open = cs.iter().position(|c| c.ch == '【' || c.ch == '[').filter(|&o| cs[..o].iter().all(|c| c.ch == ' ' || c.ch.is_ascii_digit()));
    let close = open.and_then(|o| cs[o..].iter().position(|c| c.ch == '】' || c.ch == ']').map(|k| (o, o + k)));
    if let Some((o, k, t)) = close.and_then(|(o, k)| rehearsal(&cs[o..=k].iter().map(|c| c.ch).collect::<String>()).map(|t| (o, k, t))) {
        let (x0, x1) = (cs[o].x0, cs[k].x1);
        let mut out = vec![Mark { x: x0, rect: Rect::new(x0, seg.rect.y, (x1 - x0).max(0.0), seg.rect.h), dir: Dir::Rehearsal(t) }];
        let rest: Vec<Ch> = seg.chars[k + 1..].iter().skip_while(|c| c.ch == ' ').cloned().collect();
        if let (Some(a), Some(b)) = (rest.first(), rest.last()) {
            let sub = Seg { rect: Rect::new(a.x0, seg.rect.y, (b.x1 - a.x0).max(0.0), seg.rect.h), chars: rest.clone(), boxed: false };
            out.extend(marks_in(&sub, above, chord_ok, exact));
        }
        return out;
    }
    marks_in(seg, above, chord_ok, exact)
}

/// 排成一行的力度与文字（「mf div.」「f a tempo」「S.A. unis. mf」）、和弦与文字（「Gm7(b5) poco rit.」）是两条：
/// 在交界处切开，各段照常认。字距窄的 OCR 读不出空格（「mfunis.」「ffrit.」），力度后面直接起头的是术语也切。
/// 只用在 OCR 读的字上（文字层里力度是乐谱字体的字形，不会与文字连成一段）。回切出的各段；不用切的就是它自己。
fn split_mixed(seg: &Seg, chord_ok: bool) -> Vec<Seg> {
    let cs = &seg.chars;
    let text = |a: usize, b: usize| cs[a..b].iter().map(|c| c.ch).collect::<String>();
    let part = |a: usize, b: usize| {
        let a = (a..b).find(|&i| cs[i].ch.is_alphanumeric()).unwrap_or(a);
        let b = (a..b).rev().find(|&i| cs[i].ch != ' ').map_or(b, |i| i + 1);
        Seg { chars: cs[a..b].to_vec(), rect: Rect::new(cs[a].x0, seg.rect.y, (cs[b - 1].x1 - cs[a].x0).max(0.0), seg.rect.h), boxed: false }
    };
    let n = cs.len();
    let Some(lead) = (0..n).find(|&i| cs[i].ch.is_alphanumeric()) else { return vec![seg.clone()] };
    // 打头的小节号（「51 cresc.」）不要
    let no = cs[lead..].iter().take_while(|c| c.ch.is_ascii_digit()).count();
    if (1..=3).contains(&no) && cs.get(lead + no).is_some_and(|c| c.ch == ' ') {
        let rest = text(lead + no, n);
        let head: String = rest.trim_start().chars().take_while(|c| c.is_ascii_lowercase()).collect();
        let after = rest.trim_start()[head.len()..].trim_end().to_string();
        if words::leads_direction(rest.trim()) {
            return split_mixed(&part(lead + no, n), chord_ok);
        }
        // 小节号后面是力度（「57 f With great rejoicing」「36 f>」）：单独一个 p 与挂短干的符头分不开，不这样取
        if words::dynamic(&head).is_some() && head != "p" && (after.is_empty() || after == ">" || after.starts_with(' ')) {
            let at = (lead + no..n).find(|&i| cs[i].ch != ' ').unwrap_or(lead + no);
            let mut out = vec![part(at, at + head.len())];
            if after.chars().any(char::is_alphanumeric) {
                out.extend(split_mixed(&part(at + head.len(), n), false));
            }
            return out;
        }
    }
    // 只有一串字母、它整个是力度，其余是数字与标点：旁边的符头、延长线读出来的杂墨（「mf 15.」「23mf」「-mp-」）不要。
    // 单字母的不这样取，杂墨里读出来的太多
    let mut runs = cs.split(|c| !c.ch.is_alphabetic()).filter(|r| !r.is_empty());
    if let (Some(run), None) = (runs.next(), runs.next()) {
        let word: String = run.iter().map(|c| c.ch).collect();
        if run.len() >= 2 && run.len() < n && words::dynamic(&word).is_some() {
            let a = cs.iter().position(|c| c.ch.is_alphabetic()).unwrap_or(0);
            return vec![part(a, a + run.len())];
        }
    }
    // 打头的力度（长的先试）：后面隔着别的字符，或直接接着术语
    for len in (1..=3.min(n - lead)).rev() {
        let end = lead + len;
        let d = text(lead, end);
        if !d.chars().all(|c| c.is_ascii_lowercase()) || words::dynamic(&d).is_none() {
            continue;
        }
        let Some(next) = (end..n).find(|&i| cs[i].ch.is_alphanumeric()) else { break };
        let rest = text(next, n);
        // 「mf - f」：后面又是一个力度
        let again = split_mixed(&part(next, n), false);
        if words::leads_direction(&rest) || next > end && (again.len() > 1 || words::dynamic(&rest).is_some()) || next > end && rest.chars().count() >= 3 && words::has_staff_term(&rest) {
            return [part(lead, end)].into_iter().chain(again).collect();
        }
    }
    // 夹在当中、两边隔着空白或渐变的虚线（「rit.---mp a tempo」）：两边都是指示
    for a in 1..n {
        let len = cs[a..].iter().take_while(|c| c.ch.is_ascii_lowercase()).count();
        let edge = |c: char| " -.)".contains(c);
        if !(2..=3).contains(&len) || !edge(cs[a - 1].ch) || !cs.get(a + len).is_some_and(|c| edge(c.ch)) || words::dynamic(&text(a, a + len)).is_none() {
            continue;
        }
        let (front, rest) = (text(0, a), text(a + len, n));
        if words::leads_direction(front.trim()) && words::leads_direction(rest.trim_matches(|c: char| " -.".contains(c))) {
            return [part(0, dashless(cs, a)), part(a, a + len)].into_iter().chain(split_mixed(&part(a + len, n), false)).collect();
        }
    }
    // 收尾的力度：前面隔着空白、缩写点、渐变的虚线或右括号，前面那截是指示或声部名
    let run = cs.iter().rev().take_while(|c| c.ch.is_ascii_lowercase()).count();
    if (1..=3).contains(&run) && n > run + 1 && (matches!(cs[n - run - 1].ch, ' ' | '.') || run >= 2 && matches!(cs[n - run - 1].ch, '-' | ')')) && words::dynamic(&text(n - run, n)).is_some() {
        let front = text(0, n - run);
        if words::leads_direction(front.trim()) || run >= 2 && part_in(front.trim()).is_some() {
            return vec![part(0, dashless(cs, n - run)), part(n - run, n)];
        }
    }
    // 和弦接着术语（「C dim」「G sus」一类后缀不算；「A Solo」「B unis.」的字母是段落号或声部名，也不算）
    if chord_ok && !(cs.get(lead + 1).is_some_and(|c| c.ch == ' ') && ["solo", "unis", "choir", "all"].iter().any(|w| text(lead + 2, n).to_lowercase().starts_with(w))) && !words::leads_direction(&text(lead, n)) {
        for k in 1..n {
            let rest = text(k, n);
            if cs[k].ch.is_ascii_alphabetic() && !cs[k - 1].ch.is_ascii_alphabetic() && words::leads_direction(&rest) && !rest.to_lowercase().starts_with("dim") && chords::is_annotation_line(&unspaced(&text(0, k))) {
                return vec![part(0, k), part(k, n)];
            }
        }
    }
    vec![seg.clone()]
}

/// OCR 读的一段文字指示收拾一下，回其中各条（[`split_mixed`] 切完力度、和弦之后用；不是指示的原样交回）：
///
/// - 词间窄空白读丢的补上（「atempo」「dimerit」）；
/// - 首尾的碎渣不要：旁边的符头、连音数字、弧头读成的数字、单个字母、笔画极少的字（「rit 0」「unis 44」「m quicken tempo」）。
///   以序数、第几节起头的（「1st time」「Verse 2: …」）数字是话里的，声部字母（「A unis.」）、「a tempo」的 a 也留着；
/// - 「poco rit.  a tempo」是先后两条：a tempo 前面已经是指示的，从它那里切开。
fn tidy(seg: &Seg) -> Vec<Seg> {
    let t = seg.text();
    // 「p+fl.」「+Tpt.f」：乐器进出的提示与旁边的单字母力度粘成一段，各成一条
    if let Some(k) = seg.chars.iter().position(|c| c.ch == '+') {
        let n = seg.chars.len();
        let part = |a: usize, b: usize| Seg { rect: Rect::new(seg.chars[a].x0, seg.rect.y, (seg.chars[b - 1].x1 - seg.chars[a].x0).max(0.0), seg.rect.h), chars: seg.chars[a..b].to_vec(), boxed: false };
        let end = (k + 1..n).find(|&i| seg.chars[i].ch == '.').map_or(n, |i| i + 1);
        if (k, end) != (0, n) && words::instrument(&seg.chars[k..end].iter().map(|c| c.ch).collect::<String>()) {
            return [(0, k), (k, end), (end, n)].into_iter().filter(|(a, b)| a < b).map(|(a, b)| part(a, b)).collect();
        }
    }
    if han_count(&t) > 0 && !t.chars().all(|c| !chars::is_han(c) || DEBRIS.contains(c)) || !(words::has_staff_term(&t) || GLUED.iter().any(|(g, _)| t.to_lowercase().contains(g))) || words::metronome(&t).is_some() {
        return vec![seg.clone()];
    }
    let mut cs = seg.chars.clone();
    for (g, cuts) in GLUED {
        let low: Vec<char> = cs.iter().map(|c| c.ch.to_ascii_lowercase()).collect();
        let len = g.len();
        let at = (0..(low.len() + 1).saturating_sub(len)).find(|&i| {
            low[i..i + len].iter().copied().eq(g.chars()) && (i == 0 || !low[i - 1].is_alphabetic()) && !low.get(i + len).is_some_and(|c| c.is_alphabetic())
        });
        if let Some(i) = at {
            for &k in cuts.iter().rev() {
                let x = cs[i + k].x0;
                cs.insert(i + k, Ch { ch: ' ', x0: x, x1: x });
            }
        }
    }
    // 「unis.44」「rit.----0」：碎渣紧贴在缩写点、延长虚线后面，中间没有空格的先隔开，下面照碎渣去
    let stuck = |i: usize| {
        let lead = cs[..i].iter().rposition(|c| c.ch.is_alphanumeric()).unwrap_or(0);
        let digit = |c: char| c.is_ascii_digit() || DEBRIS.contains(c);
        lead + 1 < i && digit(cs[i].ch) && cs[lead + 1..i].iter().all(|c| matches!(c.ch, '.' | '-' | '–' | '—')) && cs[..=lead].iter().rev().take_while(|c| c.ch.is_ascii_alphabetic()).count() >= 3
    };
    if let Some(i) = (1..cs.len()).find(|&i| stuck(i)) {
        let x = cs[i].x0;
        cs.insert(i, Ch { ch: ' ', x0: x, x1: x });
    }
    // 词的起止（`a..b`）
    let mut toks: Vec<(usize, usize)> = Vec::new();
    for i in 0..cs.len() {
        if cs[i].ch == ' ' {
            continue;
        }
        match toks.last_mut() {
            Some(l) if l.1 == i => l.1 = i + 1,
            _ => toks.push((i, i + 1)),
        }
    }
    let word = |&(a, b): &(usize, usize)| cs[a..b].iter().map(|c| c.ch).filter(|c| c.is_alphanumeric()).collect::<String>();
    let junk = |w: &str| w.chars().filter(|c| c.is_ascii_alphabetic()).count() <= 1 && !w.chars().any(|c| chars::is_han(c) && !DEBRIS.contains(c));
    let all: String = cs.iter().map(|c| c.ch).collect();
    let (mut a, mut b) = (0, toks.len());
    // 五个词以上是整句的说明（「… on pages 92 and 93」），首尾的数字、单字母是话里的
    if toks.len() < 5 && !words::sing_direction(all.trim()) && words::jump(all.trim()).is_none() {
        while a + 1 < b {
            let w = word(&toks[a]);
            let next = word(&toks[a + 1]).to_lowercase();
            if !junk(&w) || matches!(w.as_str(), "S" | "A" | "T" | "B") || w == "a" && matches!(next.as_str(), "tempo" | "little" | "poco" | "bit" | "cappella") || w == "D" && matches!(next.as_str(), "s" | "c") {
                break;
            }
            a += 1;
        }
        while b > a + 1 && junk(&word(&toks[b - 1])) && word(&toks[b - 1]) != "e" {
            // 「Tempo I」的 I（OCR 也读成 1、l）是话里的
            if matches!(word(&toks[b - 1]).as_str(), "I" | "1" | "l") && word(&toks[b - 2]).eq_ignore_ascii_case("tempo") {
                break;
            }
            b -= 1;
        }
    }
    let toks = &toks[a..b];
    let cut = (1..toks.len().saturating_sub(1)).find(|&i| {
        let front: String = cs[toks[0].0..toks[i].0].iter().map(|c| c.ch).collect();
        word(&toks[i]).eq_ignore_ascii_case("a") && word(&toks[i + 1]).eq_ignore_ascii_case("tempo") && words::leads_direction(front.trim()) && !front.trim().ends_with(" e")
    });
    let part = |a: usize, b: usize| {
        let v = cs[toks[a].0..toks[b - 1].1].to_vec();
        Seg { rect: Rect::new(v[0].x0, seg.rect.y, (v[v.len() - 1].x1 - v[0].x0).max(0.0), seg.rect.h), chars: v, boxed: false }
    };
    match cut {
        Some(i) => vec![part(0, i), part(i, toks.len())],
        None => vec![part(0, toks.len())],
    }
}

/// 按空格切成一个个词。
fn split_words(seg: &Seg) -> Vec<Seg> {
    seg.chars.split(|c| c.ch == ' ').filter(|w| !w.is_empty()).map(|w| Seg { chars: w.to_vec(), rect: Rect::new(w[0].x0, seg.rect.y, (w[w.len() - 1].x1 - w[0].x0).max(0.0), seg.rect.h), boxed: false }).collect()
}

/// 一串字尾上的罗马级数：回（前面那截和弦几个字，级数里是不是真有罗马数字的字母）；整串都是级数的前截为 0。
/// 手写的 I 常读成 `l`、`1`、`/`，只在本页已有够数的真级数时才跟着算（调用处看）。
fn degree_tail(w: &str) -> Option<(usize, bool)> {
    let cs: Vec<char> = w.trim_end_matches('.').chars().collect();
    let roman = |c: char| "IVⅠⅡⅢⅣⅤⅥⅦ".contains(c);
    let n = cs.iter().rev().take_while(|&&c| roman(c) || "l1L|/".contains(c)).count();
    let sure = cs[cs.len() - n..].iter().any(|&c| roman(c));
    let tail = (1..=4.min(n)).rev().map(|k| cs.len() - k).find(|&k| k == 0 && sure || k > 0 && chords::is_whole_chord(&cs[..k].iter().collect::<String>())).map(|k| (k, sure));
    // 级数上的小字也抄了一遍后缀的（「DsusVsuse」＝ Dsus4 旁写 Vsus4）：和弦后头的级数字母起，全是级数的
    tail.or_else(|| {
        let k = (2..cs.len()).find(|&k| roman(cs[k]))?;
        (cs.len() - k <= 6 && chords::is_whole_chord(&cs[..k].iter().collect::<String>())).then_some((k, true))
    })
}

/// 见 [`mend`]：以根音起头的词里，上标数字换成普通数字，紧跟着又读了一遍的那个去掉。
fn flatten_superscripts(s: &mut Seg) {
    let digit = |c: char| "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|d| d == c).map(|i| (b'0' + i as u8) as char);
    if !s.chars.iter().any(|c| digit(c.ch).is_some()) {
        return;
    }
    let (mut rooted, mut head, mut twin) = (false, true, None);
    let mut out: Vec<Ch> = Vec::with_capacity(s.chars.len());
    for mut c in s.chars.drain(..) {
        if head {
            rooted = ('A'..='G').contains(&c.ch);
        }
        head = c.ch == ' ';
        if twin.take() == Some(c.ch) {
            continue;
        }
        if let Some(d) = digit(c.ch).filter(|_| rooted) {
            c.ch = d;
            twin = Some(d);
        }
        out.push(c);
    }
    s.chars = out;
}

/// OCR 读的一行先修几处字面：
///
/// - 一个词被拆成几截的（「ri t.」「Fi n e」「M en」，斜体、粗体大字的字距宽）并回去：并起来整个是术语、跳转、声部名才算，
///   且各截都不过两个字母——「Men」「rit.」这样的短词才会拆成这样；
/// - 和弦后缀的小字读成上标数字的（「Asus⁴」，有时大小两遍都读出来「Asus⁴4」）换回普通数字。只动以根音起头的词；
/// - `degrees`：和弦后面手写的罗马级数（「DV」「Em VI」）去掉。一行里多半的词是和弦带级数才动。
fn mend(mut l: GeoLine, degrees: bool) -> GeoLine {
    for s in l.segs.iter_mut() {
        flatten_superscripts(s);
        let t = s.text();
        let toks: Vec<&str> = t.split_whitespace().collect();
        if toks.len() < 2 || toks.iter().any(|w| w.chars().filter(|c| c.is_alphabetic()).count() > 2) || !t.chars().all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '.') {
            continue;
        }
        let tight = unspaced(&t);
        let word = tight.trim_end_matches('.');
        if (3..=6).contains(&word.len()) && word.chars().skip(1).all(|c| c.is_ascii_lowercase()) && (words::has_staff_term(word) || words::jump(word).is_some() || words::part_name(word).is_some()) {
            s.chars.retain(|c| c.ch != ' ');
        }
    }
    if degrees {
        let line: String = l.segs.iter().map(|s| s.text()).collect::<Vec<_>>().join(" ");
        let toks: Vec<&str> = line.split_whitespace().collect();
        let known = toks.iter().filter(|w| degree_tail(w).is_some() || chords::is_whole_chord(w)).count();
        if known * 2 > toks.len() {
            for s in l.segs.iter_mut() {
                let mut i = 0;
                while i < s.chars.len() {
                    let n = s.chars[i..].iter().take_while(|c| c.ch != ' ').count();
                    let w: String = s.chars[i..i + n].iter().map(|c| c.ch).collect();
                    if let Some((k, _)) = degree_tail(&w).filter(|_| n > 0) {
                        for c in &mut s.chars[i + k..i + n] {
                            c.ch = ' ';
                        }
                    } else if !chords::is_whole_chord(&w) && !words::has_staff_term(&w) {
                        // 和弦与级数黏着读错的（「IVcG」「CN」）：留着会把整行带成歌词
                        for c in &mut s.chars[i..i + n] {
                            c.ch = ' ';
                        }
                    }
                    i += n + 1;
                }
            }
        }
    }
    l
}

/// 词间窄空白常读丢的几处：粘成的一串、在哪几个字前面断开。
const GLUED: [(&str, &[usize]); 7] = [("pococresc", &[4]), ("atempo", &[1]), ("apoco", &[1]), ("pocoa", &[4]), ("alfine", &[2]), ("dimerit", &[3, 4]), ("intempo", &[2])];

/// 头 `n` 个字去掉末尾的空白与虚线（「rit.---」的虚线不是字）后剩几个。
fn dashless(cs: &[Ch], n: usize) -> usize {
    cs[..n].iter().rposition(|c| c.ch != ' ' && c.ch != '-').map_or(n, |i| i + 1)
}

fn marks_in(seg: &Seg, above: bool, chord_ok: bool, exact: bool) -> Vec<Mark> {
    let t = seg.text();
    let t = t.trim();
    let x = seg.rect.x;
    let r = seg.rect;
    // 一截字（`a..b` 个字）的框，纵向取整段
    let span = |a: usize, b: usize| -> Rect {
        let (x0, x1) = (seg.chars.get(a).map_or(r.x, |c| c.x0), seg.chars.get(b.max(a + 1) - 1).map_or(r.right(), |c| c.x1));
        Rect::new(x0, r.y, (x1 - x0).max(0.0), r.h)
    };
    // 力度只收两个字母以上的：单个 p / f 从杂墨里读出来的太多（延音线的一截、符尾），留给按字形认的那一路
    if let Some(d) = words::dynamic(t).filter(|d| d.len() >= 2) {
        return vec![Mark { x: seg.rect.cx(), rect: r, dir: Dir::Dynamics(d.to_string()) }];
    }
    if let Some((lead, n)) = part_in(&seg.text()) {
        let rect = span(lead, seg.chars.len());
        return vec![Mark { x: rect.x, rect, dir: Dir::Words { text: n, above, jump: None } }];
    }
    // 节拍器从等号起解析（前面可以是汉字的速度提示）
    let eq = seg.chars.iter().position(|c| c.ch == '=' || c.ch == '＝').unwrap_or(0);
    let tail: String = seg.chars[eq..].iter().map(|c| c.ch).collect();
    if let Some((n, circa)) = words::metronome(&tail).filter(|_| seg.chars.get(eq).is_some_and(|c| c.ch == '=' || c.ch == '＝')) {
        // 「Andante ♩= 76」「欢快 热烈地 ♩= 144」：等号前（连同贴着它的音符字、开括号）是术语或中文速度提示，单挂一条；节拍器的 x 取音符字（或等号）
        let cs = &seg.chars;
        let mut k = eq;
        while k > 0 && cs[k - 1].ch == ' ' {
            k -= 1;
        }
        // 等号前单独一个字（音符字形、矢量字体里代音符的 q）：它前面是空格、开括号或段首
        let mut start = if k > 0 && (k == 1 || matches!(cs[k - 2].ch, ' ' | '(')) { k - 1 } else { k };
        while start > 0 && matches!(cs[start - 1].ch, '(' | ' ') {
            start -= 1;
        }
        // 整条括起来的「(♩ = c. 120)」照记括号
        let paren = cs[start..eq].iter().any(|c| c.ch == '(') && cs[eq..].iter().any(|c| c.ch == ')');
        let mut out = vec![Mark { x: cs.get(start).map_or(x, |c| c.x0), rect: span(start, cs.len()), dir: Dir::Metronome { per_minute: n, upto: words::metronome_to(&tail), circa, unit: NoteType::Quarter, paren } }];
        let pre: String = cs[..start].iter().map(|c| c.ch).collect();
        let pre = pre.trim();
        let han_hint = (2..=12).contains(&han_count(pre)) && !pre.chars().any(|c| c.is_ascii_digit());
        // 术语与节拍器是同一条速度指示，节拍器也从术语的左端起管（「欢快 热烈地 ♩=144」管的是开头，不是等号底下那个音）
        // 文字层的字是准的：等号前有几个拉丁字母的就是速度提示（「With excitement ♩= c. 120」），不必是认得的术语
        if ((words::has_staff_term(pre) || exact || words::tempo_phrase(pre)) && latin_count(pre) >= 3 && han_count(pre) == 0) || han_hint {
            out[0].x = x;
            out.insert(0, Mark { x, rect: span(0, start), dir: Dir::Words { text: pre.to_string(), above, jump: None } });
        }
        return out;
    }
    if words::instrument(t) || words::cue_track(t) || if exact { words::voice_label(t) } else { words::voice_label_ocr(t) } {
        return vec![Mark { x, rect: r, dir: Dir::Words { text: t.to_string(), above, jump: None } }];
    }
    // 声部标签后面紧跟着指示（「T.B. unison」）是两条：标签一条、指示一条
    if let Some(k) = seg.chars.iter().position(|c| c.ch == ' ').filter(|&k| exact && words::voice_label(&seg.chars[..k].iter().map(|c| c.ch).collect::<String>())) {
        let rest: String = seg.chars[k + 1..].iter().map(|c| c.ch).collect();
        if words::has_staff_term(&rest) {
            let word = |a: usize, b: usize| {
                let rect = span(a, b);
                Mark { x: rect.x, rect, dir: Dir::Words { text: seg.chars[a..b].iter().map(|c| c.ch).collect::<String>().trim().to_string(), above, jump: None } }
            };
            return vec![word(0, k), word(k + 1, seg.chars.len())];
        }
    }
    if let Some(j) = words::jump(t) {
        return vec![Mark { x, rect: r, dir: Dir::Words { text: t.to_string(), above, jump: Some(j) } }];
    }
    if chord_ok && chords::is_annotation_line(&unspaced(t)) {
        // 切词在逐字序列上做（下标对得上字位）；补出来的空格先去掉——根音与抬高的后缀之间有道白（`C sus4`）
        let cs: Vec<&Ch> = seg.chars.iter().filter(|c| c.ch != ' ').collect();
        let s: String = cs.iter().map(|c| c.ch).collect();
        let x_at = |i: usize| cs.get(i).map_or(0.0, |c| c.cx());
        let hs: Vec<Mark> = chords::split_tokens(&chords::blank_non_chord(&s), Some(&x_at))
            .into_iter()
            .map(|tk| {
                let last = cs[(tk.index + tk.tok.chars().count()).min(cs.len()) - 1];
                let x0 = cs[tk.index].x0;
                Mark { x: x0, rect: Rect::new(x0, r.y, (last.x1 - x0).max(0.0), r.h), dir: Dir::Harmony(chords::normalize(&tk.tok)) }
            })
            .collect();
        // 和弦行的段落词（`solo`）单独一段时切不出和弦，接着按术语认
        if !hs.is_empty() {
            return hs;
        }
    }
    if ((words::has_staff_term(t) || words::sing_direction(t)) && latin_count(t) >= 3 && t.chars().count() <= 48 && han_count(t) == 0) || (above && exact && han_hint(t)) {
        return vec![Mark { x, rect: r, dir: Dir::Words { text: words::fix_ordinal(t), above, jump: None } }];
    }
    // 开头一个方括号里的汉字段落名、后面接中文表情（「【引子】欢快 热烈地」，同接着节拍器时等号前那截一样整条记一条），末尾可带排练号「[A]」
    if above && exact {
        if let Some(rest) = lead_section(t) {
            let (hint, tail) = match rest.rfind(['[', '【']) {
                Some(k) if rehearsal(&rest[k..]).is_some() => (rest[..k].trim(), Some(rest[k..].trim())),
                _ => (rest, None),
            };
            if han_hint(hint) {
                let cs = &seg.chars;
                let cut = tail.map_or(cs.len(), |_| cs.iter().rposition(|c| c.ch == '[' || c.ch == '【').unwrap_or(cs.len()));
                let mut end = cut;
                while end > 0 && cs[end - 1].ch == ' ' {
                    end -= 1;
                }
                let mut out = vec![Mark { x, rect: span(0, end), dir: Dir::Words { text: cs[..end].iter().map(|c| c.ch).collect::<String>().trim().to_string(), above, jump: None } }];
                if let Some(tl) = tail.and_then(rehearsal) {
                    out.push(Mark { x: cs.get(cut).map_or(x, |c| c.x0), rect: span(cut, cs.len()), dir: Dir::Rehearsal(tl) });
                }
                return out;
            }
        }
    }
    Vec::new()
}

/// 行首方括号（`【】` / `[]`）里一到四个汉字的段落名：回其后的部分（去掉首尾空白）。
fn lead_section(t: &str) -> Option<&str> {
    let t = t.trim();
    let close = match t.chars().next()? {
        '【' => '】',
        '[' => ']',
        _ => return None,
    };
    let k = t.find(close)?;
    let inner = t[t.chars().next()?.len_utf8()..k].trim();
    let n = inner.chars().count();
    ((1..=4).contains(&n) && inner.chars().all(dolce_omr_core::text::chars::is_han)).then(|| t[k + close.len_utf8()..].trim())
}

/// 单独一个 p / f 的高（格）：f 上下都出头，p 只有下伸的一竖。
const F_H: (f64, f64) = (2.0, 3.3);
const P_H: (f64, f64) = (1.1, 2.4);
/// 窄过这么多格的不是（竖线、符干的一截）。
const PF_W: f64 = 1.2;

/// 单独一个 p 宽不过这么多格、离谱表至少这么多格：贴着谱表的加线上一个干朝下的空心头（第二声部的二分音符）
/// 与 p 是一个形状——圆肚、左边一竖伸下去，只有位置分得开。
const P_W: f64 = 2.6;
pub(super) const P_GAP: f64 = 0.9;

/// 单独一个 p / f：字形的高宽（格）要像力度记号，延音线的一截、符尾读成的 p / f 不是太扁就是太细。大写的 F 是和弦名。
/// `gap`：离近的那行谱几格；`above`：在那行谱的上方——干朝下的音符在谱表上方时干伸进谱表里、不会是单独一块，
/// 所以上方的 p 再近也不与它相混，不看离多远。
fn single_dynamic(seg: &Seg, sp: f64, gap: f64, above: bool) -> Option<&'static str> {
    let t = seg.text();
    let d = words::dynamic(t.trim()).filter(|d| d.len() == 1 && t.trim() != "F")?;
    let (w, h) = (seg.rect.w / sp, seg.rect.h / sp);
    let (lo, hi) = if d == "f" { F_H } else { P_H };
    // f 旁边常挨着松叶的尖，连成一段的不限宽
    (w >= PF_W && (d == "f" || w <= P_W && (above || gap >= P_GAP)) && (lo..=hi).contains(&h)).then_some(d)
}

/// 歌词行里夹着的力度（「mp懷著」「好消息. f在」「f Glo-」）：从字里取出来、另成记号。
/// 印在唱词前头的力度与词同一行，OCR 连着词一起读；它管的是后面那个字，x 就取那个字的（汉字词的力度印在字左边，那里常是休止）。
/// 汉字词里一串字母整个是力度就算；拉丁词行里的「f」「p」要在行首或前面空着、后面隔着空白，且是小写（混进来的和弦行里大写的 F 不算）。
fn take_dynamics(cs: &mut Vec<Ch>, y0: f64, y1: f64) -> Vec<Mark> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if !cs[i].ch.is_ascii_alphabetic() || i > 0 && (cs[i - 1].ch.is_ascii_alphabetic() || "'’-".contains(cs[i - 1].ch)) {
            i += 1;
            continue;
        }
        let j = i + cs[i..].iter().take_while(|c| c.ch.is_ascii_alphabetic()).count();
        let run: String = cs[i..j].iter().map(|c| c.ch).collect();
        let next = cs[j..].iter().find(|c| c.ch != ' ');
        let spaced = cs.get(j).is_none_or(|c| c.ch == ' ');
        let ok = next.is_none_or(|n| {
            dolce_omr_core::text::chars::is_han(n.ch) || run.chars().all(|c| c.is_ascii_lowercase()) && ("“‘（(\"".contains(n.ch) || spaced && n.ch.is_ascii_alphanumeric())
        });
        match words::dynamic(&run).filter(|_| ok) {
            Some(d) => {
                let (x0, x1) = (cs[i].x0, cs[j - 1].x1);
                out.push(Mark { x: next.map_or((x0 + x1) / 2.0, |n| n.cx()), rect: Rect::new(x0, y0, (x1 - x0).max(0.0), y1 - y0), dir: Dir::Dynamics(d.to_string()) });
                cs.drain(i..j);
            }
            None => i = j,
        }
    }
    out
}

/// 各条带的行 → 各行谱的歌词与记号（与 `staves` 同序）。`exact`：字取自 PDF 文字层。
pub fn classify(f: &Layout, bands: &[Band], notes: &[RowNotes], exact: bool) -> Vec<RowText> {
    let mut rows: Vec<RowText> = (0..f.staves.len()).map(|_| RowText::default()).collect();
    // 本页成行歌词（够数音节、离上面那行谱比离下面近）离上面那行谱几格：一栏头一行只有一两个音节的拿来比
    let lyric_d: Vec<f64> = bands
        .iter()
        .filter_map(|b| b.above.map(|a| (b, a)))
        .flat_map(|(b, a)| {
            let s = &f.staves[a];
            let z = b.below.map(|z| &f.staves[z]);
            b.lines.iter().filter_map(move |l| strip_bar_numbers(f, b, l)).flat_map(|l| split_scripts(&l)).filter_map(move |l| {
                let l = &l;
                let text: String = line_chars(l).iter().map(|c| c.ch).collect();
                let cx = l.cx();
                let d = (l.y0 - s.bottom(cx.clamp(s.left, s.right))) / s.space();
                let dz = z.map(|z| (z.top(cx.clamp(z.left, z.right)) - l.y1) / z.space());
                (lyric_like(&text) && syllables(&line_chars(l)).syls.len() >= LYRIC_START && dz.is_none_or(|dz| d < dz)).then_some(d)
            })
        })
        .collect();
    // 伴奏的下行：花括号两行的下面那行，同系统花括号以外的行有成行的词（声乐行）——它下面的字是脚注、说明，不是词
    let sung = |i: usize| {
        bands.iter().filter(|b| b.above == Some(i)).flat_map(|b| b.lines.iter()).any(|l| {
            let t: String = line_chars(l).iter().map(|c| c.ch).collect();
            lyric_like(&t) && syllables(&line_chars(l)).syls.len() >= LYRIC_START
        })
    };
    let accompaniment = |b: &Band| {
        b.above.is_some_and(|a| {
            f.systems.iter().any(|s| {
                let in_brace = |k: usize| s.braces.iter().any(|&u| k == u || k == u + 1);
                s.braces.iter().any(|&u| s.staves.get(u + 1) == Some(&a)) && s.staves.iter().enumerate().any(|(k, &i)| !in_brace(k) && sung(i))
            })
        })
    };
    // 贴着大谱表下面那行谱、离上面那行远得多的整句字，是标在那行谱上的音色名（合成器的「Roland PE20 Morning Lite」）；
    // 歌词离它唱的那行谱近，不会贴着下面那行。只看文字层的字
    let patch = |b: &Band, d_above: Option<f64>, d_below: Option<f64>| {
        let (Some(a), Some(z), Some(da), Some(dz)) = (b.above, b.below, d_above, d_below) else { return false };
        exact && dz < 1.0 && da > 3.0 * dz.max(1.0) && f.systems.iter().any(|s| s.braces.iter().any(|&u| s.staves.get(u) == Some(&a) && s.staves.get(u + 1) == Some(&z)))
    };
    // 和弦旁注着罗马级数的谱面：本页这样的一段至少要与认和弦的门槛一样多
    let degrees = !exact && bands.iter().flat_map(|b| &b.lines).flat_map(|l| &l.segs).flat_map(|s| s.text().split_whitespace().map(degree_tail).collect::<Vec<_>>()).filter(|d| matches!(d, Some((1.., true)))).count() >= MIN_CHORDS;
    // 印在谱表上方的词，等下方各行编完号再接在后面
    let mut over: Vec<(usize, LyricLine)> = Vec::new();
    for b in bands {
        // 歌词链：从上面那行谱往下数。已收下的歌词行 (x0, x1, y1, 行高, 拉丁)；`blocked`：链断处那行的横向范围（它下面的不再收）
        let mut chain: Vec<(f64, f64, f64, f64, bool)> = Vec::new();
        // 链上各行在 `rows[a].lyrics` 里的下标与音节数（与 `chain` 同序）
        let mut chain_at: Vec<(usize, usize)> = Vec::new();
        let mut blocked: Vec<(f64, f64)> = Vec::new();
        // 上下两行谱同属一个系统（高低音谱表之间的歌词带）
        // 只看两行谱的系统（四声部大谱表）：合唱谱多行系统里声部行与钢琴行之间印的中文表情指示会被收成歌词（望十架、紫袍荆冠）
        let in_system = matches!((b.above, b.below), (Some(a), Some(z)) if f.systems.iter().any(|s| s.staves.len() == 2 && s.staves.contains(&a) && s.staves.contains(&z)));
        let mut lines: Vec<GeoLine> = b.lines.iter().filter_map(|l| strip_bar_numbers(f, b, l)).flat_map(|l| split_scripts(&l)).map(|l| if exact { l } else { mend(l, degrees) }).collect();
        if let Some(z) = b.below.filter(|&z| !exact && f.systems.iter().any(|s| s.staves.first() == Some(&z))) {
            if let Some(m) = take_title(&mut lines) {
                // 整页最上面那个系统上方的可能是全曲的页眉，由装配那头看是不是首页
                if b.above.is_none() { rows[z].title = Some(m) } else { rows[z].marks.push(m) }
            }
        }
        // 页脚：从版权声明那行起往下都是（版权、复印说明、网址、页码），不当歌词与记号
        let footer = lines.iter().position(|l| dolce_omr_core::text::header::is_rights(&line_chars(l).iter().map(|c| c.ch).collect::<String>())).filter(|_| b.below.is_none());
        let over_at = over_lyrics(f, b, &lines, notes);
        let chord_rows = chord_rows(&lines);
        for (li, l) in lines[..footer.unwrap_or(lines.len())].iter().enumerate() {
            if over_at.contains(&li) {
                if std::env::var("OMR_TEXT_DEBUG").is_ok() {
                    eprintln!("谱上方歌词 上{:?} 下{:?} y{:.0} {:?}", b.above, b.below, l.y0, line_chars(l).iter().map(|c| c.ch).collect::<String>());
                }
                let row = syllables(&line_chars(l));
                let latin = script_of(&row.syls.iter().map(|s| s.text.as_str()).collect::<String>()) == Script::Latin;
                over.push((b.below.unwrap(), LyricLine { number: 0, latin, above: true, row, y0: l.y0, y1: l.y1 }));
                continue;
            }
            // 续页的书眉（「2　扬琴」「扬琴　3」）：首行谱上方一行里页码与字各成一段，整行不收（小节号已剔掉）
            if b.above.is_none() && l.segs.iter().any(|s| is_page_no(&s.text())) && l.segs.iter().any(|s| han_count(&s.text()) > 0) {
                continue;
            }
            let cx = l.cx();
            let d_above = b.above.map(|a| {
                let s = &f.staves[a];
                (l.y0 - s.bottom(cx.clamp(s.left, s.right))) / s.space()
            });
            // 下面那行谱上方印着简谱行的（混排谱），从最上面那条简谱行的上沿量起：和弦印在简谱行之上
            let d_below = b.below.map(|z| {
                let s = &f.staves[z];
                let lift = f.bands.iter().filter(|k| k.anchor == z && k.y1 <= 0.0).map(|k| k.y0).fold(0.0, f64::min);
                (s.top(cx.clamp(s.left, s.right)) + lift - l.y1) / s.space()
            });
            // 大谱表两行之间的力度管两只手，归上面那行（制谱软件与 MusicXML 的惯例：记上行、下方，两行间居中；只看 OCR 路线：文字层那路按字形认的力度另有归属）
            let hands = matches!((b.above, b.below), (Some(a), Some(z)) if f.systems.iter().any(|s| s.braces.iter().any(|&u| s.staves.get(u) == Some(&a) && s.staves.get(u + 1) == Some(&z))));
            let chars = line_chars(l);
            let text: String = chars.iter().map(|c| c.ch).collect();
            let (x0, x1) = (l.segs.iter().map(|s| s.rect.x).fold(f64::MAX, f64::min), l.segs.iter().map(|s| s.rect.right()).fold(f64::MIN, f64::max));
            let across = |a0: f64, a1: f64| a1.min(x1) - a0.max(x0) > XOVER * (a1 - a0).min(x1 - x0);
            // 和弦行优先：贴着下面那行谱、整行是和弦记号
            // 成行的和弦（见 [`chord_rows`]）不比远近：和弦总印在所管那行谱的上方，行距匀的谱面上它正落在两行谱的正中，差零点几格就归反
            let chord_zone = d_below.is_some_and(|d| d <= CHORD_REACH && (d_above.is_none_or(|a| d < a) || chord_rows.iter().any(|&(y0, y1)| l.y1.min(y1) - l.y0.max(y0) > 0.5 * l.h())));
            // 读花了的和弦行不算歌词，下面只取其中整个是和弦的词
            let worn = chord_zone && !exact && !chords::is_annotation_line(&unspaced(&text)) && chords::is_worn_chord_line(&l.segs.iter().map(|s| s.text()).collect::<Vec<_>>().join(" "));
            let chord_line = worn || chord_zone && chords::is_annotation_line(&unspaced(&text));
            if !exact && words::lifespan(&text) {
                continue;
            }
            // 一行排着几条指示（「rit.　Alto section　poco cresc.」）：连起来长过一条指示的字数，逐段看
            let term_line = is_term_line(&text) || !exact && (l.segs.len() > 1 && l.segs.iter().all(|s| is_term_line(&s.text())) || words::instrument_row(&text));
            // 单独一个音节常只有小写矮字母，不够一行歌词的高
            let tall = b.above.is_some_and(|a| l.h() >= LYRIC_MIN_H * f.staves[a].space()) || !exact && syllable_bit(&text);
            if std::env::var("OMR_TEXT_DEBUG").is_ok() {
                eprintln!("分类 y{:.0} {text:?}：距上 {d_above:?} 距下 {d_below:?} 高够 {tall} 像歌词 {} 和弦行 {chord_line} 链 {}", l.y0, lyric_like(&text), chain.len());
            }
            // 夹着节拍器的一行（「Andante ♩= c. 76」）是下面那行谱的速度指示，不是词；只看文字层的字（OCR 的碎墨凑得出等号和数字）
            // ——OCR 的要等号前是速度术语才作数（「Slightly slower ♩= ca. 84」）
            let tempo_line = l.segs.iter().any(|s| {
                let ms = mark_of(s, true, false, exact);
                ms.iter().any(|m| matches!(m.dir, Dir::Metronome { .. })) && (exact || ms.iter().any(|m| matches!(m.dir, Dir::Words { .. })))
            });
            if patch(b, d_above, d_below) && lyric_like(&text) && !is_term_line(&text) {
                let (x0, x1) = l.segs.iter().fold((f64::MAX, f64::MIN), |v, s| (v.0.min(s.rect.x), v.1.max(s.rect.right())));
                rows[b.below.unwrap()].marks.push(Mark { x: x0, rect: Rect::new(x0, l.y0, x1 - x0, l.h()), dir: Dir::Words { text: text.trim().to_string(), above: true, jump: None } });
                continue;
            }
            // 单个短词：与本页成行歌词离上面那行谱一样远
            // OCR 读的只认单独一个汉字（行首延续上一行的「人.」），碎墨常读成的那几个不算
            let one = single_han(&text);
            // 或一个带连字符的音节（「Glo-」）。这样的一行只有一两个字，行顶随那个字的高矮浮动，容差放一倍
            let bit = !exact && (one || syllable_bit(&text));
            let tol = if bit { 2.0 * LYRIC_D_TOL } else { LYRIC_D_TOL };
            if let Some(a) = b.above.filter(|_| !exact && !accompaniment(b) && word_tail(&text) && d_above.is_some_and(|d| d <= LYRIC_FIRST)) {
                rows[a].tail = Some(LyricLine { number: 1, latin: true, above: false, row: syllables(&chars), y0: l.y0, y1: l.y1 });
            }
            let short = (exact && short_word(&text) || bit) && d_above.is_some_and(|d| lyric_d.iter().any(|v| (v - d).abs() <= tol));
            if let Some(a) = b.above.filter(|_| !chord_line && !tempo_line && !accompaniment(b) && tall && !term_line && (lyric_like(&text) || short) && !blocked.iter().any(|&(a0, a1)| across(a0, a1))) {
                // 横向盖得住它的上方歌词行：没有就是这一栏的头一行（看离谱表多远），有就看与最下面那行的空隙
                let mut prev: Vec<(f64, f64, f64, f64, bool)> = chain.iter().filter(|c| across(c.0, c.1)).copied().collect();
                let gap_ok = |prev: &[(f64, f64, f64, f64, bool)]| match prev.iter().map(|c| (c.2, c.3)).max_by(|p, q| p.0.total_cmp(&q.0)) {
                    None => d_above.is_some_and(|d| d <= LYRIC_FIRST || in_system || d_below.is_some_and(|z| d < z)),
                    Some((bottom, h)) => l.y0 - bottom <= LYRIC_GAP * h.min(l.h()),
                };
                let mut ok = gap_ok(&prev);
                // 接不上的上方那几行合起来没几个字（碎墨读成的假行），这一行自己离谱表不远：丢掉它们、从这一行起头
                if !ok && !prev.is_empty() && d_above.is_some_and(|d| d <= LYRIC_FIRST) {
                    let weak: usize = chain.iter().zip(&chain_at).filter(|(c, _)| across(c.0, c.1)).map(|(_, a)| a.1).sum();
                    if weak <= WEAK_SYLS {
                        for (c, at) in chain.iter().zip(&chain_at) {
                            if across(c.0, c.1) {
                                rows[a].lyrics[at.0].row.syls.clear();
                            }
                        }
                        let keep: Vec<bool> = chain.iter().map(|c| !across(c.0, c.1)).collect();
                        let mut k = keep.iter();
                        chain.retain(|_| *k.next().unwrap());
                        let mut k = keep.iter();
                        chain_at.retain(|_| *k.next().unwrap());
                        prev.clear();
                        ok = true;
                    }
                }
                if ok {
                    // 行里夹着的跳转记号（行尾的 Fine、D.C.）单独挂
                    let mut lyric_chars: Vec<Ch> = Vec::new();
                    let mut jumps: Vec<Mark> = Vec::new();
                    // 夹在词行里的指示与单独成行的一样归近的那行谱：同一行里词唱的是上面那行谱，旁边的「a tempo」却贴着下面那行印
                    let mut below: Vec<Mark> = Vec::new();
                    let near_below = !hands && matches!((d_above, d_below), (Some(a), Some(z)) if z < a && z <= MARK_REACH);
                    for s in &l.segs {
                        if section_label(s.text().trim()) {
                            continue;
                        }
                        if let Some(j) = words::jump(s.text().trim()) {
                            jumps.push(Mark { x: s.rect.x, rect: s.rect, dir: Dir::Words { text: s.text().trim().to_string(), above: false, jump: Some(j) } });
                            continue;
                        }
                        if !exact && term_segment(&s.text()) {
                            for s in tidy(s) {
                                let m = Mark { x: s.rect.x, rect: s.rect, dir: Dir::Words { text: s.text().trim().to_string(), above: near_below, jump: None } };
                                if near_below { &mut below } else { &mut jumps }.push(m);
                            }
                            continue;
                        }
                        if let (Some(p), Some(n)) = (lyric_chars.last(), s.chars.first()) {
                            let sep = Ch { ch: ' ', x0: p.x1, x1: n.x0 };
                            lyric_chars.push(sep);
                        }
                        lyric_chars.extend(s.chars.iter().cloned());
                    }
                    // 力度与跳转收成歌词行了才记：整行只有力度（「mp mf」）的取完就没有词了，下面还要按记号逐段收
                    let taken = if exact { Vec::new() } else { take_dynamics(&mut lyric_chars, l.y0, l.y1) };
                    let head = lyric_chars.iter().take_while(|c| c.ch == ' ' || c.ch == '.').count();
                    let row = syllables(&lyric_chars[head..]);
                    // 一栏的头一行要有三个以上音节：碎墨读出来的一两个字（「二 一」）不开头
                    // 一栏的头一行：一两个音节的要像字——碎墨读出来的多是笔画极少的字（「二 一」「十」）
                    let debris = row.syls.len() < LYRIC_START && row.syls.iter().all(|s| s.text.chars().all(|c| DEBRIS.contains(c) || !dolce_omr_core::text::chars::is_han(c)) && s.text.chars().any(dolce_omr_core::text::chars::is_han));
                    // 一两个音节、离下面那行谱比离上面近的：是印在下面那行谱上方的提示（「反竹」），不是上面那行的词；
                    // 但离上面那行谱与本页别处整行歌词的头一行一样远的照收（行末弱起的「高唱」）
                    let hint = row.syls.len() < LYRIC_START
                        && matches!((d_above, d_below), (Some(a), Some(z)) if z < a)
                        && !d_above.is_some_and(|d| lyric_d.iter().any(|&e| (d - e).abs() <= LYRIC_D_TOL));
                    if !row.syls.is_empty() && !(prev.is_empty() && (debris || hint)) {
                        let latin = script_of(&row.syls.iter().map(|s| s.text.as_str()).collect::<String>()) == Script::Latin;
                        // 行号 = 上方同种文字、横向盖得住它的行数 + 1（副歌一行夹在主歌几行右边，是它那一栏的第 1 行）
                        let number = 1 + prev.iter().filter(|c| c.4 == latin).count() as u8;
                        chain_at.push((rows[a].lyrics.len(), row.syls.len()));
                        rows[a].lyrics.push(LyricLine { number, latin, above: false, row, y0: l.y0, y1: l.y1 });
                        chain.push((x0, x1, l.y1, l.h(), latin));
                        rows[a].marks.extend(taken);
                        rows[a].marks.extend(jumps);
                        if let Some(z) = b.below {
                            rows[z].marks.extend(below);
                        }
                        continue;
                    }
                } else if !prev.is_empty() {
                    // 链断了：这一栏后面的成行文字是脚注、版权，不再当歌词
                    blocked.push((x0, x1));
                }
            }
            // 记号与文字指示：逐段看，归近的那行谱。两个系统之间的跳转文字（「D.S. al Coda」「Coda」）惯例印在系统顶上，
            // 与上面那个系统差不多近也归下面（只看文字层的字：OCR 路线的归属已与 GT 对过，不动）
            let apart = matches!((b.above, b.below), (Some(a), Some(z)) if !f.systems.iter().any(|s| s.staves.contains(&a) && s.staves.contains(&z)));
            let jumps = exact && apart && l.segs.iter().any(|s| words::jump(s.text().trim()).is_some());
            let to_below = match (d_above, d_below) {
                (Some(a), Some(z)) => z < a || chord_line || (jumps && z <= JUMP_BELOW * a),
                (None, _) => true,
                _ => false,
            };
            let (si, dist) = if to_below { (b.below, d_below) } else { (b.above, d_above) };
            let (Some(si), Some(dist)) = (si, dist) else { continue };
            // 归下面系统的跳转文字底下还隔着它的 ⊕ / 𝄋，离谱表远：按两边的比例已经定了归属，不再限远近
            if !(jumps && to_below && d_above.is_some()) && dist > MARK_REACH.max(if chord_zone { CHORD_REACH } else { 0.0 }) {
                continue;
            }
            let dyn_row = |si: usize| if hands && !exact { b.above.unwrap_or(si) } else { si };
            // 和弦只归下面那行谱
            let chord_ok = chord_zone;
            let segs: Vec<Seg> = if exact { l.segs.clone() } else { l.segs.iter().flat_map(|s| split_mixed(s, chord_ok)).flat_map(|s| tidy(&s)).collect() };
            // 读花了的和弦行里整段认不出的，逐词取其中整个是和弦的
            let segs = if worn { segs.into_iter().flat_map(|s| if mark_of(&s, to_below, chord_ok, exact).is_empty() { split_words(&s).into_iter().filter(|w| chords::is_annotation_line(&w.text())).collect() } else { vec![s] }).collect() } else { segs };
            // 从一段里切出来的力度有旁边的文字作证，不必再看字形的高矮
            let whole = |s: &Seg| exact || l.segs.iter().any(|o| o.chars.len() == s.chars.len() && o.rect.x == s.rect.x);
            for s in &segs {
                if !whole(s) {
                    if let Some(d) = words::dynamic(s.text().trim()) {
                        rows[dyn_row(si)].marks.push(Mark { x: s.rect.cx(), rect: s.rect, dir: Dir::Dynamics(d.to_string()) });
                        continue;
                    }
                }
                if !exact {
                    if let Some(d) = single_dynamic(s, f.staves[si].space(), dist, to_below) {
                        rows[dyn_row(si)].marks.push(Mark { x: s.rect.cx(), rect: s.rect, dir: Dir::Dynamics(d.to_string()) });
                        continue;
                    }
                }
                let ms = mark_of(s, to_below, chord_ok, exact);
                // 节拍器前面的速度术语跟着节拍器归下面那行
                let tempo = !exact && ms.iter().any(|m| matches!(m.dir, Dir::Metronome { .. }));
                for mut m in ms {
                    // 力度后面接着的文字与力度是一处写的，从力度的左端起管（「mf div.」的 div. 已印到下一个音的上方）
                    if !whole(s) && matches!(m.dir, Dir::Words { .. }) {
                        if let Some(o) = l.segs.iter().filter(|o| o.rect.x <= s.rect.x && s.rect.x < o.rect.right() && words::dynamic(&split_mixed(o, false)[0].text()).is_some()).max_by(|a, b| a.rect.x.total_cmp(&b.rect.x)) {
                            m.x = o.rect.x;
                        }
                    }
                    let name = matches!(&m.dir, Dir::Words { text, .. } if words::part_name(text).is_some() || !exact && words::sing_direction(text));
                    let row = match m.dir {
                        Dir::Harmony(_) | Dir::Metronome { .. } => b.below.unwrap_or(si),
                        Dir::Words { .. } if tempo => b.below.unwrap_or(si),
                        // 声部名、排练号、演唱提示（「1st verse - SA unison」）总印在所管那行谱的上方：两个系统之间的一律归下面那个系统
                        Dir::Rehearsal(_) => b.below.filter(|_| apart).unwrap_or(si),
                        _ if name => b.below.filter(|_| apart).unwrap_or(si),
                        Dir::Dynamics(_) => dyn_row(si),
                        // 两行之间的文字（cresc.、rit.、a tempo、dolce）与力度一样管两只手；「l.h.」「r.h.」只管一只手，照远近
                        Dir::Words { ref text, jump: None, .. } if !one_hand(text) && hands => b.above.unwrap_or(si),
                        _ => si,
                    };
                    // 改归上面那行的，印在它的下方
                    if let Dir::Words { above, .. } = &mut m.dir {
                        *above &= Some(row) != b.above;
                    }
                    rows[row].marks.push(m);
                }
            }
        }
    }
    for r in rows.iter_mut() {
        r.lyrics.retain(|l| !l.row.syls.is_empty());
    }
    for (z, mut l) in over {
        l.number = 1 + rows[z].lyrics.iter().filter(|o| o.latin == l.latin).map(|o| o.number).max().unwrap_or(0);
        rows[z].lyrics.push(l);
    }
    // 整页读出的和弦记号不到三个的不要：没有和弦的谱面上，延长记号、弧头偶尔读成一个 C、D
    // （文字层的字是准的，不会凭空读出和弦：只写了一个的照记）
    if !exact && rows.iter().flat_map(|r| r.marks.iter()).filter(|m| matches!(m.dir, Dir::Harmony(_))).count() < MIN_CHORDS {
        for r in rows.iter_mut() {
            r.marks.retain(|m| !matches!(m.dir, Dir::Harmony(_)));
        }
    }
    if !exact {
        for sys in &f.systems {
            lone_letter(sys, &mut rows);
        }
    }
    fold_bilingual(f, &mut rows);
    if !exact {
        fix_thou(&mut rows);
    }
    if std::env::var("OMR_TEXT_DEBUG").is_ok() {
        for (i, r) in rows.iter().enumerate() {
            for m in r.marks.iter().filter(|m| matches!(m.dir, Dir::Dynamics(_))) {
                let (sp, r) = (f.staves[i].space(), m.rect);
                eprintln!("力度 行{i} {:?} x{:.0} y{:.0} 宽{:.2} 高{:.2}", m.dir, r.x, r.y, r.w / sp, r.h / sp);
            }
        }
    }
    rows
}

/// 整个系统只读出一个和弦、又只是光一个字母的（`C`、`D`、`A`）不要：是弧头、延长记号、声部字母读成的。
/// 有和弦的谱面一个系统里总要换几回。
fn lone_letter(sys: &crate::frame::systems::System, rows: &mut [RowText]) {
    let mut all = sys.staves.iter().flat_map(|&i| rows[i].marks.iter()).filter_map(|m| if let Dir::Harmony(h) = &m.dir { Some(h) } else { None });
    if let (Some(h), None) = (all.next(), all.next()) {
        if h.len() == 1 {
            for &i in &sys.staves {
                rows[i].marks.retain(|m| !matches!(m.dir, Dir::Harmony(_)));
            }
        }
    }
}

/// 中英对照的闭合谱：汉字词印在两行谱之间、英文词印在下面那行谱之下，唱的是同一条旋律——
/// 同系统里上一行谱有汉字词、下一行谱的词全是拉丁字母的，拉丁那几行接到上一行谱的词后面。
fn fold_bilingual(f: &Layout, rows: &mut [RowText]) {
    for sys in &f.systems {
        for w in sys.staves.windows(2) {
            let (u, l) = (w[0], w[1]);
            // 下面那行只是「Ooo」「Ah」这样的衬音，是它自己的唱词，不是上面那行的译文
            let vocalise = rows[l].lyrics.iter().flat_map(|x| &x.row.syls).all(|s| s.text.chars().filter(|c| c.is_alphabetic()).all(|c| "aeouhmn".contains(c.to_ascii_lowercase())));
            if !vocalise && rows[u].lyrics.iter().any(|x| !x.latin) && !rows[l].lyrics.is_empty() && rows[l].lyrics.iter().all(|x| x.latin) {
                let base = rows[u].lyrics.iter().filter(|x| x.latin).count() as u8;
                let moved: Vec<LyricLine> = std::mem::take(&mut rows[l].lyrics).into_iter().map(|mut x| { x.number += base; x }).collect();
                rows[u].lyrics.extend(moved);
            }
        }
    }
}

/// 歌词里误读成「称 / 稱」的「祢」改回来（[`chars::misread_thou`]）。整页孤零零一处的不动：
/// 称呼神的字一页里总要出现好几回，读对的「祢」与待改的合起来不到两处的，多半真是词表没收到的「称」。
fn fix_thou(rows: &mut [RowText]) {
    let chars_of = |l: &LyricLine| l.row.syls.iter().flat_map(|s| s.text.chars()).collect::<Vec<char>>();
    let seen: usize = rows.iter().flat_map(|r| r.lyrics.iter()).map(chars_of).map(|t| t.iter().filter(|&&c| c == '祢').count() + chars::misread_thou(&t).len()).sum();
    if seen < 2 {
        return;
    }
    for l in rows.iter_mut().flat_map(|r| r.lyrics.iter_mut()) {
        let mut all = chars_of(l);
        for i in chars::misread_thou(&all) {
            all[i] = '祢';
        }
        let mut it = all.into_iter();
        for s in l.row.syls.iter_mut() {
            s.text = it.by_ref().take(s.text.chars().count()).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 术语行与歌词行() {
        for t in ["rit. D", "unis. mf 一 1", "mfa little faster", "rit. poco a poco alfine", "slightly slower", "TB unis. mf", "gradually slowing"] {
            assert!(is_term_line(t), "{t}");
        }
        for t in ["to the end", "cross, face the cross. a tempo", "fount of", "Lord,", "a tempo He breaks the bread.", "(台)真 正 愛"] {
            assert!(!is_term_line(t), "{t}");
        }
        assert!(term_segment("a tempo") && term_segment("(unis.)"));
        assert!(!term_segment("sim-") && !term_segment("dim") && !term_segment("the cross."));
    }

    #[test]
    fn 收拾与修字() {
        let seg = |t: &str| Seg { chars: chars(t), rect: Rect::new(0.0, 0.0, t.chars().count() as f64 * 10.0, 10.0), boxed: false };
        let tidied = |t: &str| tidy(&seg(t)).iter().map(|s| s.text()).collect::<Vec<_>>();
        assert_eq!(tidied("atempo"), ["a tempo"]);
        assert_eq!(tidied("rit 0"), ["rit"]);
        assert_eq!(tidied("unis.44"), ["unis."]);
        assert_eq!(tidied("rit.----〇"), ["rit.----"]);
        assert_eq!(tidied("poco rit. a tempo"), ["poco rit.", "a tempo"]);
        assert_eq!(tidied("+Tpt.f"), ["+Tpt.", "f"]);
        assert_eq!(tidied("Tempo I"), ["Tempo I"]);
        assert_eq!(tidied("a cappella"), ["a cappella"]);
        assert_eq!(tidied("poco a pococresc."), ["poco a poco cresc."]);
        let mended = |t: &str, d: bool| mend(GeoLine { segs: vec![seg(t)], y0: 0.0, y1: 10.0 }, d).segs[0].text().split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(mended("ri t.", false), "rit.");
        assert_eq!(mended("Fi n e", false), "Fine");
        assert_eq!(mended("to me", false), "to me");
        assert_eq!(mended("G Asus⁴ A⁷ Asus⁴4", false), "G Asus4 A7 Asus4");
        assert_eq!(mended("grace¹ Word²", false), "grace¹ Word²");
        assert_eq!(mended("DV G I EmVL Am/l", true), "D G Em Am");
        assert_eq!(mended("G/B Dsus4", true), "G/B Dsus4");
    }

    fn chars(t: &str) -> Vec<Ch> {
        t.chars().enumerate().map(|(i, c)| Ch { ch: c, x0: i as f64 * 10.0, x1: i as f64 * 10.0 + 8.0 }).collect()
    }

    /// (取出的力度, 剩下的字)
    fn split(t: &str) -> (Vec<String>, String) {
        let mut cs = chars(t);
        let got = take_dynamics(&mut cs, 0.0, 10.0).into_iter().filter_map(|m| if let Dir::Dynamics(d) = m.dir { Some(d) } else { None }).collect();
        (got, cs.iter().map(|c| c.ch).collect::<String>().trim().to_string())
    }

    #[test]
    fn dynamics_out_of_lyrics() {
        assert_eq!(split("mp懷著"), (vec!["mp".into()], "懷著".into()));
        assert_eq!(split("好消息. f在大衛"), (vec!["f".into()], "好消息. 在大衛".into()));
        assert_eq!(split("f Glo-ri-a"), (vec!["f".into()], "Glo-ri-a".into()));
        // 和弦行、英文词不动
        assert_eq!(split("Bb F/A D"), (vec![], "Bb F/A D".into()));
        assert_eq!(split("if of p-"), (vec![], "if of p-".into()));
    }

    #[test]
    fn mixed_segments() {
        let cut = |t: &str, chord: bool| -> Vec<String> {
            let seg = Seg { chars: chars(t), rect: Rect::new(0.0, 0.0, t.chars().count() as f64 * 10.0, 10.0), boxed: false };
            split_mixed(&seg, chord).iter().map(|s| s.text()).collect()
        };
        assert_eq!(cut("mf div.", false), ["mf", "div."]);
        assert_eq!(cut("mfunis.", false), ["mf", "unis."]);
        assert_eq!(cut("mf-fa tempo", false), ["mf", "f", "a tempo"]);
        assert_eq!(cut("SA unis. mf", false), ["SA unis.", "mf"]);
        assert_eq!(cut("Gm7(b5)poco rit.", true), ["Gm7(b5)", "poco rit."]);
        assert_eq!(cut("rit.---mp", false), ["rit.", "mp"]);
        assert_eq!(cut("rit.---mp a tempo", false), ["rit.", "mp", "a tempo"]);
        assert_eq!(cut("mf 15.", false), ["mf"]);
        assert_eq!(cut("23mf", false), ["mf"]);
        assert_eq!(cut("p 15", false), ["p 15"]);
        assert_eq!(cut("36 f>", false), ["f"]);
        assert_eq!(cut("57 f With great rejoicing", false), ["f", "With great rejoicing"]);
        assert_eq!(cut("15 p", false), ["15 p"]);
        assert_eq!(cut("C dim", true), ["C dim"]);
        assert_eq!(cut("from the fall", false), ["from the fall"]);
        assert_eq!(cut("poco rit.", false), ["poco rit."]);
    }

    #[test]
    fn lone_syllables() {
        assert!(single_han("人.") && !single_han("。 夏-:") && !single_han("一") && !single_han("人子"));
        assert!(syllable_bit("Glo-") && !syllable_bit("r1-") && !syllable_bit("A"));
    }
}
