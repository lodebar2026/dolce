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
use crate::attrs::units::{clip_rows, column, merged, single, split_at, stems, units_in, Unit};
use crate::frame::ink::INK;
use crate::page::PageFrame;
use dolce_omr_core::image::Rect;

/// 记号指的音级与头的音级最多差这么多（半格为 1）。
pub(crate) const ACC_POS_TOL: f64 = 0.8;
/// 记号右缘到头左缘（头心往左 `HEAD_HALF` 格）的空隙范围（相对线距）：和弦的几个记号错开排，远的隔着两三格。
const ACC_GAP: (f64, f64) = (-0.4, 3.0);
const HEAD_HALF: f64 = 0.6;
/// 错开的二度、并排的两个声部，两列头横距不过这么多格。
const ACC_SIDE: f64 = 1.5;
/// 加线上切记号：一列墨不厚过谱线这么多倍的算只有加线。
const LEDGER_SLIM: f64 = 1.5;
/// 粘成一块的两个记号：块最宽（相对线距）；切口离块两边至少多远（最窄的降号、还原号约半格多宽）。
const PAIR_W: f64 = 2.6;
const PAIR_EDGE: f64 = 0.45;
/// 记号被认成音时，头心、干端可以探出记号墨块这么多（相对线距）。
const ACC_HEAD_SLACK: f64 = 0.25;
/// 同上：记号的横笔、肚子凑出的实心头模板分到不了这么高。
const ACC_HEAD_LIKE: f64 = 0.9;
/// 同上：升号的孔夹在两根竖笔之间，孔心离「干」不到这么远（相对线距）；真的空心头离干近半个头宽。
const ACC_HOLE_NEAR: f64 = 0.35;
/// 贴着头的记号：头左缘以左至少这么宽（相对线距）才切下来认。
const FUSED_W: f64 = 0.45;
const FUSED_REACH: f64 = 1.6;
const FUSED_BAND: f64 = 0.5;
/// 降号的竖笔与肚子之间断开的缝最多几列。
const ACC_SEAM: i64 = 2;
/// 记号竖笔头上掠过的弧：竖向多厚以内（相对线距）、占到条宽的几成。
const ARC_THIN: f64 = 0.4;
const ARC_SPAN: f64 = 0.5;
/// 裂开的降号：竖笔最宽、竖笔与肚子之间最宽的缝、两者下沿最多差（相对线距）。
const TORN_STEM: f64 = 0.35;
const TORN_GAP: f64 = 0.3;
const TORN_FOOT: f64 = 0.25;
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
/// 竖笔磨碎的降号（[`crumbled_flats`]）：肚子的宽、高，竖笔相邻两截的断口最多这么大（相对线距）。
const CRUMB_BOWL: ((f64, f64), (f64, f64)) = ((0.5, 1.05), (1.1, 1.6));
const CRUMB_GAP: f64 = 0.4;
/// 本页端正的附点至少这么多个，才拿来作尺子找不端正的（[`worn_dots`]）。
const WORN_MIN_SEEN: usize = 3;
/// 制谱惯例里附点离头心多远、多宽、多高。
const DOT_NORM: (f64, f64, f64) = (1.25, 0.42, 0.42);
/// 不端正的附点：离头的距离与本页附点最多差多少（相对线距）；宽是本页附点的几倍；可比本页附点高出多少（线两旁各剩一截线粗，相对线距）；
/// 占包围盒的比例；块心离间心最多多远（半格为 1，竖长的块偏向所粘的那条线）。
const WORN_DX: f64 = 0.2;
const WORN_W: (f64, f64) = (0.7, 1.4);
const WORN_TALL: f64 = 0.45;
const WORN_FILL: f64 = 0.45;
const WORN_OFF: f64 = 0.6;
/// 宽高都不到本页附点的这么多倍的是碎屑：扫描件上散在头右边的麻点也圆、也填得满，只有大小分得开
/// （真附点贴着谱线被切掉一截，也只短一边）。小号行（独奏、助奏谱）的点跟着头一起印小，
/// 尺子照那一行头的缩小比折。
const SPECK: f64 = 0.7;
/// 头心横距不到这么多（相对线距）的头在同一列，共用一列附点。
const DOT_COLUMN: f64 = 0.5;
/// 休止的点：点心在休止右缘之右多远（相对线距）。
const REST_DOT_DX: (f64, f64) = (0.1, 1.3);
/// 休止的点：点心可在休止框上下各出这么多（相对线距）。点落在间心，二分休止只有半个间高、贴在线上，
/// 点在它所贴那条线上方的间里，点心与框上沿平齐或略高（Guitar Pro 转曲的附点二分休止高出约 0.07 格），只认框内会漏。
const REST_DOT_DY: f64 = 0.5;
/// 反复点：离带反复点的小节线不到这么多（相对线距）。
const REPEAT_NEAR: f64 = 1.3;

/// 给一行谱的头挂临时记号。交回挂上的记号（和弦下标、外框）。
/// `buried` 是 [`drop_buried_acc_heads`] 从大块墨里切出来的记号：所在的块含着头，下面按块切条时够不着的，直接拿切好的条去挂。
pub fn marks(f: &PageFrame, si: usize, x_from: f64, buried: &[(usize, Unit, Acc)], row: &mut RowNotes) -> Vec<(usize, Rect)> {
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
    let units = units_in(f, s, x_from, s.right, POS_MIN as f64, POS_MAX as f64);
    let torn = torn_flats(f, s, &units, sp);
    cands.extend(units.into_iter().filter(|u| u.ids.len() > 1));
    cands.extend(torn);
    cands.extend(crumbled_flats(f, s, (x_from, s.right), (lo, hi)));
    drop_acc_heads(f, row, &cands, sp);
    // 已经认成记号的墨块不再进后面的候选
    let mut used: Vec<i32> = Vec::new();
    let mut placed: Vec<(usize, Rect)> = Vec::new();
    let mut loose: Vec<(Rect, f64, Acc, Vec<i32>)> = Vec::new();
    for u in cands {
        let r = u.rect;
        if u.ids.iter().any(|i| used.contains(i)) {
            continue;
        }
        // 含着头的单元是音符自己；只有排得太挤、记号贴上了头时，从各个头左缘往左切一条下来当记号认
        let mut edges: Vec<(f64, f64, usize, bool)> = row
            .chords
            .iter()
            .enumerate()
            .flat_map(|(ci, c)| c.heads.iter().map(move |h| (ci, h)))
            .filter(|(_, h)| h.x >= r.x && h.x <= r.right() && h.y >= r.y && h.y <= r.bottom())
            .map(|(ci, h)| (h.x - HEAD_HALF * sp, h.y, ci, on_ledger(h.pos)))
            .collect();
        // 块里含着头的，块右缘外紧挨着（[`FUSED_NEXT`] 格内）的别的头也试：记号经谱线上的一截墨连到前一个音的干上、并进前一组的块里，
        // 右边却不碰自己的头
        if !edges.is_empty() {
            let next = row
                .chords
                .iter()
                .enumerate()
                .flat_map(|(ci, c)| c.heads.iter().map(move |h| (ci, h)))
                .map(|(ci, h)| (h.x - HEAD_HALF * sp, h.y, ci, on_ledger(h.pos)))
                .filter(|&(e, hy, _, _)| e > r.right() && e - r.right() <= FUSED_NEXT * sp && hy >= r.y && hy <= r.bottom())
                .collect::<Vec<_>>();
            edges.extend(next);
        }
        let parts: Vec<(Unit, Acc)> = if !edges.is_empty() {
            edges.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let mut got: Vec<(Unit, Acc)> = Vec::new();
            for &(e, hy, ci, ledger) in &edges {
                // 别的和弦的干（前一个音朝上的干常被记号的横笔碰上）
                let stems: Vec<i64> = row.chords.iter().enumerate().filter(|&(cj, _)| cj != ci).filter_map(|(_, c)| c.stem).filter(|st| (st.top as f64) <= hy && (st.bottom as f64) >= hy).map(|st| st.x).collect();
                if let Some(p) = fused_acc(f, s, &u, e, hy, &stems, ledger, sp) {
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
    let mut loose: Vec<_> = loose
        .into_iter()
        .filter(|l| {
            let fresh = !l.3.iter().any(|i| seen.contains(i));
            seen.extend(l.3.iter().copied());
            fresh
        })
        .map(|l| (l.0, l.1, l.2))
        .collect();
    for (_, u, kind) in buried.iter().filter(|b| b.0 == si) {
        let (cx, cy) = (u.rect.cx(), u.rect.cy());
        if placed.iter().any(|(_, r)| holds(r, cx, cy)) || loose.iter().any(|(r, ..)| holds(r, cx, cy)) {
            continue;
        }
        match attach_acc(row, u.rect, acc_pos(u, *kind), *kind, sp) {
            Some(ci) => placed.push((ci, u.rect)),
            None => loose.push((u.rect, acc_pos(u, *kind), *kind)),
        }
    }
    attach_acc_stacked(row, &mut placed, loose, sp);
    stacked_fused(f, s, row, &mut placed, &used, sp);
    whole_beside(row, &placed, sp);
    placed
}

/// 记号自己被认成了音：升号的两道横笔、降号的肚子、还原号的方孔像头，竖笔像干。一整块墨按形状就是升降还原号
/// （[`acc_kind`]：尺寸合、竖笔的根数与位置合），和弦的头与干又全在这块墨里，摘掉和弦，这块墨留给下面当记号认。
/// 真的音落进来的是短干带两条符尾的十六分：符尾围出方孔，外形像还原号。它的实心头整个摆在干一侧（[`super::HEAD_BESIDE`]），
/// 升降号的横笔、肚子凑成的实心头都骑在竖笔上。空心的不看这一条：降号的肚子本来就在竖笔一侧。
///
/// 和弦只有一部分在记号里的逐头看：竖笔顺着谱线、紧挨着的另一个记号或旁边音的干往外长，量出的「干」伸出记号，
/// 或者假头并进了邻音的和弦。整个墨块（不含并起来的）就是记号的，墨里再没有真的头，只摘心落在里头的那几个。
/// 反过来，叠着三度的几个真头连成一块、又跟干断开，也凑得出两根竖笔，按 [`ACC_HEAD_LIKE`]、[`ACC_HOLE_NEAR`] 让开。
fn drop_acc_heads(f: &PageFrame, row: &mut RowNotes, cands: &[Unit], sp: f64) {
    let m = ACC_HEAD_SLACK * sp;
    let accs: Vec<_> = cands.iter().filter_map(|u| acc_kind(f, u, sp).map(|k| (u.rect, k, u.ids.len() == 1))).collect();
    let dbg = std::env::var_os("OMR_DBG").is_some();
    row.chords.retain_mut(|c| {
        let Some(st) = c.stem else { return true };
        let sx = st.x as f64;
        let beside = |h: &super::heads::Head| h.kind == super::heads::HeadKind::Filled && (h.x - sx).abs() >= super::HEAD_BESIDE * sp;
        let inside = |x: f64, y: f64, r: &Rect| (r.x - m..=r.right() + m).contains(&x) && (r.y - m..=r.bottom() + m).contains(&y);
        let whole = !c.heads.iter().any(beside) && accs.iter().any(|(r, ..)| c.heads.iter().all(|h| inside(h.x, h.y, r)) && inside(sx, st.top as f64, r) && inside(sx, st.bottom as f64, r));
        if whole {
            if dbg {
                eprintln!("记号认成音 x{:.0} y{:.0} 头 {}", c.x, c.heads[0].y, c.heads.len());
            }
            return false;
        }
        let n = c.heads.len();
        // 真头叠成的块让开：实心头像不像头看模板分，空心头看离干多远
        let on_stroke = |h: &super::heads::Head, k: Acc| match (h.kind, k) {
            (super::heads::HeadKind::Filled, _) => h.score < ACC_HEAD_LIKE,
            (_, Acc::Sharp) => (h.x - sx).abs() < ACC_HOLE_NEAR * sp,
            _ => true,
        };
        c.heads.retain(|h| beside(h) || !accs.iter().any(|(r, k, one)| *one && on_stroke(h, *k) && (r.x..=r.right()).contains(&h.x) && (r.y..=r.bottom()).contains(&h.y)));
        if dbg && c.heads.len() < n {
            eprintln!("记号认成头 x{:.0} y{:.0} 头 {n}→{}", c.x, st.top, c.heads.len());
        }
        !c.heads.is_empty()
    });
}

/// 埋在大块墨里的升号、还原号被认成了音：升号两道横笔各成一个实心头、还原号的方孔成一个空心头，
/// 两根竖笔又正好当它们的干，于是多一个和弦、少一个记号。粘着旁边的头或加线时整块不是记号的样子，
/// [`drop_acc_heads`] 只看整块，拦不住。
///
/// 拿头心周围一个记号宽的窗去切（[`buried_acc`]），切出来的一条要同时：是升号或还原号，两边没切在杠或一摞头上（[`BURIED_EDGE`]），
/// 两根竖笔挨得近（[`BURIED_LEGS`]），上下两头只有竖笔梢（[`thin_tips`]）。
/// 只看两边干不干净不行：叠着的二分头两侧的壁连起来也是两根通高竖笔，两边又都是空的，会整个和弦读成升号。
/// 降号只有一根竖笔，和带尾巴的头分不开，不在此列。
/// 要在建和弦之前做：假头一进和弦，右边错开的真头会被并进去。
pub(crate) fn drop_buried_acc_heads(f: &PageFrame, all: &mut Vec<(super::heads::Head, Option<super::stems::Stem>)>) -> Vec<(usize, Unit, Acc)> {
    use super::heads::HeadKind;
    let doubt = |h: &super::heads::Head| h.kind != HeadKind::Filled || h.score < ACC_HEAD_LIKE;
    let mut found: Vec<(usize, Unit, Acc)> = Vec::new();
    for (h, st) in all.iter() {
        let sp = f.staves[h.staff].space();
        if st.is_none() || !doubt(h) || found.iter().any(|(si, u, _)| *si == h.staff && holds(&u.rect, h.x, h.y)) {
            continue;
        }
        if let Some((u, k)) = buried_acc(f, h, sp) {
            if std::env::var_os("OMR_DBG").is_some() {
                let r = u.rect;
                eprintln!("埋着的记号 {k:?} 谱行{} 头{:.0},{:.0} {:?} {:.2} 框{:.0},{:.0} {:.2}×{:.2}", h.staff, h.x, h.y, h.kind, h.score, r.x, r.y, r.w / sp, r.h / sp);
            }
            found.push((h.staff, u, k));
        }
    }
    all.retain(|(h, _)| !(doubt(h) && found.iter().any(|(si, u, _)| *si == h.staff && holds(&u.rect, h.x, h.y))));
    found
}

fn holds(r: &Rect, x: f64, y: f64) -> bool {
    (r.x..=r.right()).contains(&x) && (r.y..=r.bottom()).contains(&y)
}

/// 切记号的窗宽（格）。
const BURIED_W: (f64, f64) = (0.7, 1.2);
/// 窗边那一列的墨最多多长（格）：容得下粘着的一个头（一格）或几截加线，容不下杠连着头、一摞头。分真假主要靠
/// [`BURIED_LEGS`] 与 [`thin_tips`]，这里收到只容加线的厚度会漏掉紧贴着头的记号。
const BURIED_EDGE: f64 = 1.3;
/// 切出来至少多高（格）：升号、还原号的竖笔都近三格；断了一截的不收。
const BURIED_H: f64 = 2.4;

/// 记号两根竖笔隔多远算到头（格）：不到大半个头宽。二分头叠着时两侧的壁也各连成一根通高的竖笔，隔的是一整个头宽。
const BURIED_LEGS: f64 = 0.7;

/// 切条的上下两头都只有竖笔梢：升号、还原号的竖笔都探出横笔之外；一头是符头的圆顶、圆底时那里是一整排宽墨。
fn thin_tips(f: &PageFrame, r: &Rect, sp: f64) -> bool {
    let (x0, x1) = (r.x as i64, r.right() as i64 - 1);
    let widest = |y: i64| {
        let (mut best, mut run) = (0, 0);
        for x in x0..=x1 {
            run = if f.ink.at(x, y) == INK { run + 1 } else { 0 };
            best = best.max(run);
        }
        best as f64
    };
    let (a, b) = ((0.15 * sp).round() as i64, (0.35 * sp).round() as i64);
    let thin = |rows: std::ops::RangeInclusive<i64>| rows.into_iter().all(|y| widest(y) <= 0.45 * sp);
    thin(r.y as i64 + a..=r.y as i64 + b) && thin(r.bottom() as i64 - 1 - b..=r.bottom() as i64 - 1 - a)
}

/// 头心周围的墨里有没有一个升号或还原号；几个窗都切得出的取两边墨最少的（见 [`drop_buried_acc_heads`]）。
fn buried_acc(f: &PageFrame, h: &super::heads::Head, sp: f64) -> Option<(Unit, Acc)> {
    let s = &f.staves[h.staff];
    let (iw, ih) = (f.ink.w, f.ink.h);
    let (y0, y1) = ((h.y - 3.4 * sp).max(0.0), (h.y + 3.4 * sp).min(ih as f64 - 1.0));
    let mut ids: Vec<i32> = Vec::new();
    for y in (h.y - sp).max(0.0) as usize..=((h.y + sp) as usize).min(ih - 1) {
        for x in (h.x - 0.5 * sp).max(0.0) as usize..=((h.x + 0.5 * sp) as usize).min(iw - 1) {
            let l = f.labels[y * iw + x];
            if l > 0 && !ids.contains(&l) {
                ids.push(l);
            }
        }
    }
    let gap = ((ACC_SLIT * sp).round() as i64).max(2);
    let mut best: Option<(i64, Unit, Acc)> = None;
    for w in (BURIED_W.0 * sp).round() as i64..=(BURIED_W.1 * sp).round() as i64 {
        for l in (h.x - w as f64 + 0.15 * sp).ceil() as i64..=(h.x - 0.15 * sp).floor() as i64 {
            if l < 0 || (l + w) as usize >= iw {
                continue;
            }
            let mut u = single(s, Rect::new(l as f64, y0, w as f64, y1 - y0), 0, 0.0);
            u.ids = ids.clone();
            let Some(u) = clip_rows(f, s, &u, h.y, gap) else { continue };
            if u.rect.h < BURIED_H * sp {
                continue;
            }
            let edge = |x: i64| column(f, &u, x).map_or(0, |(_, _, run)| run as i64);
            let (a, b) = (edge(l), edge(l + w - 1));
            if a.max(b) as f64 > BURIED_EDGE * sp || best.as_ref().is_some_and(|q| q.0 <= a + b) {
                continue;
            }
            let Some(k) = acc_kind(f, &u, sp).filter(|k| *k != Acc::Flat) else { continue };
            let st = stems(f, &u, 0.5);
            let mid = |t: &(i64, i64, i64, i64)| (t.0 + t.1) as f64 / 2.0;
            if st.len() >= 2 && mid(&st[st.len() - 1]) - mid(&st[0]) <= BURIED_LEGS * sp && thin_tips(f, &u.rect, sp) {
                best = Some((a + b, u, k));
            }
        }
    }
    best.map(|(_, u, k)| (u, k))
}

/// 形状端正的附点：各点的中心与宽高（相对线距）。
fn clean_dots(f: &PageFrame, si: usize, x_from: f64) -> Vec<Dot> {
    let s = &f.staves[si];
    let sp = s.space();
    let (lo, hi) = band(f, si);
    let mut out = Vec::new();
    for b in &f.blobs {
        let (w, h) = (b.rect.w / sp, b.rect.h / sp);
        let (cx, cy) = (b.rect.x + b.rect.w / 2.0, b.rect.y + b.rect.h / 2.0);
        if cx < x_from || cx > s.right || cy < lo || cy >= hi || w < DOT_SIZE.0 || w > DOT_SIZE.1 || h < DOT_SIZE.0 || h > DOT_SIZE.1 {
            continue;
        }
        // 线距十几像素的扫描件上点只有四到七像素大，圆点会印扁一像素：端正落在谱表间心的容这一像素。
        // 不看位置、凡扁或竖长的小块都容试过：新编成批把字的笔画、碎屑认成附点
        let pos = s.pos(cx, cy);
        let centred = (0.0..=8.0).contains(&pos) && (pos - space_of(pos)).abs() <= DOT_CENTRED;
        let flat = if centred { (w - 1.0 / sp) / h } else { w / h };
        if w / h < DOT_ASPECT.0 || flat > DOT_ASPECT.1 || (b.area as f64) < DOT_FILL * b.rect.w * b.rect.h {
            continue;
        }
        out.push(Dot { x: cx, y: cy, w, h });
    }
    out
}

struct Dot {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// 离这个位置最近的间。
fn space_of(pos: f64) -> f64 {
    ((pos - 1.0) / 2.0).round() * 2.0 + 1.0
}

/// 一页的附点：先收形状端正的；再拿本页端正的点作尺子（离头多远、多大），补上印得不端正的（[`worn_dots`]）。
///
/// `row_k`：各行的符头比本页正文小多少（正文 1），碎屑的尺子跟着折。
pub fn page_dots(f: &PageFrame, from_of: impl Fn(usize) -> f64, row_k: &[f64], rows: &mut [RowNotes]) {
    let clean: Vec<Vec<Dot>> = (0..rows.len()).map(|si| clean_dots(f, si, from_of(si))).collect();
    let mut seen: Vec<(f64, f64, f64)> = Vec::new();
    for (si, (row, dots)) in rows.iter().zip(&clean).enumerate() {
        let s = &f.staves[si];
        for d in dots {
            let pos = s.pos(d.x, d.y);
            if (pos - space_of(pos)).abs() > DOT_CENTRED {
                continue;
            }
            let near = row.chords.iter().flat_map(|c| &c.heads).filter(|h| (pos - h.pos as f64).abs() <= DOT_NEAR_HEAD).map(|h| (d.x - h.x) / s.space()).filter(|dx| (DOT_DX.0..=DOT_DX.1).contains(dx)).min_by(f64::total_cmp);
            seen.extend(near.map(|dx| (dx, d.w / row_k[si], d.h / row_k[si])));
        }
    }
    let counted = seen.len();
    // 一页没几个端正的点（粗线的扫描件上点都粘着谱线）：拿制谱的惯例尺寸补足，别整页都不查
    seen.resize(counted.max(WORN_MIN_SEEN), DOT_NORM);
    let median = |k: fn(&(f64, f64, f64)) -> f64| {
        let mut v: Vec<f64> = seen.iter().map(k).collect();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let ruler = (median(|d| d.0), median(|d| d.1), median(|d| d.2));
    if std::env::var_os("OMR_DOT_DEBUG").is_some() {
        eprintln!("附点尺子 {counted} 个 {ruler:?}");
    }
    for (si, (row, dots)) in rows.iter_mut().zip(&clean).enumerate() {
        let speck = |d: &&Dot| counted >= WORN_MIN_SEEN && d.w < SPECK * row_k[si] * ruler.1 && d.h < SPECK * row_k[si] * ruler.2;
        let at: Vec<(f64, f64)> = dots.iter().filter(|d| !speck(d)).map(|d| (d.x, d.y)).collect();
        attach_dots(&f.layout, si, row, at.iter().copied());
        let worn = worn_dots(f, si, row, (ruler.0, ruler.1 * row_k[si], ruler.2 * row_k[si]));
        if !worn.is_empty() {
            for r in row.rests.iter_mut() {
                r.dots = 0;
            }
            attach_dots(&f.layout, si, row, at.into_iter().chain(worn));
        }
    }
}

/// 印得不端正的附点（出中心，竖向归到间心）：网点印刷的淡点占不满包围盒，压着谱线的点带着去线剩下的一截、成竖长块。
/// 单看形状和碎屑分不开，但一份谱上附点离头的距离、大小都是定的：没有附点的头右边，正好在本页附点的位置上
/// （[`WORN_DX`]）、与本页附点一般宽、盖着该有点的那个间心的才算。
fn worn_dots(f: &PageFrame, si: usize, row: &RowNotes, (dx, w0, h0): (f64, f64, f64)) -> Vec<(f64, f64)> {
    let s = &f.staves[si];
    let sp = s.space();
    let mut out = Vec::new();
    for b in &f.blobs {
        let (w, h) = (b.rect.w / sp, b.rect.h / sp);
        if w < w0 * WORN_W.0 || w > w0 * WORN_W.1 || h < h0 * WORN_W.0 || h > h0 + WORN_TALL || (b.area as f64) < WORN_FILL * b.rect.w * b.rect.h {
            continue;
        }
        let x = b.rect.x + b.rect.w / 2.0;
        let (top, bottom) = (s.pos(x, b.rect.y), s.pos(x, b.rect.y + b.rect.h));
        let hit = row.chords.iter().filter(|c| c.dots == 0).flat_map(|c| &c.heads).find_map(|hd| {
            let space = if hd.pos.rem_euclid(2) == 0 { hd.pos - 1 } else { hd.pos };
            let c = space as f64;
            let covers = top < c && c < bottom && ((top + bottom) / 2.0 - c).abs() <= WORN_OFF;
            (covers && ((x - hd.x) / sp - dx).abs() <= WORN_DX).then_some(c - (top + bottom) / 2.0)
        });
        if let Some(off) = hit {
            out.push((x, b.rect.y + b.rect.h / 2.0 + off * sp / 2.0));
        }
    }
    out
}

/// 竖笔与肚子横着裂开、各成一块的降号：一根细竖笔（记号那么高、不宽过 [`TORN_STEM`]），右边隔着不到 [`TORN_GAP`] 紧跟着一块
/// 约一格高的墨、下沿与竖笔齐平（差不过 [`TORN_FOOT`]）。并起来还要读得出是降号才算。
fn torn_flats(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, units: &[Unit], sp: f64) -> Vec<Unit> {
    let mut out = Vec::new();
    for a in units.iter().filter(|a| (1.6..=3.0).contains(&a.h(sp)) && a.w(sp) <= TORN_STEM) {
        let bowl = units.iter().find(|b| {
            let gap = (b.rect.x - a.rect.right()) / sp;
            (0.0..=TORN_GAP).contains(&gap) && (0.6..=1.4).contains(&b.h(sp)) && (0.3..=0.9).contains(&b.w(sp)) && (b.rect.bottom() - a.rect.bottom()).abs() <= TORN_FOOT * sp
        });
        let Some(b) = bowl else { continue };
        let u = merged(s, a, b);
        if acc_kind(f, &u, sp) == Some(Acc::Flat) {
            out.push(u);
        }
    }
    out
}

/// 竖笔磨成一列碎段的降号：肚子（[`CRUMB_BOWL`]，比符头高、比符头窄）自成一块，左缘上方一竖排几截细墨，截与截之间隔着几像素，
/// 单看哪一截都小得像碎屑。从肚子起往上，把左缘那一竖条里够得着的（断口不过 [`CRUMB_GAP`]）逐截接上；并起来还要读得出是降号才算。
fn crumbled_flats(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, (x0, x1): (f64, f64), (lo, hi): (f64, f64)) -> Vec<Unit> {
    let sp = s.space();
    let mut out = Vec::new();
    for b in f.blobs.iter().filter(|b| b.cx >= x0 && b.cx <= x1 && b.cy >= lo && b.cy < hi) {
        if !(CRUMB_BOWL.0 .0..=CRUMB_BOWL.0 .1).contains(&(b.rect.w / sp)) || !(CRUMB_BOWL.1 .0..=CRUMB_BOWL.1 .1).contains(&(b.rect.h / sp)) {
            continue;
        }
        let strip = (b.rect.x - TORN_GAP * sp - TORN_STEM * sp, b.rect.x + TORN_STEM * sp);
        let bits: Vec<_> = f.blobs.iter().filter(|c| c.id != b.id && c.rect.w <= TORN_STEM * sp && c.rect.x >= strip.0 && c.rect.right() <= strip.1 && c.rect.bottom() <= b.rect.bottom() + TORN_FOOT * sp).collect();
        let mut u = single(s, b.rect, b.id as i32, b.area as f64);
        while let Some(c) = bits.iter().find(|c| !u.ids.contains(&(c.id as i32)) && c.rect.bottom() >= u.rect.y - CRUMB_GAP * sp) {
            u = merged(s, &u, &single(s, c.rect, c.id as i32, c.area as f64));
        }
        if u.ids.len() > 1 && acc_kind(f, &u, sp) == Some(Acc::Flat) {
            out.push(u);
        }
    }
    out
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

/// 头在上下加线上（音级 0 是第一线、8 是第五线）。
fn on_ledger(pos: i32) -> bool {
    !(-1..=9).contains(&pos)
}

/// 记号贴上了头（还原号右竖笔碰着和弦最低的头、升号右竖笔碰着一串十六分的末一个头）：和头连成一块，块里含着头。
/// 从头左缘 `edge` 往左找在头那一高（头心 `hy` 上下 [`FUSED_BAND`] 格）没有本块墨的列——与前一个音之间的空当
/// （整列空不了：上方常有杠横过去），两者之间切一条下来、竖向只留连着头那一高的一段（甩掉杠），像个记号、认得出才算。
/// 往左最多找 [`FUSED_REACH`] 格（找不着空当是记号与前面也连着，或者根本不是记号）；条至少 [`FUSED_W`] 格宽（窄了是头左边伸出的干、杠头之类）。
/// 前一个音朝上的干横过这一高、记号的横笔又碰着它的（一串十六分里的升号），照空当切不出来时那根干（`stems`）就当空当：条从干右边起。
fn fused_acc(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, u: &Unit, edge: f64, hy: f64, stems: &[i64], ledger: bool, sp: f64) -> Option<(Unit, Acc)> {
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
    let wall = stems.iter().copied().filter(|&x| x >= gap.unwrap_or(reach) - thick && x + thick < right).max();
    if let Some(got) = wall.and_then(|w| strip(w + thick)) {
        return Some(got);
    }
    // 加线上的头：记号两边都被加线连着（左边是前一个音的加线，右边是自己头的），这一高没有一列是空的。
    // 只剩一条加线那么厚的墨的列就当空当，记号从两截加线之间切出来
    if !ledger {
        return None;
    }
    let slim = (f.unit.thick * LEDGER_SLIM).ceil() as usize;
    let bare = |x: i64| x < 0 || (ya..=yb).filter(|&y| u.ids.contains(&f.labels[y as usize * f.ink.w + x as usize])).count() <= slim;
    let end = (reach..right).rev().find(|&x| !bare(x))?;
    let start = (reach..end).rev().find(|&x| bare(x))? + 1;
    strip_to(start, end + 1)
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
            let r = Rect::new(u.rect.x, top as f64, u.rect.w, (y1 - y0 - d) as f64);
            return clip_rows(f, s, &Unit { rect: r, ..u.clone() }, r.cy(), 1);
        }
    }
    None
}

/// 一个临时记号（外框 `r`、指着的音级 `pos`）挂到它右边紧挨着、音级对得上的头。两种证据共用；挂上了回那个和弦的下标。
pub fn attach_acc(row: &mut RowNotes, r: Rect, pos: f64, kind: Acc, sp: f64) -> Option<usize> {
    let fits: Vec<(f64, f64, usize, usize)> = row
        .chords
        .iter()
        .enumerate()
        .flat_map(|(ci, c)| c.heads.iter().enumerate().map(move |(hi, h)| (ci, hi, h)))
        .map(|(ci, hi, h)| ((h.x - HEAD_HALF * sp - r.right()) / sp, (h.pos as f64 - pos).abs(), ci, hi))
        .filter(|&(gap, off, _, _)| off <= ACC_POS_TOL && gap >= ACC_GAP.0 && gap <= ACC_GAP.1)
        .collect();
    // 先挑近的；与最近的只差一个头宽（错开的二度、并排的两个声部，两个头都在容差里）的几个里再挑音级对得最准的。
    // 音级不许越过近的去挑：加线区音级量偏大半级，密排的十六分里记号会越过自己的头挂到下一个音上
    let near = fits.iter().map(|f| f.0).reduce(f64::min)?;
    let key = |f: &(f64, f64, usize, usize)| (f.1 > 0.5) as u8 as f64 * 100.0 + f.0;
    let best = fits.iter().filter(|f| f.0 <= near + ACC_SIDE).min_by(|a, b| key(a).total_cmp(&key(b)));
    let &(_, _, ci, hi) = best?;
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
pub fn attach_acc_stacked(row: &mut RowNotes, placed: &mut Vec<(usize, Rect)>, loose: Vec<(Rect, f64, Acc)>, sp: f64) -> Vec<(Rect, f64, Acc)> {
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
fn stacked_fused(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, row: &mut RowNotes, placed: &mut Vec<(usize, Rect)>, used: &[i32], sp: f64) {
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
            let u = single(s, Rect::new(b.rect.x, top, b.rect.w, bot - top), id, b.area as f64);
            let Some((p, kind)) = fused_acc(f, s, &u, (x + 1) as f64, hy, &[], false, sp) else { continue };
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
fn whole_beside(row: &mut RowNotes, placed: &[(usize, Rect)], sp: f64) {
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
/// 一个和弦里各头的点上下排成一列，点数 = 同一个间里横排着几个（重合的点只算一个）。反复记号的两点（紧挨着带反复点的小节线）不算。
/// 同一拍点上两个声部各成和弦、共用一列点，点归谁见 [`share_dots`]。两种证据共用。
pub fn attach_dots(f: &crate::page::Layout, si: usize, row: &mut RowNotes, dots: impl Iterator<Item = (f64, f64)>) {
    let s = &f.staves[si];
    let sp = s.space();
    let repeat = |x: f64| f.bars.get(si).is_some_and(|bs| bs.iter().any(|b| (b.repeat_left && b.x > x && b.x - x < REPEAT_NEAR * sp) || (b.repeat_right && b.x < x && x - b.x < REPEAT_NEAR * sp)));
    // 每列（以最近的头的 x 为准）收到的点所在的间
    let mut columns: Vec<(f64, Vec<i32>)> = Vec::new();
    let mut seen: Vec<(f64, f64)> = Vec::new();
    for (cx, cy) in dots {
        if repeat(cx) || seen.iter().any(|&(x, y)| (x - cx).abs() < DOT_SAME * sp && (y - cy).abs() < DOT_SAME * sp) {
            continue;
        }
        seen.push((cx, cy));
        let mut pos = s.pos(cx, cy);
        if (pos - space_of(pos)).abs() > DOT_IN_SPACE {
            // 谱线弯了、线距外推偏了的地方（多在加线上），头与点一起偏离格点：改照最近那个头偏了多少校正
            let near = row.chords.iter().flat_map(|c| &c.heads).filter(|h| (DOT_DX.0..=DOT_DX.1).contains(&((cx - h.x) / sp)) && (pos - h.pos as f64).abs() <= DOT_NEAR_HEAD + 1.0);
            let Some(h) = near.min_by(|a, b| b.x.total_cmp(&a.x)) else { continue };
            pos -= s.pos(h.x, h.y) - h.pos as f64;
            if (pos - space_of(pos)).abs() > DOT_IN_SPACE {
                continue;
            }
        }
        let space = space_of(pos);
        // 最近的头
        let near = row.chords.iter().flat_map(|c| &c.heads).filter(|hd| (pos - hd.pos as f64).abs() <= DOT_NEAR_HEAD).map(|hd| (cx - hd.x) / sp).filter(|dx| (DOT_DX.0..=DOT_DX.1).contains(dx)).min_by(f64::total_cmp);
        if let Some(dx) = near {
            let x = cx - dx * sp;
            match columns.iter_mut().find(|(o, _)| (o - x).abs() < DOT_COLUMN * sp) {
                Some((_, v)) => v.push(space as i32),
                None => columns.push((x, vec![space as i32])),
            }
            continue;
        }
        if let Some(r) = row.rests.iter_mut().find(|r| {
            let dx = (cx - (r.rect.0 + r.rect.2)) / sp;
            dx >= REST_DOT_DX.0 && dx <= REST_DOT_DX.1 && cy >= r.rect.1 - REST_DOT_DY * sp && cy <= r.rect.1 + r.rect.3 + REST_DOT_DY * sp
        }) {
            r.dots = (r.dots + 1).min(2);
        }
    }
    for c in row.chords.iter_mut() {
        c.dots = 0;
    }
    for (x, spaces) in columns {
        let heads: Vec<(usize, i32)> = row.chords.iter().enumerate().flat_map(|(ci, c)| c.heads.iter().filter(|h| (h.x - x).abs() < DOT_COLUMN * sp).map(move |h| (ci, h.pos))).collect();
        for (space, i) in share_dots(&heads.iter().map(|h| h.1).collect::<Vec<_>>(), &spaces) {
            let n = spaces.iter().filter(|s| **s == space).count().min(2) as u8;
            // 两声部共用一个头：同时值的两个音都附点；时值不同的归长的那个
            let shared: Vec<usize> = heads.iter().filter(|h| h.1 == heads[i].1).map(|h| h.0).collect();
            let longest = shared.iter().map(|&ci| row.chords[ci].ntype()).min_by_key(|&t| t as u8);
            for ci in shared {
                if Some(row.chords[ci].ntype()) == longest {
                    row.chords[ci].dots = row.chords[ci].dots.max(n);
                }
            }
        }
    }
}

/// 一列点（各在哪个间）归同一拍点上的哪些头（音级），出（间，头的下标）。先各归各位：间里的头要同高的点，线上的头要上面那个间的点；
/// 余下的点给还没有点的头（线上的头点在下面那个间：两声部的低声部、密集和弦让位）；再余下的归最近的头。
/// 原先每个点只归横向最近的头，两声部的头同在一列时点全落到先列出的那个和弦。
fn share_dots(heads: &[i32], spaces: &[i32]) -> Vec<(i32, usize)> {
    let mut left: Vec<i32> = spaces.to_vec();
    left.sort_unstable();
    left.dedup();
    let mut out: Vec<(i32, usize)> = Vec::new();
    let want = |p: i32| if p.rem_euclid(2) == 0 { p - 1 } else { p };
    left.retain(|&d| match heads.iter().position(|&p| want(p) == d) {
        Some(i) => {
            out.push((d, i));
            false
        }
        None => true,
    });
    for d in left {
        let near = |i: &usize| (heads[*i] - d).abs() <= 1;
        let free = (0..heads.len()).filter(near).find(|&i| !out.iter().any(|o| heads[o.1] == heads[i]));
        if let Some(i) = free.or_else(|| (0..heads.len()).min_by_key(|&i| (heads[i] - d).abs())) {
            out.push((d, i));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 附点分给同拍点的头() {
        // 头在间上（奇数位）点就在同一间；头在线上（偶数位）点在上一间
        assert_eq!(share_dots(&[3], &[3]), [(3, 0)]);
        assert_eq!(share_dots(&[4], &[3]), [(3, 0)]);
        // 两声部各一个点：各归各的头
        let mut two = share_dots(&[1, 6], &[1, 5]);
        two.sort_unstable();
        assert_eq!(two, [(1, 0), (5, 1)]);
        // 下方声部的点写在线下那一间：上面的头已有自己的点，这个点归另一个
        let mut low = share_dots(&[3, 6], &[3, 7]);
        low.sort_unstable();
        assert_eq!(low, [(3, 0), (7, 1)]);
    }
}
