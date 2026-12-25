//! 整曲：各页的系统按次序接成声部与小节，谱号 / 调号 / 拍号跨行跨页沿用，交出结果模型与版面摘要。
//!
//! 次序：识别 id 预发（`ids`）→ 声部指派（`assign`：各行特征保序 DP）→ 逐系统接小节、谱号调号拍号沿用、混排互证（[`crate::mixed`]）、
//! 满拍裁决（[`crate::notes::meter`]）→ 文字、弧、松叶、房子按 x 挂到拍点（`attach`、`spans`）→ 弱起与跨行劈开的小节按拍数定 →
//! 花括号合大谱表（`grand`）→ 分谱合订切开（`partbook`）。约束（`Constraints`）由会话交进来，改了只重跑这里，不重认。
use crate::attrs::RowAttrs;
use crate::mixed::fuse;
use crate::frame::bars::BarStyle;
use crate::page::Page;
use dolce_omr_core::sheet::music::{Clef, Key};
use crate::notes::meter::{self, Bar, Stats};
use crate::notes::rests::Rest;
use crate::notes::{Chord, RowNotes, SAME_ONSET};
use dolce_omr_core::sheet::meter::{same_onset, timeline, SHARED};
use crate::text::classify::{Mark, RowText};
use crate::spans::arcs::{Arc, ChordRef};
use crate::spans::wedges::Wedge;
use dolce_omr_core::sheet::music::Pitch;
use dolce_omr_core::sheet::result::{codes, Doubt, Locus, Rid, RidKind, RidSeq, Src, SrcBox};
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::score::{self, measure_divisions, Attrs, Dir, HeadSrc, Placed, Ending, Event, Lyric, Measure, Part, Score, SpanKind, SpanMark};
use dolce_omr_core::text::lyrics::{align, Syllabic};
use serde::Serialize;

mod assemble;
mod assign;
mod attach;
mod constraints;
mod grand;
mod ids;
mod paper;
mod partbook;
mod review;
mod spans;
pub use constraints::{Added, Constraints, Context, Fact, NewNote, ADD_BASE};
pub use ids::{numbered_notes, numbered_syls};
use constraints::{apply_adds, apply_pins, apply_texts};
use assign::*;
use attach::*;
use grand::*;
use ids::*;
use spans::*;

/// 同系统各行的小节线按 x 归成一处的容差（相对线距）。
const BOUND_XTOL: f64 = 1.6;

/// 最后一条小节线之后还剩这么多格的谱线，算没印右线的半截小节。
const OPEN_TAIL: f64 = 3.0;

/// 行首区右缘到第一条小节线不过这么多格、中间又没有音的，这条线是系统的起始线（调号后才印的反复开始线）。
const LEAD_BAR_GAP: f64 = 4.0;

/// 版面摘要里一行谱（写出见 [`Song::layout_json`]，判分脚本离线读）。
#[derive(Clone)]
pub struct RowLayout {
    pub row: usize,
    pub part: usize,
    pub from: usize,
    pub to: usize,
    pub space: f64,
    /// 这一行的拍点数（和弦算一个）。
    pub seq_len: usize,
}

#[derive(Clone)]
pub struct SystemLayout {
    pub page: usize,
    pub top: f64,
    pub bars: usize,
    pub rows: Vec<RowLayout>,
    /// 这个系统各行谱的页内下标（自上而下；核对几何按它引用 [`PageGeom::staves`]）。
    pub staves: Vec<usize>,
}

/// 核对几何（编辑器对照视图、点谱行菜单用）：一页的各行谱，坐标是原图像素。
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageGeom {
    /// 1 起。
    pub pn: usize,
    pub staves: Vec<StaffGeom>,
    /// 认出的简谱带个数（有就是混排谱）。
    pub jianpu: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaffGeom {
    /// 五条线的 y（谱行横向中点处量）。
    pub line_ys: Vec<f64>,
    /// 各小节：右线 x、小节里各音的框。
    pub bars: Vec<BarGeom>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct BarGeom {
    pub right: f64,
    pub notes: Vec<NoteGeom>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct NoteGeom {
    #[serde(rename = "box")]
    pub bx: BoxLrtb,
}

/// 核对几何的坐标取到 0.01 像素：OCR 现推与读缓存的字框差在末几位，取整后同一份底本的核对 JSON 逐字相同。
pub fn px(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// 编辑器核对数据里的框形状（`left / right / top / bottom`，web `src/omr/review.ts`）。
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct BoxLrtb {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

impl From<Rect> for BoxLrtb {
    fn from(r: Rect) -> Self {
        BoxLrtb { left: px(r.x), right: px(r.right()), top: px(r.y), bottom: px(r.bottom()) }
    }
}

#[derive(Clone)]
pub struct Song {
    pub score: Score,
    pub systems: Vec<SystemLayout>,
    /// 各页的核对几何（与输入的页同序）。
    pub pages: Vec<PageGeom>,
    /// 各槽位（`RowLayout::part`）落到（第几声部, 第几谱表）：大谱表合并后两个槽位进同一个声部。
    pub slot_at: Vec<(usize, u8)>,
    /// 关联表：各系统各行配到了第几个槽位（编辑器关联表的初值；改了交回 [`Constraints::slots`]）。
    pub assignment: Vec<Vec<usize>>,
    /// 可疑清单（满拍裁决交来的；别的模块的随后并进来）。
    pub doubts: Vec<Doubt>,
    /// 满拍读数。
    pub meter: Stats,
    /// 混排谱简谱互证的读数。
    pub fused: fuse::Stats,
    /// 框架与音符取自矢量层（判分按矢量档分）。
    pub vector: bool,
    /// 干净位图（判分按干净档分）：不是矢量谱、[`CLEAN_PAGES`] 以上的页原图是图像掩膜。
    pub clean: bool,
}

/// 算干净位图要多少成的页是图像掩膜（封面、页眉贴彩图的那页不拖累整首）。
pub const CLEAN_PAGES: f64 = 0.8;

/// 一个系统的小节边界。
struct Bound {
    x: f64,
    style: BarStyle,
    /// 左边 / 右边有反复点（过半的行都有才算）。
    rep_end: bool,
    rep_start: bool,
}

fn bounds(page: &Page, rows: &[usize]) -> (Vec<Bound>, bool) {
    let f = &page.layout;
    let sp = f.unit.space;
    let mut all: Vec<(f64, BarStyle, bool, bool)> = rows
        .iter()
        .flat_map(|&i| f.bars[i].iter().filter(move |b| b.x > page.attrs[i].lead_end).map(|b| (b.x, b.style, b.repeat_left, b.repeat_right)))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Bound> = Vec::new();
    let mut i = 0;
    while i < all.len() {
        let mut j = i + 1;
        while j < all.len() && all[j].0 - all[j - 1].0 <= sp * BOUND_XTOL {
            j += 1;
        }
        let c = &all[i..j];
        if c.len() * 2 >= rows.len() {
            // 样式取各行里最多的那种非普通样式（过半的行是普通线才算普通）。单独一根粗线是两笔粘住没分开的读法，
            // 有别的行读出两笔就听它的，不与它争票；没有反复点作证的细粗、粗细要过半的行都是——紧跟在线后面的拍号数字也读得成一笔粗线
            let special: Vec<BarStyle> = c.iter().map(|e| e.1).filter(|s| *s != BarStyle::Regular).collect();
            let two: Vec<BarStyle> = special.iter().copied().filter(|s| *s != BarStyle::Heavy).collect();
            let kind = if two.is_empty() { &special } else { &two };
            let style = match special.len() * 2 {
                n if n < c.len() => BarStyle::Regular,
                n => match most(kind) {
                    BarStyle::LightHeavy | BarStyle::HeavyLight if n == c.len() && !c.iter().any(|e| e.2 || e.3) => BarStyle::Regular,
                    s => s,
                },
            };
            // 反复点要过半的行都有；线的粗细已经是反复的样子（结束细粗、开始粗细）时有一行看清了点就够：点常粘着弧、数字
            let dots = |n: usize, shape: BarStyle| n * 2 > c.len() || (n > 0 && style == shape);
            let rep_end = dots(c.iter().filter(|e| e.2).count(), BarStyle::LightHeavy);
            let rep_start = dots(c.iter().filter(|e| e.3).count(), BarStyle::HeavyLight);
            out.push(Bound { x: c[c.len() / 2].0, style, rep_end, rep_start });
        }
        i = j;
    }
    let right = rows.iter().map(|&i| f.staves[i].right).fold(f64::INFINITY, f64::min);
    let open = out.last().is_none_or(|b| right - b.x > sp * OPEN_TAIL);
    (out, open)
}

fn most(v: &[BarStyle]) -> BarStyle {
    let mut best = (0, v[0]);
    for s in v {
        let n = v.iter().filter(|t| *t == s).count();
        if n > best.0 {
            best = (n, *s);
        }
    }
    best.1
}

/// 本页实心头模板分的中位数（满拍裁决掂量「删这个头」时比的尺子）。
fn page_med(page: &Page) -> f64 {
    let v: Vec<f64> = page.notes.iter().flat_map(|r| r.chords.iter()).flat_map(|c| c.heads.iter()).filter(|h| h.kind == crate::notes::heads::HeadKind::Filled).map(|h| h.score).collect();
    dolce_omr_core::geom::median(&v, 0.0)
}

/// 房子的横线右端离谱表右端不过这么多（相对线距）、又没有收口的钩，算画到行尾（下一行接着）。
const VOLTA_TO_END: f64 = 2.5;

/// 页内杠组号（`Chord::beam`）换成整曲唯一的（高 16 位页号、低 16 位页内号；0 仍是不在杠上）。
fn beam_id(pn: usize, local: u32) -> u32 {
    if local == 0 {
        0
    } else {
        ((pn as u32 + 1) << 16) | (local & 0xffff)
    }
}

/// 弱起与跨行劈开的小节按拍数定（各声部的小节结构相同，按全部声部量）：
/// 行末线上印的 𝄋 / ⊕（记在本行末小节最后一个拍点后）是提示：下一系统第一小节开头也印了同一个的，只留下一系统那个
/// （八段锦钢片琴第 31 小节多小节休止后的「⊕」，第 33 小节行头又印一个，乐谱只有一处）。
fn drop_warning_signs(parts: &mut [Part]) {
    for p in parts.iter_mut() {
        for i in 0..p.measures.len().saturating_sub(1) {
            if !p.measures[i + 1].new_system {
                continue;
            }
            let next: Vec<Dir> = p.measures[i + 1].events.first().map(|e| e.pre.iter().map(|d| d.dir.clone()).filter(|d| matches!(d, Dir::Segno | Dir::Coda)).collect()).unwrap_or_default();
            if next.is_empty() {
                continue;
            }
            // 往回扫到本行最后一个有音的小节（多小节休止展成的几小节都只有休止，⊕ 记在其中第一小节上）
            let mut k = i;
            loop {
                for e in p.measures[k].events.iter_mut() {
                    e.post.retain(|d| !next.contains(&d.dir));
                }
                if k == 0 || p.measures[k].new_system || p.measures[k].events.iter().any(|e| !e.pitches.is_empty()) {
                    break;
                }
                k -= 1;
            }
        }
    }
}

/// 曲首小节不满拍、又是整拍的是弱起；系统首小节与上一系统末小节都不满、合起来正好一小节的是跨行劈开的后半截
/// （或上一小节各声部都不满、有一个声部两半合起来正好一小节）；
/// 按宽度估成劈开、两半其实各自满拍的撤掉。都记 `implicit`。
fn split_bars(parts: &mut [Part]) {
    let n = parts.iter().map(|p| p.measures.len()).max().unwrap_or(0);
    // 第 mi 小节的内容时值（各声部里最长的；全空为 0）与现行拍号的一小节
    let dur = |mi: usize| parts.iter().filter_map(|p| p.measures.get(mi)).flat_map(|m| m.events.iter()).map(|e| e.onset + e.divisions()).max().unwrap_or(0);
    let mut want = vec![0u32; n];
    let mut beat = vec![0u32; n];
    let mut now: Option<dolce_omr_core::sheet::music::Time> = None;
    for mi in 0..n {
        for p in parts.iter() {
            if let Some(m) = p.measures.get(mi) {
                if let Some(t) = std::iter::once(&m.attrs).chain(&m.mid).filter_map(|a| a.time).next_back() {
                    now = Some(t);
                }
            }
        }
        if let Some(t) = now {
            want[mi] = measure_divisions(t);
            beat[mi] = score::DIVISIONS * 4 / (t.beat_type as u32).max(1);
        }
    }
    let ds: Vec<u32> = (0..n).map(dur).collect();
    let firsts: Vec<bool> = (0..n).map(|mi| parts.iter().any(|p| p.measures.get(mi).is_some_and(|m| m.new_system))).collect();
    // 各声部各小节的内容时值
    let pds: Vec<Vec<u32>> = parts.iter().map(|p| p.measures.iter().map(|m| m.events.iter().map(|e| e.onset + e.divisions()).max().unwrap_or(0)).collect()).collect();
    let mut set = |mi: usize, v: bool| parts.iter_mut().filter_map(|p| p.measures.get_mut(mi)).for_each(|m| m.implicit = v);
    if n > 1 && want[0] > 0 && ds[0] > 0 && ds[0] < want[0] && ds[0].is_multiple_of(beat[0]) {
        set(0, true);
    }
    for mi in 1..n {
        let w = want[mi];
        if !firsts[mi] || w == 0 || ds[mi] == 0 || ds[mi - 1] == 0 {
            continue;
        }
        // 各声部分开量：上一小节各声部都不满、有一个声部两半合起来正好一小节的也算（别的声部有一半时值读错，新编 139 低音第 16 小节读成 4 拍）
        let prev_short = pds.iter().filter_map(|d| d.get(mi - 1)).all(|&d| d < w);
        let one_exact = pds.iter().any(|d| d.get(mi).is_some_and(|&a| a > 0 && a < w) && d.get(mi - 1).is_some_and(|&b| b + d[mi] == w));
        if (ds[mi] < w && ds[mi - 1] < w && ds[mi] + ds[mi - 1] == w) || (prev_short && one_exact) {
            set(mi, true);
        } else if ds[mi] == w && ds[mi - 1] == w {
            set(mi, false);
        }
    }
}

/// 把各页（按次序）拼成整曲。
pub fn assemble(pages: &[Page], title: Option<String>) -> Song {
    assemble_with(pages, title, &Constraints::default())
}

/// 带约束拼整曲（[`Constraints`]：关联表、钉住的事实、从某处起改的谱号调号拍号）。只重跑拼接，不重认。
pub fn assemble_with(pages: &[Page], title: Option<String>, c: &Constraints) -> Song {
    let plan = assemble::Plan::new(pages, c);
    let mut asm = assemble::Asm::new(&plan);
    for (pn, page) in pages.iter().enumerate() {
        (asm.ids.page, asm.ids.up) = (pn + 1, page.layout.up);
        for si in 0..page.layout.systems.len() {
            asm.system(&plan, pn, si);
        }
    }
    asm.finish(plan, title)
}

impl Song {
    /// 版面摘要里的 `notes`：各音（休止一条）的识别号、所在谱行、左右缘、和弦号，挂在它上面的松叶起端 `ws`、止端 `we` 的横坐标
    /// （`wa`：止端写在音后，收在小节末）。判分端据此看松叶端点落在两个音之间时是不是两可。坐标是原图像素。
    fn layout_notes(&self) -> Vec<String> {
        // (声部, 第几谱表) → 各系统的那一行：起止小节、全曲谱行号
        let mut rows: std::collections::HashMap<(usize, u8), Vec<(usize, usize, usize)>> = std::collections::HashMap::new();
        for r in self.systems.iter().flat_map(|s| &s.rows) {
            let (part, staff) = self.slot_at.get(r.part).copied().unwrap_or((r.part, 1));
            rows.entry((part, staff)).or_default().push((r.from, r.to, r.row));
        }
        let wedge = |v: &[score::Placed], start: bool| {
            v.iter().find(|d| matches!(d.dir, Dir::Wedge(w) if (w != score::Wedge::Stop) == start)).and_then(|d| d.src.at).map(|a| if start { a.rect.x } else { a.rect.right() })
        };
        let mut out = Vec::new();
        let mut chord = 0;
        for (pi, part) in self.score.parts.iter().enumerate() {
            for (mi, e) in part.measures.iter().enumerate().flat_map(|(mi, m)| m.events.iter().map(move |e| (mi, e))) {
                let Some(row) = rows.get(&(pi, e.staff.max(1))).and_then(|v| v.iter().find(|r| (r.0..=r.1).contains(&mi))).map(|r| r.2) else { continue };
                chord += 1;
                let written: Vec<Src> = if e.pitches.is_empty() { vec![e.src_of(None)] } else { e.pitches.iter().map(|p| e.src_of(Some(p))).collect() };
                for (k, (rid, at)) in written.iter().filter_map(|s| s.rid.zip(s.at)).enumerate() {
                    let id: String = rid.to_string().chars().filter(char::is_ascii_digit).collect();
                    let mut o = format!("{{\"id\":{id},\"row\":{row},\"l\":{:.1},\"r\":{:.1},\"chord\":{chord}", at.rect.x, at.rect.right());
                    if e.pitches.is_empty() {
                        o.push_str(",\"rest\":true");
                    }
                    if k > 0 {
                        o.push_str(",\"extra\":true");
                    } else {
                        if let Some(x) = wedge(&e.pre, true) {
                            o.push_str(&format!(",\"ws\":{x:.1}"));
                        }
                        let after = wedge(&e.post, false);
                        if let Some(x) = wedge(&e.pre, false).or(after) {
                            o.push_str(&format!(",\"we\":{x:.1}"));
                        }
                        if after.is_some() {
                            o.push_str(",\"wa\":true");
                        }
                    }
                    o.push('}');
                    out.push(o);
                }
            }
        }
        out
    }

    /// 版面摘要（判分脚本离线读的那份 JSON 文本）。
    pub fn layout_json(&self) -> String {
        let mut o = String::from("{\"version\":1,\"systems\":[");
        let mut sp = String::new();
        for (i, s) in self.systems.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!("{{\"page\":{},\"top\":{:.1},\"bars\":{},\"rows\":[", s.page, s.top, s.bars));
            for (k, r) in s.rows.iter().enumerate() {
                if k > 0 {
                    o.push(',');
                }
                let (part, staff) = self.slot_at.get(r.part).copied().unwrap_or((r.part, 1));
                o.push_str(&format!("{{\"row\":{},\"slot\":\"P{}.{staff}\",\"part\":{part},\"staff\":{staff},\"from\":{},\"to\":{},\"seqLen\":{}}}", r.row, part + 1, r.from, r.to, r.seq_len));
                if !sp.is_empty() {
                    sp.push(',');
                }
                sp.push_str(&format!("\"{}\":{:.2}", r.row, r.space));
            }
            o.push_str("]}");
        }
        let ds: Vec<String> = self
            .doubts
            .iter()
            .map(|d| {
                let r = &d.rect;
                let top = self.systems.get(d.at.system).map_or(0.0, |s| s.top);
                format!("{{\"page\":{},\"sysTop\":{:.0},\"row\":{},\"m\":{},\"kind\":\"{}\",\"box\":[{:.0},{:.0},{:.0},{:.0}],\"note\":{:?}}}", d.at.page, top, d.at.row, d.at.measure.map_or(0, |m| m + 1), d.code, r.x, r.y, r.right(), r.bottom(), d.note)
            })
            .collect();
        let m = &self.meter;
        o.push_str(&format!("],\"vector\":{},\"clean\":{},\"notes\":[{}],\"rowSp\":{{{sp}}},\"doubts\":[{}],\"meter\":{{\"checked\":{},\"fullBefore\":{},\"fullAfter\":{},\"fixed\":{}}}}}", self.vector, self.clean, self.layout_notes().join(","), ds.join(","), m.checked, m.full_before, m.full_after, m.fixed));
        o
    }
}
