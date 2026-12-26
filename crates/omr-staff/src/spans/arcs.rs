//! 弧（圆滑线 / 延音线）：拱着的细笔画，两端各挂一个和弦；行首、行尾只挂得上一端的是跨行的半条。
use super::Piece;
use crate::attrs::RowAttrs;
use crate::notes::{Chord, RowNotes};
use crate::frame::ink::{Probe, INK};
use crate::page::Layout;
use dolce_omr_core::sheet::staff::Staff;

/// 弧的宽度下限、拱高下限（相对线距）；拱高还不得低于宽的这么多、不得高过宽的这么多（延长记号的拱又短又高）。
/// 「不低于宽的这么多」防的是微斜的直线（歌词延长线、松叶的臂）；矢量曲线对象（[`Piece::curve`]）本身画成曲线，不受它限：
/// Guitar Pro 转曲 PDF 跨两小节的全音符延音线宽三十多格、拱高只半格（宽的 1.5%）。
pub(crate) const MIN_W: f64 = 1.1;
pub(crate) const MIN_ARCH: f64 = 0.15;
const ARCH_PER_W: f64 = 0.03;
/// 拱高到了这么多（相对线距）就不再与宽比：微斜的直线、松叶的臂鼓不出这么多，罩着几小节的长弧却常不到宽的 3%。
const ARCH_SURE: f64 = 1.5;
/// 从上一行接来的半条弧挤在行首区与第一个音之间，横向压窄、拱高照旧，拱高与宽之比放宽到这么多。
const STUB_ARCH_PER_W: f64 = 1.0;
const ARCH_MAX_PER_W: f64 = 0.45;
/// 倚音连主音的小弧拱高与宽之比的上限：两头挨得近，画得比半圆（0.5）还深一点。
const GRACE_ARCH_PER_W: f64 = 0.65;
/// 背面（不朝拱的一侧）鼓出不过这么多（相对线距）与拱高的这么多。
const BACK_MAX: f64 = 0.12;
pub(crate) const BACK_PER_ARCH: f64 = 0.3;
/// 墨厚（各列中位）不过这么多（相对线距）；两端连线的斜率上限；拱顶不在最外这一截里。
pub(crate) const THICK_MAX: f64 = 0.32;
const THICK_CURVE: f64 = 0.5;
/// 位图上厚过 [`THICK_MAX`] 的弧，拱高、宽要到厚的这么多倍（数字、力度字的笔画碎片也拱，但又短又粗，厚是宽的两成多）。
const ARCH_PER_THICK: f64 = 1.5;
const W_PER_THICK: f64 = 8.0;
const SLOPE_MAX: f64 = 1.2;
const SLOPE_MAX_CROSS: f64 = 2.2;
const PEAK_EDGE: f64 = 0.12;
/// 挂端：弧端在和弦左 / 右多远以内（相对线距；起端在头心稍右、止端在头心稍左是常态）。
const END_OUT: f64 = 1.0;
const END_IN: f64 = 2.0;
const END_BIAS: f64 = 0.6;
/// 符头半宽（相对线距）。
const HEAD_HALF: f64 = 0.6;
/// 单个符尾的宽（相对线距）：起在朝上的符尾音上方的弧从符尾右边起笔。
const FLAG_W: f64 = 1.0;
/// 弧起笔在朝上的干左边这么远（相对线距）、又低过干端，就不是从这个音起的。
const STEM_LEFT: f64 = 0.4;
/// 描空心头的外圈时两端离头心的横向上限（相对线距；全音符头宽一点八格上下）。
const HEAD_W: f64 = 1.1;
/// 弧端离和弦（各头、干端）纵向不过这么多（相对线距）；宽弧躲中间高/低音时端头离得更远。
const END_DY: f64 = 2.6;
const END_DY_WIDE: f64 = 4.5;
const END_DY_CROSS: f64 = 7.5;
const WIDE_W: f64 = 7.0;
/// 弧端正落在符头的正上（下）方（横向不出符头半宽）、朝着它的，隔这么远也是它（相对线距）：琶音低音上空起笔的弧、大谱表两行之间的弧。
const OVER_DY: f64 = 6.0;
/// 纵向距离在花费里的份量；正上（下）方的那个头纵向远一点不算什么，份量轻些。
const DY_COST: f64 = 0.4;
const DY_COST_OVER: f64 = 0.2;
/// 位图上弧端跑到了头的背面（朝上拱的弧起在头的下面）的添这么多花费：多半是正对着的另一个音的。
const FACE_COST: f64 = 0.2;
/// 弧端离符头心纵向不过这么多（相对线距）是贴着它画的（见 [`beam_head`]）。
const HEAD_NEAR: f64 = 1.75;
/// 一条笔画有这么多列落在某个符头的框里，是那个头的轮廓（空心头的上半圈连着旁边升号的横笔），不是弧。
const IN_HEAD: f64 = 0.5;
/// 止端没挂上、退到左边最后一个和弦（[`arcs`] 里的 `trailing`）：弧端越过小节线这么多格以内还算在这一小节里；花费。
const BAR_SLACK: f64 = 0.8;
const TRAIL_COST: f64 = 5.0;
/// 没挂上音的弧报给用户看：离谱表不过这么远、至少这么宽（相对线距）。
const LOOSE_OFF: f64 = 4.0;
const LOOSE_W: f64 = 2.0;
/// 跨谱表弧两端朝另一行谱方向的高差下限（相对线距）。
const CROSS_RISE: f64 = 2.0;
/// 跨行的半条：空着的那一端要越过本行最外的和弦这么多、离谱表端不过这么多（相对线距）。
const OPEN_PAST: f64 = 0.8;
const OPEN_EDGE: f64 = 3.5;
/// 位图上画到行尾的弧一直画到谱表右端（离它不过这么多，相对线距），正文里收住的弧不会：靠这个认「罩着行末几个音、跨到下一行」的弧。
const TO_EDGE: f64 = 0.5;

/// 指认一个和弦：它的 x 与最上面那个头的 y（同一拍点上下两个声部各带干的两个和弦 x 相同）；
/// 弧端落在它前面的倚音上时 `grace` 是第几个倚音（[`Chord::graces`] 的下标，只有矢量页给）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChordRef {
    pub x: f64,
    pub y: f64,
    pub grace: Option<usize>,
}

impl ChordRef {
    pub(super) fn of(c: &Chord) -> Self {
        ChordRef { x: c.x, y: c.heads[0].y, grace: None }
    }

    fn at(chords: &[Chord], at: At) -> Self {
        ChordRef { grace: at.grace, ..Self::of(&chords[at.chord]) }
    }
}

/// 一条弧。
#[derive(Clone, Debug, PartialEq)]
pub struct Arc {
    pub staff: usize,
    /// 止端所在谱行（同谱行弧与 `staff` 相同；跨谱表弧为另一行）。
    pub end_staff: usize,
    /// 两端（像素）。
    pub a: (f64, f64),
    pub b: (f64, f64),
    /// 朝上拱（画在音的上方）。
    pub above: bool,
    /// 起端、止端挂的和弦；空着的一端是跨行的（弧画到行尾 / 从行首来）。
    pub start: Option<ChordRef>,
    pub end: Option<ChordRef>,
}

/// 和弦纵向占的几处（各头、干端）里离 `y` 最近的距离。
fn dy_to(c: &Chord, y: f64) -> f64 {
    let tips = c.stem.iter().flat_map(|s| [s.top as f64, s.bottom as f64]);
    c.heads.iter().map(|h| h.y).chain(tips).map(|v| (v - y).abs()).fold(f64::MAX, f64::min)
}

/// 弧端挂在哪：第几个和弦，或它前面的第几个倚音。
#[derive(Clone, Copy)]
struct At {
    chord: usize,
    grace: Option<usize>,
}

/// 弧端可以落的一处：和弦（心在 `x`）或它前面的倚音。
struct Spot {
    at: At,
    x: f64,
    dy: f64,
    /// 弧端在它朝弧那一侧（宽弧离得远时要；不要求时为真）。
    facing: bool,
    /// 弧端就在它朝弧那一侧（不管要不要求）。
    faced: bool,
    /// 弧端在它正上（下）方、朝弧那一侧。
    over: bool,
}

/// 弧的一端 `(x, y)` 在这一行里挂哪个和弦：回 `(挂处, 花费)`。`start`：起端（和弦在弧端左边一点）。
/// `above`：弧朝上拱；`faced`：只收在它朝弧那一侧的和弦。
/// `exact`：矢量曲线对象，端点就是画的端点——横向按离符头边缘多远算（碰着哪个头就是哪个），倚音也算一处；
/// 位图描出来的端头常短一截，照「起端在头心稍右、止端在头心稍左」的常态偏着算。
fn anchor_with(st: &Staff, chords: &[Chord], (x, y): (f64, f64), start: bool, out: f64, max_dy: f64, above: bool, faced: bool, exact: bool) -> Option<(At, f64)> {
    let sp = st.space();
    // 从符头边缘量起的，容差也从边缘算（起端早于符头的弧，左边隔着一个干很长的音时不会让给它的干端）
    let out = if exact { out + HEAD_HALF } else { out };
    let (lo, hi) = if start { (x - END_IN * sp, x + out * sp) } else { (x - out * sp, x + END_IN * sp) };
    let want = if start { x - END_BIAS * sp } else { x + END_BIAS * sp };
    let toward = |hy: f64| if above { y < hy } else { y > hy };
    let facing = |hy: f64| !faced || toward(hy);
    let over = |hx: f64, dy: f64, hy: f64| toward(hy) && (hx - x).abs() <= HEAD_HALF * sp && dy <= if exact { END_DY_WIDE } else { OVER_DY } * sp;
    // 位图的起端画在干端那一侧时对着干端，不对着头（朝上的干在头右边大半个头宽，对着头量会让给下一个密排的音）；单个的符尾还要让过去
    let at_tip = |c: &Chord| {
        // 只管起端：止端照样对着朝下的干端量过，密排的八分音符里弧都让给了下一个音，新编净亏，撤了
        let s = c.stem.filter(|s| start && !exact && above == s.up)?;
        Some(s.x as f64 + if s.up && c.tails > 0 && !c.beamed { FLAG_W * sp } else { 0.0 })
    };
    // 朝上拱的弧起在干朝上的音上，起笔在干端之上；起笔落在干的左边、又低过干端的，是从前一个音（多半带着符尾，起笔让到符尾右边）来的；
    // 贴着这个音自己的头起笔的（和弦上方的延音线）不算
    let blocked = |c: &Chord| start && !exact && above && c.stem.is_some_and(|s| s.up && x < s.x as f64 - STEM_LEFT * sp && y > s.top as f64 && y < s.bottom as f64) && !c.heads.iter().any(|h| (h.x - x).abs() <= HEAD_HALF * sp && (h.y - y).abs() <= HEAD_NEAR * sp);
    let mains = chords.iter().enumerate().filter(|(_, c)| !blocked(c)).map(|(i, c)| Spot { at: At { chord: i, grace: None }, x: at_tip(c).filter(|t| (t - x).abs() < (c.x - x).abs()).unwrap_or(c.x), dy: dy_to(c, y), facing: c.heads.iter().any(|h| facing(h.y)), faced: c.heads.iter().any(|h| toward(h.y)), over: c.heads.iter().any(|h| over(c.x, dy_to(c, y), h.y)) });
    let graces = chords.iter().enumerate().filter(|_| exact).flat_map(|(i, c)| c.grace_x.iter().zip(&c.graces).enumerate().map(move |(k, (&gx, g))| (At { chord: i, grace: Some(k) }, gx, g))).filter_map(|(at, gx, g)| {
        let near = g.iter().map(|&(pos, _)| st.y_of(gx, pos as f64)).min_by(|a, b| (a - y).abs().total_cmp(&(b - y).abs()))?;
        Some(Spot { at, x: gx, dy: (near - y).abs(), facing: facing(near), faced: toward(near), over: over(gx, (near - y).abs(), near) })
    });
    let dx = |s: &Spot| if exact { ((s.x - x).abs() - HEAD_HALF * sp).max(0.0) } else if s.over { (s.x - (x + want) / 2.0).abs() } else { (s.x - want).abs() };
    mains
        .chain(graces)
        // 端点正落在符头的正上（下）方的（和弦的弧连高音，收在下一拍低音的上空），隔得远一点也是它
        .filter(|s| {
            s.x >= lo && s.x <= hi && (s.over || (s.dy <= max_dy * sp && (s.dy <= END_DY * sp || s.facing)))
        })
        .map(|s| (s.at, (dx(&s) + if s.over && !exact { DY_COST_OVER } else { DY_COST } * s.dy) / sp + if exact || s.faced { 0.0 } else { FACE_COST }))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

fn anchor(st: &Staff, chords: &[Chord], p: (f64, f64), start: bool, wide: bool, above: bool, exact: bool) -> Option<(At, f64)> {
    anchor_with(st, chords, p, start, END_OUT, END_DY, above, false, exact)
        .or_else(|| wide.then(|| anchor_with(st, chords, p, start, END_OUT, END_DY_WIDE, above, true, exact)).flatten())
}

/// 位图上罩着好几个音的弧起在杠组第二个音上的，改记到这一组的头一个音：排版软件把起笔画在头一个音的干右边，
/// 描出来的端头又常叫谱线吃掉一截，量着就离第二个音更近了；长弧从组中间起的写法极少。头一个音离得远的不动；
/// 端头贴着第二个音的符头的（离它不过 [`HEAD_NEAR`]），就是从它起的。
fn beam_head(chords: &[Chord], i: usize, (x, y): (f64, f64), above: bool, sp: f64) -> usize {
    let beam = chords[i].beam;
    if beam == 0 || chords[i].heads.iter().any(|h| (h.y - y).abs() <= HEAD_NEAR * sp) {
        return i;
    }
    let mut before = chords.iter().enumerate().filter(|(_, c)| c.beam == beam && c.x < chords[i].x);
    let (Some((k, c)), None) = (before.next(), before.next()) else { return i };
    let at = c.stem.filter(|s| s.up && above).map_or(c.x, |s| s.x as f64);
    if x - at <= END_IN * sp { k } else { i }
}

/// 矢量曲线的起端可以早于符头、止端可以过了符头一格多（起在低音前面、收在后一拍的空处）。画到行尾、从行首来的那一端不走这条。
fn anchor_loose(st: &Staff, chords: &[Chord], p: (f64, f64), start: bool, wide: bool, above: bool) -> Option<(At, f64)> {
    anchor_with(st, chords, p, start, END_IN, if wide { END_DY_WIDE } else { END_DY }, above, true, true)
}

/// 倚音到主音的弧：矢量曲线对象起端落在倚音、止端落在它的主音上的，记到主音上（[`Chord::grace_slur`]）。
pub fn grace_slurs(f: &Layout, notes: &mut [RowNotes], pieces: &[Piece]) {
    for p in pieces.iter().filter(|p| p.curve) {
        for (si, st) in f.staves.iter().enumerate() {
            let sp = st.space();
            // 倚音挨着主音，弧短而深：两端分别落在倚音与它自己的主音上已是很强的证据，拱高按两端连线的长放宽一档
            if !arch_like_deep(p, sp, SLOPE_MAX_CROSS, true, GRACE_ARCH_PER_W) {
                continue;
            }
            let (a, b) = (p.shape.a, p.shape.b);
            for c in notes[si].chords.iter_mut() {
                let from = c.grace_x.iter().zip(&c.graces).any(|(&gx, g)| {
                    (a.0 - gx).abs() <= END_OUT * sp && a.0 < c.x - HEAD_HALF * sp && g.iter().any(|&(pos, _)| (st.y_of(gx, pos as f64) - a.1).abs() <= END_DY * sp)
                });
                if from && (c.x - b.0).abs() <= (HEAD_HALF + END_OUT) * sp && dy_to(c, b.1) <= END_DY * sp {
                    c.grace_slur = true;
                }
            }
        }
    }
}

/// 挤窄的延音线：两个紧挨着的符头之间放不下正常的弧，排版软件画成一个窄而深的 U / ∩（宽不到 [`MIN_W`]、拱高过宽的
/// [`ARCH_MAX_PER_W`]，过不了 [`arch_like`]）。形状由调用方认（矢量页：单环曲线对象，开口一侧两端到顶、中间只剩底上一层墨），
/// 这里只挂两端：`(x0, x1)` 左右缘、`y` 开口那一侧的边（两端所在高度）、`above` 朝上拱（∩）。
/// 两端挂的必须是本行左右紧邻的两个和弦（中间没有别的拍点），且对象在两者之间——它只在这种挤着的地方出现。
pub fn squeezed_tie(f: &Layout, notes: &[RowNotes], (x0, x1): (f64, f64), y: f64, above: bool) -> Option<Arc> {
    let (a, b) = ((x0, y), (x1, y));
    let cx = (x0 + x1) / 2.0;
    let mut best: Option<(Arc, f64)> = None;
    for (si, st) in f.staves.iter().enumerate() {
        let sp = st.space();
        if y < st.top(cx) - 7.0 * sp || y > st.bottom(cx) + 7.0 * sp {
            continue;
        }
        let chords = &notes[si].chords;
        let (Some((i, ci)), Some((j, cj))) = (anchor(st, chords, a, true, false, above, false), anchor(st, chords, b, false, false, above, false)) else { continue };
        let (xi, xj) = (chords[i.chord].x, chords[j.chord].x);
        let between = chords.iter().any(|c| c.x > xi + 0.3 * sp && c.x < xj - 0.3 * sp);
        if xi < cx && cx < xj && !between && best.as_ref().is_none_or(|o| ci + cj < o.1) {
            best = Some((Arc { staff: si, end_staff: si, a, b, above, start: Some(ChordRef::at(chords, i)), end: Some(ChordRef::at(chords, j)) }, ci + cj));
        }
    }
    best.map(|(arc, _)| arc)
}

/// 位图上挤窄的延音线宽的下限、拱高下限、拱高与宽之比上限（相对线距）。
const TIGHT_W: f64 = 0.7;
const TIGHT_ARCH: f64 = 0.2;
const TIGHT_ARCH_PER_W: f64 = 0.6;

/// 位图上两个紧挨着的同音之间那条窄得不到 [`MIN_W`] 的延音线：形状左右对称、两端差不多高，两端挂的是紧邻的两个和弦、
/// 有一个头同音级。窄笔画里符尾的钩、字的一笔多得很，不同音的不收。
fn tight_tie(f: &Layout, notes: &[RowNotes], p: &Piece) -> Option<Arc> {
    let (sp, w) = (f.unit.space, p.width());
    let (arch, above) = p.shape.arch();
    let ok = !p.curve
        && (TIGHT_W * sp..MIN_W * sp).contains(&w)
        && arch >= TIGHT_ARCH * sp
        && arch <= TIGHT_ARCH_PER_W * w
        && p.shape.back() <= BACK_MAX * sp
        && p.shape.thick <= thick_max(sp)
        && (p.shape.a.1 - p.shape.b.1).abs() <= BACK_MAX * sp
        && (0.3..=0.7).contains(&p.shape.peak);
    if !ok {
        return None;
    }
    let arc = squeezed_tie(f, notes, (p.shape.a.0, p.shape.b.0), (p.shape.a.1 + p.shape.b.1) / 2.0, above)?;
    let of = |r: Option<ChordRef>| notes[arc.staff].chords.iter().find(|c| r.is_some_and(|r| ChordRef::of(c) == r));
    let (a, b) = (of(arc.start)?, of(arc.end)?);
    a.heads.iter().any(|h| b.heads.iter().any(|g| g.pos == h.pos)).then_some(arc)
}

/// 画到行尾的延音线，末音与小节线之间只剩一条缝时画成的小拱：宽的下限（上限是 [`MIN_W`]）、左端离末音头心、右端离谱表右端的范围，
/// 离末音纵向的上限（相对线距）。
const LAST_W: f64 = 0.5;
const LAST_FROM: f64 = 0.4;
const LAST_EDGE: f64 = 1.0;
const LAST_DY: f64 = 1.5;

/// 行尾小节线前那条窄得不到 [`MIN_W`] 的半条延音线：小拱整个在末音右边、贴着谱表右端、与末音差不多高。
/// 朝哪边拱不作数（挤成这样时排版软件换过边），接不接得上由下一行行首来的半条定。
fn last_stub(f: &Layout, notes: &[RowNotes], p: &Piece) -> Option<Arc> {
    let (sp, w) = (f.unit.space, p.width());
    let (arch, above) = p.shape.arch();
    let ok = !p.curve && (LAST_W * sp..MIN_W * sp).contains(&w) && arch >= TIGHT_ARCH * sp && arch <= TIGHT_ARCH_PER_W * w && p.shape.back() <= BACK_MAX * sp && p.shape.thick <= thick_max(sp) && (0.3..=0.7).contains(&p.shape.peak);
    if !ok {
        return None;
    }
    let (a, b) = (p.shape.a, p.shape.b);
    f.staves.iter().enumerate().find_map(|(si, st)| {
        let sp = st.space();
        let c = notes[si].chords.last()?;
        let y = (a.1 + b.1) / 2.0;
        let near = c.heads.iter().any(|h| (h.y - y).abs() <= LAST_DY * sp);
        (near && a.0 >= c.x + LAST_FROM * sp && b.0 <= st.right && b.0 >= st.right - LAST_EDGE * sp).then(|| Arc { staff: si, end_staff: si, a, b, above, start: Some(ChordRef::of(c)), end: None })
    })
}

/// 折起来的延音线（[`folded_ties`]）：两个同音头心最远、小钩离头的范围、小钩的高、横向鼓出（起笔一侧、收笔一侧）、墨宽的上限（相对线距）。
const FOLD_DX: (f64, f64) = (1.0, 2.3);
const FOLD_DY: (f64, f64) = (0.6, 4.5);
const FOLD_H: (f64, f64) = (0.6, 1.7);
const FOLD_OUT: (f64, f64) = (0.3, 0.25);
const FOLD_THICK: f64 = 0.45;

/// 两个同音头挨到几乎相接时，延音线的起笔（让开前一个音的符尾、杠）反而在收笔右边，曲线折成一个朝右鼓的小钩「⊃」，
/// 逐列追踪追不出来（一列上有两层墨）。这里逐**行**看：两音之间、后一个音的干左边，每行最靠右的那段细墨自上而下（弧在下方时自下而上）
/// 先往右、再往左折回，另一头悬空——符尾从干上长出来、起笔那头连着干，不会悬空。只认紧邻的两个同音，后一个带临时记号的不算。
/// `known`：已经认出的弧，同两端的不重复收。
pub fn folded_ties(f: &Layout, ink: &dyn Probe, notes: &[RowNotes], known: &[Arc]) -> Vec<Arc> {
    let mut out = Vec::new();
    for (si, st) in f.staves.iter().enumerate() {
        let sp = st.space();
        let chords = &notes[si].chords;
        for (i, a) in chords.iter().enumerate() {
            // 同一列上两个声部各一个和弦的，右边最近的拍点上可能有两个
            let dx = |c: &Chord| (c.x - a.x) / sp;
            for b in chords.iter().filter(|c| (FOLD_DX.0..=FOLD_DX.1).contains(&dx(c))) {
                if chords.iter().enumerate().any(|(k, c)| k != i && dx(c) > 0.4 && dx(c) < dx(b) - 0.4) {
                    continue;
                }
                let Some(h) = b.heads.iter().find(|h| h.acc.is_none() && a.heads.iter().any(|g| g.pos == h.pos)) else { continue };
                let (start, end) = (Some(ChordRef::of(a)), Some(ChordRef::of(b)));
                if known.iter().any(|k| k.staff == si && k.start == start && k.end == end) {
                    continue;
                }
                let x0 = (a.x + 0.3 * sp) as i64;
                let x1 = b.stem.filter(|s| s.x as f64 > b.x - 0.2 * sp).map_or((b.x + HEAD_HALF * sp) as i64, |s| s.x - 2);
                for above in [true, false] {
                    if let Some((p, q)) = fold(ink, h.y, (x0, x1), above, sp) {
                        out.push(Arc { staff: si, end_staff: si, a: p, b: q, above, start, end });
                        break;
                    }
                }
            }
        }
    }
    out
}

/// 找小钩：回起笔（悬空的那头）、收笔两点。
fn fold(ink: &dyn Probe, y: f64, (x0, x1): (i64, i64), above: bool, sp: f64) -> Option<((f64, f64), (f64, f64))> {
    let d = if above { 1 } else { -1 };
    let on = |x: i64, y: i64| ink.at(x, y) == INK;
    let run = |y: i64| {
        let r = (x0..=x1).rev().find(|&x| on(x, y))?;
        let l = (x0..=r).rev().take_while(|&x| on(x, y)).last()?;
        Some((l, r))
    };
    let far = y.round() as i64 - d * (FOLD_DY.1 * sp) as i64;
    let rows = ((FOLD_DY.1 - FOLD_DY.0) * sp) as i64;
    (0..rows).find_map(|k| {
        let y0 = far + d * k;
        let first = run(y0)?;
        if (first.0 - 1..=first.1 + 1).any(|x| on(x, y0 - d)) {
            return None;
        }
        let mid = |r: (i64, i64)| (r.0 + r.1) as f64 / 2.0;
        let (mut prev, mut top) = (first, mid(first));
        for n in 1..=(FOLD_H.1 * sp) as i64 {
            let yy = y0 + d * n;
            if (rows - k) < n {
                return None;
            }
            let next = run(yy).filter(|r| r.0 <= prev.1 + 1 && r.1 >= prev.0 - 1);
            // 收笔直着落下、没折回来的：这一头也悬空，两头都不连着别的墨
            let Some(r) = next else {
                let hung = !(prev.0 - 1..=prev.1 + 1).any(|x| on(x, yy));
                return (hung && n as f64 >= FOLD_H.0 * sp && top - mid(first) >= FOLD_OUT.0 * sp).then(|| ((mid(first), y0 as f64), (mid(prev), (yy - d) as f64)));
            };
            if (r.1 - r.0 + 1) as f64 > FOLD_THICK * sp {
                return None;
            }
            top = top.max(mid(r));
            if n as f64 >= FOLD_H.0 * sp && top - mid(first) >= FOLD_OUT.0 * sp && top - mid(r) >= FOLD_OUT.1 * sp {
                return Some(((mid(first), y0 as f64), (mid(r), yy as f64)));
            }
            prev = r;
        }
        None
    })
}

/// 位图上弧厚的上限（像素）：厚度量出来是整像素，线距十来像素的小图上差一像素就是一成格，放进半个像素的取整误差。
fn thick_max(sp: f64) -> f64 {
    THICK_MAX * sp + 0.5
}

/// 像不像弧。
fn arch_like(p: &Piece, sp: f64, slope_max: f64, perp: bool) -> bool {
    arch_like_deep(p, sp, slope_max, perp, ARCH_MAX_PER_W)
}

/// 同 [`arch_like`]，拱高与宽之比的上限由调用方给。
fn arch_like_deep(p: &Piece, sp: f64, slope_max: f64, perp: bool, arch_max: f64) -> bool {
    let (arch, _) = p.shape.arch();
    let w = p.width();
    let slope = p.shape.slope();
    let thick = if perp { p.shape.thick / (1.0 + slope * slope).sqrt() } else { p.shape.thick };
    w >= MIN_W * sp
        && arch >= (MIN_ARCH * sp).max(if p.curve { 0.0 } else { (ARCH_PER_W * w).min(ARCH_SURE * sp) })
        // 拱高是竖着量的，斜着的弧要折成垂直于两端连线的拱高、比两端连线的长（各差 √(1+斜率²)）；
        // 只对矢量曲线对象与跨谱表弧折（位图同谱表的细笔画斜率、拱高都带噪声，照旧偏严）
        && (if p.curve || perp { arch / (1.0 + slope * slope) } else { arch }) <= arch_max * w
        && p.shape.back() <= (BACK_MAX * sp).max(BACK_PER_ARCH * arch)
        // 矢量曲线对象没有粘着的墨，厚就是排版软件画的弧肚子（Sibelius 的短延音线有三分之一格多）：不比拱高还厚就行
        // 位图上弧肚子粗的字体（线距十六七像素、弧厚六像素）同理，但厚度里混着毛边与粘墨，要拱高明显大过厚才放宽
        && thick <= if p.curve { (THICK_MAX * sp).max(arch.min(THICK_CURVE * sp)) } else { thick_max(sp).max((arch / ARCH_PER_THICK).min(w / W_PER_THICK).min(THICK_CURVE * sp)) }
        && slope.abs() <= slope_max
        && p.shape.peak > PEAK_EDGE
        && p.shape.peak < 1.0 - PEAK_EDGE
}

/// 同两端的两条弧横向重合过窄的那条这么多、两端平均高差过这么多格（相对线距）：叠着画的两条（和弦里两个音各一条延音线），都留。
const STACKED_OVERLAP: f64 = 0.5;
const STACKED_DY: f64 = 0.75;
/// 矢量页两条曲线的两端各相距不过这么多（相对线距）才算同一条。
const SAME_ARC: f64 = 0.25;

/// 没挂上音的弧：哪一行谱、框（像素）。
/// 弧端、松叶端「旁边另一个音也差不多近」试过报可疑，撤了：合唱谱上按差多少分档，各档真错的都是一成上下，与随便挑一条没有分别。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loose {
    pub staff: usize,
    pub rect: dolce_omr_core::image::Rect,
}

/// 挂不上音的笔画里真像弧的（位图）：离最近那行谱不远、在行首区右边、拱得端正。
fn loose_of(f: &Layout, attrs: &[RowAttrs], p: &Piece) -> Option<Loose> {
    let (a, b) = (p.shape.a, p.shape.b);
    let (mx, my) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let off = |s: &Staff| (s.top(mx) - my).max(my - s.bottom(mx)).max(0.0);
    let (si, st) = f.staves.iter().enumerate().filter(|(_, s)| mx > s.left && mx < s.right).min_by(|x, y| off(x.1).total_cmp(&off(y.1)))?;
    let sp = st.space();
    let ok = !p.curve && a.0 >= attrs.get(si).map_or(st.left, |r| r.lead_end) - OPEN_EDGE * sp && off(st) <= LOOSE_OFF * sp && p.width() >= LOOSE_W * sp && arch_like(p, sp, SLOPE_MAX, false);
    let (y0, y1) = p.stroke.cols.iter().fold((f64::MAX, f64::MIN), |(u, v), c| (u.min(c.0 as f64), v.max(c.1 as f64)));
    ok.then(|| Loose { staff: si, rect: dolce_omr_core::image::Rect::new(a.0, y0, b.0 - a.0, y1 - y0) })
}

pub fn arcs(f: &Layout, attrs: &[RowAttrs], notes: &[RowNotes], pieces: &[Piece]) -> (Vec<Arc>, Vec<Loose>) {
    let mut out: Vec<(Arc, f64)> = Vec::new();
    let mut loose = Vec::new();
    for p in pieces {
        if let Some(arc) = tight_tie(f, notes, p) {
            out.push((arc, p.width()));
            continue;
        }
        if let Some(arc) = last_stub(f, notes, p) {
            out.push((arc, p.width()));
            continue;
        }
        // 行首的半条：左端在第一个音之前、离行首区不远，右端就收在第一个音上
        let stub = |si: usize| {
            let (st, sp) = (&f.staves[si], f.staves[si].space());
            let lead = attrs.get(si).map_or(st.left, |r| r.lead_end.max(st.left));
            let (a, b) = (p.shape.a, p.shape.b);
            !p.curve
                && a.0 <= lead + OPEN_EDGE * sp
                && notes[si].chords.first().is_some_and(|c| a.0 < c.x - OPEN_PAST * sp && (b.0 - c.x).abs() <= HEAD_HALF * sp && dy_to(c, b.1) <= END_DY * sp)
                && arch_like_deep(p, sp, SLOPE_MAX, false, STUB_ARCH_PER_W)
        };
        if !arch_like(p, f.unit.space, SLOPE_MAX_CROSS, true) && !(0..f.staves.len()).any(stub) {
            continue;
        }
        let (a, b) = (p.shape.a, p.shape.b);
        let (_, above) = p.shape.arch();
        // 整条在一个符头的框里：空心头的上（下）半圈
        if !p.curve && notes.iter().flat_map(|r| &r.chords).flat_map(|c| &c.heads).any(|h| [a, b].iter().all(|e| (e.0 - h.x).abs() <= HEAD_W * f.unit.space && (e.1 - h.y).abs() <= HEAD_HALF * f.unit.space)) {
            continue;
        }
        let inside = |hx: f64, hy: f64| p.stroke.cols.iter().enumerate().filter(|(i, c)| ((p.stroke.x0 + *i as i64) as f64 - hx).abs() <= HEAD_W * f.unit.space && ((c.0 + c.1) as f64 / 2.0 - hy).abs() <= HEAD_HALF * f.unit.space).count();
        if !p.curve && notes.iter().flat_map(|r| &r.chords).flat_map(|c| &c.heads).any(|h| inside(h.x, h.y) as f64 >= IN_HEAD * p.width()) {
            continue;
        }
        // 各行谱里各自找两端，取挂得最好的那一行；两端都挂上的优先
        let mut best: Option<(Arc, f64)> = None;
        // 位图上跨行、又不是「末音 / 首音」的半条：只一端有音可证，跨谱表弧（起笔也常在行首区边上）配得上两端时让给它
        let mut open: Option<(Arc, f64)> = None;
        for (si, st) in f.staves.iter().enumerate() {
            let sp = st.space();
            let my = (a.1 + b.1) / 2.0;
            let mx = (a.0 + b.0) / 2.0;
            if my < st.top(mx) - 7.0 * sp || my > st.bottom(mx) + 7.0 * sp || !arch_like(p, sp, SLOPE_MAX, false) && !stub(si) {
                continue;
            }
            let wide = p.width() >= WIDE_W * sp;
            let chords = &notes[si].chords;
            let (s, e) = (anchor(st, chords, a, true, wide, above, p.curve), anchor(st, chords, b, false, wide, above, p.curve));
            let s = if wide && !p.curve { s.map(|(at, c)| (At { chord: beam_head(chords, at.chord, a, above, sp), ..at }, c)) } else { s };
            // 弧端越过本行最外的音、挨着谱表那一端的，是画到行尾 / 从行首来的
            let lead = attrs.get(si).map_or(st.left, |r| r.lead_end.max(st.left));
            let (first, last) = (chords.first().map_or(f64::MAX, |c| c.x), chords.last().map_or(f64::MIN, |c| c.x));
            let to_next = b.0 > last + OPEN_PAST * sp && b.0 >= st.right - OPEN_EDGE * sp;
            // 矢量曲线的端点准：离第一个音的头不过半格多的是起在它上面的，不是续段
            let past = if p.curve { HEAD_HALF + END_BIAS } else { OPEN_PAST };
            // 画到行尾的弧常只比末音的头多伸出一点：容差从头心量，伸出头边缘的归行尾，不挂到末音上
            let at_edge = !p.curve && to_next && b.0 >= st.right - TO_EDGE * sp;
            let e = e.filter(|&(j, _)| !((p.curve || at_edge) && to_next && b.0 - chords[j.chord].x > END_OUT * sp));
            let from_prev = a.0 < first - past * sp && a.0 <= lead + OPEN_EDGE * sp;
            // 矢量曲线的止端收在小节线前、休止上（Sibelius 导出的谱常把弧尾拖到小节线）：挂到同一小节里它左边最后一个和弦
            let trailing = || {
                let j = chords.iter().rposition(|c| c.x < b.0)?;
                let bar = f.bars.get(si).is_some_and(|v| v.iter().any(|l| l.x > chords[j].x && l.x < b.0 - BAR_SLACK * sp));
                (!bar && dy_to(&chords[j], (a.1 + b.1) / 2.0) <= END_DY_CROSS * sp).then_some((At { chord: j, grace: None }, TRAIL_COST))
            };
            let s = s.or_else(|| if p.curve && !from_prev { anchor_loose(st, chords, a, true, wide, above) } else { None });
            let e = e.or_else(|| if p.curve && !to_next { anchor_loose(st, chords, b, false, wide, above).or_else(trailing) } else { None });
            let cand = match (s, e) {
                (Some((i, ci)), Some((j, cj))) if chords[i.chord].x < chords[j.chord].x => Some((Some(ChordRef::at(chords, i)), Some(ChordRef::at(chords, j)), ci + cj)),
                (Some((i, ci)), _) => {
                    // 画到行尾：越过本行最后一个和弦、离谱表右端不远。起端是本行最后一个和弦（跨行延音线）；
                    // 矢量曲线对象本身是一整条弧（不是没接上的碎段），起端在前面的也收：跨行的圆滑线罩着行末几个音（八段锦中音笙第 52 小节）；
                    // 位图上的要一直画到谱表右端
                    (to_next && (p.curve || at_edge || chords[i.chord].x >= last - 1.0)).then_some((Some(ChordRef::at(chords, i)), None, ci + 10.0))
                }
                (None, Some((j, cj))) => {
                    // 从行首来：起在本行第一个和弦之前、离行首区不远，止端可在后面（没有上一行画到行尾的半条接，拼接时丢掉）
                    from_prev.then_some((None, Some(ChordRef::at(chords, j)), cj + 10.0))
                }
                // 接上一行的半条（矢量曲线）整个画在行首区里，没够着第一个音：止端就是第一个和弦
                (None, None) if p.curve => chords.first().and_then(|c| {
                    let dy = dy_to(c, b.1);
                    (b.0 < c.x && a.0 < st.left && b.0 >= st.left && b.0 <= lead + OPEN_EDGE * sp && dy <= END_DY_WIDE * sp).then(|| (None, Some(ChordRef::of(c)), 0.4 * dy / sp + 12.0))
                }),
                _ => None,
            };
            if let Some((start, end, cost)) = cand {
                let inner = !p.curve && (start.is_none() && end.is_some_and(|c| c.x > first + 1.0) || end.is_none() && start.is_some_and(|c| c.x < last - 1.0));
                let best = if inner { &mut open } else { &mut best };
                if best.as_ref().is_none_or(|b| cost < b.1) {
                    *best = Some((Arc { staff: si, end_staff: si, a, b, above, start, end }, cost));
                }
            }
        }
        // 陡着爬上去的短弧（左手低音 → 高音）按竖直量的拱高过不了上面那道门，折成垂直于两端连线的才像弧：
        // 两端都挂得上同一行谱的先收，不先送去跨谱表那条——送去的话止端会挂到另一行谱同一拍的音上
        if best.is_none() && !p.curve {
            for (si, st) in f.staves.iter().enumerate() {
                let sp = st.space();
                if p.width() < 2.0 * sp || !arch_like(p, sp, SLOPE_MAX_CROSS, true) {
                    continue;
                }
                let chords = &notes[si].chords;
                let (Some((i, ci)), Some((j, cj))) = (anchor(st, chords, a, true, false, above, false), anchor(st, chords, b, false, false, above, false)) else { continue };
                if chords[i.chord].x < chords[j.chord].x && best.as_ref().is_none_or(|o| ci + cj < o.1) {
                    best = Some((Arc { staff: si, end_staff: si, a, b, above, start: Some(ChordRef::at(chords, i)), end: Some(ChordRef::at(chords, j)) }, ci + cj));
                }
            }
        }
        // 跨谱表弧：花括号大谱表两行之间（如钢琴左右手琶音圆滑线）
        if best.is_none() {
            let mx = (a.0 + b.0) / 2.0;
            let my = (a.1 + b.1) / 2.0;
            for sys in &f.systems {
                for &bi in &sys.braces {
                    let Some((&u, &l)) = sys.staves.get(bi).zip(sys.staves.get(bi + 1)) else { continue };
                    let sp = (f.staves[u].space() + f.staves[l].space()) / 2.0;
                    if p.width() < 2.0 * sp || my < f.staves[u].top(mx) - 7.0 * sp || my > f.staves[l].bottom(mx) + 7.0 * sp || !arch_like(p, sp, SLOPE_MAX_CROSS, true) {
                        continue;
                    }
                    let wide = p.width() >= WIDE_W * sp;
                    for (s1, s2) in [(u, l), (l, u)] {
                        // 跨谱表弧从一行谱的音斜着通到另一行谱的音：止端比起端朝另一行谱那边挪过 `CROSS_RISE` 格；
                        // 两端差不多高的是挂在某一行谱上的弧（另一端没挂上），不在这里硬挂到另一行
                        let rise = if s1 == u { b.1 - a.1 } else { a.1 - b.1 };
                        if rise < CROSS_RISE * sp {
                            continue;
                        }
                        let c1 = &notes[s1].chords;
                        let c2 = &notes[s2].chords;
                        let s = anchor(&f.staves[s1], c1, a, true, wide, above, p.curve).or_else(|| {
                            (a.1 >= f.staves[u].top(a.0) - 2.0 * sp && a.1 <= f.staves[l].bottom(a.0) + 2.0 * sp)
                                .then(|| anchor_with(&f.staves[s1], c1, a, true, END_OUT, END_DY_CROSS, above, false, p.curve))
                                .flatten()
                        });
                        let e = anchor(&f.staves[s2], c2, b, false, wide, above, p.curve).or_else(|| {
                            (b.1 >= f.staves[u].top(b.0) - 2.0 * sp && b.1 <= f.staves[l].bottom(b.0) + 2.0 * sp)
                                .then(|| anchor_with(&f.staves[s2], c2, b, false, END_OUT, END_DY_CROSS, above, false, p.curve))
                                .flatten()
                        });
                        if let (Some((i, ci)), Some((j, cj))) = (s, e) {
                            if c2[j.chord].x > c1[i.chord].x + 0.8 * sp {
                                let cost = ci + cj;
                                if best.as_ref().is_none_or(|b| cost < b.1) {
                                    best = Some((Arc { staff: s1, end_staff: s2, a, b, above, start: Some(ChordRef::at(c1, i)), end: Some(ChordRef::at(c2, j)) }, cost));
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some((arc, _)) = best.or(open) {
            // 同样两端的只留最宽的一条（没接上的碎段）。横向大半重合、上下错开一格以上的是和弦里各音各自的延音线，不是碎段
            let sp = f.staves[arc.staff].space();
            let stacked = |o: &Arc| {
                // 矢量曲线对象没有碎段（画两遍的已并过）：两端不重合就是另一条（行首接过来的一条延音线、一条圆滑线，止端同是第一个音）
                if p.curve {
                    return [(arc.a, o.a), (arc.b, o.b)].iter().any(|(u, v)| (u.0 - v.0).hypot(u.1 - v.1) > SAME_ARC * sp);
                }
                let ov = arc.b.0.min(o.b.0) - arc.a.0.max(o.a.0);
                let dy = (arc.a.1 + arc.b.1 - o.a.1 - o.b.1).abs() / 2.0;
                ov >= STACKED_OVERLAP * (arc.b.0 - arc.a.0).min(o.b.0 - o.a.0) && dy >= STACKED_DY * sp
            };
            match out.iter_mut().find(|(o, _)| o.staff == arc.staff && o.end_staff == arc.end_staff && o.start == arc.start && o.end == arc.end && o.above == arc.above && !stacked(o)) {
                Some(o) if p.width() > o.1 => *o = (arc, p.width()),
                Some(_) => {}
                None => out.push((arc, p.width())),
            }
        } else if let Some(l) = loose_of(f, attrs, p) {
            loose.push(l);
        }
    }
    (out.into_iter().map(|(a, _)| a).collect(), loose)
}
