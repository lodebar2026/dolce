//! 音符数据（另有贴头奏法 [`artics`]、连音候选 [`tuplets`]、倚音 [`graces`]）：实心头候选（[`heads`]）、空心头与全音符（[`hollow`]）、加线作证（[`ledgers`]）→ 挂符干（[`stems`]）
//! → 裁决（[`resolve`]：归属、争同一处墨的候选取舍、同干假头）→ 成和弦；休止（[`rests`]）、符杠符尾（[`beams`]）、临时记号与附点（[`marks`]）。
//! 满拍裁决（[`meter`]）要小节与拍号，在整曲拼接时逐系统做（[`crate::song`]）。
mod alike;
mod arpeggio;
pub mod artics;
pub mod beams;
pub mod graces;
pub mod heads;
pub mod hollow;
pub mod ledgers;
pub mod marks;
pub mod meter;
pub mod resolve;
pub mod rests;
mod stacks;
pub mod stems;
pub mod tuplets;

use crate::attrs::RowAttrs;
use crate::frame::ink::{Blob, InkLayers, BG, INK, LINE};
use crate::page::PageFrame;
use heads::{Head, HeadKind, InkSum, Template};
use ledgers::FILLED_HALF_W;
use resolve::Claims;
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::score::NoteType;
use serde::{Deserialize, Serialize};
use stems::Stem;

/// 同一根干：两个头找到的干的列相差不过这么多（相对线距）、纵向连着。
pub(crate) const SAME_STEM: f64 = 0.25;
/// 模板分比本页挂干种子的中位数低这么多的种子丢掉。
const TPL_DROP: f64 = 0.2;
/// 同一根干上虚实混着时，实心头的分到门槛以上这么多个 [`TPL_DROP`]（比本页中位数只低四分之一的宽限）才算认得牢（[`resolve::resolve_mixed_kinds`]）。
/// 试过不留：一半的宽限（糊图「愛」里孔被填死的空心头也够得上），本页样本分的一成、四分之一分位（页面越干净门槛越高，真头反而够不上）。
const SURE_KIND: f64 = 0.75;
/// 量一柱墨多高时看候选正中左右各这么宽（相对线距）的几列：避开两侧的干。
const LONE_COLS: f64 = 0.25;
/// 两个和弦的头横向相隔不到这么多（相对线距）的算同一拍点（上下两个声部各自带干）。
pub const SAME_ONSET: f64 = 0.8;
/// 常见字体的实心头宽（相对线距，按模板过中心那一行量）。
pub(crate) const HEAD_W: f64 = 1.25;
/// 挂不上干的种子借同列邻头的干：两头最多差几个音级（和弦里按三度叠，五度以内）。
const CHORD_STACK: i32 = 4;
/// 差到六度、八度（`CHORD_STACK_FAR` 个音级）的也借，但两头之间那段干的列上墨要占 `STACK_INK` 以上：
/// 隔得远，两头之间那截干印断的多半还剩大半截（新编 238 一类），空着的是另一声部恰好同列的头
const CHORD_STACK_FAR: i32 = 7;
const STACK_INK: f64 = 0.6;
/// 同列：两个头的中心横向相差不过这么多（相对线距）。
const STACK_DX: f64 = 0.3;

impl Chord {
    /// 头型（同干的头按第一个算）。
    pub fn kind(&self) -> HeadKind {
        self.heads[0].kind
    }

    /// 时值的基本型：头型，实心头再按符杠 / 符尾数减半。
    pub fn ntype(&self) -> NoteType {
        match (self.kind(), self.tails) {
            (HeadKind::Whole, _) => NoteType::Whole,
            (HeadKind::Half, _) => NoteType::Half,
            (HeadKind::Filled, 0) => NoteType::Quarter,
            (HeadKind::Filled, 1) => NoteType::Eighth,
            (HeadKind::Filled, 2) => NoteType::N16th,
            (HeadKind::Filled, _) => NoteType::N32nd,
        }
    }
}

/// 一个和弦（同一根干上的头；单音也是）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chord {
    /// 各头中心 x 的平均。
    pub x: f64,
    /// 自上而下。
    pub heads: Vec<Head>,
    /// 全音符没有干。
    pub stem: Option<Stem>,
    /// 符杠层数或符尾条数（[`beams`]）。
    pub tails: u8,
    /// `tails` 数的是符杠（否则是符尾）。
    pub beamed: bool,
    /// 杠组号（一页内从 1 起；同一条杠连着的干同号，[`beams`]）。0 = 不在杠上。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub beam: u32,
    /// 附点数。
    pub dots: u8,
    /// 同组邻干上一截没连上的断杠朝这根干伸过来、那根干的层数（[`beams`]；0 = 没有）。
    /// 断杠本来朝着同组那个长一些的音（多半是附点音）伸；这根干层数比它少、又没有附点的，多半是半截杠印到一半断了，
    /// 这个音其实跟那个音同样短。满拍裁决给它加符尾的花费打折（[`meter`]）。
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub hooked: u8,
    /// 贴头奏法（[`artics`]）。
    #[serde(default)]
    pub arts: Vec<dolce_omr_core::sheet::score::Art>,
    /// 连音（满拍裁决收下的候选，[`tuplets`]）。
    #[serde(default)]
    pub tuplet: Option<dolce_omr_core::sheet::score::Tuplet>,
    /// 用户钉住的（时值、音高照钉的；满拍裁决不再动它，见 `song::Constraints`）。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// 挂在前面的倚音，自左而右；每个倚音是一根干上的几个头（谱位与前面印的临时记号；倚音和弦不止一个）。混排页取自简谱行，`mixed::fuse::attach_graces`。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graces: Vec<Vec<(i32, Option<i8>)>>,
    /// 各倚音的 x（与 `graces` 一一对应；从简谱行接来的没有）：圆滑线的一端可以落在倚音上（[`spans::arcs`](crate::spans::arcs)）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grace_x: Vec<f64>,
    /// 倚音与主音之间连着一条弧。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grace_slur: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn is_zero_u8(n: &u8) -> bool {
    *n == 0
}

/// 一行谱的音符（按 x 排）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RowNotes {
    pub chords: Vec<Chord>,
    /// 休止（按 x 排）。
    pub rests: Vec<rests::Rest>,
    /// 连音候选（[`tuplets`]）；满拍裁决收下的记到和弦上。
    #[serde(default)]
    pub tuplets: Vec<tuplets::TupletCand>,
    /// 谱面上什么都没印的小节（左右小节线之间的 x 段）：整曲拼接时记一个整小节休止。只有矢量路线给（墨迹确定）；
    /// 位图上认不出音的小节多半是漏认，不当空小节。
    #[serde(default)]
    pub blank: Vec<(f64, f64)>,
    /// 排查（设了环境变量 `OMR_RESIDUAL` 才有，[`residual`]）：像符头的墨没成头。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub residual: Vec<Residual>,
}

/// 一处没成头的符头候选：中心、谱位、哪一路候选在哪一关丢的。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Residual {
    pub x: f64,
    pub y: f64,
    pub pos: i32,
    pub what: String,
}

/// 排查残墨：本页各行里像符头、却没成头的墨——实心头种子（`heads::seeds`，不论挂不挂得上干）与空心头的孔
/// （`hollow::hollow_heads_traced` 报的各关），离最终的头横向不到一个头宽、谱位差不过 1 的不算。只统计用，不进识别。
fn residual(f: &PageFrame, attrs: &[RowAttrs], solid: &crate::frame::ink::InkLayers, claims: &Claims, holes: &hollow::Holes, scale: f64, rows: &mut [RowNotes]) {
    let sum = InkSum::new(solid);
    for (si, row) in rows.iter_mut().enumerate() {
        let s = &f.staves[si];
        let sp = s.space();
        let finals: Vec<(f64, i32)> = row.chords.iter().flat_map(|c| c.heads.iter().map(|h| (h.x, h.pos))).collect();
        let taken = |x: f64, pos: i32| finals.iter().any(|&(fx, fp)| (fx - x).abs() < HEAD_W * sp && (fp - pos).abs() <= 1);
        // 上下文：离最近的已认出的头横向几格（同一拍点上的和弦），以及与它差几个谱位
        let ctx = |x: f64, pos: i32| -> String {
            finals.iter().min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs())).map_or(String::from("ctx - -"), |&(fx, fp)| format!("ctx {:.2} {}", (fx - x).abs() / sp, (fp - pos).abs()))
        };
        let mut out: Vec<Residual> = Vec::new();
        for h in heads::fullest(heads::seeds(f, solid, &sum, si, x_from(f, attrs, si)), sp) {
            if taken(h.x, h.pos) {
                continue;
            }
            let stem = stems::find_stem(&f.stem_ink(), &h, sp, f.unit.thick, None, &|x| claims.bar_col(si, x)).is_some();
            let ledger = ledgers::ledger_ok(f, &h, FILLED_HALF_W * sp);
            out.push(Residual { x: h.x, y: h.y, pos: h.pos, what: format!("{} 实心种子 干{} 加线{}", ctx(h.x, h.pos), if stem { "有" } else { "无" }, if ledger { "合" } else { "不合" }) });
        }
        let mut traced: Vec<((i64, i64, i64, i64), String)> = Vec::new();
        hollow::hollow_heads_traced(f, holes, claims, si, x_from(f, attrs, si), scale, &[], &mut |b, why| traced.push((b, why)));
        for ((hx, hy, hw, hh), why) in traced {
            let (cx, cy) = (hx as f64 + hw as f64 / 2.0, hy as f64 + hh as f64 / 2.0);
            let pos = s.pos(cx, cy).round() as i32;
            if !(heads::POS_MIN..=heads::POS_MAX).contains(&pos) || taken(cx, pos) || out.iter().any(|r| (r.x - cx).abs() < HEAD_W * sp && (r.pos - pos).abs() <= 1) {
                continue;
            }
            let probe = Head { staff: si, x: cx, y: cy, pos, kind: HeadKind::Half, fill: 0.0, score: 0.0, acc: None, cross: false, rid: None };
            let ledger = ledgers::ledger_ok(f, &probe, FILLED_HALF_W * scale * sp);
            out.push(Residual { x: cx, y: cy, pos, what: format!("{} 加线{} 孔：{why}", ctx(cx, pos), if ledger { "合" } else { "不合" }) });
        }
        out.sort_by(|a, b| a.x.total_cmp(&b.x));
        row.residual = out;
    }
}

/// 与墨块 `b` 隔着细缝的别的墨块：同一行里一小截存疑像素（不长过 `slit`）两边分别是 `b` 与另一块的墨。
/// 符号里两笔之间的细缝正落在线带上时，缝里只有谱线那几行有墨、纵向墨段短，会被当成线，一个符号断成两块（八分休止的圆点与斜笔）。
/// 只在认休止、临时记号时局部并：试过在墨层全局并，相邻的调号记号被并成一块，撤了。
pub(crate) fn bridged(f: &PageFrame, b: &Blob, slit: usize) -> Vec<i32> {
    let pw = f.ink.w;
    let (x0, y0, w, h) = (b.rect.x as usize, b.rect.y as usize, b.rect.w as usize, b.rect.h as usize);
    let me = b.id as i32;
    let mut out: Vec<i32> = Vec::new();
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            if f.labels[y * pw + x] != me {
                continue;
            }
            // 向左、向右各看一截
            for dir in [-1i64, 1] {
                let mut n = 0;
                let mut xx = x as i64 + dir;
                while xx >= 0 && (xx as usize) < pw && n < slit && f.ink.tri[y * pw + xx as usize] == LINE {
                    xx += dir;
                    n += 1;
                }
                if n == 0 || xx < 0 || xx as usize >= pw {
                    continue;
                }
                let other = f.labels[y * pw + xx as usize];
                if other != 0 && other != me && !out.contains(&other) {
                    out.push(other);
                }
            }
        }
    }
    out
}

/// 实心头的前半段：封过口的墨层、各行挂得上干的种子、自举模板的样本与模板。
struct SeedStage {
    solid: crate::frame::ink::InkLayers,
    cands: Vec<(Head, Stem)>,
    /// 哪一路都挂不上干的种子（印成一串短截的干另找，见 [`stems::broken_stem`]）。
    bare: Vec<Head>,
    samples: Vec<(f64, f64, f64)>,
    tpl: Template,
    /// 各行的符头比本页的正文小多少（正文 1，小号行 [`CUE_K`]，见 [`row_scales`]）。
    row_k: Vec<f64>,
}

/// 小号行（合唱谱顶上印的长笛、小提琴助奏）：谱线照常，符头、干都缩小。缩小的倍数取排版软件小音符的常见值上下。
const CUE_K: f64 = 0.7;
/// 认小号行：缩小的种子至少挂上这么多个干，正文大小的不到它的这么多。
const CUE_MIN: usize = 6;
const CUE_NORMAL: f64 = 0.2;
/// 这些种子与缩小的椭圆模板的吻合度中位数下限（还要比正文大小的椭圆更像）：全是二分音符的行，空心头的壁也撑得满缩小的框，不像椭圆。
const CUE_LIKE: f64 = 0.88;

/// 一行谱的小号证据：缩小的种子挂得上干的有几个、正文大小的有几个，缩小的那些与缩小 / 正文大小椭圆的吻合度。
struct CueSigns {
    small: usize,
    normal: usize,
    like: f64,
    like_normal: f64,
}

/// 两种大小的种子各找一遍，数挂得上干、不争同一处墨的有几个（谱表外的要加线作证：长笛、小提琴助奏多半写在高音加线上）。
/// 正文大小的行里缩小的框也撑得满，但正文大小的照样数得出来；小号行里正文大小的框几乎一个也撑不满。
fn cue_signs(f: &PageFrame, solid: &crate::frame::ink::InkLayers, sum: &InkSum, claims: &Claims, si: usize, from: f64) -> CueSigns {
    let count = |k: f64| {
        let sp = f.staves[si].space() * k;
        let v = heads::seeds_scaled(f, solid, sum, si, from, k, heads::band(f, si))
            .into_iter()
            .filter(|h| ledgers::ledger_ok(f, h, FILLED_HALF_W * sp))
            .filter(|h| stems::find_stem(&f.stem_ink(), h, sp, f.unit.thick, None, &|x| claims.bar_col(si, x)).is_some())
            .collect();
        heads::fullest(v, sp)
    };
    let small = count(CUE_K);
    let tpl = Template::synthetic();
    let like = |k: f64, r: i64| dolce_omr_core::geom::median(&small.iter().map(|h| tpl.best_score(solid, h.x, h.y, f.staves[si].space() * k, r).0).collect::<Vec<_>>(), 0.0);
    CueSigns { small: small.len(), normal: count(1.0).len(), like: like(CUE_K, 1), like_normal: like(1.0, 3) }
}

/// 各行谱的符头缩小多少（正文 1，小号行 [`CUE_K`]）。先按本行自己的证据判；音少的行（休止多、只剩两三个长音）凑不满数，
/// 本页别的系统里同一行位（自上而下第几行）已判成小号的，跟着它：助奏在每个系统里印在同一行位。
fn row_scales(f: &PageFrame, solid: &crate::frame::ink::InkLayers, sum: &InkSum, claims: &Claims, from: &dyn Fn(usize) -> f64) -> Vec<f64> {
    let signs: Vec<CueSigns> = (0..f.staves.len()).map(|si| cue_signs(f, solid, sum, claims, si, from(si))).collect();
    let few_normal = |c: &CueSigns| (c.normal as f64) < CUE_NORMAL * c.small as f64;
    let shaped = |c: &CueSigns| c.like >= CUE_LIKE && c.like > c.like_normal;
    let own: Vec<bool> = signs.iter().map(|c| c.small >= CUE_MIN && few_normal(c) && shaped(c)).collect();
    // 跟随的行形状门取本页两类行的中点：缩小的椭圆在小号行上套得准，在正文行上只盖住头的一块，两类分得很开
    let mid_of = |cue: bool| dolce_omr_core::geom::median(&signs.iter().zip(&own).filter(|(c, &o)| o == cue && c.small > 0).map(|(c, _)| c.like).collect::<Vec<_>>(), 0.0);
    let gate = (mid_of(true) + mid_of(false)) / 2.0;
    let place = |si: usize| f.systems.iter().find_map(|s| s.staves.iter().position(|&x| x == si).map(|i| (i, s.staves.len())));
    let follows = |si: usize| place(si).is_some_and(|(i, n)| n > 1 && f.systems.iter().any(|s| s.staves.len() > 1 && s.staves.get(i).is_some_and(|&x| own[x])));
    (0..signs.len())
        .map(|si| {
            let c = &signs[si];
            let cue = own[si] || (c.normal * 2 < c.small && c.like > gate && follows(si));
            if c.small > 0 && std::env::var_os("OMR_CUE_DEBUG").is_some() {
                eprintln!("小号? 行 {si} 小 {} 正文 {} 像 {:.2} / {:.2} → {cue}", c.small, c.normal, c.like, c.like_normal);
            }
            if cue { CUE_K } else { 1.0 }
        })
        .collect()
}

fn x_from(f: &PageFrame, attrs: &[RowAttrs], si: usize) -> f64 {
    attrs.get(si).map_or(f.staves[si].left, |a| a.lead_end.max(f.staves[si].left))
}

/// 头心到干的距离与本行中位距相差不过这么多格，算照常贴着干。升降号的竖笔上也撑得出种子，那里种子心离「干」近得多。
const GAP_TOL: f64 = 0.1;

/// 加线没凑齐、却挂得上干的种子：头心量偏了几像素，加线就数不着。照干重定头心再查一遍加线，凑齐才收。
/// - 差二度错开的两个头连成一块墨，种子心偏到两头之间（同颂主恩 p2 的 B3+C4）：干的另一侧要有差一级的种子。
/// - 单个头印得毛、加线短，只差几像素：头心到干要照常（见 [`GAP_TOL`]）。
///
/// 两条都不满足的不收：临时升号的竖笔当得了干、横笔撑得满种子框，不设这道限就成了假头。
/// 试过不留的：改认「只在头一侧露出短截」的加线，没有收益。
fn recentred(f: &PageFrame, h: &Head, st: Stem, all: &[(Head, Option<Stem>, bool)], gap: Option<f64>, sp: f64) -> Option<Head> {
    // 离谱表近一级的头已有加线作证、争的又是同一处墨：这一颗只是它的边，不收（否则 D4 被抢成 C4）
    let out = |p: i32| (p - 4).abs();
    if all.iter().any(|(g, _, d)| !d && heads::same_ink(g, h, sp) && out(g.pos) < out(h.pos)) {
        return None;
    }
    let stem = st.x as f64;
    let side = if st.up { -HEAD_W / 2.0 * sp } else { HEAD_W / 2.0 * sp };
    let usual = gap.is_some_and(|g| ((h.x - stem).abs() - g).abs() <= GAP_TOL * sp);
    let second = || all.iter().any(|(g, _, _)| (g.pos - h.pos).abs() == 1 && (g.x - stem) * side < 0.0 && (g.x - stem).abs() <= HEAD_W * sp);
    if !usual && !second() {
        return None;
    }
    let mut h = h.clone();
    if (stem + side - h.x).abs() <= HEAD_W / 2.0 * sp {
        h.x = stem + side;
    }
    ledgers::ledger_ok(f, &h, FILLED_HALF_W * sp).then_some(h)
}

/// 和弦里叠着、自己挂不上干的头 `h` 借邻头的干：同一列上差三度到五度（两头之间干的列上墨够多的到八度）的邻头已挂上干，
/// 这个头在那根干的头端那一侧（干朝上、头在邻头下方，反之亦然），两头之间那截干印断了（新编 236 一类淡印本，干在头与头之间、
/// 过线处常断开一格上下）。回伸到这个头上的干。
fn stacked_stem<'a>(f: &PageFrame, h: &Head, hosts: impl Iterator<Item = (&'a Head, &'a Stem)>, sp: f64) -> Option<Stem> {
    let (_, gs) = hosts
        .filter(|(g, gs)| {
            let d = (g.pos - h.pos).abs();
            g.staff == h.staff && (2..=CHORD_STACK_FAR).contains(&d) && (g.x - h.x).abs() <= STACK_DX * sp && gs.up == (h.y > g.y) && (d <= CHORD_STACK || {
                // 差六度到八度：两头之间那段干的列上要多半是墨（容左右一列）
                let (a, b) = ((g.y.min(h.y) + FILLED_HALF_W * sp / 2.0) as i64, (g.y.max(h.y) - FILLED_HALF_W * sp / 2.0) as i64);
                let ink = (a..b).filter(|&y| (gs.x - 1..=gs.x + 1).any(|x| f.bin.ink(x, y))).count();
                b > a && ink as f64 >= STACK_INK * (b - a) as f64
            })
        })
        .min_by_key(|(g, _)| (g.pos - h.pos).abs())?;
    let mut st = *gs;
    let edge = (FILLED_HALF_W * sp).round() as i64;
    if st.up {
        st.bottom = st.bottom.max(h.y.round() as i64 + edge);
    } else {
        st.top = st.top.min(h.y.round() as i64 - edge);
    }
    Some(st)
}

fn seed_stage(f: &PageFrame, attrs: &[RowAttrs], claims: &Claims) -> SeedStage {
    // 实心头在封过口的墨层上找：扫描件的头里常夹着几像素的白缝，种子框、模板都按「满不满」量
    let solid = f.ink.sealed((hollow::SLIT_AREA * f.unit.space * f.unit.space).round() as usize);
    let sum = InkSum::new(&solid);
    // 各行的种子（谱表外的要加线作证）与各自的干
    let mut cands: Vec<(Head, Stem)> = Vec::new();
    // 自举模板的样本：争同一处墨的种子里最满的那个
    let mut samples: Vec<(f64, f64, f64)> = Vec::new();
    let mut bare: Vec<Head> = Vec::new();
    let row_k = row_scales(f, &solid, &sum, claims, &|si| x_from(f, attrs, si));
    let bands: Vec<(f64, f64)> = (0..f.staves.len()).map(|si| heads::band(f, si)).collect();
    let at_home = |h: &Head| (bands[h.staff].0..=bands[h.staff].1).contains(&h.y);
    for si in 0..f.staves.len() {
        let sp = f.staves[si].space() * row_k[si];
        let bar = |x: i64| claims.bar_col(si, x);
        let find = |h: &Head| {
            let ink = f.stem_ink();
            // 头印花了、中间漏着白点的：从头心往外量缘走到白点就停，贴着头缘的干落在窗外。种子本来就是在封好小孔的墨层上找的，
            // 挂不上干时按那一层再量一次缘（哈利路亚主复活第 7 小节整行的头都这样丢）
            stems::find_stem(&ink, h, sp, f.unit.thick, None, &bar).or_else(|| {
                let edges = stems::head_edges(&solid, h, sp);
                (edges != stems::head_edges(&ink, h, sp)).then(|| stems::find_stem(&ink, h, sp, f.unit.thick, Some(edges), &bar))?
            })
        };
        // 谱表外的种子要加线作证；没凑齐的先记着（`true`），挂得上干的再看一次
        let all: Vec<(Head, Option<Stem>, bool)> = heads::seeds_scaled(f, &solid, &sum, si, x_from(f, attrs, si), row_k[si], heads::reach(f, si))
            .into_iter()
            .map(|mut h| {
                let mut doubt = false;
                if !ledgers::ledger_ok(f, &h, FILLED_HALF_W * sp) {
                    match ledgers::ledger_walk(f, &h, FILLED_HALF_W * sp, false) {
                        Some(p) => h.pos = p,
                        None => doubt = true,
                    }
                }
                let st = find(&h);
                (h, st, doubt)
            })
            .collect();
        // 本行有加线作证（或在谱表内）的头，头心到干的中位距
        let mut gaps: Vec<f64> = all.iter().filter(|(_, _, d)| !d).filter_map(|(h, st, _)| Some((h.x - st.as_ref()?.x as f64).abs())).collect();
        gaps.sort_by(f64::total_cmp);
        let gap = gaps.get(gaps.len() / 2).copied();
        let seeds: Vec<(Head, Option<Stem>)> = all
            .iter()
            .filter_map(|(h, st, doubt)| if *doubt { recentred(f, h, (*st)?, &all, gap, sp).map(|h| (h, *st)) } else { Some((h.clone(), *st)) })
            .collect();
        // 挂不上干的：差二度的邻头已挂上干、两根干印在同一列的，在那一列找反方向的短干（见 `stems::second_stem`）
        let mut row: Vec<(Head, Stem)> = seeds.iter().filter_map(|(h, st)| st.map(|st| (h.clone(), st))).collect();
        let mut seconds = Vec::new();
        for (h, _) in seeds.iter().filter(|(_, st)| st.is_none()) {
            let found = row.iter().filter(|(g, _)| (g.pos - h.pos).abs() == 1 && (g.x - h.x).abs() <= HEAD_W * sp).find_map(|(g, gs)| {
                // 邻头的干朝着远离这个头的那边（这个头在上、邻头干朝下，反之亦然）
                if gs.up != (h.y > g.y) {
                    return None;
                }
                let st = stems::second_stem(&f.stem_ink(), h, sp, f.unit.thick, gs, &bar)?;
                let others: Vec<&Head> = row.iter().map(|(g, _)| g).collect();
                short_stem_clear(f, h, &st, sp, FILLED_HALF_W * sp, &others).then_some(st)
            });
            if let Some(st) = found {
                seconds.push((h.clone(), st));
            }
        }
        row.extend(seconds);
        // 两声部差二度、上声部朝上的干与下声部朝下的干印在同一列，两个头却都挂上了同一根干（读成和弦）：
        // 离干端远的那个头（共一根朝下的干时是上头）在那一列反方向另有一根至少 `MIN_LEN` 的干，改挂那根。
        // 和弦的干只往一边伸，越过远端那个头再伸出一整根干长的是另一声部的干（新编 009 一类：G4 朝上、F4 朝下）
        let tol = (sp / 4.0).round() as i64;
        let split: Vec<(usize, Stem)> = row
            .iter()
            .enumerate()
            .filter(|(_, (h, hs))| row.iter().any(|(g, gs)| (g.pos - h.pos).abs() == 1 && (gs.x - hs.x).abs() <= tol && gs.up == hs.up && hs.up == (h.y > g.y)))
            .filter_map(|(i, (h, hs))| {
                let st = stems::second_stem(&f.stem_ink(), h, sp, f.unit.thick, hs, &bar)?;
                let len = if st.up { h.y - st.top as f64 } else { st.bottom as f64 - h.y };
                (len >= stems::MIN_LEN * sp).then_some((i, st))
            })
            .collect();
        for (i, st) in split {
            row[i].1 = st;
        }
        // 挂不上干的：是和弦里叠着的头、两头之间那截干印断了的，借邻头的干（[`stacked_stem`]）。
        // 借到干的头再借给下一个：一摞头中间断了不止一处时，离干远的那个只够得着旁边同样没干的头
        let mut stacked: Vec<(Head, Stem)> = Vec::new();
        loop {
            let more: Vec<(Head, Stem)> = seeds
                .iter()
                .filter(|(h, st)| st.is_none() && !stacked.iter().any(|(o, _)| o == h))
                .filter_map(|(h, _)| Some((h.clone(), stacked_stem(f, h, row.iter().chain(&stacked).map(|(g, gs)| (g, gs)), sp)?)))
                .collect();
            if more.is_empty() {
                break;
            }
            stacked.extend(more);
        }
        let left = seeds.iter().filter(|(h, st)| st.is_none() && !stacked.iter().any(|(o, _)| o == h));
        bare.extend(left.map(|(h, _)| h.clone()));
        row.extend(stacked);
        // 小号行不进样本：头小，干、杠在它自己的尺子里偏粗
        if row_k[si] == 1.0 {
            samples.extend(heads::fullest(row.iter().map(|(h, _)| h.clone()).filter(|h| at_home(h)).collect(), sp).iter().map(|h| (h.x, h.y, sp)));
        }
        cands.extend(row);
    }
    // 过了两行中点的头（[`heads::reach`]）：同一处墨在它离得近的那一行也有候选的，归那一行
    let home: Vec<(f64, f64)> = cands.iter().map(|(h, _)| h).chain(&bare).filter(|h| at_home(h)).map(|h| (h.x, h.y)).collect();
    let stays = |h: &Head| {
        let sp = f.staves[h.staff].space();
        at_home(h) || !home.iter().any(|&(x, y)| (x - h.x).abs() < HEAD_W / 2.0 * sp && (y - h.y).abs() < sp / 2.0)
    };
    cands.retain(|(h, _)| stays(h));
    bare.retain(stays);
    // 样本按墨的上下沿摆正再叠：头高过一格时相邻两级的种子框都撑得满，头又往右上斜，[`heads::fullest`] 留下的多是低一级偏左的，
    // 样本成片偏低约一成线距，叠出来的模板跟着偏低，比一格高的头就被判低一级（天父世界、Remember Me 整行低一级）
    for s in &mut samples {
        if let Some(y) = heads::rim_mid(&solid, s.0, s.1, s.2) {
            s.1 = y;
        }
    }
    // 模板：挂得上干的种子叠出来
    let tpl = Template::bootstrap(&solid, &samples).unwrap_or_else(Template::synthetic);
    SeedStage { solid, cands, bare, samples, tpl, row_k }
}

/// 本页符头比常见的大多少（不小于 1）：实心头模板量出的头宽比 `HEAD_W`。空心头的孔、外圈的尺寸上限照它放大。
pub fn head_scale(f: &PageFrame, attrs: &[RowAttrs]) -> f64 {
    scale_of(&seed_stage(f, attrs, &Claims::new(f)).tpl)
}

fn scale_of(tpl: &Template) -> f64 {
    (tpl.head_width() / HEAD_W).max(1.0)
}

/// 空心头半宽（相对线距，照本页头的放大倍数放大）：找同音共头的另一根干时当头的左右缘。
const UNISON_HALF_W: f64 = 0.6;

/// 短于 [`stems::MIN_LEN`] 的干（共头的第二根、差二度共列的那根）可信：远端不落在同谱表另一个头里（`hw`：与头横向相距多远内算），
/// 伸出头外那段两旁 0.4 格的列上有墨的行不到五分之一（相邻的头或头上小环的壁连成的竖墨两旁多在四分之一以上，真的短干几乎全空）。
fn short_stem_clear(f: &PageFrame, h: &Head, st: &Stem, sp: f64, hw: f64, others: &[&Head]) -> bool {
    let far = if st.up { st.top } else { st.bottom } as f64;
    if others.iter().any(|g| g.staff == h.staff && g.pos != h.pos && (g.x - h.x).abs() <= hw && (g.y - far).abs() <= 0.75 * sp) {
        return false;
    }
    let side = if st.up { -1.0 } else { 1.0 };
    let d = (0.4 * sp).round() as i64;
    let (r0, r1) = ((h.y + side * 0.6 * sp).round() as i64, far as i64);
    let (lo, hi) = (r0.min(r1), r0.max(r1));
    let n = (hi - lo + 1).max(1);
    let k = (lo..=hi).filter(|&r| f.ink.at(st.x - d, r) != BG || f.ink.at(st.x + d, r) != BG).count() as i64;
    k * 5 < n
}

/// 空心头短的第二根干那一侧、离头一格上下另有一个孔（和弦里差三度的空心头，认没认出来都算）：那根「干」是那个头的外圈侧壁
/// 接着本头外圈连成的竖墨，不是干。孔中心横向在头半宽 `hw` 以内、纵向离头心 0.5~1.75 格、在干伸出的那一边。
fn hole_on_stem_side(holes: &hollow::Holes, h: &Head, st: &Stem, sp: f64, hw: f64) -> bool {
    let side = if st.up { -1.0 } else { 1.0 };
    holes.list.iter().any(|&((x, y, w, hh), _, _)| {
        let (cx, cy) = (x as f64 + w as f64 / 2.0, y as f64 + hh as f64 / 2.0);
        let dy = (cy - h.y) * side;
        (cx - h.x).abs() <= hw && (0.5 * sp..=1.75 * sp).contains(&dy)
    })
}

/// 只有一个头的和弦，别的都空着（单独探杠尾用，见 [`beams::lone_tails`]）。
fn lone_chord(h: &Head, stem: Option<Stem>) -> Chord {
    Chord { x: h.x, heads: vec![h.clone()], stem, tails: 0, beamed: false, beam: 0, dots: 0, hooked: 0, arts: Vec::new(), tuplet: None, pinned: false, graces: Vec::new(), grace_x: Vec::new(), grace_slur: false }
}

/// 一页各行谱的音符（与 `staves` 同序）。
pub fn page_notes(f: &PageFrame, attrs: &[RowAttrs], ocr: Option<&dyn crate::attrs::DigitReader>) -> Vec<RowNotes> {
    let claims = Claims::new(f);
    let from_of = |si: usize| x_from(f, attrs, si);
    let SeedStage { solid, mut cands, bare, samples, tpl, row_k } = seed_stage(f, attrs, &claims);
    // 量符头、找干用的尺子：小号行的跟着缩
    let sp_of = |si: usize| f.staves[si].space() * row_k[si];
    // 种子框里墨的满度低于本页一成分位的（没有就空着），原地就过了门槛也照下面「救回来的」办，等空心头认完再收：差三度的两个空心头
    // 夹着一条加线时，中间那团墨四角漏白、模板照样过门槛（新编 084、065）。干端有杠或尾的不算——空心头的干上没有这两样，
    // 一并延后的话空心头几路先把淡印的八分头占成二分（奇妙的祝福、作基督门徒）
    let thin: Vec<bool> = {
        let mut v: Vec<f64> = cands.iter().map(|(h, _)| h.fill).collect();
        v.sort_by(f64::total_cmp);
        let low = v.get(v.len() / 10).copied().unwrap_or(0.0);
        cands.iter().map(|(h, st)| h.fill < low && beams::lone_tails(&f.ink, &lone_chord(h, Some(*st)), sp_of(h.staff), f.unit.thick) == 0).collect()
    };
    // 逐个打分，比本页中位数差得多的丢掉
    for (h, _) in cands.iter_mut() {
        let (s, x, y) = tpl.best_score(&solid, h.x, h.y, sp_of(h.staff), 1);
        (h.score, h.x, h.y) = (s, x, y);
    }
    let sample_scores: Vec<f64> = samples.iter().map(|&(x, y, sp)| tpl.best_score(&solid, x, y, sp, 1).0).collect();
    let floor = dolce_omr_core::geom::median(&sample_scores, 0.0) - TPL_DROP;
    // 不够门槛的，按干重定头心再量一次：头一侧紧贴着别的墨（下一个音的临时记号）时，种子按连成一块的墨取中心，偏向那一侧，
    // 模板只在种子旁一像素内找、对不上头。干在头的哪一缘是定的（朝上贴右缘、朝下贴左缘），头心离干半个头宽。
    // 这样救回来的头先不进实心头表，等空心头几路都认完再收，和已认的头（多半是空心头）横向不到半个头宽、谱位差不过 1 的丢掉：差三度的两个空心头
    // （二分和弦）之间，上头的下缘、谱线、下头的上缘叠成一团实墨，挪正了也像实心头（新编 065、180 把 F+A 二分认成 G 四分），先收了
    // 它，空心头几路就当那里已有头、不再认。两头压着加线时孔不完整，按孔判夹在中间不可靠
    let half = tpl.head_width() / 2.0;
    let mut moved = thin;
    for (i, (h, st)) in cands.iter_mut().enumerate().filter(|(_, (h, _))| h.score < floor) {
        let sp = sp_of(h.staff);
        let ax = st.x as f64 + if st.up { -half * sp } else { half * sp };
        let (s, x, y) = tpl.best_score(&solid, ax, h.y, sp, 2);
        if s > h.score {
            (h.score, h.x, h.y) = (s, x, y);
            moved[i] = true;
        }
    }
    let (cands, low): (Vec<_>, Vec<_>) = cands.into_iter().zip(moved).partition(|((h, _), _)| h.score >= floor);
    let (cands, moved): (Vec<(Head, Stem)>, Vec<bool>) = cands.into_iter().unzip();
    // 争同一处墨的相邻音级候选：取总分最高的一组（分 = 模板分高出门槛多少）
    // 救回来的另做一组：挪过的头分数涨了，和原地的候选一起争，会把原本对的头挤成上下两个邻音级
    let pick_of = |rescue: bool| -> Vec<usize> {
        let idx: Vec<usize> = (0..cands.len()).filter(|&i| moved[i] == rescue).collect();
        let hs: Vec<Head> = idx.iter().map(|&i| cands[i].0.clone()).collect();
        let w: Vec<f64> = hs.iter().map(|h| h.score - floor + 0.01).collect();
        let tall = |i: usize| {
            let (h, sp) = (&hs[i], sp_of(hs[i].staff));
            let (cx, cy, far) = (h.x.round() as i64, h.y.round() as i64, sp.round() as i64);
            let q = (sp * LONE_COLS).round() as i64;
            let runs = (-q..=q).map(|dx| (-far..=far).filter(|&dy| solid.at(cx + dx, cy + dy) != BG).count() as f64);
            dolce_omr_core::geom::median(&runs.collect::<Vec<_>>(), 0.0) >= resolve::LONE_RUN * sp
        };
        resolve::pick(&hs, &w, &sp_of, &tall).into_iter().map(|k| idx[k]).collect()
    };
    let (kept, rescued) = (pick_of(false), pick_of(true));
    let mut all: Vec<(Head, Option<Stem>)> = kept.into_iter().map(|i| (cands[i].0.clone(), Some(cands[i].1))).collect();
    all.extend(displaced_seconds(f, &solid, &tpl, floor, &all, low.into_iter().map(|(c, _)| c)));
    // 空心头与全音符
    let holes = hollow::page_holes(f);
    let filled = all.clone();
    for (si, k) in row_k.iter().enumerate() {
        all.extend(hollow::hollow_heads(f, &holes, &claims, si, from_of(si), scale_of(&tpl) * k, &filled));
    }
    unpair_stems(&mut all);
    // 环有缺口、内腔漏出去的空心头
    if std::env::var("OMR_NO_OPEN").is_err() {
        for (si, k) in row_k.iter().enumerate() {
            let more = hollow::open_cavity_heads(f, &holes, &claims, si, from_of(si), scale_of(&tpl) * k, &all);
            all.extend(more);
        }
    }
    // 挂着空心头的干上，孔、开口内腔两路都没认出的空心头
    if std::env::var("OMR_NO_ALONG").is_err() {
        let more = hollow::along_stem_heads(f, &holes, &|si| scale_of(&tpl) * row_k[si], &all);
        all.extend(more);
    }
    // 按干重定头心救回的实心头，别的头（多半是空心头）没占那团墨、也不在别的头的干梢上的才收。干梢接符杠那一团墨挪正了也像头（新编 190）；
    // 真要救的头（旁边贴着临时记号）在自己那根干的根上。和弦的干印歪了，从下头往上量常在上头处走出列外、断在那里，
    // 上头就像落在它的干梢上：上头自己量出来的干还往外伸出一根干长（[`stems::MIN_LEN`]）的不是梢
    let late: Vec<(Head, Option<Stem>)> = rescued
        .into_iter()
        .map(|i| (cands[i].0.clone(), Some(cands[i].1)))
        .filter(|(h, st)| {
            let sp = f.staves[h.staff].space();
            let st = st.unwrap();
            !all.iter().any(|(o, os)| {
                let near = (o.x - h.x).abs() < half * sp && (o.pos - h.pos).abs() <= 1;
                let free = if st.up { h.y - st.top as f64 } else { st.bottom as f64 - h.y };
                let tip = os.is_some_and(|os| !(os.up == st.up && free >= stems::MIN_LEN * sp) && (os.x - st.x).abs() as f64 <= SAME_STEM * sp && (if os.up { os.top } else { os.bottom } as f64 - h.y).abs() < 0.75 * sp);
                o.staff == h.staff && (near || tip)
            })
        })
        .collect();
    all.extend(late);
    // 干印成一串短截的清晰实心头：别的几路都认完，没占着那团墨的才收
    let mut dashed: Vec<(Head, Stem)> = Vec::new();
    let rooted = beams::rooted(&all, &f.staves);
    let stemless = bare.clone();
    let row_rests = rests::page_rests(f, from_of, &row_k);
    let on_rest = |h: &Head| row_rests.get(h.staff).is_some_and(|rs| rs.iter().any(|r| (r.rect.0..=r.rect.0 + r.rect.2).contains(&h.x) && (r.rect.1..=r.rect.1 + r.rect.3).contains(&h.y)));
    for mut h in bare {
        let sp = sp_of(h.staff);
        // 贴在邻头那根干另一侧的（二度错开）：借那根干
        if let Some((h, st)) = across_stem(&solid, &tpl, floor, &h, all.iter().filter_map(|(g, gs)| Some((g, gs.as_ref()?))).chain(dashed.iter().map(|(g, gs)| (g, gs))), sp) {
            dashed.push((h, st));
            continue;
        }
        (h.score, h.x, h.y) = tpl.best_score(&solid, h.x, h.y, sp, 1);
        if h.score < floor || all.iter().any(|(o, _)| o.staff == h.staff && (o.x - h.x).abs() < half * sp && (o.pos - h.pos).abs() <= 1) {
            continue;
        }
        // 同一列上后来才认出、挂着干的头（空心头几路、救回来的）也借：一摞里挂得住干的只有印花成空心样的那个，
        // 混着的头型由 `resolve::resolve_mixed_kinds` 裁
        if let Some(st) = stacked_stem(f, &h, all.iter().filter_map(|(g, gs)| Some((g, gs.as_ref()?))), sp) {
            dashed.push((h, st));
            continue;
        }
        let edges = ((h.x - half * sp).round() as i64, (h.x + half * sp).round() as i64);
        let broken = worn_stem(f, &claims, &h, edges);
        // 连零星几截都接不上的：杠作证补一根，头本身要认得牢（分不低于本页中位数一半的宽限）
        let sure = h.score >= floor + TPL_DROP / 2.0;
        if let Some(st) = broken.or_else(|| sure.then(|| beams::under_beam(&f.ink, &rooted, &h, edges, h.score >= floor + TPL_DROP, sp, f.unit.thick)).flatten()) {
            dashed.push((h, st));
        } else if sure && !on_rest(&h) && lone_oval(&f.ink, &h, half, sp, f.unit.thick) {
            let st = ghost_stem(f, &claims, &h, edges, all.iter().filter_map(|(g, gs)| Some((g, gs.as_ref()?))), sp);
            dashed.push((h, st));
        }
    }
    let hs: Vec<Head> = dashed.iter().map(|(h, _)| h.clone()).collect();
    let w: Vec<f64> = hs.iter().map(|h| h.score - floor + 0.01).collect();
    all.extend(resolve::pick(&hs, &w, &sp_of, &|_| false).into_iter().map(|i| (dashed[i].0.clone(), Some(dashed[i].1))));
    stacks::fill(f, &solid, &InkSum::new(&solid), &tpl, &sp_of, &claims, floor, &stemless, &mut all);

    beams::in_beam(&f.ink, &mut all, &f.staves);
    // 两声部同音共用一个头（上下各一根干）：一个头出两个音，各挂各的干
    let scale = scale_of(&tpl);
    let twins: Vec<(Head, Option<Stem>)> = all
        .iter()
        .filter_map(|(h, st)| {
            let st = st.as_ref()?;
            let sp = f.staves[h.staff].space();
            let edges = (h.kind != heads::HeadKind::Filled).then(|| {
                let hw = UNISON_HALF_W * scale * sp;
                ((h.x - hw).round() as i64, (h.x + hw).round() as i64)
            });
            let other = stems::unison_stem(&f.stem_ink(), h, sp, f.unit.thick, edges, st, &|x| claims.bar_col(h.staff, x))?;
            // 短于 MIN_LEN 的第二根干（真的是本子把共头那根干印短，远端悬空、两旁空白；空心头上的也有，只伸出一格八九），假的几种：
            // - 空心头：外圈接着和弦里差三度那个空心头的侧壁，连成一格半的竖墨，侧壁旁是对方的空腔，看不出不是干——
            //   按那一侧离头一格上下另有孔排除（[`hole_on_stem_side`]；原先空心头一律不收，漏掉印短的共头干）；
            // - 远端落在同谱表另一个已认的头里；
            // - 伸出头外那段两旁 0.4 格的列上有五分之一以上的行有墨：相邻那个头（本身可能漏认）或头上小环的壁。
            //   真的短干两旁几乎全空（读到最多一两行），假的多在四分之一以上
            // 试过不留：按伸出段的行宽（真的干也有本页线宽一倍半）、左右缘游移（贴头那几行被头墨拉开）分，都分不开；
            // 斜着收进头里的弧端（远端悬空、两旁空白）仍会当成短干
            let far = if other.up { other.top } else { other.bottom } as f64;
            if (h.y - far).abs() < stems::MIN_LEN * sp {
                if h.kind != heads::HeadKind::Filled && hole_on_stem_side(&holes, h, &other, sp, UNISON_HALF_W * scale * sp) {
                    return None;
                }
                let others: Vec<&Head> = all.iter().map(|(g, _)| g).collect();
                if !short_stem_clear(f, h, &other, sp, UNISON_HALF_W * scale * sp, &others) {
                    return None;
                }
            }
            Some((h.clone(), Some(other)))
        })
        .collect();
    all.extend(twins);
    let buried = marks::drop_buried_acc_heads(f, &mut all);
    let mut rows = build_rows(&f.layout, &f.ink, all, false);
    for (row, rs) in rows.iter_mut().zip(row_rests) {
        row.rests = rs;
    }
    drop_misread(f, &mut rows);
    worn_filled(f, &holes, &mut rows);
    beams::tails(&f.ink.sealed((beams::SPECK_AREA * f.unit.space * f.unit.space).round() as usize), &mut rows, &f.staves, f.unit.thick);
    beams::faded(&f.ink, &mut rows, &f.staves);
    for row in rows.iter_mut() {
        resolve::ring_stacks(&mut row.chords, |si| f.staves[si].space());
        for c in row.chords.iter_mut() {
            resolve::resolve_mixed_kinds(c, floor + TPL_DROP * SURE_KIND);
        }
        let sps: Vec<f64> = f.staves.iter().map(|s| s.space()).collect();
        unison_pairs(&mut row.chords, |si| sps[si]);
        row.chords.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
    let mut placed: Vec<_> = rows.iter_mut().enumerate().map(|(si, row)| marks::marks(f, si, from_of(si), &buried, row)).collect();
    alike::by_example(f, &InkSum::new(&f.ink), from_of, &mut rows, &mut placed);
    marks::page_dots(f, from_of, &row_k, &mut rows);
    artics::artics(f, &mut rows);
    arpeggio::arpeggios(f, &mut rows);
    tuplets::tuplets(f, &mut rows, ocr);
    let sum = InkSum::new(&solid);
    for (si, row) in rows.iter_mut().enumerate() {
        let mut gs = graces::from_chords(f, si, row);
        gs.extend(graces::raster(f, &solid, &sum, &claims, si, from_of(si), row));
        graces::attach(row, f.staves[si].space(), &gs);
    }
    if std::env::var_os("OMR_RESIDUAL").is_some() {
        residual(f, attrs, &solid, &claims, &holes, scale, &mut rows);
    }
    rows
}

/// 四周空白、独自成块的斜椭圆：干整根印没了的实心头。凭形状认，不看干：左右两旁除了加线没有墨（字、临时记号的笔画、粗小节线都挨着别的墨），
/// 上下也没有接着的墨；左上、右下两角是空的（全休止、二分休止是方块，四角都满）。
fn lone_oval(ink: &InkLayers, h: &Head, half: f64, sp: f64, thick: f64) -> bool {
    let (cx, cy) = (h.x.round() as i64, h.y.round() as i64);
    let inked = |xs: std::ops::RangeInclusive<i64>, ys: std::ops::RangeInclusive<i64>| ys.map(|y| xs.clone().filter(|&x| ink.at(x, y) == INK).count()).collect::<Vec<_>>();
    let r = (LONE_ROWS * sp).round() as i64;
    // 两旁：有墨的行不多过一条加线
    let side = |dir: i64| {
        let (a, b) = (cx + dir * ((half + LONE_CLEAR.0) * sp).round() as i64, cx + dir * ((half + LONE_CLEAR.1) * sp).round() as i64);
        let rows = inked(a.min(b)..=a.max(b), cy - r..=cy + r).into_iter().filter(|&n| n > 0).count() as f64;
        rows <= (2.0 * thick).max(0.25 * sp) + 1.0
    };
    // 上下：头的中段正对着的那一条不成片（零星的加线、谱线残墨不算）
    let q = (0.25 * sp).round() as i64;
    let cap = |dir: i64| {
        let (a, b) = (cy + dir * (0.7 * sp).round() as i64, cy + dir * (0.95 * sp).round() as i64);
        inked(cx - q..=cx + q, a.min(b)..=a.max(b)).into_iter().filter(|&n| n > 0).count() as f64 <= thick + 1.0
    };
    // 左上、右下两角
    let corner = |dir: i64| {
        let (x0, y0) = (cx + dir * (0.45 * sp).round() as i64, cy + dir * (0.3 * sp).round() as i64);
        let (x1, y1) = (x0 + dir * (0.2 * sp).round() as i64, y0 + dir * (0.2 * sp).round() as i64);
        let n: usize = inked(x0.min(x1)..=x0.max(x1), y0.min(y1)..=y0.max(y1)).into_iter().sum();
        (n as f64) < 0.5 * (((x1 - x0).abs() + 1) * ((y1 - y0).abs() + 1)) as f64
    };
    side(-1) && side(1) && cap(-1) && cap(1) && corner(-1) && corner(1)
}

/// [`lone_oval`]：看两旁时看头心上下这么多格的行；两旁从头缘外多远看到多远（相对线距）。
const LONE_ROWS: f64 = 0.4;
const LONE_CLEAR: (f64, f64) = (0.2, 0.45);

/// 给 [`lone_oval`] 认下的头虚拟一根干：同一列上有挂着干、干朝另一头伸的头就借它的（一摞和弦里干在两头之间那截印没了）；
/// 否则看头两侧的列上哪边留的墨多（磨剩的点、远端的旗），都没有就照记谱惯例，头在第三线及以上朝下、以下朝上。
/// 干长照惯例一个八度，那附近留着墨的以墨为准。
fn ghost_stem<'a>(f: &PageFrame, claims: &Claims, h: &Head, edges: (i64, i64), hosts: impl Iterator<Item = (&'a Head, &'a Stem)>, sp: f64) -> Stem {
    let cy = h.y.round() as i64;
    let host = hosts.filter(|(g, gs)| g.staff == h.staff && (g.x - h.x).abs() <= STACK_DX * sp && (g.pos - h.pos).abs() <= CHORD_STACK_FAR && gs.up == (h.y > g.y)).min_by_key(|(g, _)| (g.pos - h.pos).abs());
    if let Some((_, gs)) = host {
        return if gs.up { Stem { bottom: gs.bottom.max(cy), ..*gs } } else { Stem { top: gs.top.min(cy), ..*gs } };
    }
    // 头缘那一列上，从头外到五格远，有墨的行
    let trace = |up: bool| -> Vec<i64> {
        let x = if up { edges.1 } else { edges.0 };
        if claims.bar_col(h.staff, x) {
            return Vec::new();
        }
        let (a, b) = ((0.7 * sp) as i64, (4.5 * sp) as i64);
        (a..=b).filter(|d| (-1..=1).any(|dx| f.ink.at(x + dx, cy + if up { -d } else { *d }) == INK)).collect()
    };
    let (u, d) = (trace(true), trace(false));
    let up = if u.len() == d.len() { h.pos < 4 } else { u.len() > d.len() };
    let long = if up { &u } else { &d }.last().copied().filter(|&v| v as f64 >= 2.5 * sp).unwrap_or((3.5 * sp).round() as i64);
    if up { Stem { x: edges.1, top: cy - long, bottom: cy, up } } else { Stem { x: edges.0, top: cy, bottom: cy + long, up } }
}

/// 没有完整的干的头：印成一串短截的（[`stems::broken_stem`]）、磨成一串小点的（[`stems::dotted_stem`]）。
/// 只用在实心头上：空心头没挂上干的多是降号圈、粗线里的白斑、歌词笔画夹出的孔，旁边的零星墨也排得出一列点（试过，得失相抵）。
fn worn_stem(f: &PageFrame, claims: &Claims, h: &Head, edges: (i64, i64)) -> Option<Stem> {
    let s = &f.staves[h.staff];
    let (ink, sp, taken) = (f.stem_ink(), s.space(), |x| claims.bar_col(h.staff, x));
    let on_line = |x: f64, y: f64| (0..5).map(|k| (s.y_of(x, 2.0 * k as f64) - y).abs()).fold(f64::MAX, f64::min);
    stems::broken_stem(&ink, h, sp, f.unit.thick, edges, &taken).or_else(|| stems::dotted_stem(&ink, h, sp, f.unit.thick, edges, &taken, &on_line))
}

/// 别的记号整个被认成了音的和弦，摘掉：
/// - 弯折笔画的休止（四分及更短）：下弯的圈像空心头、中段像干。头与干全落在认出的休止框里，头心又骑在干上。
///   头摆在干一侧（离干半个头宽）的倒是真音：短干的二分音符整个一块墨，高矮宽窄都像四分休止，那个休止是假的，去掉休止；
/// - 反过来，带圆点的休止（八分及更短）框里有别的和弦的头，或有它的干穿过大半个框（四分只看干穿过），而那个和弦又伸出框外：
///   是头带着旗、头挨着残墨被认成了休止，去掉休止；
/// - 贯通两行谱的小节线：「干」从这行首线起、到下一行末线止，两端各合谱线。旁边排得挤，小节线的那一笔存疑、没占住列（[`Claims`]），
///   线旁的空白就成了空心头的孔。跨谱表的真干一端在头上、一端在杠上，不会两端都正合两行谱的边线；
///   上下两行各一根干恰好对齐、接成一条的（新编 301）两端也合，但头是实心的，故只摘全是空心头的。
fn drop_misread(f: &PageFrame, rows: &mut [RowNotes]) {
    let dbg = std::env::var_os("OMR_DBG").is_some();
    for (si, row) in rows.iter_mut().enumerate() {
        let sp = f.staves[si].space();
        let m = MISREAD_SLACK * sp;
        let inside = |r: &Rect, x: f64, y: f64| x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom();
        let within = |r: &rests::Rest, c: &Chord| {
            let b = Rect::new(r.rect.0 - m, r.rect.1 - m, r.rect.2 + 2.0 * m, r.rect.3 + 2.0 * m);
            r.rect.3 >= r.rect.2 && c.stem.is_some_and(|st| inside(&b, st.x as f64, st.top as f64) && inside(&b, st.x as f64, st.bottom as f64)) && c.heads.iter().all(|h| inside(&b, h.x, h.y))
        };
        let beside = |c: &Chord| c.stem.is_some_and(|st| c.heads.iter().all(|h| (h.x - st.x as f64).abs() >= HEAD_BESIDE * sp));
        let chords = &row.chords;
        row.rests.retain(|r| !chords.iter().any(|c| beside(c) && within(r, c)));
        let crossed = |r: &rests::Rest, c: &Chord| {
            let Some(st) = c.stem else { return false };
            let b = Rect::new(r.rect.0, r.rect.1, r.rect.2, r.rect.3);
            let over = (st.bottom as f64).min(b.bottom()) - (st.top as f64).max(b.y);
            let runs = st.x as f64 >= b.x && st.x as f64 <= b.right() && over >= REST_CROSS * b.h;
            runs || r.ntype != NoteType::Quarter && c.heads.iter().any(|h| inside(&b, h.x, h.y))
        };
        row.rests.retain(|r| !matches!(r.ntype, NoteType::Quarter | NoteType::Eighth | NoteType::N16th | NoteType::N32nd) || !chords.iter().any(|c| crossed(r, c) && !within(r, c)));
        let rests = &row.rests;
        row.chords.retain(|c| {
            let Some(st) = c.stem else { return true };
            let (x, top, bot) = (st.x as f64, st.top as f64, st.bottom as f64);
            let on_rest = rests.iter().any(|r| within(r, c));
            let edge = |v: f64, e: f64| (v - e).abs() <= BAR_END * sp;
            let hollow = c.heads.iter().all(|h| h.kind != HeadKind::Filled);
            let bar = hollow && [si.wrapping_sub(1), si].iter().any(|&u| f.staves.get(u).zip(f.staves.get(u + 1)).is_some_and(|(a, b)| edge(top, a.top(x)) && edge(bot, b.bottom(x))));
            if dbg && (on_rest || bar) {
                eprintln!("{}认成音 x{x:.0} y{top:.0}~{bot:.0} 头 {}", if bar { "小节线" } else { "休止" }, c.heads.len());
            }
            !on_rest && !bar
        });
    }
}

/// 磨花的实心头被认成空心：影印件实心头里洗出白点、白缝，够得上内腔的下限就成了孔。同一页印的空心头内腔大小相当，
/// 带干空心头的孔（被谱线劈开的两截相加）小到本页上四分位的 [`WORN_HOLE`] 以下的是白点，改回实心。
/// 取上四分位不取中位：磨花重的页上白点能占到小一半。够不上 [`WORN_MIN`] 个头的页不判；头框里找不到孔的（开口内腔那几路）不动；
/// 同一根干上另有内腔够大的空心头也不动（一根干上的头同一种，小孔是残墨填的）。
fn worn_filled(f: &PageFrame, holes: &hollow::Holes, rows: &mut [RowNotes]) {
    let area = |h: &Head| {
        let sp = f.staves[h.staff].space();
        let inside = |b: &(i64, i64, i64, i64)| (h.x - b.0 as f64 - b.2 as f64 / 2.0).abs() < 0.6 * sp && (h.y - b.1 as f64 - b.3 as f64 / 2.0).abs() < 0.45 * sp;
        holes.list.iter().filter(|(b, _, _)| inside(b)).map(|h| h.1).sum::<i64>() as f64 / (sp * sp)
    };
    let half = |c: &Chord| c.stem.is_some();
    let mut all: Vec<f64> = rows.iter().flat_map(|r| &r.chords).filter(|c| half(c)).flat_map(|c| &c.heads).filter(|h| h.kind == HeadKind::Half).map(area).filter(|&a| a > 0.0).collect();
    if all.len() < WORN_MIN {
        return;
    }
    all.sort_by(f64::total_cmp);
    let least = WORN_HOLE * all[all.len() * 3 / 4];
    for c in rows.iter_mut().flat_map(|r| &mut r.chords).filter(|c| half(c)) {
        let (worn, whole): (Vec<usize>, Vec<usize>) = (0..c.heads.len()).filter(|&i| c.heads[i].kind == HeadKind::Half).partition(|&i| (f64::MIN_POSITIVE..least).contains(&area(&c.heads[i])));
        if whole.is_empty() {
            worn.into_iter().for_each(|i| c.heads[i].kind = HeadKind::Filled);
        }
    }
}

/// [`worn_filled`]：孔不到本页上四分位的几成算白点（环粗、压线的小字号真空心头有小到三四成的）；至少多少个有孔的空心头才统计。
const WORN_HOLE: f64 = 0.3;
const WORN_MIN: usize = 8;

/// [`drop_misread`]：头心、干端可以探出休止框多少；小节线两端离谱行边线多远以内（相对线距）。
const MISREAD_SLACK: f64 = 0.15;
const BAR_END: f64 = 1.3;
/// [`drop_misread`]：干穿过休止框的高度占框高多少算「穿过」。
const REST_CROSS: f64 = 0.5;
/// [`drop_misread`]、`marks::drop_acc_heads`：头心离干这么远（相对线距）是摆在干一侧的真头。真头离干半个头宽（六成格以上），休止的弯圈骑在中段上，不到四成。
const HEAD_BESIDE: f64 = 0.5;

/// 和弦里差二度、在干两侧错开的两个实心头斜着碰在一起：外侧那个头的模板窗口一角压着邻头的墨（加线上下各一条时更显），
/// 分够不上门槛先被丢了（破碎 G3+♭B3+C4 的 ♭B3）。够不上门槛的候选，同一根干上已留下差二度、横向错开（不争同一处墨）的邻头时，
/// 把已留下的头盖着的格子扣掉再量（[`heads::Template::best_score_masked`]），过了门槛才收；和已留下的头争同一处墨的不收。
fn displaced_seconds(f: &PageFrame, solid: &crate::frame::ink::InkLayers, tpl: &Template, floor: f64, kept: &[(Head, Option<Stem>)], low: impl Iterator<Item = (Head, Stem)>) -> Vec<(Head, Option<Stem>)> {
    let mut out: Vec<(Head, Option<Stem>)> = Vec::new();
    for (mut h, st) in low {
        let sp = f.staves[h.staff].space();
        let tol = (sp / 4.0).round() as i64;
        let on_stem = |o: &Head, os: &Option<Stem>| o.staff == h.staff && os.is_some_and(|os| os.up == st.up && (os.x - st.x).abs() <= tol);
        let clash = |x: f64, out: &[(Head, Option<Stem>)]| kept.iter().chain(out).any(|(o, _)| heads::same_ink(o, &Head { x, ..h.clone() }, sp));
        // 种子按连成一团的墨取中心，两个头碰着时偏到干上：邻头在干的哪一侧是定的，这个头在另一侧、头心离干半个头宽，照那里再量一次
        let half = tpl.head_width() / 2.0 * sp;
        let mut spots: Vec<(f64, i64)> = Vec::new();
        for (o, _) in kept.iter().filter(|(o, os)| on_stem(o, os) && (o.pos - h.pos).abs() == 1) {
            if !heads::same_ink(o, &h, sp) {
                spots.push((h.x, 1));
            }
            spots.push((st.x as f64 + if o.x < st.x as f64 { half } else { -half }, 2));
        }
        spots.retain(|&(x, _)| !clash(x, &out));
        let near: Vec<(f64, f64)> = kept.iter().filter(|(o, _)| o.staff == h.staff && (o.x - h.x).abs() < 2.0 * sp && (o.y - h.y).abs() < 1.5 * sp).map(|(o, _)| (o.x, o.y)).collect();
        let best = spots.into_iter().map(|(x, r)| tpl.best_score_masked(solid, x, h.y, sp, r, &near)).max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((s, x, y)) = best.filter(|b| b.0 >= floor) {
            (h.score, h.x, h.y) = (s, x, y);
            out.push((h, Some(st)));
        }
    }
    out
}

/// 挂不上干的种子 `h` 借差二度的实心邻头那根干：和弦里二度错开的头摆在干的另一侧，那一侧通常不挂干（干朝上的头在干左、错开的那个在干右），
/// 干又断断续续的，种子自己量不出来（奇妙的祝福）。头心照干的位置摆正（离干半个头宽）、扣掉邻头再量，过了门槛才收；
/// 干要够得到这个头。
fn across_stem<'a>(solid: &crate::frame::ink::InkLayers, tpl: &Template, floor: f64, h: &Head, hosts: impl Iterator<Item = (&'a Head, &'a Stem)>, sp: f64) -> Option<(Head, Stem)> {
    let half = tpl.head_width() / 2.0 * sp;
    let hosts: Vec<(&Head, &Stem)> = hosts.filter(|(g, _)| g.staff == h.staff && (g.x - h.x).abs() <= 2.0 * sp).collect();
    let near: Vec<(f64, f64)> = hosts.iter().filter(|(g, _)| (g.y - h.y).abs() < 1.5 * sp).map(|(g, _)| (g.x, g.y)).collect();
    let reach = STACK_DX * sp;
    let best = hosts
        .iter()
        .filter(|(g, gs)| {
            let (x, side) = (gs.x as f64, (h.x - gs.x as f64).signum());
            g.kind == HeadKind::Filled
                && (g.pos - h.pos).abs() == 1
                && (g.x - x) * side < 0.0
                && ((h.x - x).abs() - half).abs() <= ACROSS_DX * sp
                && (gs.top as f64 - reach..=gs.bottom as f64 + reach).contains(&h.y)
        })
        .map(|(_, gs)| (tpl.best_score_masked(solid, gs.x as f64 + half * (h.x - gs.x as f64).signum(), h.y, sp, 2, &near), **gs))
        .max_by(|a, b| a.0.0.total_cmp(&b.0.0))?;
    let ((score, x, y), st) = best;
    let head = Head { score, x, y, ..h.clone() };
    (score >= floor && !hosts.iter().any(|(g, _)| heads::same_ink(g, &head, sp))).then_some((head, st))
}
/// [`across_stem`]：种子心离干与半个头宽可以差这么多（相对线距）。
const ACROSS_DX: f64 = 0.3;

/// [`whole_seconds`]：二度错开的两个全音符头心横距上限（相对线距）。错开一个全音符宽（约一格半）；先后两个全音符之间至少隔着小节线和两三格。
const WHOLE_SECOND_DX: f64 = 2.0;

/// 和弦里二度错开的全音符：无干，摆在一列就撞上，一个往旁边让开一个头宽，头心相距过了 [`SAME_ONSET`]，按 x 排时间线时排成先后两拍。
/// 两个无干全音符和弦有头差一级、头心横距不过 [`WHOLE_SECOND_DX`]：是同一个和弦，连同两列上另有的全音符并成一个，x 取头多的那一列。
/// 不并的话各头单成和弦，同一拍点几个无干的全音符排时间线时分进两个声部。
fn whole_seconds(chords: &mut Vec<Chord>, sp_of: impl Fn(usize) -> f64) {
    let whole = |c: &Chord| c.stem.is_none() && c.heads.iter().all(|h| h.kind == HeadKind::Whole);
    let mut moves: Vec<(usize, f64, f64)> = Vec::new();
    for a in chords.iter() {
        for b in chords.iter() {
            if !whole(a) || !whole(b) || a.heads[0].staff != b.heads[0].staff || b.x <= a.x {
                continue;
            }
            let sp = sp_of(a.heads[0].staff);
            let dx = b.x - a.x;
            if dx > SAME_ONSET * sp && dx <= WHOLE_SECOND_DX * sp && a.heads.iter().any(|p| b.heads.iter().any(|q| (p.pos - q.pos).abs() == 1)) {
                moves.push((a.heads[0].staff, a.x, b.x));
            }
        }
    }
    for (si, ax, bx) in moves {
        let sp = sp_of(si);
        let col = |x: f64, c: &Chord| (c.x - x).abs() < SAME_ONSET * sp / 2.0;
        let near = |c: &Chord| whole(c) && c.heads[0].staff == si && (col(ax, c) || col(bx, c));
        // 和弦 x 取头多的那一列（让开的是少数）；弧端等按和弦 x 找拍点，取两列中点会偏出半个头
        let count = |x: f64| chords.iter().filter(|c| near(c) && col(x, c)).map(|c| c.heads.len()).sum::<usize>();
        let main = if count(ax) > count(bx) { ax } else { bx };
        let Some(k) = chords.iter().position(near) else { continue };
        let mut heads: Vec<Head> = Vec::new();
        let mut n = 0;
        chords.retain(|c| {
            if near(c) {
                heads.extend(c.heads.iter().cloned());
                n += 1;
                n == 1
            } else {
                true
            }
        });
        heads.sort_by_key(|h| h.pos);
        let k = k.min(chords.len() - 1);
        chords[k].heads = heads;
        chords[k].x = main;
    }
}

/// 两声部同音一实一空并排（[`hollow::hollow_heads`] 的 `beside`）：两头的干在同一列上，实心头的干量出来是整列，
/// 截到空心头那段干之前，不然两头按同一根干并成一个和弦。
fn unpair_stems(all: &mut [(Head, Option<Stem>)]) {
    let halves: Vec<(usize, i32, Stem)> = all.iter().filter(|(h, _)| h.kind == HeadKind::Half).filter_map(|(h, st)| Some((h.staff, h.pos, (*st)?))).collect();
    for (h, st) in all.iter_mut() {
        let Some(st) = st.as_mut() else { continue };
        if h.kind != HeadKind::Filled {
            continue;
        }
        for &(si, pos, hs) in &halves {
            if si == h.staff && pos == h.pos && hs.x == st.x && hs.up != st.up {
                if st.up {
                    st.bottom = st.bottom.min(hs.top - 1);
                } else {
                    st.top = st.top.max(hs.bottom + 1);
                }
            }
        }
    }
}

/// 头与各自的干成和弦（同一根干的头一次成组），再按同干假头规则裁一遍。两种证据共用。
/// `exact`：干的列与朝向是准的（矢量），才按 [`back_to_back`] 拆开同一列上反向的两根干。
pub fn build_rows<P: crate::frame::ink::Probe + ?Sized>(f: &crate::page::Layout, ink: &P, all: Vec<(Head, Option<Stem>)>, exact: bool) -> Vec<RowNotes> {
    let mut rows: Vec<RowNotes> = (0..f.staves.len()).map(|_| RowNotes::default()).collect();
    for (h, st) in all {
        let sp = f.staves[h.staff].space();
        let row = &mut rows[h.staff];
        let hit = st.and_then(|st| row.chords.iter_mut().find(|c| c.stem.is_some_and(|cs| (cs.x - st.x).abs() as f64 <= SAME_STEM * sp && cs.top <= st.bottom && st.top <= cs.bottom && !opposed(&cs, &st, sp) && !(exact && back_to_back(c, &cs, &h, &st)))));
        match (hit, st) {
            (Some(c), Some(st)) => {
                let cs = c.stem.as_mut().unwrap();
                cs.top = cs.top.min(st.top);
                cs.bottom = cs.bottom.max(st.bottom);
                c.heads.push(h);
            }
            _ => row.chords.push(Chord { x: h.x, heads: vec![h], stem: st, tails: 0, beamed: false, beam: 0, dots: 0, hooked: 0, arts: Vec::new(), tuplet: None, pinned: false, graces: Vec::new(), grace_x: Vec::new(), grace_slur: false }),
        }
    }
    for row in rows.iter_mut() {
        if !exact {
            split_voices(&mut row.chords, |si| f.staves[si].space());
        }
        for c in row.chords.iter_mut() {
            c.heads.sort_by(|a, b| a.pos.cmp(&b.pos).then(a.x.total_cmp(&b.x)));
            c.heads.dedup_by(|a, b| a.pos == b.pos && (a.x - b.x).abs() < 1.0);
            resolve::chord_rules(f, ink, c);
            // x 按裁完假头剩下的头算：干端贴着符杠的「头」（杠端）偏在干的另一侧，算进去会把密排十六分的单音拉向右邻，
            // 两拍点只差不到 [`SAME_ONSET`]，排时间线时并成一个二度和弦
            c.x = c.heads.iter().map(|h| h.x).sum::<f64>() / c.heads.len() as f64;
        }
        same_column(&mut row.chords, |si| f.staves[si].space());
        whole_seconds(&mut row.chords, |si| f.staves[si].space());
        row.chords.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
    rows
}

/// 上下两声部的头紧挨着、干落在同一列，一实一空被并成一个和弦的，按声部拆开（一根干上只有一种头型，混着的到
/// [`resolve::resolve_mixed_kinds`] 只留得下一种，另一声部整个丢掉）：
/// - 实心头另有自己那根反向的干（`unison_stem` 给它配的第二根干，其实是另一声部空心头的）：把它从空心头这根干上摘掉。
///   干朝哪边看空心头摆在干的哪一侧（在右的朝下），实心头得整个在空心头的另一头；
/// - 两种头分在一列干的左右两侧，左边的（干朝上）不低于右边的（干朝下），那一列上下又都伸出头外一根干长：是接成一条的两根干，从中间分。
fn split_voices(chords: &mut Vec<Chord>, sp_of: impl Fn(usize) -> f64) {
    let kinds = |c: &Chord| -> (Vec<Head>, Vec<Head>) { c.heads.iter().cloned().partition(|h| h.kind == HeadKind::Filled) };
    let ys = |hs: &[Head]| hs.iter().fold((f64::MAX, f64::MIN), |(a, b), h| (a.min(h.y), b.max(h.y)));
    for i in 0..chords.len() {
        let Some(st) = chords[i].stem else { continue };
        let (filled, open) = kinds(&chords[i]);
        if filled.is_empty() || open.is_empty() {
            continue;
        }
        let sp = sp_of(filled[0].staff);
        let x = st.x as f64;
        let side = |hs: &[Head], right: bool| hs.iter().all(|h| (h.x - x) * (if right { 1.0 } else { -1.0 }) >= HEAD_BESIDE * sp);
        let ((ft, fb), (ot, ob)) = (ys(&filled), ys(&open));
        let half = (HEAD_BESIDE * sp).round() as i64;
        let down = side(&open, true);
        if (down || side(&open, false)) && (if down { fb < ot } else { ft > ob }) {
            let twin = |h: &Head| chords.iter().enumerate().any(|(j, o)| j != i && o.stem.is_some_and(|s| s.up == down) && o.heads.iter().any(|g| g.staff == h.staff && g.x == h.x && g.y == h.y));
            if filled.iter().all(twin) {
                let c = &mut chords[i];
                let s = c.stem.as_mut().unwrap();
                if down {
                    s.top = s.top.max(ot.round() as i64 - half);
                } else {
                    s.bottom = s.bottom.min(ob.round() as i64 + half);
                }
                s.up = !down;
                c.heads = open;
                continue;
            }
        }
        let (upper, lower) = if side(&filled, false) && side(&open, true) {
            (filled, open)
        } else if side(&open, false) && side(&filled, true) {
            (open, filled)
        } else {
            continue;
        };
        let ((ut, ub), (lt, lb)) = (ys(&upper), ys(&lower));
        let long = stems::MIN_LEN * sp;
        if ub <= lt && ut - st.top as f64 >= long && st.bottom as f64 - lb >= long {
            let mut low = chords[i].clone();
            low.heads = lower;
            low.stem = Some(Stem { top: lt.round() as i64 - half, up: false, ..st });
            let c = &mut chords[i];
            c.heads = upper;
            c.stem = Some(Stem { bottom: ub.round() as i64 + half, up: true, ..st });
            chords.push(low);
        }
    }
}

/// 上声部朝下的干与下声部朝上的干背靠背立在同一列、首尾相接（Guitar Pro 导出的谱：下声部一串十六分杠在上头、上声部紧接的八分杠在下头），
/// 从两头各量出来是同一段墨，[`opposed`] 的「各伸出对方一格」分不出。一根干上的和弦，头都在干的同一侧（二度错开的除外），
/// 干朝上的头在干左、朝下的在干右；方向相反、各在自己那侧、又不是二度的两个头，是两个音。
/// 只信矢量的干：位图量出的干列与朝向不够准，「各在自己那侧」常误判，试过在位图上开，独唱、合唱扫描、新编都净亏
fn back_to_back(c: &Chord, cs: &Stem, h: &Head, st: &Stem) -> bool {
    let own_side = |x: f64, s: &Stem| if s.up { x < s.x as f64 } else { x > s.x as f64 };
    cs.up != st.up && own_side(h.x, st) && c.heads.iter().all(|o| own_side(o.x, cs) && (o.pos - h.pos).abs() > 1)
}

/// 列差不到 [`SAME_STEM`]、纵向交叠的两根干，一根朝上一根朝下、各往自己那头伸出对方一格以上：是二度错开的两个头各自的干
///（上头朝上的干在它右缘、下头朝下的干在它左缘，两列只隔一两个线宽），不是同一根。同一根干从和弦里各头量出来，两端差不了这么多
fn opposed(a: &Stem, b: &Stem, sp: f64) -> bool {
    let (u, d) = match (a.up, b.up) {
        (true, false) => (a, b),
        (false, true) => (b, a),
        _ => return false,
    };
    ((d.top - u.top) as f64) > sp && ((d.bottom - u.bottom) as f64) > sp
}

/// 两声部同音一实一空各挂一根干并排（[`unison_pairs`]）：头心横距范围（相对线距）。空心头的干立在两头之间时两头隔开到两格多
/// （新编 064 量 1.5、2.1 格）；同一行先后两个四分至少隔两格半。
const UNISON_DX: (f64, f64) = (0.6, 2.2);

/// [`same_column`]：上声部朝上的干在左、下声部朝下的干在右时两列最多隔这么多（相对线距）。两干各贴自己的头缘，中间隔着
/// 一两道干宽再加印刷的留白（新编 061 量 0.32 格）；同一行先后两拍的干至少隔一格半。反过来下干在左、上干在右的只容 [`SAME_STEM`]
const SECOND_STEM_GAP: f64 = 0.5;

/// 两声部的干立在同一列、一上一下（上声部的头在左、下声部的头在右，如同音一实一空并排、二度错开）：是同一拍点，两个和弦的 x 都取干那一列。
/// 头心相距一个头宽，过了 [`SAME_ONSET`]，不然按 x 排时间线时排成先后两拍。
/// 二度错开的两根干各自量进对方的头里、上下交叠的，按 [`opposed`] 认（各往自己那头伸出对方一格以上）。
fn same_column(chords: &mut [Chord], sp_of: impl Fn(usize) -> f64) {
    for i in 0..chords.len() {
        for j in 0..chords.len() {
            let (Some(a), Some(b)) = (chords[i].stem, chords[j].stem) else { continue };
            let sp = sp_of(chords[i].heads[0].staff);
            // 两头差三度以内（同音、二度错开；三度的两头竖着对齐也不撞，手写体与一些排版仍把下声部的头往右错开），或下声部有头和上声部
            // 某个头竖着对齐（上声部和弦里带二度、有头翻到干右边）：同一拍的两声部，两根干才落到同一列。差得远、头又不对齐的
            // （上头在干左、下头在干右）是先后两拍：一组朝上带杠的末音、紧接着下一组朝下带杠的首音（矢量分谱量到差六、七度）
            let near = |a: &Chord, b: &Chord| b.heads.iter().map(|h| h.pos).min().unwrap_or(i32::MAX) - a.heads.iter().map(|h| h.pos).max().unwrap_or(i32::MIN) <= 2;
            let stacked = |a: &Chord, b: &Chord| a.heads.iter().any(|ha| b.heads.iter().any(|hb| (ha.x - hb.x).abs() < HEAD_W * sp / 2.0));
            let gap = (b.x - a.x) as f64;
            // 两干隔开过 [`SAME_STEM`] 或上下交叠的（二度错开）还要两声部不交叉：下声部的头不高过上声部。同一声部先朝上后朝下的两个四分
            // （上干的头在下、下干的头在上）干也贴得这么近（破碎量 0.47 格）
            let ordered = |a: &Chord, b: &Chord| b.heads.iter().map(|h| h.pos).min() >= a.heads.iter().map(|h| h.pos).max();
            let snug = gap <= SAME_STEM * sp && a.bottom < b.top;
            if a.up && !b.up && (-SAME_STEM * sp..=SECOND_STEM_GAP * sp).contains(&gap) && (a.bottom < b.top || opposed(&a, &b, sp)) && (snug || ordered(&chords[i], &chords[j])) && chords[i].x < chords[j].x && (near(&chords[i], &chords[j]) || stacked(&chords[i], &chords[j])) {
                chords[i].x = a.x as f64;
                chords[j].x = a.x as f64;
            }
        }
    }
}

/// 两声部同音一实一空、各挂一根干并排（干朝向不拘，如都朝下：实心头的干在左、空心头的干立在两头之间）：
/// 两个和弦音级全同、一个全是实心四分（不带尾不带杠，认完尾杠再看）一个全是空心头、头心横距在 [`UNISON_DX`] 内——
/// 一个和弦不会同音两个头，先后两拍的四分后面也不会只留这么点地方（新编 064）。是同一拍点，x 都取两者中点。
/// 下声部是全音符、挨在上声部同音实心头右边的（[`hollow::WHOLE_BESIDE_DX`]，上声部带不带尾杠都行）也是同一拍点：全音符的 x 取实心头的。
fn unison_pairs(chords: &mut [Chord], sp_of: impl Fn(usize) -> f64) {
    let kind = |c: &Chord| {
        let k = c.heads[0].kind;
        c.heads.iter().all(|h| h.kind == k).then_some(k)
    };
    for i in 0..chords.len() {
        for j in 0..chords.len() {
            let (a, b) = (&chords[i], &chords[j]);
            if i != j && a.stem.is_some_and(|s| s.up) && b.stem.is_none() && a.heads[0].staff == b.heads[0].staff && kind(a) == Some(HeadKind::Filled) && kind(b) == Some(HeadKind::Whole) {
                let sp = sp_of(a.heads[0].staff);
                let (lo, hi) = hollow::WHOLE_BESIDE_DX;
                if a.heads.iter().any(|p| b.heads.iter().any(|q| p.pos == q.pos && (lo * sp..=hi * sp).contains(&(q.x - p.x)))) {
                    chords[j].x = chords[i].x;
                }
                continue;
            }
            if i == j || a.stem.is_none() || b.stem.is_none() || a.heads[0].staff != b.heads[0].staff || a.heads.len() != b.heads.len() {
                continue;
            }
            let sp = sp_of(a.heads[0].staff);
            let dx = b.x - a.x;
            let unison = a.heads.iter().zip(&b.heads).all(|(p, q)| p.pos == q.pos);
            if unison && kind(a) == Some(HeadKind::Filled) && a.tails == 0 && !a.beamed && kind(b) == Some(HeadKind::Half) && (UNISON_DX.0 * sp..=UNISON_DX.1 * sp).contains(&dx.abs()) {
                let mid = (a.x + b.x) / 2.0;
                chords[i].x = mid;
                chords[j].x = mid;
            }
        }
    }
}

/// 点原图补认（会话的补音）：在 (x, y)（页内工作坐标）附近找一个头。
/// 先看首轮的空心头检出在点周围有没有；没有再用同首轮一把尺子——本页自举的实心头模板（`seed_stage`），窗口限在点的周围（横向 ±1 格、音级 ±1）、门槛放宽一档。
/// 实心头再探干与杠尾（左右两侧都看，见 [`beams::lone_tails`]）；都找不到回 None（调用方按点的位置造一个四分音符）。回 (头, 干, 杠尾数)。
pub fn head_near(f: &PageFrame, attrs: &[RowAttrs], si: usize, x: f64, y: f64) -> Option<(Head, Option<Stem>, u8)> {
    let st = f.staves.get(si)?;
    let sp = st.space();
    let claims = Claims::new(f);
    let SeedStage { solid, samples, tpl, .. } = seed_stage(f, attrs, &claims);
    let p0 = st.pos(x, y).round() as i32;
    // 空心头 / 全音符先看（实心模板放宽了门槛，空心头的环也能够上分）：同首轮的空心头检出，取点周围（横向 1.5 格、音级 ±1）最近的
    let holes = hollow::page_holes(f);
    let near = hollow::hollow_heads(f, &holes, &claims, si, x_from(f, attrs, si), scale_of(&tpl), &[])
        .into_iter()
        .filter(|(h, _)| (h.x - x).abs() <= sp * 1.5 && (h.pos - p0).abs() <= 1)
        .min_by(|a, b| ((a.0.x - x).abs() + (a.0.y - y).abs()).total_cmp(&((b.0.x - x).abs() + (b.0.y - y).abs())));
    if let Some((h, stem)) = near {
        return Some((h, stem, 0));
    }
    let sample_scores: Vec<f64> = samples.iter().map(|&(x, y, sp)| tpl.best_score(&solid, x, y, sp, 1).0).collect();
    let floor = dolce_omr_core::geom::median(&sample_scores, 0.0) - 2.0 * TPL_DROP;
    let r = sp.round().max(1.0) as i64;
    let mut best: Option<(f64, f64, f64, i32)> = None;
    for p in p0 - 1..=p0 + 1 {
        for dx in -r..=r {
            let cx = x + dx as f64;
            let (s, bx, by) = tpl.best_score(&solid, cx, st.y_of(cx, p as f64), sp, 1);
            // 一样高取离点近的音级
            if best.is_none_or(|b| s > b.0 + 1e-9 || (s > b.0 - 1e-9 && (p - p0).abs() < (b.3 - p0).abs())) {
                best = Some((s, bx, by, p));
            }
        }
    }
    let (score, hx, hy, pos) = best.filter(|b| b.0 >= floor)?;
    let head = Head { staff: si, x: hx, y: hy, pos, kind: heads::HeadKind::Filled, fill: 1.0, score, acc: None, cross: false, rid: None };
    let stem = stems::find_stem(&f.stem_ink(), &head, sp, f.unit.thick, None, &|_| false);
    let chord = lone_chord(&head, stem);
    let tails = beams::lone_tails(&f.ink, &chord, sp, f.unit.thick);
    Some((head, stem, tails))
}
