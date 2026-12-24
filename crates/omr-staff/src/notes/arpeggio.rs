//! **琶音线**（位图路）：和弦左边竖着的一条波纹，跨谱表的从上行一直画到下行。
//!
//! 波纹压着谱线、常与头或谱线粘着，按墨块找不全；从和弦左边的细墨起上下逐行描，量它左右摆的次数、幅度与间隔：
//! 波纹一格一个来回，干、小节线、升降号的竖笔不摆，四分休止只摆一下。描出的一列挂到和弦上与矢量路共用（[`super::artics::attach_arpeggio`]）。
use super::artics::{arpeggio_reach, attach_arpeggio};
use super::{Chord, RowNotes, HEAD_W};
use crate::frame::ink::{Probe, INK, LINE};
use crate::page::PageFrame;
use dolce_omr_core::geom::median;
use dolce_omr_core::image::Rect;

/// 描线时墨段最宽多少，更宽的是碰着头、谱线的地方，不作数；不作数的连着最多这么长、断口最多这么长（相对线距）。
const WIDE: f64 = 0.7;
const HIDDEN: f64 = 0.6;
const GAP: f64 = 0.2;

/// 回头超过这么多（相对线距）才算折了一下；一折的高、横摆的范围（相对线距），合这个范围的折占多少才算匀。
/// 粗笔画的波纹中线只摆一成格出头，偶尔够不着；门槛放到 0.09 格试过，救不回来，反倒多认升降号、扫描毛边。
const TURN: f64 = 0.12;
const FOLD_H: (f64, f64) = (0.28, 0.78);
const FOLD_W: (f64, f64) = (0.12, 0.42);
const EVEN: f64 = 0.8;
/// 一折的高、横摆与本列中位数的比：升号、还原号两根错开的竖笔加上横笔也凑得出四五折，各折大小差着一倍。
const LIKE: (f64, f64) = (0.7, 1.45);
/// 整列至少几个转折点：升号、还原号上下两道横笔各出两个，最多四个，也可以很匀；波纹盖过两个头就不止。
const MIN_TURNS: usize = 5;
/// 断成几截的：横向错开不过、上下相隔不过这么多（相对线距）的并成一列。
const JOIN_DX: f64 = 0.3;
const JOIN_GAP: f64 = 0.6;

/// 干离波纹列的外框不到这么远（相对线距）算落在波纹上。
const ON_WAVE: f64 = 0.15;

/// 描出的一行：行号、墨段中点。
type Row = (i64, f64);

fn run_at(ink: &dyn Probe, x: f64, y: i64, reach: i64) -> Option<(i64, i64)> {
    let c = x.round() as i64;
    let hit = (0..=reach).flat_map(|d| [c - d, c + d]).find(|&v| ink.at(v, y) == INK)?;
    let ext = |d: i64| (1..).take_while(|k| ink.at(hit + d * k, y) == INK).count() as i64;
    Some((hit - ext(-1), hit + ext(1)))
}

/// 从 (x, y) 起朝 `dir` 逐行描下去。
fn trace(ink: &dyn Probe, x: f64, y: i64, dir: i64, sp: f64) -> Vec<Row> {
    let reach = (0.12 * sp).ceil() as i64;
    let (mut out, mut cx, mut blank, mut hidden): (Vec<Row>, f64, f64, f64) = (Vec::new(), x, 0.0, 0.0);
    let mut v = y;
    while blank <= GAP * sp && hidden <= HIDDEN * sp && v >= 0 && v < ink.height() as i64 {
        v += dir;
        match run_at(ink, cx, v, reach) {
            Some((a, b)) if (b - a + 1) as f64 <= WIDE * sp => {
                cx = (a + b) as f64 / 2.0;
                out.push((v, cx));
                (blank, hidden) = (0.0, 0.0);
            }
            Some(_) => hidden += 1.0,
            None if ink.at(cx.round() as i64, v) == LINE => hidden += 1.0,
            None => blank += 1.0,
        }
    }
    out
}

/// 左右摆的转折点：回头超过 `hys` 才算。
fn turns(rows: &[Row], hys: f64) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    let (mut lo, mut hi) = (rows[0], rows[0]);
    let mut dir = 0;
    for &r in rows {
        if r.1 < lo.1 {
            lo = r;
        }
        if r.1 > hi.1 {
            hi = r;
        }
        if dir >= 0 && hi.1 - r.1 >= hys {
            out.push(hi);
            (dir, lo) = (-1, r);
        } else if dir <= 0 && r.1 - lo.1 >= hys {
            out.push(lo);
            (dir, hi) = (1, r);
        }
    }
    out
}

/// 给一页各行的和弦挂琶音线。
pub fn arpeggios(f: &PageFrame, rows: &mut [RowNotes]) {
    let mut cols: Vec<Column> = Vec::new();
    for (si, row) in rows.iter().enumerate() {
        let sp = f.staves[si].space();
        for c in &row.chords {
            find(f, si, c, sp, &mut cols);
        }
    }
    for c in joined(cols, f.unit.space).iter().filter(|c| c.turns >= MIN_TURNS) {
        for (si, row) in rows.iter_mut().enumerate() {
            drop_on_wave(row, f.staves[si].space(), c.rect);
            attach_arpeggio(row, f.staves[si].space(), c.rect);
        }
    }
}

/// 波纹与谱线围出的小格像空心头的孔、波纹自己像干：干落在波纹列里、头全在列的竖向范围内的和弦是波纹，摘掉——
/// 不摘的话琶音线还会挂到它上面，轮不到右边真的和弦。
fn drop_on_wave(row: &mut RowNotes, sp: f64, r: Rect) {
    row.chords.retain(|c| {
        let on = c.stem.is_some_and(|st| (r.x - ON_WAVE * sp..=r.right() + ON_WAVE * sp).contains(&(st.x as f64)));
        !(on && c.heads.iter().all(|h| (r.y..=r.bottom()).contains(&h.y)))
    });
}

/// 描出的一截波纹：外框、转折点数。
struct Column {
    rect: Rect,
    turns: usize,
}

fn joined(mut cols: Vec<Column>, sp: f64) -> Vec<Column> {
    cols.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
    let mut out: Vec<Column> = Vec::new();
    for c in cols {
        match out.iter_mut().find(|o| (o.rect.cx() - c.rect.cx()).abs() <= JOIN_DX * sp && c.rect.y - o.rect.bottom() <= JOIN_GAP * sp) {
            // 上下接续的相加；从两个起点描出的同一截只算一遍
            Some(o) => {
                let next = c.rect.y > o.rect.bottom() - JOIN_GAP * sp;
                (o.rect, o.turns) = (o.rect.union(&c.rect), if next { o.turns + c.turns } else { o.turns.max(c.turns) });
            }
            None => out.push(c),
        }
    }
    out
}

/// 转折匀不匀：回转折点数（不匀的 0）。
fn wavy(rows: &[Row], sp: f64) -> usize {
    let t = turns(rows, TURN * sp);
    if t.len() < 3 {
        return 0;
    }
    let folds: Vec<(f64, f64)> = t.windows(2).map(|w| ((w[1].0 - w[0].0) as f64 / sp, (w[1].1 - w[0].1).abs() / sp)).collect();
    let mid = |g: fn(&(f64, f64)) -> f64| median(&folds.iter().map(g).collect::<Vec<_>>(), 1.0);
    let (mh, mw) = (mid(|v| v.0), mid(|v| v.1));
    let within = |v: f64, r: (f64, f64)| (r.0..=r.1).contains(&v);
    let ok = folds.iter().filter(|v| within(v.0, FOLD_H) && within(v.1, FOLD_W) && within(v.0 / mh, LIKE) && within(v.1 / mw, LIKE)).count();
    if ok as f64 >= EVEN * (t.len() - 1) as f64 { t.len() } else { 0 }
}

/// 从这个和弦左边的细墨描起，匀着摆的收进 `cols`。
fn find(f: &PageFrame, si: usize, c: &Chord, sp: f64, cols: &mut Vec<Column>) {
    let left = c.heads.iter().map(|h| h.x).fold(f64::MAX, f64::min) - HEAD_W / 2.0 * sp;
    let (top, bot) = (c.heads[0].y, c.heads[c.heads.len() - 1].y);
    let (xa, xb) = ((left - arpeggio_reach(c) * sp) as i64, (left + 0.1 * sp) as i64);
    let mut seen: Vec<Rect> = Vec::new();
    let mut y = (top - 0.5 * sp) as i64;
    while y as f64 <= bot + 0.5 * sp {
        for x in (xa..=xb).rev().filter(|&x| f.ink.at(x, y) == INK && f.ink.at(x + 1, y) != INK) {
            if seen.iter().chain(cols.iter().map(|c| &c.rect)).any(|r| r.y <= y as f64 && r.bottom() >= y as f64 && r.x - 1.0 <= x as f64 && r.right() + 1.0 >= x as f64) {
                continue;
            }
            let mut v = trace(&f.ink, x as f64, y + 1, -1, sp);
            v.reverse();
            v.extend(trace(&f.ink, x as f64, y, 1, sp));
            if v.len() < 2 {
                continue;
            }
            let (x0, x1) = v.iter().fold((f64::MAX, f64::MIN), |(a, b), r| (a.min(r.1), b.max(r.1)));
            let (y0, y1) = (v[0].0 as f64, v[v.len() - 1].0 as f64);
            let r = Rect::new(x0 - 0.5, y0, x1 - x0 + 1.0, y1 - y0 + 1.0);
            seen.push(r);
            let turns = wavy(&v, sp);
            if turns > 0 {
                if std::env::var_os("OMR_ARP_DEBUG").is_some() {
                    eprintln!("琶音线 行{si} 和弦 x{:.0} 列 x{:.0} y{y0:.0}~{y1:.0} 折 {turns}", c.x, r.cx());
                }
                cols.push(Column { rect: r, turns });
            }
        }
        y += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SP: f64 = 20.0;

    /// 一格一个来回、横摆四分之一格的折线。
    fn wave(n: i64) -> Vec<Row> {
        (0..n).map(|y| (y, { let t = (y % 20) as f64; 0.5 * if t < 10.0 { t } else { 20.0 - t } })).collect()
    }

    #[test]
    fn even_wave_counts() {
        assert!(wavy(&wave(100), SP) >= 8);
        // 直的竖笔、只折两下的
        assert_eq!(wavy(&(0..100).map(|y| (y, 0.0)).collect::<Vec<_>>(), SP), 0);
        assert_eq!(wavy(&wave(22), SP), 0);
        // 疏密不匀
        assert_eq!(wavy(&(0..100).map(|y| (y, if [10, 11, 50, 51, 90, 91].contains(&y) { 5.0 } else { 0.0 })).collect::<Vec<_>>(), SP), 0);
    }

    #[test]
    fn pieces_join() {
        let c = |y: f64, x: f64| Column { rect: Rect::new(x, y, 5.0, 50.0), turns: 3 };
        let v = joined(vec![c(60.0, 1.0), c(0.0, 0.0), c(2.0, 1.0), c(60.0, 40.0)], SP);
        assert_eq!(v.iter().map(|c| c.turns).collect::<Vec<_>>(), vec![6, 3]);
    }
}
