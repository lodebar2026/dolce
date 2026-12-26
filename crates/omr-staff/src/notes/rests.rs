//! **休止候选**：从符号墨的墨块里认，不去线。休止符不挂干、不连别的符号，在墨层里各是孤立的一块。
//!
//! - 全 / 二分休止：实心的扁方块，贴着一条谱线——上沿贴线（吊着）的是全休止（整小节休止同形），下沿贴线（坐着）的是二分休止。
//! - 八分及更短：左上有实心的圆点、底下是一根向左下斜的细笔；圆点个数按块高分八分 / 十六分 / 三十二分。
//! - 四分：两格半到三格多高、一格上下宽的弯折笔画。没有孔（升降还原号都有孔）、没有长竖笔（符干、升降还原号的竖笔占块高的大半）。
use super::bridged;
use super::heads::{band, POS_MAX, POS_MIN, SEED_FILL, SEED_H, SEED_W};
use crate::frame::ink::LINE;
use crate::page::PageFrame;
use dolce_omr_core::geom::fill_rings;
use dolce_omr_core::image::Rect;
use dolce_omr_core::pixel::contour::for_each_hole;
use dolce_omr_core::sheet::prims::VSeg;
use dolce_omr_core::sheet::score::NoteType;
use dolce_omr_core::sheet::Staff;
use serde::{Deserialize, Serialize};

/// 块状休止的宽、高范围（相对线距；高里含贴着的那条线）与占包围盒的比例。
const BLOCK_W: (f64, f64) = (0.9, 2.4);
/// 比 [`BLOCK_W`] 下限窄、宽到这么多（相对线距）的块状休止待定，本页有同大的块状休止作证才收（[`page_rests`]）。
/// Guitar Pro 导出的全 / 二分休止只有九成格宽（Bravura 一格多），位图上量宽又有一像素上下的出入：
/// 3 倍渲的 GP 页同一字形量成 0.89 / 0.96 格，下限 0.9 时半数全休止漏、整小节补成隐形休止。
/// 直接把下限压到 0.75 或 0.85 都不行：扫描合唱谱里贴线的短符杠碎块也有 0.75~0.87 格宽、满墨，
/// 收进来成假全休止（当预备耶和华的路、紫袍荆冠等），光凭宽分不开，所以要本页作证。
const BLOCK_W_LOOSE: f64 = 0.75;
/// 待定块与作证块宽、高各差不过这么多（相对线距；约一像素的量化出入）。全休止与二分休止同形同大，两种互相作证。
const BLOCK_PEER: f64 = 0.1;
/// 待定块不贴线那一沿的两个角：各取块宽、块高这么多比例的角框，墨至少占这么多。
/// 休止是直角方块，角是满的；被谱线截成半边的实心符头（紫袍荆冠里收成假全休止）是半个椭圆，离线那侧两角空。
const CORNER: (f64, f64) = (0.25, 0.35);
const CORNER_FILL: f64 = 0.6;
const BLOCK_H: (f64, f64) = (0.35, 0.8);
/// 厚印的块状休止高到这么多（相对线距）：不贴线那一沿离下一条线近了，凑不够 [`BLOCK_OFF`]，按两沿哪个离线更近分
/// （至少差 [`BLOCK_LEAN`]，半格为 1），另要四角直、四周空（[`square_corners`]、[`alone`]）——短符杠碎块、半个符头也有这么高。
const BLOCK_THICK: f64 = 1.0;
const BLOCK_LEAN: f64 = 0.1;
const BLOCK_FILL: f64 = 0.8;
/// 块状休止贴线的那一沿离线心最远多少、另一沿离最近的线至少多少（半格为 1）。
const BLOCK_ON: f64 = 0.35;
const BLOCK_OFF: f64 = 0.5;
/// 弯折笔画（四分及更短）的宽范围（相对线距）。
const CURVY_W: (f64, f64) = (0.65, 1.5);
/// 带圆点的按块高分几个点（相对线距）：八分、十六分、三十二分。
const H_8TH: (f64, f64) = (1.4, 2.35);
const H_16TH: f64 = 3.5;
const H_32ND: f64 = 4.5;
/// 四分休止的高范围（相对线距）。顶上那段细笔贴着谱线时会被当成线、断在块外，下限留出这一截。
const H_QUARTER: (f64, f64) = (2.1, 3.5);
/// 最长的纵向墨段不过块高的这么多（有竖笔的不是休止：符干、降号的竖笔几乎与块等高；四分休止粗的那段到七成）。
const VRUN_MAX: f64 = 0.8;
/// 竖笔的最宽（相对线距）：横向墨段宽过这么多的那几行不算在竖笔里（见 `Mask::max_vrun`）。
const VRUN_THIN: f64 = 0.25;
/// 一段竖墨里细行至少占这么多才算竖笔（见 `Mask::max_vrun`）。
const VRUN_THIN_SHARE: f64 = 0.5;
/// 四分休止占包围盒的比例范围。
const QUARTER_FILL: (f64, f64) = (0.25, 0.65);
/// 四分休止中段的实心团上下各至少伸出去这么多（相对线距），上头那一笔每下一行至少往右这么多（见 [`waist`]）。
const WAIST_END: f64 = 0.4;
const WAIST_LEAN: f64 = 0.25;
/// 四分休止的轮廓每折一次左右至少走这么多（相对线距，见 [`zigzag`]）。
const ZIG: f64 = 0.2;
/// 带圆点的休止（八分及更短）最宽这么多（相对线距）：粗印的圆点大，整块比四分休止宽。
const FLAG_W: f64 = 1.7;
/// 与斜笔分家的圆点（[`split_flags`]）：边长的范围、斜笔那一截的左缘离圆点右缘多远（往左、往右）、
/// 顶与圆点顶的高差、斜笔从顶到底至少往左走多少（相对线距）。
const LONE_DOT: (f64, f64) = (0.4, 0.95);
const LONE_DX: (f64, f64) = (0.2, 0.7);
const LONE_DY: f64 = 0.6;
const LONE_LEAN: f64 = 0.15;
/// 八分休止的圆点：边长这么多（相对线距）的实心方框，落在块的上部左侧。
const DOT_SIDE: f64 = 0.4;
const DOT_FILL: f64 = 0.9;
/// 与本页已认出的休止比字形（[`same_shape`]）：线距差不过多少（比例）的行之间比、最多拿几个样子；
/// 墨差开多少（相对线距）之内算盖住、圆点对上之后再挪多少找最合的；粗比、细比各要盖住的比例。
const SAME_SP: f64 = 0.06;
const SAME_MAX: usize = 6;
const SAME_TOL: f64 = 0.06;
const SAME_SHIFT: f64 = 0.12;
const SAME_ROUGH: f64 = 0.55;
const SAME: f64 = 0.85;
/// 圆点里淡印的白心、描边印成的圈：两边都不过这么长的孔填上再找圆点（相对线距；升降还原号的孔有一格上下高，不受影响）。
const DOT_HOLE: f64 = 0.45;
/// 八分休止底下那段细笔：块高最底下这么多比例的各行，墨不宽过这么多（相对线距）。
const TAIL_PART: f64 = 0.3;
const TAIL_W: f64 = 0.45;
/// 细笔底端落在块宽的这一段里（比例）。
const TAIL_AT: (f64, f64) = (0.3, 0.85);
/// 休止尾巴粘着的全音符环：高的范围、侧壁宽的下限（相对线距，见 [`rest_on_ring`]）。
const RING_H: (f64, f64) = (0.7, 1.4);
const RING_W: f64 = 0.4;
/// 环的内腔宽范围（相对线距）。
const BORE_W: (f64, f64) = (0.3, 1.1);
/// 断开的斜笔往下接尾巴（[`tailed`]）：竖向隔缝不过这么多（相对线距；一条谱线连同断墨），
/// 尾巴右缘在上一截末行左端以左、右端以右各不过这么多（斜笔往左下走，所以左边放得宽）。
const TAIL_GAP: f64 = 0.4;
const TAIL_DX: (f64, f64) = (0.3, 0.15);
/// 锯齿边的块状休止四周多远之内要空（线距倍数），与多小的碎点不算（占块外框面积的比例）。
const ALONE: f64 = 0.5;
const ALONE_BIT: f64 = 0.15;
/// 打击乐谱号连同它前面的空占行首多宽（线距倍数）。
const PERC_CLEF: f64 = 2.5;
/// 圆点与斜笔之间隔着白的行至少这么多（相对线距）。
const GAP_ROWS: f64 = 0.1;
/// 矢量轮廓画成小图时一个线距多少像素（[`outline_rest`]）。
const OUTLINE_PX: f64 = 24.0;
/// 夹在两块墨之间、横向不长过这么多（相对线距）的存疑像素算把两块连着。
const SLIT: f64 = 0.15;
/// 块心离中线不过这么多（半格为 1）：块状的在谱表里；带圆点的与折线轮廓齐全、四周又空的四分（[`zigzag`]、[`alone`]，不查空会收进歌词的偏旁）形状特征强，
/// 另一声部的常挪到谱表外，放到符头的音级范围。
const CENTER_TOL: f64 = 4.0;

/// 一个休止候选。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rest {
    pub staff: usize,
    /// 包围盒中心（像素）。
    pub x: f64,
    pub y: f64,
    pub ntype: NoteType,
    /// 包围盒 `(x, y, w, h)`。
    pub rect: (f64, f64, f64, f64),
    /// 附点数（[`super::marks`]）。
    pub dots: u8,
    /// 延长记号（[`super::artics`]）。
    #[serde(default)]
    pub arts: Vec<dolce_omr_core::sheet::score::Art>,
    /// 多小节休止的小节数（[`multi_rests`]；普通休止为 0）。整曲拼接时展开成这么多个整小节休止。
    #[serde(default)]
    pub measures: u16,
    /// 识别 id（同 [`super::heads::Head::rid`]）。
    #[serde(default)]
    pub rid: Option<dolce_omr_core::sheet::result::Rid>,
    /// 用户钉住的（同 [`super::Chord::pinned`]）。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// 连音（满拍裁决收下的候选里有它，[`super::tuplets`]；同 [`super::Chord::tuplet`]）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuplet: Option<dolce_omr_core::sheet::score::Tuplet>,
}

/// 多小节休止：横条高（相对线距）、至少多宽、条心离中线不过多远；两端竖线的高与离条端多远；数字在条上方不出多远。
const MR_BAR_H: (f64, f64) = (0.3, 0.8);
const MR_BAR_W: f64 = 3.0;
const MR_MID: f64 = 0.4;
const MR_END_H: (f64, f64) = (1.2, 3.0);
const MR_END_NEAR: f64 = 0.3;
/// 多小节休止的小节数中心离横条中点不过这么多格（居中印）。
const MR_NUM_CENTER: f64 = 2.0;
const MR_NUM_UP: f64 = 4.0;

/// **多小节休止**（两种证据共用的判据）：谱表中线上一道粗横条（`bars`：实心横条的外框），两端各一笔竖线（`vsegs`），
/// 上方印小节数（`digits`：读出的数与外框，横向落在横条上方、离谱表顶不出 `MR_NUM_UP` 格）。没印数的不收。
pub fn multi_rests(staves: &[Staff], bars: &[Rect], vsegs: &[VSeg], digits: &[(u32, Rect)]) -> Vec<Rest> {
    let mut out = Vec::new();
    for b in bars {
        let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
        let Some((si, st)) = staves.iter().enumerate().find(|(_, s)| (s.ys[2] - cy).abs() <= MR_MID * s.space() && b.x >= s.left - s.space() && b.right() <= s.right + s.space()) else { continue };
        let sp = st.space();
        if b.w < MR_BAR_W * sp || b.h < MR_BAR_H.0 * sp || b.h > MR_BAR_H.1 * sp {
            continue;
        }
        let end = |x: f64| {
            vsegs.iter().any(|v| {
                let len = (v.y1 - v.y0) as f64;
                (v.cx() - x).abs() <= MR_END_NEAR * sp && len >= MR_END_H.0 * sp && len <= MR_END_H.1 * sp && ((v.y0 + v.y1) as f64 / 2.0 - cy).abs() <= 0.5 * sp
            })
        };
        if !end(b.x) || !end(b.right()) {
            continue;
        }
        let top = st.top(cx);
        // 小节数居中印在横条正上方：同一带里还有别的数（行首速度记号「♩=112」的数字也可能是音乐字体）时取最居中的
        let Some(&(n, _)) = digits
            .iter()
            .filter(|(_, r)| (r.x + r.w / 2.0 - cx).abs() <= MR_NUM_CENTER * sp && r.bottom() <= top + 0.5 * sp && top - r.bottom() <= MR_NUM_UP * sp)
            .min_by(|a, c| (a.1.x + a.1.w / 2.0 - cx).abs().total_cmp(&(c.1.x + c.1.w / 2.0 - cx).abs()))
        else {
            continue;
        };
        if n < 2 {
            continue;
        }
        out.push(Rest { staff: si, x: cx, y: cy, ntype: NoteType::Whole, rect: (b.x, b.y, b.w, b.h), dots: 0, arts: Vec::new(), measures: n.min(u16::MAX as u32) as u16, rid: None, pinned: false, tuplet: None });
    }
    out
}

/// 一个墨块的像素（包围盒内，行优先）。
struct Mask {
    w: usize,
    h: usize,
    d: Vec<bool>,
}

impl Mask {
    /// 标号在 `ids` 里的墨块在框 `r` 里的像素；同一行里夹在这些墨之间、不长过 `slit` 的存疑像素也算。
    fn of(f: &PageFrame, ids: &[i32], r: Rect, slit: usize) -> Mask {
        let (x0, y0, w, h) = (r.x as usize, r.y as usize, r.w as usize, r.h as usize);
        let pw = f.ink.w;
        let mut d: Vec<bool> = (0..w * h).map(|i| ids.contains(&f.labels[(y0 + i / w) * pw + x0 + i % w])).collect();
        for y in 0..h {
            let mut x = 1;
            while x < w {
                if f.ink.tri[(y0 + y) * pw + x0 + x] != LINE || !d[y * w + x - 1] {
                    x += 1;
                    continue;
                }
                let a = x;
                while x < w && f.ink.tri[(y0 + y) * pw + x0 + x] == LINE {
                    x += 1;
                }
                if x < w && x - a <= slit && d[y * w + x] {
                    d[y * w + a..y * w + x].fill(true);
                }
            }
        }
        // 同一列上下夹着的存疑像素也算：谱线横穿八分休止的圆点，去线后那几行整行是线，横着补不上，圆点被切成两半凑不满方框
        let horiz = d.clone();
        for x in 0..w {
            let mut y = 1;
            while y < h {
                if f.ink.tri[(y0 + y) * pw + x0 + x] != LINE || !horiz[(y - 1) * w + x] {
                    y += 1;
                    continue;
                }
                let a = y;
                while y < h && f.ink.tri[(y0 + y) * pw + x0 + x] == LINE {
                    y += 1;
                }
                if y < h && y - a <= slit && horiz[y * w + x] {
                    (a..y).for_each(|yy| d[yy * w + x] = true);
                }
            }
        }
        Mask { w, h, d }
    }

    /// 框 [x0, x1) × [y0, y1) 里的墨占比。
    fn fill(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> f64 {
        let n = (y0..y1).map(|y| (x0..x1).filter(|&x| self.d[y * self.w + x]).count()).sum::<usize>();
        n as f64 / ((x1 - x0) * (y1 - y0)).max(1) as f64
    }

    /// 削掉锯齿边：四边上墨不到一半的行、列一圈圈去掉，回剩下的部分与上沿去掉了几行。
    /// 传真式二值化的扫描件，横平竖直的边印成一像素一跳的锯齿，扁方块的填充率只剩六七成。
    fn trimmed(&self) -> Option<(Mask, usize)> {
        let (mut x0, mut y0, mut x1, mut y1) = (0, 0, self.w, self.h);
        loop {
            if x1 < x0 + 2 || y1 < y0 + 2 {
                return None;
            }
            let thin = |f: f64| f < 0.5;
            if thin(self.fill(x0, y0, x1, y0 + 1)) {
                y0 += 1;
            } else if thin(self.fill(x0, y1 - 1, x1, y1)) {
                y1 -= 1;
            } else if thin(self.fill(x0, y0, x0 + 1, y1)) {
                x0 += 1;
            } else if thin(self.fill(x1 - 1, y0, x1, y1)) {
                x1 -= 1;
            } else {
                let d = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| self.d[y * self.w + x]).collect();
                return Some((Mask { w: x1 - x0, h: y1 - y0, d }, y0));
            }
        }
    }

    /// 最长的纵向竖笔：一列里连着的墨算一段，段里多半行（[`VRUN_THIN_SHARE`]）这一点所在的横向墨段不宽过 `thin` 像素才算竖笔
    /// （竖笔是细的，穿过符头那几行变宽不打断它；粗印的四分休止斜着的粗笔在某一列上也能连成块高的八成以上，但那些行都宽，新编 064）。
    /// 逐行要求细、宽行就打断试过：挂着头的干被头截成几段，合唱谱净涨。
    fn max_vrun(&self, thin: usize) -> usize {
        let mut best = 0;
        for x in 0..self.w {
            let (mut run, mut narrow) = (0, 0);
            for y in 0..=self.h {
                if y < self.h && self.d[y * self.w + x] {
                    let row = &self.d[y * self.w..(y + 1) * self.w];
                    let l = (0..x).rev().take_while(|&i| row[i]).count();
                    let r = (x + 1..self.w).take_while(|&i| row[i]).count();
                    run += 1;
                    narrow += usize::from(l + r < thin);
                    continue;
                }
                if narrow as f64 >= VRUN_THIN_SHARE * run as f64 {
                    best = best.max(run);
                }
                (run, narrow) = (0, 0);
            }
        }
        best
    }

    /// 有没有孔（从包围盒外灌不到的底，面积不小于 `min_area`）。
    fn has_hole(&self, min_area: usize) -> bool {
        let data: Vec<u8> = self.d.iter().map(|&v| v as u8).collect();
        let mut any = false;
        for_each_hole(&data, self.w, self.h, 0, |o| any |= o.area >= min_area);
        any
    }

    /// 两边都不长过 `max` 像素的孔填上。
    fn plugged(&self, max: usize) -> Mask {
        let data: Vec<u8> = self.d.iter().map(|&v| v as u8).collect();
        let mut d = self.d.clone();
        for_each_hole(&data, self.w, self.h, max * max, |o| {
            if o.x1 - o.x0 < max && o.y1 - o.y0 < max {
                o.px.iter().for_each(|&i| d[i] = true);
            }
        });
        Mask { w: self.w, h: self.h, d }
    }

    /// 第 `y` 行的各段墨（左右端，含）。
    fn row_runs(&self, y: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut x = 0;
        while x < self.w {
            if !self.d[y * self.w + x] {
                x += 1;
                continue;
            }
            let a = x;
            while x < self.w && self.d[y * self.w + x] {
                x += 1;
            }
            out.push((a, x - 1));
        }
        out
    }

    /// 区域 [x0, x1) × [y0, y1) 里有没有一个 `bw` × `bh` 的框墨占比不低于 `fill`。
    #[allow(clippy::too_many_arguments)]
    fn has_solid(&self, x0: usize, y0: usize, x1: usize, y1: usize, bw: usize, bh: usize, fill: f64) -> bool {
        let (x1, y1) = (x1.min(self.w), y1.min(self.h));
        if x1 < x0 + bw || y1 < y0 + bh {
            return false;
        }
        (y0..=y1 - bh).any(|y| (x0..=x1 - bw).any(|x| self.fill(x, y, x + bw, y + bh) >= fill))
    }
}

/// 整页各行的休止候选（`x_from(行号)` 之右），各行按 x 排。
/// `row_k`：各行的符号比正文小多少（见 `notes` 的小号行）。
/// 偏窄的块状休止（[`BLOCK_W_LOOSE`]）要本页有照常认出、宽高都相近的块状休止作证才收。
pub fn page_rests(f: &PageFrame, x_from: impl Fn(usize) -> f64, row_k: &[f64]) -> Vec<Vec<Rest>> {
    let (mut rows, pending): (Vec<Vec<Rest>>, Vec<Vec<Rest>>) = (0..f.staves.len())
        .map(|si| {
            let (k, from) = (row_k[si], x_from(si));
            let (mut out, mut narrow) = rests(f, si, from, k);
            // 小号行里也有印成正文大小的休止（整小节休止常见）：照正文的尺子再找一遍，与已认出的不重叠的才收
            if k != 1.0 {
                let apart = |r: &Rest, own: &[Rest]| !own.iter().any(|o| r.rect.0 < o.rect.0 + o.rect.2 && o.rect.0 < r.rect.0 + r.rect.2 && r.rect.1 < o.rect.1 + o.rect.3 && o.rect.1 < r.rect.1 + r.rect.3);
                let (full, _) = rests(f, si, from, 1.0);
                let full: Vec<Rest> = full.into_iter().filter(|r| apart(r, &out)).collect();
                narrow.retain(|r| apart(r, &full));
                out.extend(full);
                out.sort_by(|a, b| a.x.total_cmp(&b.x));
            }
            (out, narrow)
        })
        .unzip();
    let same = same_shape(f, &x_from, row_k, &rows);
    for (row, more) in rows.iter_mut().zip(same) {
        if !more.is_empty() {
            row.extend(more);
            row.sort_by(|a, b| a.x.total_cmp(&b.x));
        }
    }
    let size = |r: &Rest| {
        let sp = f.staves[r.staff].space() * row_k[r.staff];
        (r.rect.2 / sp, r.rect.3 / sp)
    };
    let peers: Vec<(f64, f64)> = rows.iter().flatten().filter(|r| matches!(r.ntype, NoteType::Whole | NoteType::Half)).map(size).collect();
    for (row, extra) in rows.iter_mut().zip(pending) {
        let before = row.len();
        row.extend(extra.into_iter().filter(|r| {
            let (w, h) = size(r);
            peers.iter().any(|&(pw, ph)| (pw - w).abs() <= BLOCK_PEER && (ph - h).abs() <= BLOCK_PEER)
        }));
        if row.len() > before {
            row.sort_by(|a, b| a.x.total_cmp(&b.x));
        }
    }
    rows
}

/// 一行谱的休止候选（`x_from` 之右），按 x 排（`k`：这一行的符号比正文小多少，尺寸照它缩，音级照实际线距）；另返回偏窄待定的块状休止（见 [`page_rests`]）。
fn rests(f: &PageFrame, si: usize, x_from: f64, k: f64) -> (Vec<Rest>, Vec<Rest>) {
    let s = &f.staves[si];
    let sp = s.space() * k;
    let (lo, hi) = band(f, si);
    let (mut out, mut narrow) = (Vec::new(), Vec::new());
    // 一线谱（打击乐）的谱号是贴着行首的竖框或两道粗杠，没有别的判据认它：让开
    let x_from = if s.one_line { x_from.max(s.left + PERC_CLEF * sp) } else { x_from };
    let slit = ((sp * SLIT).round() as usize).max(2);
    // 从并起来的墨里单独认出的那些块（见下）
    let mut split: Vec<Rect> = Vec::new();
    for b in &f.blobs {
        if b.cx < x_from || b.cx > s.right || b.cy < lo || b.cy >= hi || b.rect.w > BLOCK_W.1 * sp || b.rect.h > H_32ND * sp {
            continue;
        }
        // 隔着细缝的另一块并进来一起判
        let mut ids = vec![b.id as i32];
        let mut r = b.rect;
        for pid in bridged(f, b, slit) {
            if let Some(o) = f.blobs.iter().find(|o| o.id as i32 == pid) {
                let (x1, y1) = ((r.x + r.w).max(o.rect.x + o.rect.w), (r.y + r.h).max(o.rect.y + o.rect.h));
                (r.x, r.y) = (r.x.min(o.rect.x), r.y.min(o.rect.y));
                (r.w, r.h) = (x1 - r.x, y1 - r.y);
                ids.push(pid);
            }
        }
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let pos = s.pos(cx, cy);
        let (bw, bh) = (r.w / sp, r.h / sp);
        if pos < POS_MIN as f64 || pos > POS_MAX as f64 || bw > BLOCK_W.1 || bh > H_32ND || bw < CURVY_W.0 || bh < BLOCK_H.0 {
            continue;
        }
        if let Some((t, u)) = rest_on_ring(f, b, sp) {
            split.push(u);
            out.push(Rest { staff: si, x: u.cx(), y: u.cy(), ntype: t, rect: (u.x, u.y, u.w, u.h), dots: 0, arts: Vec::new(), measures: 0, rid: None, pinned: false, tuplet: None });
            continue;
        }
        let m = Mask::of(f, &ids, r, slit);
        // 并起来不是带圆点的休止、单看这一块却是：斜笔的尾巴落在下声部全音符的环口上，隔着细缝把半个环并了进来，
        // 整块高得像四分休止。本来就是断成两截的十六分休止，并起来仍带圆点，不走这里
        if ids.len() > 1 && bh > BLOCK_H.1 && !flagged(&m, sp, tail_from(&m)) {
            let (br, own) = (b.rect, Mask::of(f, &ids[..1], b.rect, slit));
            let kind = curvy(&own, sp, br.w / sp, br.h / sp);
            if kind.is_some_and(|t| t != NoteType::Quarter) && br.w / sp >= CURVY_W.0 {
                split.push(br);
                out.push(Rest { staff: si, x: b.cx, y: b.cy, ntype: kind.unwrap(), rect: (br.x, br.y, br.w, br.h), dots: 0, arts: Vec::new(), measures: 0, rid: None, pinned: false, tuplet: None });
                continue;
            }
        }
        let ntype = if bh <= BLOCK_THICK {
            let exact = if bh <= BLOCK_H.1 { block(s, &m, r.y, bw, cx) } else { None };
            exact.or_else(|| ragged_block(s, &m, r.y, sp, cx).or_else(|| thick_block(s, &m, r.y, bw, cx)).filter(|_| alone(f, &ids, r, sp)))
        } else { curvy(&m, sp, bw, bh).or_else(|| line_closed(s, &m, r, sp))
        };
        // 斜笔断在谱线上、尾巴另成一块的：顺着接下去再认，只收带圆点的
        if ntype.is_none() && bh > DOT_SIDE {
            if let Some((t, u)) = tailed(f, &m, r, sp).filter(|(_, u)| (pos - 4.0).abs() <= CENTER_TOL || lone(f, *u, sp)) {
                out.push(Rest { staff: si, x: u.cx(), y: u.cy(), ntype: t, rect: (u.x, u.y, u.w, u.h), dots: 0, arts: Vec::new(), measures: 0, rid: None, pinned: false, tuplet: None });
                continue;
            }
        }
        // 谱表外带圈的是歌词里的字、手写的简谱数字（4、6），圈只在谱表里才当圆点里漏的白心
        if let Some(ntype) = ntype.filter(|t| (pos - 4.0).abs() <= CENTER_TOL || (matches!(t, NoteType::Eighth | NoteType::N16th | NoteType::N32nd) && !m.has_hole(hole_min(sp))) || (*t == NoteType::Quarter && zigzag(&m, sp) && alone(f, &ids, r, sp))) {
            let dst = if bh <= BLOCK_H.1 && bw < BLOCK_W.0 {
                if !square_corners(&m, ntype == NoteType::Whole) {
                    continue;
                }
                &mut narrow
            } else {
                &mut out
            };
            dst.push(Rest { staff: si, x: cx, y: cy, ntype, rect: (r.x, r.y, r.w, r.h), dots: 0, arts: Vec::new(), measures: 0, rid: None, pinned: false, tuplet: None });
        }
    }
    out.extend(split_flags(f, si, x_from, sp, &out));
    // 单独认出的那块，从半个环那头并过来又认成一个高的：去掉
    let holds = |o: &(f64, f64, f64, f64), i: &Rect| o.0 <= i.x && o.1 <= i.y && o.0 + o.2 >= i.right() && o.1 + o.3 >= i.bottom() && (o.2 > i.w || o.3 > i.h);
    out.retain(|r| !split.iter().any(|i| holds(&r.rect, i)));
    // 两块并成的，从两头各认出一次
    for v in [&mut out, &mut narrow] {
        v.sort_by(|a, b| a.x.total_cmp(&b.x));
        v.dedup_by(|a, b| a.rect == b.rect);
    }
    (out, narrow)
}

/// 上声部的八分（及更短）休止斜笔的尾巴粘在下声部全音符的环口上，两个连成一块：块底 [`RING_H`] 格里有一处只剩细细一笔
/// （尾巴，不宽过 [`TAIL_W`]），往下又粗成环的侧壁（[`RING_W`] 以上；环常被谱线断成左右两半，尾巴只粘着一半），往上单看是带圆点的休止。回休止的种类与它自己的外框。
/// 二分音符的干也是环上一根细笔，但干上没有圆点，认不成休止。
pub(super) fn rest_on_ring(f: &PageFrame, b: &crate::frame::ink::Blob, sp: f64) -> Option<(NoteType, Rect)> {
    let r = b.rect;
    if r.h < (H_8TH.0 + RING_H.0) * sp {
        return None;
    }
    let m = Mask::of(f, &[b.id as i32], r, ((sp * SLIT).round() as usize).max(2));
    let span = |y: usize| {
        let runs = m.row_runs(y);
        runs.first().zip(runs.last()).map(|(a, z)| (a.0, z.1))
    };
    let (from, to) = (m.h.saturating_sub((RING_H.1 * sp).round() as usize), m.h.saturating_sub((RING_H.0 * sp).round() as usize));
    let neck = (from..=to).rev().find(|&y| span(y).is_some_and(|(a, z)| (z - a + 1) as f64 <= TAIL_W * sp))?;
    if !(neck..m.h).filter_map(span).any(|(a, z)| (z - a + 1) as f64 >= RING_W * sp) {
        return None;
    }
    // 环的中间那一行：尾巴粘着的这一侧壁与对面的侧壁夹着内腔（对面那半环可能是另一块墨）。没有对壁的是行中谱号之类的弯笔
    let mid = r.y as i64 + (neck + m.h) as i64 / 2;
    let ink = |x: i64| x >= 0 && (x as usize) < f.ink.w && f.labels[mid as usize * f.ink.w + x as usize] != 0;
    let (wall, bore) = ((RING_W * 0.5 * sp).round() as i64, ((BORE_W.0 * sp).round() as i64, (BORE_W.1 * sp).round() as i64));
    let paired = [r.x as i64, r.right() as i64 - 1].into_iter().any(|from| {
        [-1i64, 1].into_iter().any(|d| {
            let run = |x: i64, on: bool| (0..).take_while(|k| ink(x + d * k) == on && *k <= f.ink.w as i64).count() as i64;
            let Some(a) = (0..(2.0 * sp) as i64).map(|k| from + d * k).find(|&x| ink(x)) else { return false };
            let near = run(a, true);
            let gap = run(a + d * near, false);
            near >= wall && (bore.0..=bore.1).contains(&gap) && run(a + d * (near + gap), true) >= wall
        })
    });
    if !paired {
        return None;
    }
    let (x0, x1) = (0..=neck).filter_map(span).fold((usize::MAX, 0), |(a, z), (l, h)| (a.min(l), z.max(h)));
    let u = Rect::new(r.x + x0 as f64, r.y, (x1 - x0 + 1) as f64, (neck + 1) as f64);
    let own = Mask::of(f, &[b.id as i32], u, 2);
    let t = curvy(&own, sp, u.w / sp, u.h / sp)?;
    (t != NoteType::Quarter).then_some((t, u))
}

/// 本页已认出的一个带圆点的休止的字形：外框里的墨（1）、空白（0）与谱线（2，看不出有没有墨）。
struct Shape {
    ntype: NoteType,
    w: i64,
    h: i64,
    d: Vec<u8>,
    /// `d` 往四周各让 `pad` 后、每点 `pad` 之内有没有墨（[`spread`]），行宽 `w + 2 * pad`。
    near: Vec<bool>,
    /// 圆点的左上角在框里的位置（[`corner`]），对位用。
    at: (i64, i64),
}

/// 一块墨左上角的圆点：最左一列与从那一列起 [`DOT_SIDE`] 宽的范围里最高的一行（右边斜笔的顶高低不定，不用它对位）。
fn corner(ink: impl Fn(i64, i64) -> bool, r: (i64, i64, i64, i64), sp: f64) -> Option<(i64, i64)> {
    let (x0, y0, x1, y1) = r;
    let left = (x0..x1).find(|&x| (y0..y1).any(|y| ink(x, y)))?;
    let to = (left + (DOT_SIDE * sp).round() as i64).min(x1);
    (y0..y1).find(|&y| (left..to).any(|x| ink(x, y))).map(|y| (left, y))
}

/// 框 `(x0, y0, w, h)` 里每一点上下左右 `tol` 之内有没有非零的点（方窗膨胀，先横后竖）。
fn spread(v: impl Fn(i64, i64) -> u8, (x0, y0, w, h): (i64, i64, i64, i64), tol: i64) -> Vec<bool> {
    let (w, h, t) = (w as usize, h as usize, tol as usize);
    let mut rows = vec![false; w * (h + 2 * t)];
    for y in 0..h + 2 * t {
        for x in 0..w + 2 * t {
            if v(x0 + x as i64 - tol, y0 + y as i64 - tol) != 0 {
                rows[y * w + x.saturating_sub(2 * t).min(w)..y * w + (x + 1).min(w)].fill(true);
            }
        }
    }
    (0..w * h).map(|i| (0..=2 * t).any(|j| rows[i + j * w])).collect()
}

/// 与本页已认出的带圆点的休止**同形**的补认：同一页印的是同一个字形，去线、断墨的样子各处不同，逐条量笔画的判据有的过有的不过。
/// 拿认出的几个作样子，圆点对圆点挪着比（谱线上的像素两边都不算），互相盖得住 [`SAME`]、下半截的斜笔也盖得住才收。
fn same_shape(f: &PageFrame, x_from: &impl Fn(usize) -> f64, row_k: &[f64], rows: &[Vec<Rest>]) -> Vec<Vec<Rest>> {
    let (w, h) = (f.ink.w as i64, f.ink.h as i64);
    let at = |x: i64, y: i64| -> u8 {
        if x < 0 || y < 0 || x >= w || y >= h {
            return 0;
        }
        let i = (y * w + x) as usize;
        if f.ink.tri[i] == LINE { 2 } else { u8::from(f.labels[i] != 0) }
    };
    let taken = |own: &[Rest], r: &Rect| own.iter().any(|o| r.x < o.rect.0 + o.rect.2 && o.rect.0 < r.right() && r.y < o.rect.1 + o.rect.3 && o.rect.1 < r.bottom());
    let mut out: Vec<Vec<Rest>> = vec![Vec::new(); rows.len()];
    for (si, row) in rows.iter().enumerate() {
        let s = &f.staves[si];
        let sp = s.space() * row_k[si];
        let tol = ((SAME_TOL * sp).round() as i64).max(1);
        // 样子取印得一样大、离得近的几行里的，近的在前；印在谱表里的才算数
        let mut from: Vec<(usize, &Rest)> = rows
            .iter()
            .enumerate()
            .filter(|(j, _)| (f.staves[*j].space() * row_k[*j] / sp - 1.0).abs() <= SAME_SP)
            .flat_map(|(j, v)| v.iter().map(move |r| (j.abs_diff(si), r)))
            .filter(|(_, r)| matches!(r.ntype, NoteType::Eighth | NoteType::N16th) && (f.staves[r.staff].pos(r.x, r.y) - 4.0).abs() <= CENTER_TOL)
            .collect();
        from.sort_by_key(|(d, _)| *d);
        let shapes: Vec<Shape> = from
            .iter()
            .take(SAME_MAX)
            .filter_map(|(_, r)| {
                let (x0, y0, sw, sh) = (r.rect.0 as i64, r.rect.1 as i64, r.rect.2 as i64, r.rect.3 as i64);
                let d: Vec<u8> = (0..sw * sh).map(|i| at(x0 + i % sw, y0 + i / sw)).collect();
                let c = corner(|x, y| d[(y * sw + x) as usize] == 1, (0, 0, sw, sh), sp)?;
                let near = spread(|x, y| if x < 0 || y < 0 || x >= sw || y >= sh { 0 } else { d[(y * sw + x) as usize] }, (-tol, -tol, sw + 2 * tol, sh + 2 * tol), tol);
                Some(Shape { ntype: r.ntype, w: sw, h: sh, d, near, at: c })
            })
            .collect();
        if shapes.is_empty() {
            continue;
        }
        let (lo, hi) = band(f, si);
        let shift = ((SAME_SHIFT * sp).round() as i64).max(1);
        // 挪着比的位置都在 (cx, cy) 一带，谱面那一侧「周围 tol 之内有没有墨」（碰着谱线的算有，看不出）按这一带一次算好
        let (mw, mh) = shapes.iter().fold((0, 0), |m, s| (m.0.max(s.w), m.1.max(s.h)));
        let score = |sh: &Shape, ox: i64, oy: i64, around: &dyn Fn(i64, i64) -> bool| -> f64 {
            let own = |x: i64, y: i64| if x < 0 || y < 0 || x >= sh.w || y >= sh.h { 0 } else { sh.d[(y * sh.w + x) as usize] };
            let share = |n: u32, hit: u32| if n == 0 { 0.0 } else { hit as f64 / n as f64 };
            // 样子的墨在谱面上有没有着落（整个、下半截）；谱面的墨在样子里有没有着落
            let (mut all, mut low, mut back) = ((0u32, 0u32), (0u32, 0u32), (0u32, 0u32));
            for y in -tol..sh.h + tol {
                for x in -tol..sh.w + tol {
                    let (a, p) = (own(x, y), at(ox + x, oy + y));
                    if a == 1 && p != 2 {
                        let hit = u32::from(around(ox + x, oy + y));
                        all = (all.0 + 1, all.1 + hit);
                        if y >= sh.h / 2 {
                            low = (low.0 + 1, low.1 + hit);
                        }
                    }
                    if p == 1 && a != 2 {
                        back = (back.0 + 1, back.1 + u32::from(sh.near[((y + tol) * (sh.w + 2 * tol) + x + tol) as usize]));
                    }
                }
            }
            share(all.0, all.1).min(share(back.0, back.1)).min(share(low.0, low.1))
        };
        for b in f.blobs.iter().filter(|b| b.cx >= x_from(si) && b.cx <= s.right && b.cy >= lo && b.cy < hi) {
            let r = b.rect;
            if r.w < DOT_SIDE * sp || r.h < DOT_SIDE * sp || r.w > FLAG_W * sp || r.h > H_8TH.1 * sp || taken(row, &r) || taken(&out[si], &r) {
                continue;
            }
            let id = b.id as i32;
            let Some(c) = corner(|x, y| f.labels[(y * w + x) as usize] == id, (r.x as i64, r.y as i64, r.right() as i64, r.bottom() as i64), sp) else { continue };
            // 样子的左上角落在圆点往左上不过一个样子的地方，右下再出一个样子
            let zone = (c.0 - mw - shift, c.1 - mh - shift, 2 * (mw + shift), 2 * (mh + shift));
            let page = spread(at, zone, tol);
            let around = |x: i64, y: i64| page[((y - zone.1) * zone.2 + x - zone.0) as usize];
            let best = shapes
                .iter()
                .filter(|sh| score(sh, c.0 - sh.at.0, c.1 - sh.at.1, &around) >= SAME_ROUGH)
                .flat_map(|sh| (-shift..=shift).flat_map(move |dy| (-shift..=shift).map(move |dx| (sh, c.0 - sh.at.0 + dx, c.1 - sh.at.1 + dy))))
                .map(|(sh, x, y)| (score(sh, x, y, &around), sh, x, y))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((v, sh, x, y)) = best else { continue };
            let u = Rect::new(x as f64, y as f64, sh.w as f64, sh.h as f64);
            let pos = s.pos(u.cx(), u.cy());
            if v < SAME || pos < POS_MIN as f64 || pos > POS_MAX as f64 || taken(row, &u) || taken(&out[si], &u) || !lone(f, u, sp) {
                continue;
            }
            out[si].push(Rest { staff: si, x: u.cx(), y: u.cy(), ntype: sh.ntype, rect: (u.x, u.y, u.w, u.h), dots: 0, arts: Vec::new(), measures: 0, rid: None, pinned: false, tuplet: None });
        }
    }
    out
}

/// 圆点与斜笔分了家的休止：两者在底下相连的那一横正好压着谱线，去线后圆点、斜笔各成一块，哪块都不够宽，
/// 同页同样的字形高低差一点就认得出、认不出。从一个实心的小圆块起，右边找顶差不多高、往下伸得更低的细笔并起来，
/// 不够长的再顺着往下接（[`tailed`]），合起来带圆点、斜笔确实往左下走的才收（残干是竖直的）。`own`：已经认出的，不重复收。
fn split_flags(f: &PageFrame, si: usize, x_from: f64, sp: f64, own: &[Rest]) -> Vec<Rest> {
    let s = &f.staves[si];
    let (lo, hi) = band(f, si);
    let taken = |r: &Rect| own.iter().any(|o| r.x < o.rect.0 + o.rect.2 && o.rect.0 < r.right() && r.y < o.rect.1 + o.rect.3 && o.rect.1 < r.bottom());
    let side = |v: f64| (LONE_DOT.0 * sp..=LONE_DOT.1 * sp).contains(&v);
    let slit = ((sp * SLIT).round() as usize).max(2);
    let mut out = Vec::new();
    for b in f.blobs.iter().filter(|b| b.cx >= x_from && b.cx <= s.right && b.cy >= lo && b.cy < hi && side(b.rect.w) && side(b.rect.h)) {
        let pos = s.pos(b.cx, b.cy);
        if pos < POS_MIN as f64 || pos > POS_MAX as f64 || taken(&b.rect) {
            continue;
        }
        let found = f.blobs.iter().filter(|o| o.id != b.id && !taken(&o.rect)).find_map(|o| {
            let dx = o.rect.x - b.rect.right();
            if o.rect.w > LONE_DOT.1 * sp || dx < -LONE_DX.0 * sp || dx > LONE_DX.1 * sp || (o.rect.y - b.rect.y).abs() > LONE_DY * sp || o.rect.right() <= b.rect.right() {
                return None;
            }
            let (y0, y1) = (b.rect.y.min(o.rect.y), b.rect.bottom().max(o.rect.bottom()));
            let x0 = b.rect.x.min(o.rect.x);
            let r = Rect::new(x0, y0, o.rect.right() - x0, y1 - y0);
            if r.w > FLAG_W * sp || r.w < CURVY_W.0 * sp {
                return None;
            }
            let m = Mask::of(f, &[b.id as i32, o.id as i32], r, slit);
            let whole = curvy(&m, sp, r.w / sp, r.h / sp).filter(|t| *t != NoteType::Quarter).map(|t| (t, r));
            let (t, u) = whole.or_else(|| tailed(f, &m, r, sp))?;
            // 谱表外常是歌词的偏旁、手写的简谱数字；谱表里磨断的谱线是一串挨着的残段
            if !lone(f, u, sp) {
                return None;
            }
            // 斜笔的顶在块的右缘、底在左边
            let foot = (0..f.ink.w).filter(|&x| x as f64 >= u.x && (x as f64) < u.right() && f.labels[(u.bottom() as usize - 1) * f.ink.w + x] != 0).max()? as f64;
            (u.right() - 1.0 - foot >= LONE_LEAN * sp).then_some((t, u))
        });
        if let Some((t, u)) = found {
            out.push(Rest { staff: si, x: u.cx(), y: u.cy(), ntype: t, rect: (u.x, u.y, u.w, u.h), dots: 0, arts: Vec::new(), measures: 0, rid: None, pinned: false, tuplet: None });
        }
    }
    out
}

/// 带圆点的休止断成上下几截：细斜笔穿过谱线那几行只有谱线粗细、被当成线，淡印的还再断一截，尾巴成了另外的小碎块。
/// 从块 `r`（像素 `m`）最底下一行的墨往下找窄碎块（不宽过 [`TAIL_W`]，竖向隔缝 [`TAIL_GAP`]、横向落在 [`TAIL_DX`] 之内），
/// 圆点漏墨拖出的腿比斜笔的断口还低时，碎块的顶在块底以上（不高过 [`TAIL_GAP`]），拿断口上面那几行里最靠右的墨去对；
/// 接的只是斜笔那一段墨，不拿整行的首尾：圆点的底与斜笔同在最底一行时，照首尾补满会在两者之间围出假孔。
/// 一截截接上，隔着的几行照两头的墨斜着补满，合起来是带圆点的休止才收。[`bridged`] 只看同一行里的缝，接不上这种。
fn tailed(f: &PageFrame, m: &Mask, r: Rect, sp: f64) -> Option<(NoteType, Rect)> {
    let top = r.y as i64;
    let mut px: Vec<(i64, i64)> = (0..m.w * m.h).filter(|&i| m.d[i]).map(|i| (r.x as i64 + (i % m.w) as i64, top + (i / m.w) as i64)).collect();
    let span = |px: &[(i64, i64)], y: i64| px.iter().filter(|p| p.1 == y).fold((i64::MAX, i64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let mut best = None;
    let mut bottom = r.bottom() as i64 - 1;
    let mut used: Vec<u32> = Vec::new();
    // 顶在第 `y` 行的碎块往上能接的墨段（行、左右端）：断口上面 reach 行里，最底下一行的最右一段，与右端最靠右的那一段
    // （圆点漏墨拖出的腿比斜笔的断口低时，最底下那行是腿，接的是斜笔）
    let reach = (TAIL_GAP * sp) as i64;
    let anchors = |px: &[(i64, i64)], y: i64| -> Vec<(i64, i64, i64)> {
        let runs: Vec<(i64, i64, i64)> = (y - reach - 1..y)
            .rev()
            .filter_map(|v| {
                let mut xs: Vec<i64> = px.iter().filter(|p| p.1 == v).map(|p| p.0).collect();
                xs.sort_unstable();
                let end = *xs.last()?;
                let start = xs.iter().rev().zip(0..).take_while(|(&x, k)| x == end - k).last().map_or(end, |(&x, _)| x);
                Some((v, start, end))
            })
            .collect();
        let far = runs.iter().rev().max_by_key(|r| r.2).copied();
        runs.first().copied().into_iter().chain(far).collect()
    };
    let hold = |px: &[(i64, i64)], o: &Rect| {
        let right = o.right() - 1.0;
        anchors(px, o.y as i64).into_iter().find(|a| right >= a.1 as f64 - TAIL_DX.0 * sp && right <= a.2 as f64 + TAIL_DX.1 * sp)
    };
    loop {
        let next = f
            .blobs
            .iter()
            .filter(|o| {
                let gap = o.rect.y - bottom as f64 - 1.0;
                if o.rect.w > TAIL_W * sp || gap.abs() > TAIL_GAP * sp || o.rect.bottom() - 1.0 <= bottom as f64 || used.contains(&(o.id as u32)) {
                    return false;
                }
                hold(&px, &o.rect).is_some()
            })
            .min_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
        let Some(o) = next else { return best };
        let (ox, oy, id) = (o.rect.x as i64, o.rect.y as i64, o.id as i32);
        let add: Vec<(i64, i64)> = (oy..o.rect.bottom() as i64)
            .flat_map(|y| (ox..o.rect.right() as i64).map(move |x| (x, y)))
            .filter(|&(x, y)| f.labels[y as usize * f.ink.w + x as usize] == id)
            .collect();
        used.push(o.id as u32);
        let Some((ya, xa, xb)) = hold(&px, &o.rect) else { return best };
        let (na, nb) = span(&add, oy);
        for y in ya + 1..oy {
            let t = (y - ya) as f64 / (oy - ya) as f64;
            let at = |a: i64, b: i64| (a as f64 + (b - a) as f64 * t).round() as i64;
            px.extend((at(xa, na)..=at(xb, nb)).map(|x| (x, y)));
        }
        px.extend(add);
        bottom = o.rect.bottom() as i64 - 1;
        let (x0, x1) = px.iter().fold((i64::MAX, i64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
        let u = Rect::new(x0 as f64, r.y, (x1 - x0 + 1) as f64, (bottom - top + 1) as f64);
        if u.h > H_32ND * sp || u.w > CURVY_W.1 * sp {
            return best;
        }
        let mut own = Mask { w: u.w as usize, h: u.h as usize, d: vec![false; (u.w * u.h) as usize] };
        px.iter().for_each(|p| own.d[(p.1 - top) as usize * own.w + (p.0 - x0) as usize] = true);
        if let Some(t) = curvy(&own, sp, u.w / sp, u.h / sp).filter(|t| *t != NoteType::Quarter) {
            best = Some((t, u));
        }
    }
}

/// 全 / 二分休止：实心扁方块，一沿贴线、另一沿在间里。
fn block(s: &dolce_omr_core::sheet::Staff, m: &Mask, y: f64, bw: f64, cx: f64) -> Option<NoteType> {
    if bw < BLOCK_W_LOOSE || m.fill(0, 0, m.w, m.h) < BLOCK_FILL {
        return None;
    }
    // 两沿各离最近的谱线多远（只看谱表里的五条线）
    let off = |yy: f64| {
        let p = s.pos(cx, yy);
        let near = ((p / 2.0).round() * 2.0).clamp(0.0, 8.0);
        (p - near).abs()
    };
    let (top, bottom) = (off(y), off(y + m.h as f64));
    if top <= BLOCK_ON && bottom >= BLOCK_OFF {
        Some(NoteType::Whole)
    } else if bottom <= BLOCK_ON && top >= BLOCK_OFF {
        Some(NoteType::Half)
    } else {
        None
    }
}

/// 厚印的块状休止（见 [`BLOCK_THICK`]）：满墨、四角直。两沿各看离**往外**最近的谱线还差多少：粗谱线与块连成一团时，
/// 块框把那条线也框了进去，沿已经越过线心，算贴着（越过的不多过半条线粗加 [`BLOCK_ON`]）；贴线的一沿之外，另一沿离线远就行。
fn thick_block(s: &Staff, m: &Mask, y: f64, bw: f64, cx: f64) -> Option<NoteType> {
    if bw < BLOCK_W.0 || m.fill(0, 0, m.w, m.h) < BLOCK_FILL || !square_corners(m, true) || !square_corners(m, false) {
        return None;
    }
    // `out`：往外的方向（上沿 -1、下沿 1）
    let gap = |yy: f64, out: f64| {
        let p = s.pos(cx, yy);
        let k = (p / 2.0).round().clamp(0.0, 4.0);
        let short = (k * 2.0 - p) * out;
        let over = s.thick[k as usize] / s.space() + BLOCK_ON;
        if (-over..=0.0).contains(&short) { 0.0 } else { short.abs() }
    };
    let (top, bottom) = (gap(y, -1.0), gap(y + m.h as f64, 1.0));
    if top.min(bottom) > BLOCK_ON || (top - bottom).abs() < BLOCK_LEAN {
        return None;
    }
    Some(if top < bottom { NoteType::Whole } else { NoteType::Half })
}

/// 边沿印成锯齿的块状休止（[`Mask::trimmed`]）：削掉锯齿后仍有休止那么大、满墨、贴线，两角是直的。
/// 削边会把半个符头也削成满的，所以四角都查。
fn ragged_block(s: &dolce_omr_core::sheet::Staff, m: &Mask, y: f64, sp: f64, cx: f64) -> Option<NoteType> {
    if m.fill(0, 0, m.w, m.h) >= BLOCK_FILL {
        return None;
    }
    let (core, cut) = m.trimmed()?;
    if (core.w as f64) < BLOCK_W.0 * sp || (core.h as f64) < BLOCK_H.0 * sp || !square_corners(&core, true) || !square_corners(&core, false) {
        return None;
    }
    block(s, &core, y + cut as f64, core.w as f64 / sp, cx)
}

/// 块的四周（[`ALONE`] 之内）除了谱线与细碎墨点是空的。粗印的谱线断成的残段、被谱线切下来的弧顶，削边后也是贴线的扁方块，
/// 但残段旁边总还跟着别的残段、弧顶两侧紧接着弧的余段。只用来查 [`ragged_block`]：满墨方正的块不靠这个。
fn alone(f: &PageFrame, ids: &[i32], r: Rect, sp: f64) -> bool {
    let d = ALONE * sp;
    let area = r.w * r.h;
    !f.blobs.iter().any(|o| {
        !ids.contains(&(o.id as i32))
            && o.rect.x < r.right() + d
            && o.rect.right() > r.x - d
            && o.rect.y < r.bottom() + d
            && o.rect.bottom() > r.y - d
            && o.rect.w * o.rect.h >= ALONE_BIT * area
    })
}

/// 框 `r` 四周（[`ALONE`] 之内）没有别的墨块伸进来，框里的墨都算自己的（几块并成的休止用；同 [`alone`]）。
fn lone(f: &PageFrame, r: Rect, sp: f64) -> bool {
    let inside: Vec<i32> = f.blobs.iter().filter(|o| o.cx >= r.x && o.cx <= r.right() && o.cy >= r.y && o.cy <= r.bottom()).map(|o| o.id as i32).collect();
    alone(f, &inside, r, sp)
}

/// 块不贴线那一沿（全休止吊着、是下沿；二分休止坐着、是上沿）的两个角都满墨（见 [`CORNER`]）。
fn square_corners(m: &Mask, hanging: bool) -> bool {
    let (cw, ch) = (((m.w as f64 * CORNER.0).round() as usize).max(1), ((m.h as f64 * CORNER.1).round() as usize).max(1));
    let (y0, y1) = if hanging { (m.h - ch, m.h) } else { (0, ch) };
    m.fill(0, y0, cw, y1) >= CORNER_FILL && m.fill(m.w - cw, y0, m.w, y1) >= CORNER_FILL
}

/// 实心团是不是四分休止中段那一笔：最上面那个团上下都还伸出去至少 [`WAIST_END`]（底下的钩粗的也够得上这个框，不另查），
/// 上头伸出去的是一笔往右下斜的细画（顶端在左、接团处在右）。
/// 断了干的音符实心团（符头）在块的一端，伸出去的残干是竖直的，两条都不合。
fn waist(m: &Mask, sp: f64, hw: usize, hh: usize) -> bool {
    let solid = |y: &usize| m.has_solid(0, *y, m.w, *y + hh, hw, hh, SEED_FILL);
    let Some(top) = (0..=m.h - hh).find(solid) else { return false };
    let end = WAIST_END * sp;
    if (top as f64) < end || ((m.h - top - hh) as f64) < end {
        return false;
    }
    let mid = |y: usize| {
        let on: Vec<usize> = (0..m.w).filter(|&x| m.d[y * m.w + x]).collect();
        (on.first().copied().unwrap_or(0) + on.last().copied().unwrap_or(0)) as f64 / 2.0
    };
    mid(top / 2) - mid(0) >= WAIST_LEAN * top as f64 / 2.0
}

/// 轮廓是不是四分休止那样来回折的一笔：顶上往右下斜（左右两沿都往右走），折回左边，再往右，各至少 [`ZIG`]；
/// 顶上左沿只要走一半（粗印的顶端本来就宽，左沿往右走得少；符头朝上那半的左沿是往左走的）。
/// 断了干的音符不合：残干是竖直的；符头朝上那半的左沿往左走。
fn zigzag(m: &Mask, sp: f64) -> bool {
    let edge: Vec<(f64, f64)> = (0..m.h)
        .filter_map(|y| {
            let row = &m.d[y * m.w..(y + 1) * m.w];
            Some((row.iter().position(|&v| v)? as f64, row.iter().rposition(|&v| v)? as f64))
        })
        .collect();
    let t = ZIG * sp;
    // 第一折在上半
    let Some(a) = (0..edge.len() / 2).rev().max_by(|&i, &j| edge[i].1.total_cmp(&edge[j].1)) else { return false };
    if edge[a].1 - edge[0].1 < t || edge[..=a].iter().map(|e| e.0).fold(0.0, f64::max) - edge[0].0 < t / 2.0 {
        return false;
    }
    // 折回去再往右：右沿降下至少 t 之后又升起至少 t
    let mut low = edge[a].1;
    edge[a..].iter().any(|e| {
        low = low.min(e.1);
        low <= edge[a].1 - t && e.1 >= low + t
    })
}

/// 孔至少这么多像素才算孔。
fn hole_min(sp: f64) -> usize {
    ((sp * sp * 0.03) as usize).max(3)
}

/// 四分及更短的休止：弯折笔画，没有孔、没有长竖笔。
fn curvy(m: &Mask, sp: f64, bw: f64, bh: f64) -> Option<NoteType> {
    if bw > FLAG_W || bh < H_8TH.0 {
        return None;
    }
    let hole = hole_min(sp);
    if long_stroke(m, sp) {
        return None;
    }
    let solid = m.plugged((DOT_HOLE * sp).round() as usize);
    if !solid.has_hole(hole) && flagged(&solid, sp, tail_from(m)) {
        return Some(flag_type(bh));
    }
    if bw > CURVY_W.1 || m.has_hole(hole) {
        return None;
    }
    // 里面有符头那么大的实心团的是断了干的音符（两个头靠残干连着）。带圆点的不查：圆点坐在粗谱线上时连钩带线能凑满这个框；
    // 粗体字形的四分休止也够得上这个框：中段那一笔按 [`waist`] 分，底下的钩按 [`zigzag`] 分
    let (hw, hh) = (((SEED_W * sp).round() as usize).max(3), ((SEED_H * sp).round() as usize).max(3));
    if m.has_solid(0, 0, m.w, m.h, hw, hh, SEED_FILL) && !waist(m, sp, hw, hh) && !zigzag(m, sp) {
        return None;
    }
    let fill = m.fill(0, 0, m.w, m.h);
    (bh >= H_QUARTER.0 && bh < H_QUARTER.1 && fill >= QUARTER_FILL.0 && fill <= QUARTER_FILL.1).then_some(NoteType::Quarter)
}

/// 有一道长竖笔（符干、小节线）。
fn long_stroke(m: &Mask, sp: f64) -> bool {
    m.max_vrun(((VRUN_THIN * sp).round() as usize).max(2)) as f64 > VRUN_MAX * m.h as f64
}

/// 带圆点的休止按高矮分时值。
fn flag_type(bh: f64) -> NoteType {
    if bh < H_8TH.1 {
        NoteType::Eighth
    } else if bh < H_16TH {
        NoteType::N16th
    } else {
        NoteType::N32nd
    }
}

/// 一圈轮廓（矢量路的一个字形块，工作坐标）是不是弯折的休止：按 [`OUTLINE_PX`] 画成小图，走与位图同一套笔画判据（[`curvy`]）。
/// 轮廓干净，比位图多要、多读两样：四分要折线轮廓齐全（[`zigzag`]，同大小的字也能凑够宽高与填充率）；
/// 带圆点的数圆点（[`dots`]），不按块高——有的字体十六分休止只有两格出头高，与别家的八分一般高；这样矮的块，
/// 最底下 [`TAIL_PART`] 里还带着末一个圆点的下沿，斜笔的底端从末一个圆点以下看起。
pub(crate) fn outline_rest(rings: &[Vec<(f64, f64)>], r: &Rect, sp: f64) -> Option<NoteType> {
    let (bw, bh) = (r.w / sp, r.h / sp);
    if !(CURVY_W.0..=FLAG_W).contains(&bw) || !(H_8TH.0..=H_32ND).contains(&bh) {
        return None;
    }
    let k = OUTLINE_PX / sp;
    // 四舍五入，不进位：进位多出的末行取样点落在轮廓外，是空行，斜笔的底就认不着
    let (w, h) = ((r.w * k).round() as usize, (r.h * k).round() as usize);
    let local: Vec<Vec<(f64, f64)>> = rings.iter().map(|g| g.iter().map(|&(x, y)| ((x - r.x) * k, (y - r.y) * k)).collect()).collect();
    let mut m = Mask { w, h, d: vec![false; w * h] };
    fill_rings(&local, w, h, &mut |x, y| m.d[y * w + x] = true);
    let (n, below) = dots(&m, OUTLINE_PX);
    if n > 0 && !m.has_hole(hole_min(OUTLINE_PX)) && !long_stroke(&m, OUTLINE_PX) && flagged(&m, OUTLINE_PX, tail_from(&m).max(below)) {
        return match n {
            1 => Some(NoteType::Eighth),
            2 => Some(NoteType::N16th),
            3 => Some(NoteType::N32nd),
            _ => None,
        };
    }
    (curvy(&m, OUTLINE_PX, bw, bh) == Some(NoteType::Quarter) && zigzag(&m, OUTLINE_PX)).then_some(NoteType::Quarter)
}

/// 带圆点的休止有几个圆点、末一个圆点以下从哪一行起：每个圆点与斜笔之间隔着白、往下又由一道横钩连到斜笔上，
/// 所以从上往下看，断成几段墨的行有几截（不短于 [`GAP_ROWS`]、左段宽到过圆点的 [`DOT_SIDE`]）就有几个圆点。
/// 钩的下沿往下凸，连到斜笔之后左边还会露出短短一截，一并算在圆点里。钩粗的字体，钩与斜笔并排走一段，
/// 那几行是三段墨，仍是同一个圆点；只剩斜笔一段才算过完。
fn dots(m: &Mask, sp: f64) -> (usize, usize) {
    let (mut n, mut rows, mut wide, mut below) = (0, 0usize, 0usize, 0);
    for y in 0..=m.h {
        let runs = if y < m.h { m.row_runs(y) } else { Vec::new() };
        if runs.len() >= 2 {
            rows += 1;
            wide = wide.max(runs[0].1 - runs[0].0 + 1);
            below = y + 1;
            continue;
        }
        n += usize::from(rows as f64 >= GAP_ROWS * sp && wide as f64 >= DOT_SIDE * sp);
        (rows, wide) = (0, 0);
    }
    (n, below)
}

/// 圆点漏墨拖出一条腿、与斜笔都碰到同一条谱线，去线剩下的一截横在两者之间，围成一个假孔：把谱线那几行抹掉就没有孔的，
/// 照带圆点的休止认。只放宽带圆点的一种——空心头抹掉谱线也开口，但上部左侧没有实心圆点。
fn line_closed(s: &Staff, m: &Mask, r: Rect, sp: f64) -> Option<NoteType> {
    let (bw, bh) = (r.w / sp, r.h / sp);
    let hole = hole_min(sp);
    if bw > CURVY_W.1 || bh < H_8TH.0 || !m.has_hole(hole) {
        return None;
    }
    let mut open = Mask { w: m.w, h: m.h, d: m.d.clone() };
    for k in 0..5 {
        let (y, half) = (s.line_y(k, r.cx()) - r.y, s.thick[k] / 2.0 + 1.0);
        for row in ((y - half).round().max(0.0) as usize)..((y + half).round().max(0.0) as usize + 1).min(m.h) {
            open.d[row * m.w..(row + 1) * m.w].fill(false);
        }
    }
    (!open.has_hole(hole) && flagged(m, sp, tail_from(m))).then(|| flag_type(bh))
}

/// 斜笔底端那一段从哪一行起（[`TAIL_PART`]）。
fn tail_from(m: &Mask) -> usize {
    m.h.saturating_sub(((TAIL_PART * m.h as f64) as usize).max(2))
}

/// 八分及更短休止的样子：上部左侧有实心圆点；圆点那几行右边隔着一道白另有一笔（钩的末端接斜笔顶）；
/// 最底下一段（`from` 行起）是单根细笔，落在块宽的中段（斜笔向左下，圆点在它左边）。
fn flagged(m: &Mask, sp: f64, from: usize) -> bool {
    let side = ((DOT_SIDE * sp).round() as usize).max(2);
    if m.w < side + 2 || m.h < side * 2 {
        return false;
    }
    // 圆点：落在块顶往下一格之内、左侧
    let (dy_max, dx_max) = ((sp as usize).min(m.h - side), (m.w - side) * 6 / 10);
    if !m.has_solid(0, 0, dx_max + side, dy_max + side, side, side, DOT_FILL) {
        return false;
    }
    // 圆点与斜笔之间的白：上部有几行恰是两段墨，左段有圆点那么宽
    let gap_rows = (0..dy_max + side)
        .filter(|&y| {
            let runs = m.row_runs(y);
            runs.len() == 2 && runs[0].1 - runs[0].0 + 1 >= side
        })
        .count();
    if (gap_rows as f64) < GAP_ROWS * sp {
        return false;
    }
    if from >= m.h {
        return false;
    }
    let mut tail_x = 0.0;
    for y in from..m.h {
        // 毛边的行断成几截也按首尾算
        let runs = m.row_runs(y);
        let (Some(a), Some(b)) = (runs.first().map(|r| r.0), runs.last().map(|r| r.1)) else { return false };
        if (b - a + 1) as f64 > TAIL_W * sp {
            return false;
        }
        tail_x += (a + b) as f64 / 2.0 / (m.h - from) as f64;
    }
    tail_x >= TAIL_AT.0 * m.w as f64 && tail_x <= TAIL_AT.1 * m.w as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 线距为 1 的轮廓（一个圆点一道横钩接到斜笔上，圆点个数由 `dots` 给），按 `sp` 放大。
    fn flagged_outline(dots: usize, sp: f64) -> (Vec<Vec<(f64, f64)>>, Rect) {
        let h = 1.3 + 0.9 * dots as f64 - 0.4;
        // 斜笔右缘：顶在右、底在左
        let edge = |y: f64| 1.35 - 0.6 * y / h;
        let mut g: Vec<(f64, f64)> = vec![(edge(0.0), 0.0), (edge(h), h), (edge(h) - 0.12, h)];
        for i in (0..dots).rev() {
            let (y, x) = (0.9 * i as f64, 0.25 * (dots - 1 - i) as f64 * 0.5);
            let foot = y + 0.72;
            g.extend([(edge(foot) - 0.12, foot), (x + 0.1, foot), (x, foot - 0.15), (x, y + 0.15), (x + 0.1, y + 0.02), (x + 0.45, y + 0.02), (x + 0.55, y + 0.15), (x + 0.55, y + 0.5), (edge(y + 0.5) - 0.12, y + 0.5)]);
        }
        g.push((edge(0.0) - 0.08, 0.0));
        boxed(g, sp)
    }

    fn boxed(g: Vec<(f64, f64)>, sp: f64) -> (Vec<Vec<(f64, f64)>>, Rect) {
        let g: Vec<(f64, f64)> = g.into_iter().map(|(x, y)| (100.0 + x * sp, 50.0 + y * sp)).collect();
        let (x0, x1) = g.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
        let (y0, y1) = g.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        (vec![g], Rect::new(x0, y0, x1 - x0, y1 - y0))
    }

    #[test]
    fn outline_rests_by_strokes() {
        for sp in [5.0, 16.8] {
            for (dots, want) in [(1, NoteType::Eighth), (2, NoteType::N16th), (3, NoteType::N32nd)] {
                let (g, r) = flagged_outline(dots, sp);
                assert_eq!(outline_rest(&g, &r, sp), Some(want), "{dots} 个圆点");
            }
            // 钩粗、与斜笔并排走一段（中间几行三段墨）的八分：仍是一个圆点
            let hooked = vec![(1.13, 0.0), (0.5, 2.21), (0.42, 2.21), (0.95, 0.4), (0.6, 0.76), (0.35, 0.8), (0.1, 0.65), (0.0, 0.4), (0.12, 0.24), (0.42, 0.24), (0.58, 0.4), (0.52, 0.6), (0.7, 0.55), (1.08, 0.0)];
            let (g, r) = boxed(hooked, sp);
            assert_eq!(outline_rest(&g, &r, sp), Some(NoteType::Eighth));
            // 四分：往右下、折回左下、再往右下、底下一钩
            let q = vec![(0.3, 0.0), (0.9, 0.8), (0.65, 1.3), (1.0, 1.95), (0.55, 1.85), (0.5, 2.3), (0.6, 2.8), (0.05, 2.2), (0.3, 1.7), (0.65, 1.75), (0.2, 1.1), (0.5, 0.6)];
            let (g, r) = boxed(q, sp);
            assert_eq!(outline_rest(&g, &r, sp), Some(NoteType::Quarter));
            // 同样大小的斜杠不是
            let (g, r) = boxed(vec![(0.6, 0.0), (1.0, 0.0), (0.4, 2.8), (0.0, 2.8)], sp);
            assert_eq!(outline_rest(&g, &r, sp), None);
        }
    }
}
