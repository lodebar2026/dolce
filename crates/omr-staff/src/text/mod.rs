//! 文本及符号：先按形状摘出自成一块的记号（[`signs`]），其余切成文字行（[`lines`]）→ 分类与归属（[`classify`]）；页眉另走文字检测（[`header`]）。
//! 这里只定「是什么、归哪一行谱、在哪个 x」；挂到哪个音在整曲拼接时按 x 定（[`crate::song`]）。
pub mod classify;
pub mod header;
pub mod lines;
pub mod octaves;
pub mod signs;

use crate::attrs::DigitReader;
use crate::notes::RowNotes;
use crate::page::PageFrame;
use classify::RowText;
use dolce_omr_core::source::raster::SourceImage;
use dolce_omr_core::text::header::Credit;

/// 一页的文字。
#[derive(Clone, Debug, Default)]
pub struct PageText {
    /// 各行谱的歌词与记号（与 `staves` 同序）。
    pub rows: Vec<RowText>,
    /// 页眉各条（字号是点）。
    pub credits: Vec<Credit>,
    /// 各条带切出的行（排查与核对用）。
    pub bands: Vec<lines::Band>,
    /// 八度线（[`octaves`]；标签与读成字的横线已从 `bands` 里拿掉）。
    pub octaves: Vec<octaves::Octave>,
    /// 落在字行里的假符头（由页识别从音符里摘掉）。
    pub false_heads: Vec<lines::FalseHead>,
    /// 各行谱左边印的声部名（与 `staves` 同序；分谱、总谱系统开头的「扬琴」「Violin」），没有为 None。
    pub labels: Vec<Option<String>>,
    /// 页边的字（PDF 文字层才有，[`crate::vector::text::margins`]）：首行谱上方远离谱面的书眉（续页的页码、乐器名），与页底的页脚。分谱合订记进各份的页眉。
    pub running: Vec<Credit>,
    pub footer: Vec<Credit>,
}

/// 落在某个系统左端以左、竖向在系统（上下各放半格）以内的字段（声部名的候选）：回那个系统。
fn label_zone<'a>(f: &'a crate::page::Layout, s: &lines::Seg) -> Option<&'a crate::frame::systems::System> {
    f.systems.iter().find(|sys| {
        let Some(left) = sys.staves.iter().map(|&i| f.staves[i].left).reduce(f64::min) else { return false };
        let top = sys.staves.iter().map(|&i| f.staves[i].ys[0] - 0.5 * f.staves[i].space()).fold(f64::MAX, f64::min);
        let bottom = sys.staves.iter().map(|&i| f.staves[i].ys[4] + 0.5 * f.staves[i].space()).fold(f64::MIN, f64::max);
        s.rect.right() <= left && s.rect.cy() >= top && s.rect.cy() <= bottom
    })
}

/// 去掉声部名那几段字（不再当歌词、记号分类）。
pub fn strip_labels(f: &crate::page::Layout, lines: Vec<lines::GeoLine>) -> Vec<lines::GeoLine> {
    lines
        .into_iter()
        .filter_map(|mut l| {
            l.segs.retain(|s| label_zone(f, s).is_none());
            (!l.segs.is_empty()).then_some(l)
        })
        .collect()
}

/// 各行谱左边的声部名：整个落在系统左端以左、竖向在系统（上下各放半格）以内的字段，归竖向落在其上下半格内的那行谱；
/// 夹在两行之间的（大谱表的名字印在两行中间）归离得近的那行。有汉字或两个以上拉丁字母才算。
pub fn staff_labels(f: &crate::page::Layout, lines: &[lines::GeoLine]) -> Vec<Option<String>> {
    let mut segs_of: Vec<Vec<&lines::Seg>> = vec![Vec::new(); f.staves.len()];
    for s in lines.iter().flat_map(|l| &l.segs) {
        let Some(sys) = label_zone(f, s) else { continue };
        let reach = |i: usize, y: f64| {
            let st = &f.staves[i];
            let h = 0.5 * st.space();
            if y < st.ys[0] - h {
                st.ys[0] - h - y
            } else if y > st.ys[4] + h {
                y - st.ys[4] - h
            } else {
                0.0
            }
        };
        if let Some(&i) = sys.staves.iter().min_by(|&&a, &&b| reach(a, s.rect.cy()).total_cmp(&reach(b, s.rect.cy()))) {
            segs_of[i].push(s);
        }
    }
    segs_of
        .into_iter()
        .map(|mut segs| {
            segs.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y).then(a.rect.x.total_cmp(&b.rect.x)));
            // 字距拉开排的「扬　琴」：一行里的空白只在两边都是拉丁字母时留一个；上下分行印的（一行谱上两件乐器「小锣 / 大锣」）行间隔一个空格
            let mut t = String::new();
            let mut prev: Option<&lines::Seg> = None;
            for s in segs {
                let new_line = prev.is_some_and(|p| s.rect.y >= p.rect.bottom() - 0.2 * p.rect.h);
                let x = s.text();
                for w in x.split_whitespace() {
                    let joint = t.chars().last().is_some_and(|c| c.is_ascii_alphanumeric()) && w.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
                    if !t.is_empty() && (joint || (new_line && w == x.split_whitespace().next().unwrap_or(""))) {
                        t.push(' ');
                    }
                    t.push_str(w);
                }
                prev = Some(s);
            }
            let t = t.trim();
            dolce_omr_core::text::header::keep_line(t).then(|| t.to_string())
        })
        .collect()
}

/// 拖腔的连字符：宽、高（相对线距），相邻两个的间隔与中位差不过这么多（比例），至少几个间隔是匀的。
const LEADER_W: (f64, f64) = (0.3, 1.0);
const LEADER_H: f64 = 0.3;
const LEADER_EVEN: f64 = 0.15;
const LEADER_MIN: usize = 4;

/// 花腔拖了一整行，行里只印着词中间的一个音节（「- - - - ri -」）：OCR 没有上下文，`i` 读成 `1`。
/// 有一串等距的连字符与它同高作证的，照拉丁音节读，补上后面的连字符——分类时才认得出它是词的一截（[`classify`] 的 `syllable_bit`）。
fn held_syllable(f: &PageFrame, l: &mut lines::GeoLine) {
    let [seg] = l.segs.as_mut_slice() else { return };
    let text = seg.text();
    let core = text.trim().trim_end_matches('-');
    if !(2..=4).contains(&core.len()) || !core.starts_with(|c: char| c.is_ascii_alphabetic()) || !core.chars().skip(1).all(|c| c.is_ascii_lowercase() || c == '1') {
        return;
    }
    let (y0, y1) = (l.y0, l.y1);
    let Some(st) = f.staves.iter().min_by(|a, b| (a.bottom(a.left) - y0).abs().total_cmp(&(b.bottom(b.left) - y0).abs())) else { return };
    let sp = st.space();
    let mut xs: Vec<f64> = f.blobs.iter().filter(|b| b.rect.w >= LEADER_W.0 * sp && b.rect.w <= LEADER_W.1 * sp && b.rect.h <= LEADER_H * sp && b.cy > y0 && b.cy < y1 && b.cx > st.left && b.cx < st.right).map(|b| b.cx).collect();
    xs.sort_by(f64::total_cmp);
    let gaps: Vec<f64> = xs.windows(2).map(|w| w[1] - w[0]).collect();
    let med = dolce_omr_core::geom::median(&gaps, 0.0);
    if gaps.iter().filter(|g| (*g - med).abs() <= LEADER_EVEN * med).count() < LEADER_MIN {
        return;
    }
    for c in seg.chars.iter_mut().skip(1).filter(|c| c.ch == '1') {
        c.ch = 'i';
    }
    if let Some(end) = seg.chars.last().filter(|c| c.ch != '-').map(|c| c.x1) {
        seg.chars.push(dolce_omr_core::text::Ch { ch: '-', x0: end, x1: end });
    }
}

/// 与 𝄋、⊕、排练号并排印着的文字（「2nd time to ⊕」「D.S. al 𝄋」「[F] Broadly」）是同一处的指示，归同一行谱：
/// 两个系统之间的字按远近归，常归到上面那个系统去。
fn follow_signs(f: &PageFrame, signs: &signs::Signs, rows: &mut [RowText]) {
    use dolce_omr_core::sheet::score::Dir;
    for (staff, s) in signs.marks.iter().filter(|(_, m)| !matches!(m.dir, Dir::Harmony(_) | Dir::Dynamics(_))) {
        let near = SIGN_NEAR * f.staves[*staff].space();
        for i in (0..rows.len()).filter(|i| i != staff) {
            let (go, stay) = std::mem::take(&mut rows[i].marks).into_iter().partition(|m| {
                let (r, q) = (&m.rect, &s.rect);
                matches!(m.dir, Dir::Words { .. }) && r.cy() > q.y && r.cy() < q.bottom() && r.x < q.right() + near && r.right() > q.x - near
            });
            rows[i].marks = stay;
            rows[*staff].marks.extend(<Vec<classify::Mark>>::into_iter(go).map(|mut m| {
                if let Dir::Words { above, .. } = &mut m.dir {
                    *above = true;
                }
                m
            }));
        }
    }
}

/// 延长记号 𝄐 的拱读成 C、D、A（拱里一点，或缺口朝下），成了和弦名：单独一个字母、与认出的拱是同一处的去掉。
/// 四行谱上下都印着的一页就有四五个，过得了「整页不到三个和弦不要」那一关（[`classify`]）。
fn drop_fermatas(f: &PageFrame, bands: &mut [lines::Band]) {
    let marks = crate::notes::artics::fermatas(f);
    if marks.is_empty() {
        return;
    }
    let same = |s: &lines::Seg| marks.iter().any(|(r, ..)| (s.rect.x..=s.rect.right()).contains(&r.cx()) && (s.rect.y..=s.rect.bottom()).contains(&r.cy()) && r.w >= 0.5 * s.rect.w);
    for l in bands.iter_mut().flat_map(|b| b.lines.iter_mut()) {
        l.segs.retain(|s| s.text().trim().chars().count() != 1 || !same(s));
    }
    for b in bands.iter_mut() {
        b.lines.retain(|l| !l.segs.is_empty());
    }
}

/// 文字离记号不过这么多格算并排。
const SIGN_NEAR: f64 = 2.5;

pub fn page_text(f: &PageFrame, src: &SourceImage, notes: &[RowNotes], ocr: Option<&dyn DigitReader>) -> PageText {
    let Some(ocr) = ocr else { return PageText { rows: (0..f.staves.len()).map(|_| RowText::default()).collect(), ..Default::default() } };
    let mut signs = signs::find(f, src, ocr);
    signs::dynamics(f, src, notes, ocr, &mut signs);
    signs::letters(f, src, notes, ocr, &mut signs);
    let (mut bands, false_heads) = lines::page_bands(f, src, notes, &signs.used, ocr);
    bands.iter_mut().filter(|b| b.above.is_some()).flat_map(|b| b.lines.iter_mut()).for_each(|l| held_syllable(f, l));
    let octaves = octaves::take(&f.staves, &f.ink, &mut bands);
    drop_fermatas(f, &mut bands);
    let mut rows = classify::classify(f, &bands, notes, false);
    follow_signs(f, &signs, &mut rows);
    for (staff, m) in signs.marks {
        rows[staff].marks.push(m);
    }
    let (credits, tempo) = header::page_credits(f, src, ocr);
    header::add_tempo(f, tempo, &mut rows);
    if std::env::var("OMR_TEXT_DEBUG").is_ok() {
        eprintln!("页眉 {:?}", credits.iter().map(|c| &c.text).collect::<Vec<_>>());
        for b in &bands {
            for l in &b.lines {
                eprintln!("文字带 上{:?} 下{:?} y{:.0}-{:.0} {:?}", b.above, b.below, l.y0, l.y1, l.segs.iter().map(|s| format!("{}@{:.0}", s.text(), s.rect.x)).collect::<Vec<_>>());
            }
        }
    }
    PageText { rows, credits, bands, octaves, false_heads, labels: Vec::new(), ..Default::default() }
}
