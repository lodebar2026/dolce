//! 文本及符号（M4）：文字行（[`lines`]）→ 分类与归属（[`classify`]）；页眉另走文字检测（[`header`]）。
//! 这里只定「是什么、归哪一行谱、在哪个 x」；挂到哪个音在整曲拼接时按 x 定（[`crate::song`]）。
pub mod classify;
pub mod header;
pub mod lines;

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
    /// 落在字行里的假符头（M4 4.7：由页识别从音符里摘掉）。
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

pub fn page_text(f: &PageFrame, src: &SourceImage, notes: &[RowNotes], ocr: Option<&dyn DigitReader>) -> PageText {
    let Some(ocr) = ocr else { return PageText { rows: (0..f.staves.len()).map(|_| RowText::default()).collect(), ..Default::default() } };
    let (bands, false_heads) = lines::page_bands(f, src, notes, ocr);
    let mut rows = classify::classify(f, &bands, false);
    let (credits, tempo) = header::page_credits(f, src, ocr);
    // 页眉里的速度记号归首行谱（那行谱上方的带里已认出节拍器的不重复记）
    if let Some(si) = (0..f.staves.len()).min_by(|&a, &b| f.staves[a].ys[0].total_cmp(&f.staves[b].ys[0])) {
        if !rows[si].marks.iter().any(|m| matches!(m.dir, dolce_omr_core::sheet::score::Dir::Metronome { .. })) {
            rows[si].marks.extend(tempo.into_iter().take(1));
        }
    }
    if std::env::var("OMR_TEXT_DEBUG").is_ok() {
        eprintln!("页眉 {:?}", credits.iter().map(|c| &c.text).collect::<Vec<_>>());
        for b in &bands {
            for l in &b.lines {
                eprintln!("文字带 上{:?} 下{:?} y{:.0}-{:.0} {:?}", b.above, b.below, l.y0, l.y1, l.segs.iter().map(|s| format!("{}@{:.0}", s.text(), s.rect.x)).collect::<Vec<_>>());
            }
        }
    }
    PageText { rows, credits, bands, false_heads, labels: Vec::new(), ..Default::default() }
}
