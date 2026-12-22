//! **六线谱（吉他谱 TAB）**：五线谱下面挂一条六（七）线的 TAB 谱表，同一段音再印一遍弦与品——品位数字压在弦线上，弦线在数字处断开。
//!
//! - [`find`]：逐列等距线组里六到七条的（[`crate::frame::staves::column_groups`]）串成 TAB 谱表；五条的才是五线谱。
//!   密排页一串品位数字把弦线整段遮断，一条 TAB 断成几段轨迹，按空当里的弦线接上（[`join_tracks`]），验墨时容数字遮线（[`solid`]）
//! - [`claim`]：配上紧挨着的上方谱表，读品位（[`read`]），整条 TAB 的墨从各层划出去（不然品位数字当符头、弦线挡小节线）
//! - [`fuse`]：整曲拼接时按 x 把品位配给同一列的音；拼完按声部推调弦、两边对不上时裁决
//!
//! 只认挂在五线谱下的 TAB；单独的六线谱（没有五线谱、靠 TAB 上的符干记节奏）、四线的贝斯 TAB（四条凑不成五连）还不认。
pub mod fuse;
mod read;

use crate::frame::staves::{column_groups, fill_curve, Group, COL_STEP, MAX_LINES, MAX_SPACE};
use dolce_omr_core::geom::median;
use dolce_omr_core::image::Binary;
use dolce_omr_core::sheet::{LineCurve, Staff, Unit};
use std::sync::Arc;

pub use read::Fret;

/// 一条 TAB 谱表。弦线自上而下（第 1 弦在最上）。
#[derive(Clone, Debug, PartialEq)]
pub struct TabStaff {
    /// 各弦线在曲线偏移为 0 处的 y。
    pub ys: Vec<f64>,
    pub space: f64,
    pub thick: f64,
    pub left: f64,
    pub right: f64,
    pub curve: Option<Arc<LineCurve>>,
}

impl TabStaff {
    /// 这一点落在这条 TAB 一带（首末弦线外各放 [`PAD`] 格）。
    pub fn covers(&self, x: f64, y: f64) -> bool {
        let pad = self.space * PAD;
        x >= self.left - self.space && x <= self.right + self.space && y >= self.top(x) - pad && y <= self.bottom(x) + pad
    }
    /// 整条的外框。
    pub fn rect(&self) -> dolce_omr_core::image::Rect {
        let (y0, y1) = (self.top(self.left), self.bottom(self.left));
        dolce_omr_core::image::Rect::new(self.left, y0, self.right - self.left, y1 - y0)
    }
    pub fn line_y(&self, k: usize, x: f64) -> f64 {
        self.ys[k] + self.curve.as_ref().map_or(0.0, |c| c.at(x))
    }
    pub fn top(&self, x: f64) -> f64 {
        self.line_y(0, x)
    }
    pub fn bottom(&self, x: f64) -> f64 {
        self.line_y(self.ys.len() - 1, x)
    }
    /// y 在第几条弦线上（小数；0 = 第 1 弦）。
    pub fn pos(&self, x: f64, y: f64) -> f64 {
        (y - self.top(x)) / self.space
    }
}

/// 一行谱下的 TAB：配给哪一行谱（页内下标）、谱表、读出的品位（自左而右）。
#[derive(Clone, Debug, PartialEq)]
pub struct TabRow {
    pub staff: usize,
    pub tab: TabStaff,
    pub frets: Vec<Fret>,
}

/// 同一条 TAB 相邻两次命中中心至多挪多少（相对线距）、至多断多宽（相对线距；品位数字一个挨一个把弦线遮断）。
const TRACK_STEP: f64 = 0.5;
const TRACK_GAP: f64 = 4.0;
/// 同一条 TAB 断成的几段轨迹，中间空当的取样列至少这么多比例里弦线缺不过两条，就接成一条（[`join_tracks`]）。
const JOIN_COVER: f64 = 0.9;
/// 一条 TAB 至少有这么多取样列量到线组（与五线谱同一口径：占页宽取样列的比例，另有下限）。
const SUPPORT: f64 = 0.12;
const MIN_COLS: usize = 16;
/// 往两头验墨定左右端：至少几条弦线有墨（少一条：品位数字遮断的那条），断口容多宽（相对线距）。
const END_GAP: f64 = 0.6;
/// 上方谱表的末线到 TAB 首线至多这么多个谱表线距（再远是下一个系统的东西）；横向至少重叠 TAB 的这么多。
/// 谱表与 TAB 之间印了推弦箭头与「full」、P.M. 之类的行，间距撑过 [`REACH`]（在你呼召之地 量 14.2 格）：中间没夹着别的 TAB、
/// 这条又是那行谱表底下最近的一条 TAB 的，放到 [`REACH_FAR`] 格（一个系统一行谱表配一条 TAB，单独的六线谱底下夹着上一系统自己的 TAB，配不过去）
const REACH: f64 = 14.0;
const REACH_FAR: f64 = 28.0;
const OVERLAP: f64 = 0.5;
/// 划墨的纵向范围：首末弦线外各放这么多 TAB 线距（品位数字骑在线上，半格高出头一点）。
const PAD: f64 = 0.75;

/// 找一页的 TAB 谱表（自上而下）。
pub fn find(bin: &Binary) -> Vec<TabStaff> {
    let max_space = MAX_SPACE.max((bin.w.max(bin.h) / 50) as f64);
    let mut gs: Vec<Group> = column_groups(bin, max_space, true).into_iter().filter(|g| g.ys.len() >= 6 && g.ys.len() <= MAX_LINES).collect();
    if gs.is_empty() {
        return vec![];
    }
    gs.sort_by(|a, b| a.x.cmp(&b.x).then(a.ys[0].total_cmp(&b.ys[0])));
    let space = median(&gs.iter().map(|g| g.space).collect::<Vec<_>>(), 0.0);
    // 串成轨迹（线数相同、首线相近、中断不过 TRACK_GAP 格）
    let mut open: Vec<Vec<Group>> = Vec::new();
    let mut tracks: Vec<Vec<Group>> = Vec::new();
    for g in gs {
        let mut k = 0;
        while k < open.len() {
            if (g.x - open[k].last().unwrap().x) as f64 > space * TRACK_GAP {
                tracks.push(open.swap_remove(k));
            } else {
                k += 1;
            }
        }
        let best = open
            .iter_mut()
            .filter(|t| {
                let l = t.last().unwrap();
                l.x < g.x && l.ys.len() == g.ys.len() && (l.ys[0] - g.ys[0]).abs() <= space * TRACK_STEP
            })
            .min_by(|a, b| (a.last().unwrap().ys[0] - g.ys[0]).abs().total_cmp(&(b.last().unwrap().ys[0] - g.ys[0]).abs()));
        match best {
            Some(t) => t.push(g),
            None => open.push(vec![g]),
        }
    }
    tracks.extend(open);
    let tracks = join_tracks(bin, tracks);
    let cols = bin.w.div_ceil(COL_STEP);
    let need = MIN_COLS.max((cols as f64 * SUPPORT) as usize);
    let mut out: Vec<TabStaff> = tracks.iter().filter(|t| t.len() >= need).map(|t| make(bin, t, cols)).filter(|t| solid(bin, t)).collect();
    out.sort_by(|a, b| a.ys[0].total_cmp(&b.ys[0]));
    out
}

/// 密排的 TAB（Guitar Pro 一小节十六个品位、一串数字挨着压在同一两根弦上）在数字处一列列断开，
/// 逐列只剩四五条线，凑成六线的列只在小节两头零星几段，段与段隔得远过 [`TRACK_GAP`]、各段列数也不够 [`SUPPORT`]。
/// 线数相同、首线与线距相近、横向不重叠的两段，中间空当里各取样列在预计的弦线处缺墨不过两条（[`JOIN_COVER`]）就接上；
/// 五线谱的五条线也贯穿空当，所以接上的还要过 [`solid`]。
fn join_tracks(bin: &Binary, mut tracks: Vec<Vec<Group>>) -> Vec<Vec<Group>> {
    tracks.sort_by_key(|t| t[0].x);
    let mut out: Vec<Vec<Group>> = Vec::new();
    for t in tracks {
        let g = &t[0];
        let n = g.ys.len();
        let host = out.iter_mut().filter(|o| {
            let l = o.last().unwrap();
            l.x < g.x && l.ys.len() == n && (l.ys[0] - g.ys[0]).abs() <= g.space * TRACK_STEP && (l.space - g.space).abs() <= g.space * 0.1
        });
        let host = host.min_by(|a, b| (a.last().unwrap().ys[0] - g.ys[0]).abs().total_cmp(&(b.last().unwrap().ys[0] - g.ys[0]).abs()));
        let bridged = host.as_ref().is_some_and(|o| {
            let (l, r) = (o.last().unwrap(), g);
            let r_ink = (l.thick / 2.0).ceil() as i64 + 1;
            let cols: Vec<usize> = (l.x + COL_STEP..r.x).step_by(COL_STEP).collect();
            let ok = cols
                .iter()
                .filter(|&&x| {
                    let f = (x - l.x) as f64 / (r.x - l.x) as f64;
                    let inked = (0..n).filter(|&k| { let yc = (l.ys[k] + (r.ys[k] - l.ys[k]) * f).round() as i64; (yc - r_ink..=yc + r_ink).any(|y| bin.ink(x as i64, y)) }).count();
                    inked + 2 >= n
                })
                .count();
            ok as f64 >= cols.len() as f64 * JOIN_COVER
        });
        match host {
            Some(o) if bridged => o.extend(t),
            _ => out.push(t),
        }
    }
    out
}

/// 每条弦线沿 TAB 全长有墨的列至少占这么多（品位数字只遮断一小截）。
const LINE_COVER: f64 = 0.7;
/// 放宽口径：弦线上下这么多、左右这么多（相对 TAB 线距）里有墨也算这列有这条弦。品位数字骑在弦线上、把弦线断开，
/// 一串挨着的数字（「3333…」）整段遮住弦线，数字之间的小缝里既没线也没字（只看本列线心时密排行首弦只盖到六成五）。
const DIGIT_REACH: (f64, f64) = (0.25, 0.45);
/// 放宽口径过的还要验左端：左端这么多格（相对 TAB 线距；「TAB」谱号一段，还没写品位）里每条弦线照线心验墨至少盖到这么多。
/// 只用放宽口径时，扫描合唱谱五线谱下一格处的加线、符头、歌词墨在上下左右的窗里也凑够七成，收成假 TAB（是爱）；那条「线」左端是空的。
const HEAD_SPAN: f64 = 3.0;
const HEAD_COVER: f64 = 0.8;

/// 条条弦线都贯穿全长：五线谱下面碰巧有一条等距的横线（歌词下划线、拍号区的线）在一些列上凑成六条，那条线盖不满整行。
/// 照线心验墨（原口径）过的收；被品位数字整段遮住的，放宽口径（[`DIGIT_REACH`]）贯穿全长、左端又是实线（[`HEAD_SPAN`]）也收。
fn solid(bin: &Binary, t: &TabStaff) -> bool {
    let (x0, x1) = (t.left as i64, t.right as i64);
    if x1 <= x0 {
        return false;
    }
    let tight = (t.thick / 2.0).ceil() as i64 + 1;
    let cover = |k: usize, from: i64, to: i64, hx: i64, r: i64| {
        let hit = (from..=to)
            .step_by(COL_STEP)
            .filter(|&x| {
                let yc = t.line_y(k, x as f64).round() as i64;
                (x - hx..=x + hx).any(|xx| (yc - r..=yc + r).any(|y| bin.ink(xx, y)))
            })
            .count();
        hit as f64 / ((to - from) as f64 / COL_STEP as f64).max(1.0)
    };
    let n = t.ys.len();
    if (0..n).all(|k| cover(k, x0, x1, 0, tight) >= LINE_COVER) {
        return true;
    }
    let (hx, r) = ((t.space * DIGIT_REACH.0).round() as i64, tight.max((t.space * DIGIT_REACH.1).round() as i64));
    let head = (x0 + (t.space * HEAD_SPAN).round() as i64).min(x1);
    (0..n).all(|k| cover(k, x0, x1, hx, r) >= LINE_COVER && cover(k, x0, head, 0, tight) >= HEAD_COVER)
}

/// 一条轨迹 → TAB 谱表：各弦线取中位、共同偏移曲线、左右端沿线验墨。
fn make(bin: &Binary, t: &[Group], cols: usize) -> TabStaff {
    let n = t[0].ys.len();
    let ys: Vec<f64> = (0..n).map(|k| median(&t.iter().map(|g| g.ys[k]).collect::<Vec<_>>(), 0.0)).collect();
    let space = (ys[n - 1] - ys[0]) / (n - 1) as f64;
    let thick = median(&t.iter().map(|g| g.thick).collect::<Vec<_>>(), 1.0);
    let mut per: Vec<Vec<f64>> = vec![Vec::new(); cols];
    for g in t {
        let d: Vec<f64> = (0..n).map(|k| g.ys[k] - ys[k]).collect();
        per[(g.x / COL_STEP).min(cols - 1)].push(median(&d, 0.0));
    }
    let raw: Vec<f64> = per.iter().map(|a| if a.is_empty() { f64::NAN } else { median(a, 0.0) }).collect();
    let d = fill_curve(&raw);
    let flat = d.iter().all(|v| v.abs() <= 1.0);
    let curve = LineCurve { step: COL_STEP, d };
    let r = (thick / 2.0).ceil() as i64 + 1;
    let present = |x: i64| (0..n).filter(|&k| { let yc = (ys[k] + curve.at(x.max(0) as f64)).round() as i64; (yc - r..=yc + r).any(|y| bin.ink(x, y)) }).count() + 1 >= n;
    let gap_max = 2.max((space * END_GAP).round() as i64);
    let walk = |from: i64, dir: i64| {
        let (mut end, mut gap, mut x) = (from, 0, from);
        while x >= 0 && (x as usize) < bin.w {
            if present(x) {
                end = x;
                gap = 0;
            } else {
                gap += 1;
                if gap > gap_max {
                    break;
                }
            }
            x += dir;
        }
        end
    };
    let (x0, x1) = (t[0].x as i64, t[t.len() - 1].x as i64);
    let (left, right) = (walk(x0, -1) as f64, walk(x1, 1) as f64);
    TabStaff { ys, space, thick, left, right, curve: if flat { None } else { Some(Arc::new(curve)) } }
}

/// 矢量页：TAB 的几条横段 → 谱表（矢量几何精确，不挂曲线）。
pub fn from_hsegs(hs: &[dolce_omr_core::sheet::prims::HSeg], lines: &[Vec<usize>]) -> TabStaff {
    let ys: Vec<f64> = lines.iter().map(|l| hs[l[0]].y).collect();
    let n = ys.len();
    let all = || lines.iter().flatten().map(|&i| &hs[i]);
    TabStaff {
        space: (ys[n - 1] - ys[0]) / (n - 1) as f64,
        thick: median(&all().map(|h| h.w.max(1.0)).collect::<Vec<_>>(), 1.0),
        left: all().map(|h| h.x0).fold(f64::MAX, f64::min),
        right: all().map(|h| h.x1).fold(f64::MIN, f64::max),
        ys,
        curve: None,
    }
}

/// 矢量页认领 TAB：配谱表、读品位（[`read::vector_frets`]）。矢量页不划墨：TAB 的横段记作谱线，里面的字与路径块由调用方从字形、文字候选里剔掉（[`TabRow::covers`]）。
pub fn claim_vector(vp: &dolce_omr_core::source::vector::VecPage, tabs: Vec<TabStaff>, staves: &[Staff], pieces: &[dolce_omr_core::source::vector::GlyphPiece], ocr: Option<&dyn crate::attrs::DigitReader>) -> (Vec<TabRow>, Vec<TabStaff>) {
    let all = tabs.clone();
    let mut stray = Vec::new();
    let rows = tabs
        .into_iter()
        .filter_map(|tab| {
            let Some(si) = anchor(&tab, &all, staves) else {
                stray.push(tab);
                return None;
            };
            let frets = read::vector_frets(vp, &tab, pieces, ocr);
            if std::env::var("OMR_TAB_DEBUG").is_ok() {
                eprintln!("矢量 TAB y{:.0} {} 线 → 谱行 {si}；品位 {:?}", tab.ys[0], tab.ys.len(), frets.iter().map(|f| format!("{}弦{}@{:.0}", f.string, f.fret, f.x)).collect::<Vec<_>>());
            }
            Some(TabRow { staff: si, tab, frets })
        })
        .collect();
    (rows, stray)
}

impl TabRow {
    /// 框的中心落在这条 TAB 一带。
    pub fn covers(&self, r: &dolce_omr_core::image::Rect) -> bool {
        self.tab.covers(r.cx(), r.cy())
    }
}

/// TAB 配给哪一行谱：末线在 TAB 首线之上、横向重叠过半的谱表里最近的那行；离得不过 [`REACH`] 格，
/// 或不过 [`REACH_FAR`] 格且两者之间没有 `others` 里别的 TAB（`others` 可含 `tab` 自己）。
pub(crate) fn anchor(tab: &TabStaff, others: &[TabStaff], staves: &[Staff]) -> Option<usize> {
    let xm = (tab.left + tab.right) / 2.0;
    let (si, s) = staves
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            let ov = s.right.min(tab.right) - s.left.max(tab.left);
            tab.top(xm) - s.bottom(xm) > 0.0 && ov >= (tab.right - tab.left) * OVERLAP
        })
        .min_by(|a, b| (tab.top(xm) - a.1.bottom(xm)).total_cmp(&(tab.top(xm) - b.1.bottom(xm))))?;
    let gap = tab.top(xm) - s.bottom(xm);
    let between = || others.iter().any(|o| o.top(xm) < tab.top(xm) - tab.space * 0.5 && o.top(xm) > s.bottom(xm));
    (gap <= s.space() * REACH || (gap <= s.space() * REACH_FAR && !between())).then_some(si)
}

/// 认领一页的 TAB：找、配谱表、读品位（有 OCR 才读），再把 TAB 一带的墨（连同从谱表伸下来的小节线那一截）从 `bin`、`soft` 上划掉。
/// 配不上谱表的 TAB 不收、也不划（单独的六线谱还不认），另交回来提示用户。
pub fn claim(bin: &mut Binary, soft: Option<&mut Binary>, staves: &[Staff], unit: &Unit, ocr: Option<&dyn crate::attrs::DigitReader>) -> (Vec<TabRow>, Vec<TabStaff>) {
    let mut rows = Vec::new();
    let mut stray = Vec::new();
    let found = find(bin);
    for tab in found.iter().cloned() {
        let Some(si) = anchor(&tab, &found, staves) else {
            if std::env::var("OMR_TAB_DEBUG").is_ok() {
                eprintln!("TAB y{:.0} x{:.0}~{:.0} 配不上谱表", tab.ys[0], tab.left, tab.right);
            }
            stray.push(tab);
            continue;
        };
        let frets = ocr.map(|o| read::frets(bin, &tab, o)).unwrap_or_default();
        if std::env::var("OMR_TAB_DEBUG").is_ok() {
            eprintln!("TAB y{:.0} {} 线 线距 {:.1} x{:.0}~{:.0} → 谱行 {si}；品位 {:?}", tab.ys[0], tab.ys.len(), tab.space, tab.left, tab.right, frets.iter().map(|f| format!("{}弦{}@{:.0}", f.string, f.fret, f.x)).collect::<Vec<_>>());
        }
        rows.push(TabRow { staff: si, tab, frets });
    }
    let mut layers: Vec<&mut Binary> = vec![bin];
    if let Some(s) = soft {
        if s.w == layers[0].w && s.h == layers[0].h {
            layers.push(s);
        }
    }
    for r in &rows {
        erase(&mut layers, &r.tab, &staves[r.staff], unit);
    }
    // 排查：划过之后的页写成 PGM
    if let Ok(path) = std::env::var("OMR_TAB_DUMP") {
        let b = &layers[0];
        let mut out = format!("P5\n{} {}\n255\n", b.w, b.h).into_bytes();
        out.extend(b.data.iter().map(|&v| if v != 0 { 0u8 } else { 255 }));
        let _ = std::fs::write(path, out);
    }
    (rows, stray)
}

/// TAB 一带的墨划掉；谱表末线到 TAB 之间整段连着的竖笔（贯通的小节线、系统线）也划掉，免得谱表的小节线伸出一大截当别的东西认。
/// 竖笔边上几列常被加线、符头挡掉一截，贯通的列左右各放一个线宽一起划。
fn erase(layers: &mut [&mut Binary], tab: &TabStaff, st: &Staff, unit: &Unit) {
    let (w, h) = (layers[0].w as i64, layers[0].h as i64);
    let pad = tab.space * PAD;
    let x0 = (tab.left - tab.space).max(0.0) as i64;
    let x1 = ((tab.right + tab.space) as i64).min(w - 1);
    let vgap = 1.max((unit.thick).round() as i64);
    let band = |x: i64| {
        let xf = x as f64;
        (((tab.top(xf) - pad).floor() as i64).max(0), ((tab.bottom(xf) + pad).ceil() as i64).min(h - 1))
    };
    // 谱表末线（加两个线宽）到 TAB 划墨上沿之间整段有墨（容一两个像素的断口）：贯通的竖笔
    let gap_of = |x: i64| ((st.bottom(x as f64) + unit.thick * 2.0).ceil() as i64, band(x).0);
    let through: Vec<i64> = (x0..=x1)
        .filter(|&x| {
            let (ga, gb) = gap_of(x);
            let mut gap = 0;
            ga < gb
                && (ga..gb).all(|y| {
                    gap = if layers[0].ink(x, y) { 0 } else { gap + 1 };
                    gap <= vgap
                })
        })
        .collect();
    let widen = unit.thick.ceil().max(1.0) as i64;
    for l in layers.iter_mut() {
        let lw = l.w;
        for x in x0..=x1 {
            let (ya, yb) = band(x);
            for y in ya..=yb {
                l.data[y as usize * lw + x as usize] = 0;
            }
        }
        for &x in &through {
            for xx in (x - widen).max(0)..=(x + widen).min(w - 1) {
                let (ga, gb) = gap_of(xx);
                for y in ga.max(0)..gb.min(h) {
                    l.data[y as usize * lw + xx as usize] = 0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 密排 TAB：第 1、2 弦中段被一串挨着的品位数字整段遮住（数字间留小缝、缝里没线），
    /// 六线齐全的列只在两头各一小段，单段列数都不够——两段接上、放宽口径验墨后认成一条 TAB；左端没有实线的假第六线不收。
    #[test]
    fn dense_frets_join_into_one_tab() {
        let (w, h) = (1200, 300);
        let draw = |bin: &mut Binary, x0: usize, x1: usize, y0: usize, y1: usize| {
            for y in y0..y1 {
                for x in x0..x1 {
                    bin.data[y * w + x] = 1;
                }
            }
        };
        let page = |head_line: bool| {
            let mut bin = Binary::new(w, h);
            for k in 0..6 {
                let y = 100 + 20 * k;
                let from = if k == 0 && !head_line { 220 } else { 50 };
                draw(&mut bin, from, 1150, y, y + 2);
            }
            // 第 1、2 弦 220..1000 擦掉，换成 10 宽 14 高、隔 4 的数字块
            for k in 0..2 {
                let y = 100 + 20 * k;
                draw(&mut bin, 220, 1000, y, y + 2);
                for x in 220..1000 {
                    for yy in y..y + 2 {
                        bin.data[yy * w + x] = 0;
                    }
                }
                let mut x = 221;
                while x + 10 < 1000 {
                    draw(&mut bin, x, x + 10, y - 6, y + 8);
                    x += 14;
                }
            }
            bin
        };
        let tabs = find(&page(true));
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].ys.len(), 6);
        assert!(tabs[0].left <= 60.0 && tabs[0].right >= 1140.0);
        assert!(find(&page(false)).is_empty());
    }
}
