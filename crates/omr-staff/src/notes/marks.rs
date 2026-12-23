//! **临时记号与附点**。
//!
//! - 临时记号：谱表带里的字形单元按竖笔认升 / 降 / 还原（与调号同一套判据，[`crate::attrs::lead::acc_kind`]），
//!   它指着的音级位置右边紧挨着的头归它。挂不上头的不要（行中调号、别的记号）。
//! - 附点：头（或休止）右边的小圆点，落在间里——头在线上时点在上面（偶尔下面）那个间，头在间里时点与头同高。
//!   反复记号的两点（紧挨着带反复点的小节线）不算。
use super::heads::{band, POS_MAX, POS_MIN};
use super::RowNotes;
use crate::attrs::lead::{acc_kind, acc_pos, acc_sized, Acc};
use super::bridged;
use crate::attrs::units::{clip_rows, column, merged, single, split_at, units_in, Unit};
use crate::page::PageFrame;

/// 记号指的音级与头的音级最多差这么多（半格为 1）。
pub(crate) const ACC_POS_TOL: f64 = 0.8;
/// 记号右缘到头左缘（头心往左 `HEAD_HALF` 格）的空隙范围（相对线距）：和弦的几个记号错开排，远的隔着两三格。
const ACC_GAP: (f64, f64) = (-0.4, 3.0);
const HEAD_HALF: f64 = 0.6;
/// 粘成一块的两个记号：块最宽（相对线距）；切口离块两边至少多远（最窄的降号、还原号约半格多宽）。
const PAIR_W: f64 = 2.6;
const PAIR_EDGE: f64 = 0.45;
/// 贴着头的记号：头左缘以左至少这么宽（相对线距）才切下来认。
const FUSED_W: f64 = 0.45;
const FUSED_REACH: f64 = 1.6;
const FUSED_BAND: f64 = 0.5;
/// 降号的竖笔与肚子之间断开的缝最多几列。
const ACC_SEAM: i64 = 2;
/// 记号竖笔头上掠过的弧：竖向多厚以内（相对线距）、占到条宽的几成。
const ARC_THIN: f64 = 0.4;
const ARC_SPAN: f64 = 0.5;
/// 头的半高（相对线距）。
const HEAD_HALF_H: f64 = 0.5;
/// 记号块并进了前一个音的块、右边又不碰自己的头：块右缘到头左缘最多隔这么多（相对线距），记号贴着头排。
const FUSED_NEXT: f64 = 1.0;
/// 记号断成两块时，两块之间隔着的那截谱线最长这么多（相对线距）。
const ACC_SLIT: f64 = 0.4;
/// 附点的宽高范围（相对线距）、宽高比、占包围盒的比例。
const DOT_SIZE: (f64, f64) = (0.18, 0.6);
const DOT_ASPECT: (f64, f64) = (0.6, 1.7);
const DOT_FILL: f64 = 0.6;
/// 印扁一像素的点（见 [`marks`]）：点心离间心不过这么多（半格为 1）。
const DOT_CENTRED: f64 = 0.3;
/// 点心在头心右边多远（相对线距；第二个点再远半格多）。
const DOT_DX: (f64, f64) = (0.7, 2.6);
/// 点离最近的间心最多差这么多、离头的音级最多差这么多（半格为 1）。
const DOT_IN_SPACE: f64 = 0.6;
const DOT_NEAR_HEAD: f64 = 1.4;
/// 两个点的中心横竖都差不到这么多（相对线距）是同一个点：有的导出软件把一个附点画两遍（Guitar Pro 转曲 PDF 两个重合的路径对象），
/// 不能数成双附点；双附点的两点左右隔半格以上。
const DOT_SAME: f64 = 0.2;
/// 休止的点：点心在休止右缘之右多远（相对线距）。
const REST_DOT_DX: (f64, f64) = (0.1, 1.3);
/// 休止的点：点心可在休止框上下各出这么多（相对线距）。点落在间心，二分休止只有半个间高、贴在线上，
/// 点在它所贴那条线上方的间里，点心与框上沿平齐或略高（Guitar Pro 转曲的附点二分休止高出约 0.07 格），只认框内会漏。
const REST_DOT_DY: f64 = 0.5;
/// 反复点：离带反复点的小节线不到这么多（相对线距）。
const REPEAT_NEAR: f64 = 1.3;

/// 给一行谱的头挂临时记号、给和弦与休止数附点。
pub fn marks(f: &PageFrame, si: usize, x_from: f64, row: &mut RowNotes) {
    let s = &f.staves[si];
    let sp = s.space();
    // 临时记号
    // 候选：单个墨块在先（干净的记号各是一块）；并过碎块的单元在后（扫描件断成几截的）。并块会把记号与正上、正下方的别的墨并到一起，所以不只看单元
    let (lo, hi) = band(f, si);
    let singles = f.blobs.iter().filter(|b| b.cx >= x_from && b.cx <= s.right && b.cy >= lo && b.cy < hi).map(|b| single(s, b.rect, b.id as i32, b.area as f64));
    let mut cands: Vec<_> = singles.collect();
    // 隔着线带断开的（降号肚子的上沿、下端正贴着谱线，被当成线，竖笔与肚子分成两块）
    let slit = ((ACC_SLIT * sp).round() as usize).max(2);
    for b in f.blobs.iter().filter(|b| b.cx >= x_from && b.cx <= s.right && b.cy >= lo && b.cy < hi && b.rect.h <= 3.7 * sp && b.rect.w <= 1.45 * sp) {
        let mut u = single(s, b.rect, b.id as i32, b.area as f64);
        let before = u.ids.len();
        for pid in bridged(f, b, slit) {
            if let Some(o) = f.blobs.iter().find(|o| o.id as i32 == pid) {
                u = merged(s, &u, &single(s, o.rect, pid, o.area as f64));
            }
        }
        if u.ids.len() > before {
            cands.push(u);
        }
    }
    cands.extend(units_in(f, s, x_from, s.right, POS_MIN as f64, POS_MAX as f64).into_iter().filter(|u| u.ids.len() > 1));
    // 已经认成记号的墨块不再进后面的候选
    let mut used: Vec<i32> = Vec::new();
    let mut placed: Vec<(usize, dolce_omr_core::image::Rect)> = Vec::new();
    let mut loose: Vec<(dolce_omr_core::image::Rect, f64, Acc, Vec<i32>)> = Vec::new();
    for u in cands {
        let r = u.rect;
        if u.ids.iter().any(|i| used.contains(i)) {
            continue;
        }
        // 含着头的单元是音符自己；只有排得太挤、记号贴上了头时，从各个头左缘往左切一条下来当记号认
        let mut edges: Vec<(f64, f64, usize)> = row
            .chords
            .iter()
            .enumerate()
            .flat_map(|(ci, c)| c.heads.iter().map(move |h| (ci, h)))
            .filter(|(_, h)| h.x >= r.x && h.x <= r.right() && h.y >= r.y && h.y <= r.bottom())
            .map(|(ci, h)| (h.x - HEAD_HALF * sp, h.y, ci))
            .collect();
        // 块里含着头的，块右缘外紧挨着（[`FUSED_NEXT`] 格内）的别的头也试：记号经谱线上的一截墨连到前一个音的干上、并进前一组的块里，
        // 右边却不碰自己的头
        if !edges.is_empty() {
            let next = row
                .chords
                .iter()
                .enumerate()
                .flat_map(|(ci, c)| c.heads.iter().map(move |h| (ci, h)))
                .map(|(ci, h)| (h.x - HEAD_HALF * sp, h.y, ci))
                .filter(|&(e, hy, _)| e > r.right() && e - r.right() <= FUSED_NEXT * sp && hy >= r.y && hy <= r.bottom())
                .collect::<Vec<_>>();
            edges.extend(next);
        }
        let parts: Vec<(Unit, Acc)> = if !edges.is_empty() {
            edges.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let mut got: Vec<(Unit, Acc)> = Vec::new();
            for &(e, hy, ci) in &edges {
                // 别的和弦的干（前一个音朝上的干常被记号的横笔碰上）
                let stems: Vec<i64> = row.chords.iter().enumerate().filter(|&(cj, _)| cj != ci).filter_map(|(_, c)| c.stem).filter(|st| (st.top as f64) <= hy && (st.bottom as f64) >= hy).map(|st| st.x).collect();
                if let Some(p) = fused_acc(f, s, &u, e, hy, &stems, sp) {
                    // 和弦里几个头切出的是同一条
                    if !got.iter().any(|g| g.0.rect.x == p.0.rect.x && g.0.rect.y == p.0.rect.y) {
                        got.push(p);
                    }
                }
            }
            got
        } else {
            match acc_kind(f, &u, sp) {
                Some(kind) => vec![(u.clone(), kind)],
                None => match split_pair(f, s, &u, sp) {
                    Some(v) => v,
                    None => continue,
                },
            }
        };
        for (p, kind) in parts {
            match attach_acc(row, p.rect, acc_pos(&p, kind), kind, sp) {
                Some(ci) => {
                    used.extend(p.ids.iter().copied());
                    placed.push((ci, p.rect));
                }
                None => loose.push((p.rect, acc_pos(&p, kind), kind, p.ids.clone())),
            }
        }
    }
    // 挂不上头的再按记号列挂（同一块墨既单拿又并进单元的只留一份）
    let mut seen: Vec<i32> = used.clone();
    let loose: Vec<_> = loose
        .into_iter()
        .filter(|l| {
            let fresh = !l.3.iter().any(|i| seen.contains(i));
            seen.extend(l.3.iter().copied());
            fresh
        })
        .map(|l| (l.0, l.1, l.2))
        .collect();
    attach_acc_stacked(row, &mut placed, loose, sp);
    stacked_fused(f, s, row, &mut placed, &used, sp);
    whole_beside(row, &placed, sp);
    // 附点
    let dots = f.blobs.iter().filter_map(|b| {
        let (w, h) = (b.rect.w / sp, b.rect.h / sp);
        let (cx, cy) = (b.rect.x + b.rect.w / 2.0, b.rect.y + b.rect.h / 2.0);
        if cx < x_from || cx > s.right || cy < lo || cy >= hi || w < DOT_SIZE.0 || w > DOT_SIZE.1 || h < DOT_SIZE.0 || h > DOT_SIZE.1 {
            return None;
        }
        // 线距十几像素的扫描件上点只有四到七像素大，圆点会印扁一像素：端正落在谱表间心的容这一像素。
        // 不看位置、凡扁或竖长的小块都容试过：新编成批把字的笔画、碎屑认成附点
        let pos = s.pos(cx, cy);
        let centred = (0.0..=8.0).contains(&pos) && (pos - (((pos - 1.0) / 2.0).round() * 2.0 + 1.0)).abs() <= DOT_CENTRED;
        let flat = if centred { (w - 1.0 / sp) / h } else { w / h };
        if w / h < DOT_ASPECT.0 || flat > DOT_ASPECT.1 || (b.area as f64) < DOT_FILL * b.rect.w * b.rect.h {
            return None;
        }
        Some((cx, cy))
    });
    attach_dots(&f.layout, si, row, dots);
}

/// 和弦前错开排的两个记号挨得太紧、粘成一块（降号肚子碰着右边升号的下横）：块有记号高、宽过一个记号而不到两个半，
/// 在中段（离两边各 [`PAIR_EDGE`] 格以上）取墨最少的一列切开，两半各自像个记号、认得出才算。
fn split_pair(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, u: &Unit, sp: f64) -> Option<Vec<(Unit, Acc)>> {
    let (w, h) = (u.w(sp), u.h(sp));
    if !(1.6..=3.7).contains(&h) || !(1.45..=PAIR_W).contains(&w) {
        return None;
    }
    let (x0, x1) = ((u.rect.x + PAIR_EDGE * sp).ceil() as i64, (u.rect.right() - PAIR_EDGE * sp).floor() as i64);
    let cut = (x0..=x1).min_by_key(|&x| column(f, u, x).map_or(0, |(t, b, _)| b - t + 1))?;
    let (a, b) = split_at(f, s, u, cut as f64)?;
    let ka = acc_sized(&a, sp).then(|| acc_kind(f, &a, sp)).flatten()?;
    let kb = acc_sized(&b, sp).then(|| acc_kind(f, &b, sp)).flatten()?;
    Some(vec![(a, ka), (b, kb)])
}

/// 记号贴上了头（还原号右竖笔碰着和弦最低的头、升号右竖笔碰着一串十六分的末一个头）：和头连成一块，块里含着头。
/// 从头左缘 `edge` 往左找在头那一高（头心 `hy` 上下 [`FUSED_BAND`] 格）没有本块墨的列——与前一个音之间的空当
/// （整列空不了：上方常有杠横过去），两者之间切一条下来、竖向只留连着头那一高的一段（甩掉杠），像个记号、认得出才算。
/// 往左最多找 [`FUSED_REACH`] 格（找不着空当是记号与前面也连着，或者根本不是记号）；条至少 [`FUSED_W`] 格宽（窄了是头左边伸出的干、杠头之类）。
/// 前一个音朝上的干横过这一高、记号的横笔又碰着它的（一串十六分里的升号），照空当切不出来时那根干（`stems`）就当空当：条从干右边起。
fn fused_acc(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, u: &Unit, edge: f64, hy: f64, stems: &[i64], sp: f64) -> Option<(Unit, Acc)> {
    // 头左缘往右取整：宁可带进头的一丝边，别切掉记号贴头的那一笔（取墨最少的一列会落在还原号两笔之间）
    let right = (edge.ceil() as i64).min(u.rect.right().ceil() as i64);
    let reach = (right as f64 - FUSED_REACH * sp).floor() as i64;
    let (ya, yb) = (((hy - FUSED_BAND * sp).floor() as i64).max(0), ((hy + FUSED_BAND * sp).ceil() as i64).min(f.ink.h as i64 - 1));
    let mine = |x: i64| x >= 0 && (x as usize) < f.ink.w && (ya..=yb).any(|y| u.ids.contains(&f.labels[y as usize * f.ink.w + x as usize]));
    let gap = (reach..right).rev().find(|&x| !mine(x)).map(|x| x + 1);
    let strip_to = |left: i64, right: i64| -> Option<(Unit, Acc)> {
        if ((right - left) as f64) < FUSED_W * sp {
            return None;
        }
        let rest = if left as f64 > u.rect.x { split_at(f, s, u, left as f64)?.1 } else { u.clone() };
        // 条右界就是块右缘（记号块在右边并进前一组、不碰自己的头）时不必再切
        let a = if (right as f64) < rest.rect.right() { split_at(f, s, &rest, right as f64)?.0 } else { rest };
        let a = clip_rows(f, s, &a, hy, ((ACC_SLIT * sp).round() as i64).max(2))?;
        if let Some(k) = acc_kind(f, &a, sp) {
            return Some((a, k));
        }
        // 竖笔的一头顶着弧：去掉弧那一截再认。只认还原号与降号（端头是单独一根竖笔）；升号会由前一个音的干与头凑出来
        let a = shave_arc(f, s, &a, sp)?;
        let k = acc_kind(f, &a, sp).filter(|k| matches!(k, Acc::Flat | Acc::Natural))?;
        Some((a, k))
    };
    // 头左缘那一线上另有朝下的干（二度叠着的另一声部的头）：带进条里竖向就长出一截。照头左缘切不出来时退掉一根干粗再切。
    // 只认还原号（两边都是直的竖笔）：放开升号，前一个音的干与和弦下方的头会凑出一个
    let thick = f.unit.thick.ceil().max(1.0) as i64;
    let strip = |left: i64| strip_to(left, right).or_else(|| strip_to(left, right - thick).filter(|g| g.1 == Acc::Natural));
    if let Some(got) = gap.and_then(strip) {
        return Some(got);
    }
    // 空当只有一两列宽的，是降号竖笔与肚子之间断开的缝，不是与前一个音之间的：跨过去再往左找；
    // 头左缘估得偏右、空当露出一两列的（记号贴着头而没碰上）也是这样
    let slit = gap.and_then(|g| {
        let end = (reach.max(g - 1 - ACC_SEAM)..g - 1).rev().find(|&x| mine(x))?;
        (reach..end).rev().find(|&x| !mine(x)).map(|x| x + 1)
    });
    if let Some(got) = slit.and_then(strip) {
        return Some(got);
    }
    // 别的和弦的干（`stems`，横过头那一高的）：照空当切不出记号时，条从空当以右最靠右的那根干右边起再切一次。
    // 试过一律从干右边起切：干穿过记号（记号竖笔被认成别的和弦的干）的，记号被切掉一半，合唱谱丢了六处原本认得的记号
    let wall = stems.iter().copied().filter(|&x| x >= gap.unwrap_or(reach) - thick && x + thick < right).max()?;
    strip(wall + thick)
}

/// 弧从记号竖笔头上掠过、与竖笔粘着的，切下来的条一端多出一截斜的薄墨。从条的左缘或右缘往里数，连着几列在这一端都只有
/// 薄薄一小截墨（[`ARC_THIN`] 格以内）、再往里隔着空白才到记号的，是弧；占到条宽的 [`ARC_SPAN`] 就把它所在的那几行裁掉。
/// 一直数到弧粘着的那根竖笔为止；还原号自己的横笔夹在两根竖笔之间，从边上数不到。按整行满墨找横不行：弧是斜的，没有一行满。
fn shave_arc(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, u: &Unit, sp: f64) -> Option<Unit> {
    let (x0, x1) = (u.rect.x.floor().max(0.0) as i64, (u.rect.right().ceil() as i64).min(f.ink.w as i64));
    let (y0, y1) = (u.rect.y as i64, u.rect.bottom() as i64);
    let ink = |x: i64, y: i64| u.ids.contains(&f.labels[y as usize * f.ink.w + x as usize]);
    // 从一端往里的第一截墨：薄、后面还有别的墨，回它最靠里的一行离这一端几行
    let cap = |x: i64, down: bool| -> Option<i64> {
        let at = |k: i64| ink(x, if down { y0 + k } else { y1 - 1 - k });
        let n = y1 - y0;
        let a = (0..n).find(|&k| at(k))?;
        let b = (a..n).find(|&k| !at(k))?;
        ((b - a) as f64 <= ARC_THIN * sp && b as f64 <= sp && (b..n).any(at)).then_some(b)
    };
    for down in [true, false] {
        for rev in [true, false] {
            let cols: Vec<i64> = if rev { (x0..x1).rev().map_while(|x| cap(x, down)).collect() } else { (x0..x1).map_while(|x| cap(x, down)).collect() };
            if (cols.len() as f64) < ARC_SPAN * (x1 - x0) as f64 {
                continue;
            }
            let d = cols.into_iter().max()?;
            let top = if down { y0 + d } else { y0 };
            let r = dolce_omr_core::image::Rect::new(u.rect.x, top as f64, u.rect.w, (y1 - y0 - d) as f64);
            return clip_rows(f, s, &Unit { rect: r, ..u.clone() }, r.cy(), 1);
        }
    }
    None
}

/// 一个临时记号（外框 `r`、指着的音级 `pos`）挂到它右边紧挨着、音级对得上的头。两种证据共用；挂上了回那个和弦的下标。
pub fn attach_acc(row: &mut RowNotes, r: dolce_omr_core::image::Rect, pos: f64, kind: Acc, sp: f64) -> Option<usize> {
    let mut best: Option<(f64, usize, usize)> = None;
    for (ci, c) in row.chords.iter().enumerate() {
        for (hi, h) in c.heads.iter().enumerate() {
            let gap = (h.x - HEAD_HALF * sp - r.right()) / sp;
            // 先挑音级对得最准的（挨着的二度两个头都在容差里），再挑近的
            let off = (h.pos as f64 - pos).abs();
            let key = (off > 0.5) as u8 as f64 * 100.0 + gap;
            if off <= ACC_POS_TOL && gap >= ACC_GAP.0 && gap <= ACC_GAP.1 && best.is_none_or(|b| key < b.0) {
                best = Some((key, ci, hi));
            }
        }
    }
    let (_, ci, hi) = best?;
    let h = &mut row.chords[ci].heads[hi];
    if h.acc.is_none() {
        h.acc = Some(kind.alter());
    }
    Some(ci)
}

/// 和弦里错开排的几列记号，外列右缘到里一列左缘的空隙范围（相对线距；相邻两列常左右交叠一点）。
const STACK_GAP: (f64, f64) = (-0.6, 1.0);
/// 往外接记号列的前提：这个和弦最里一列记号（右缘最靠右的）到头的空隙不超过这么多格。错开排的记号最里一列总贴着头；
/// 行首、行中调号里的降号偶尔被当临时记号挂到两三格外的头上，不设这一条就会顺着它把整串调号接成一列列记号。
const STACK_INNER_MAX: f64 = 1.0;

/// 挂不上头的临时记号（外框、指着的音级、种类）再按**记号列**挂：和弦的记号多了错开排成三四列，最外一列离头超出 [`ACC_GAP`]，
/// 但它右边紧贴着（[`STACK_GAP`]）这个和弦已挂上的记号块左缘，音级又对得上这个和弦里还没带记号的头，就是它的。
/// 最里一列要贴着头（[`STACK_INNER_MAX`]）。一列挂上了记号块就往左长，再看更外一列，直到挂不动。`placed` 是已挂上的记号（和弦下标、外框），挂上的也记进去；交回挂不上的。两种证据共用。
pub fn attach_acc_stacked(row: &mut RowNotes, placed: &mut Vec<(usize, dolce_omr_core::image::Rect)>, loose: Vec<(dolce_omr_core::image::Rect, f64, Acc)>, sp: f64) -> Vec<(dolce_omr_core::image::Rect, f64, Acc)> {
    let mut left = loose;
    loop {
        let mut hit: Option<(usize, usize, usize, f64)> = None;
        for (li, &(r, pos, _)) in left.iter().enumerate() {
            for (ci, c) in row.chords.iter().enumerate() {
                let Some(edge) = placed.iter().filter(|p| p.0 == ci).map(|p| p.1.x).reduce(f64::min) else { continue };
                let inner = placed.iter().filter(|p| p.0 == ci).map(|p| p.1.right()).fold(f64::MIN, f64::max);
                let head_left = c.heads.iter().map(|h| h.x).fold(f64::MAX, f64::min) - HEAD_HALF * sp;
                if (head_left - inner) / sp > STACK_INNER_MAX {
                    continue;
                }
                let gap = (edge - r.right()) / sp;
                if r.cx() >= edge || gap < STACK_GAP.0 || gap > STACK_GAP.1 {
                    continue;
                }
                for (hi, h) in c.heads.iter().enumerate() {
                    if h.acc.is_none() && (h.pos as f64 - pos).abs() <= ACC_POS_TOL && hit.is_none_or(|b| gap < b.3) {
                        hit = Some((li, ci, hi, gap));
                    }
                }
            }
        }
        let Some((li, ci, hi, _)) = hit else { return left };
        let (r, _, kind) = left.remove(li);
        row.chords[ci].heads[hi].acc = Some(kind.alter());
        placed.push((ci, r));
    }
}

/// 错开排的外列记号粘上了别的音（破碎 m80：E♭4 的降号排在 F♯4 升号外侧，竖笔顶端碰着前一和弦二分头的下缘）：
/// 记号并进前一和弦的块，块里含着头，切条只从块里的头左缘起切，够不着；块右缘又远在后面，「块右缘外紧挨着的头」也不试。
/// 已挂上记号的和弦，对还没带记号的头，从这个和弦记号列左缘往左 [`STACK_GAP`] 上限之内、头那一高（[`FUSED_BAND`]）找没用过的墨，
/// 最靠右的一列当记号右缘，照贴头记号那样往左切条认（[`fused_acc`]）；音级对得上这个头才挂。
fn stacked_fused(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, row: &mut RowNotes, placed: &mut Vec<(usize, dolce_omr_core::image::Rect)>, used: &[i32], sp: f64) {
    for ci in 0..row.chords.len() {
        for hi in 0..row.chords[ci].heads.len() {
            let h = &row.chords[ci].heads[hi];
            if h.acc.is_some() {
                continue;
            }
            let Some(edge) = placed.iter().filter(|p| p.0 == ci).map(|p| p.1.x).reduce(f64::min) else { continue };
            let (hy, hpos) = (h.y, h.pos as f64);
            let (ya, yb) = (((hy - FUSED_BAND * sp).floor() as i64).max(0), ((hy + FUSED_BAND * sp).ceil() as i64).min(f.ink.h as i64 - 1));
            let right = (edge.floor() as i64 - 1).min(f.ink.w as i64 - 1);
            let reach = ((edge - STACK_GAP.1 * sp).floor() as i64).max(0);
            let hit = (reach..=right).rev().find_map(|x| {
                (ya..=yb).map(|y| f.labels[y as usize * f.ink.w + x as usize]).find(|&l| l > 0 && !used.contains(&l)).map(|l| (x, l))
            });
            let Some((x, id)) = hit else { continue };
            let Some(b) = f.blobs.iter().find(|b| b.id as i32 == id) else { continue };
            // 记号不会压着别的音的头：块竖向截到条那几列上下最近的别的头（头心上下 [`HEAD_HALF_H`] 格）之间，甩掉粘上的头和它的干
            let (sx0, sx1) = (x as f64 - FUSED_REACH * sp, x as f64);
            let others = row.chords.iter().enumerate().filter(|&(cj, _)| cj != ci).flat_map(|(_, c)| c.heads.iter()).filter(|o| o.x + HEAD_HALF * sp >= sx0 && o.x - HEAD_HALF * sp <= sx1);
            let (mut top, mut bot) = (b.rect.y, b.rect.bottom());
            for o in others {
                if o.y < hy {
                    top = top.max(o.y + HEAD_HALF_H * sp);
                } else {
                    bot = bot.min(o.y - HEAD_HALF_H * sp);
                }
            }
            if bot <= top {
                continue;
            }
            let u = single(s, dolce_omr_core::image::Rect::new(b.rect.x, top, b.rect.w, bot - top), id, b.area as f64);
            let Some((p, kind)) = fused_acc(f, s, &u, (x + 1) as f64, hy, &[], sp) else { continue };
            if (acc_pos(&p, kind) - hpos).abs() > ACC_POS_TOL {
                continue;
            }
            row.chords[ci].heads[hi].acc = Some(kind.alter());
            placed.push((ci, p.rect));
        }
    }
}

/// [`whole_beside`]：全音符头半宽（相对线距；全音符比实心头宽，约一格半宽）。
const WHOLE_HALF: f64 = 0.8;
/// [`whole_beside`]：全音符右缘到右边那个和弦最左的墨（它的临时记号或头的左缘）最多隔这么多（相对线距）。
/// 让开二度时右边的声部紧贴着全音符排，中间只夹着它自己的记号（破碎量 0.5 格）；
/// 全音符是长音，后面接着的下一拍总留出两三格以上。
const WHOLE_BESIDE_GAP: f64 = 1.0;

/// 两声部差二度以内、一个是无干的全音符：摆在一列头就撞上，另一个声部的和弦往旁边让开一个头宽，
/// 和弦还带临时记号的，记号夹在两者之间、把和弦推得更远（头心隔到快三格，过了 [`super::SAME_ONSET`]，排时间线时排成先后两拍，
/// 一小节里全音符后头又接两个二分，撑爆小节）。
/// 判据：相邻两者音级差不到两级（撞头），带干的那个干朝外（在全音符下方的朝下、上方的朝上，是另一声部），
/// 左边的右缘到右边那个最左的墨（右边的是和弦就算上它挂着的记号）不过 [`WHOLE_BESIDE_GAP`]。认作同一拍点，x 都取全音符那一列。
fn whole_beside(row: &mut RowNotes, placed: &[(usize, dolce_omr_core::image::Rect)], sp: f64) {
    let whole = |c: &super::Chord| c.stem.is_none() && c.heads.iter().all(|h| h.kind == super::heads::HeadKind::Whole);
    let mut moves: Vec<(usize, f64)> = Vec::new();
    for wi in 0..row.chords.len() {
        let w = &row.chords[wi];
        if !whole(w) {
            continue;
        }
        let (wtop, wbot) = (w.heads.iter().map(|h| h.pos).min().unwrap(), w.heads.iter().map(|h| h.pos).max().unwrap());
        for (ci, c) in row.chords.iter().enumerate() {
            let Some(st) = c.stem else { continue };
            if c.heads[0].staff != w.heads[0].staff {
                continue;
            }
            let (ctop, cbot) = (c.heads.iter().map(|h| h.pos).min().unwrap(), c.heads.iter().map(|h| h.pos).max().unwrap());
            // 音级往下增大：和弦在全音符下方（顶头比全音符底头低不到两级）干朝下，上方的干朝上
            let below = ctop >= wtop && ctop - wbot <= 1 && !st.up;
            let above = cbot <= wbot && wtop - cbot <= 1 && st.up;
            if !below && !above {
                continue;
            }
            let c_left = placed.iter().filter(|p| p.0 == ci).map(|p| p.1.x).fold(c.heads.iter().map(|h| h.x).fold(f64::MAX, f64::min) - HEAD_HALF * sp, f64::min);
            let c_right = c.heads.iter().map(|h| h.x).fold(f64::MIN, f64::max) + HEAD_HALF * sp;
            let w_left = placed.iter().filter(|p| p.0 == wi).map(|p| p.1.x).fold(w.x - WHOLE_HALF * sp, f64::min);
            let gap = if c.x > w.x { c_left - (w.x + WHOLE_HALF * sp) } else { w_left - c_right };
            if gap <= WHOLE_BESIDE_GAP * sp && (c.x - w.x).abs() > super::SAME_ONSET * sp {
                moves.push((ci, w.x));
            }
        }
    }
    if moves.is_empty() {
        return;
    }
    for (ci, x) in moves {
        row.chords[ci].x = x;
    }
    row.chords.sort_by(|a, b| a.x.total_cmp(&b.x));
}

/// 附点（各点的中心）挂到和弦与休止上：点落在间里——头在线上时点在上面（偶尔下面）那个间，头在间里时点与头同高；
/// 一个和弦里各头的点上下排成一列，点数 = 同一个间里横排着几个（重合的点只算一个）。反复记号的两点（紧挨着带反复点的小节线）不算。两种证据共用。
pub fn attach_dots(f: &crate::page::Layout, si: usize, row: &mut RowNotes, dots: impl Iterator<Item = (f64, f64)>) {
    let s = &f.staves[si];
    let sp = s.space();
    let repeat = |x: f64| f.bars.get(si).is_some_and(|bs| bs.iter().any(|b| (b.repeat_left && b.x > x && b.x - x < REPEAT_NEAR * sp) || (b.repeat_right && b.x < x && x - b.x < REPEAT_NEAR * sp)));
    let mut chord_dots: Vec<Vec<i32>> = vec![Vec::new(); row.chords.len()];
    let mut seen: Vec<(f64, f64)> = Vec::new();
    for (cx, cy) in dots {
        if repeat(cx) || seen.iter().any(|&(x, y)| (x - cx).abs() < DOT_SAME * sp && (y - cy).abs() < DOT_SAME * sp) {
            continue;
        }
        seen.push((cx, cy));
        let pos = s.pos(cx, cy);
        let space = ((pos - 1.0) / 2.0).round() * 2.0 + 1.0;
        if (pos - space).abs() > DOT_IN_SPACE {
            continue;
        }
        // 最近的头
        let mut best: Option<(f64, usize)> = None;
        for (ci, c) in row.chords.iter().enumerate() {
            for hd in &c.heads {
                let dx = (cx - hd.x) / sp;
                if dx >= DOT_DX.0 && dx <= DOT_DX.1 && (pos - hd.pos as f64).abs() <= DOT_NEAR_HEAD && best.is_none_or(|b| dx < b.0) {
                    best = Some((dx, ci));
                }
            }
        }
        if let Some((_, ci)) = best {
            chord_dots[ci].push(space as i32);
            continue;
        }
        if let Some(r) = row.rests.iter_mut().find(|r| {
            let dx = (cx - (r.rect.0 + r.rect.2)) / sp;
            dx >= REST_DOT_DX.0 && dx <= REST_DOT_DX.1 && cy >= r.rect.1 - REST_DOT_DY * sp && cy <= r.rect.1 + r.rect.3 + REST_DOT_DY * sp
        }) {
            r.dots = (r.dots + 1).min(2);
        }
    }
    for (c, ds) in row.chords.iter_mut().zip(chord_dots) {
        c.dots = ds.iter().map(|d| ds.iter().filter(|e| *e == d).count()).max().unwrap_or(0).min(2) as u8;
    }
}
