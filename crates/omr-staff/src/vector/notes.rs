//! 矢量页的**结构信息与音符候选**：字形身份直接给出「这一块是什么」（谱号、升降号、拍号数字、符头、休止、符尾、附点、奏法），
//! 其后的位置规则——行首次序（谱号 → 调号 → 拍号）、调号位置自证、挂干、成和弦、数杠、挂临时记号与附点、贴头奏法——走与位图同一份
//! （`attrs::lead` 的常数与 `Clef::key_pos`、`notes::stems::find_stem`、`notes::build_rows`、`notes::beams::tails`、
//! `notes::marks::{attach_acc, attach_dots}`、`notes::artics::{attach_fermata, attach_art, attach_tremolo}`）。
//!
//! 矢量的几何是精确的：头心就是字形框的中心，头缘就是字形框的左右缘，不用模板打分、不用拆粘连。
use super::glyphs::VSym;
use super::VecInk;
use crate::attrs::lead::{Acc, KEY_GAP, KEY_GAP_FIRST, KEY_POS_TOL};
use crate::attrs::{Change, RowAttrs};
use crate::notes::artics::{art_reach, attach_art, attach_fermata, attach_tremolo};
use crate::notes::heads::{Head, HeadKind, POS_MAX, POS_MIN};
use crate::notes::marks::{attach_acc, attach_acc_stacked, attach_dots};
use crate::notes::resolve::Claims;
use crate::notes::rests::Rest;
use crate::notes::stems::{find_stem, Stem};
use crate::notes::{beams, build_rows, RowNotes};
use crate::page::Layout;
use dolce_omr_core::sheet::music::{Clef, Key, Time, TimeSymbol};
use dolce_omr_core::sheet::score::{Art, Attrs, NoteType};

/// 头干尾一体的字形（`metNote*`）：头宽（相对线距，SMuFL 实心符头宽 1.18 格）；头心在谱表上方不出这么多个音级（再高的是速度记号里的音符）。
const HEAD_W: f64 = 1.18;
const MET_POS_MIN: f64 = -5.0;
/// 谱号要在谱行左端这么多格以内起头（同位图）。
const CLEF_WITHIN: f64 = 4.0;
/// 拍号离前一个记号最多隔这么多格（同位图）。
const TIME_GAP: f64 = 3.0;
/// 临时记号离它的符头最多几格（记号右缘到符头左缘），与符头差不过几个音级（中心同高、差不过 0.35 格）。
const TEMP_ACC_DX: f64 = 1.2;
const TEMP_ACC_POS: f64 = 0.7;
/// 空小节判据：谱表上下、小节线内侧各放这么多格（相对线距）。
const BLANK_PAD: f64 = 0.5;
/// 行首区对象串：相邻两个对象的间隙不过这么多格（相对线距；谱号与调号、调号与拍号之间约 1 格）。
const BLANK_LEAD_GAP: f64 = 1.5;
/// 符杠原语不薄于这么多（相对线距；同位图数杠的厚度下限）。
const BAND_MIN: f64 = 0.18;
/// 字号（或墨迹高）小于本页符头字号（同名符头墨迹高）中位数的这个比例的符头是倚音。
const GRACE_EM: f64 = 0.8;
/// 行中的调号串紧跟在小节线（或换谱号）之后这么多格以内。
const MID_KEY_GAP: f64 = 2.0;
/// 琶音波纹：同一列的段横向错开不过 [`ARP_COL_DX`]、上下相隔不过 [`ARP_COL_GAP`]；列右缘到和弦最左头的左缘不过 [`ARP_GAP`]（线距）。
const ARP_COL_DX: f64 = 0.3;
const ARP_COL_GAP: f64 = 0.5;
const ARP_GAP: f64 = 1.5;
/// 打击乐谱号（两道竖条）比高音谱号窄两格上下，后面的调号照高音谱号的位置起排：离谱号右缘的上限多放这么多（线距；八段锦小钗 3.3 格）。
const PERC_KEY_GAP: f64 = 1.5;
/// 行中调号串的右缘离下一个符头至少这么多格：紧贴符头的是那个音的临时记号。
const MID_KEY_CLEAR: f64 = 0.8;

/// 字形归哪一行谱：音级位置落在 [lo, hi] 里、离谱表中线最近的那一行；横向要在谱行左右端（放宽一格）之内。
fn staff_of(f: &Layout, s: &VSym, lo: f64, hi: f64) -> Option<usize> {
    let (cx, cy) = (s.cx(), s.cy());
    (0..f.staves.len())
        .filter(|&i| {
            let st = &f.staves[i];
            let p = st.pos(cx, cy);
            cx >= st.left - st.space() && cx <= st.right + st.space() && p >= lo && p <= hi
        })
        .min_by(|&a, &b| (f.staves[a].pos(cx, cy) - 4.0).abs().total_cmp(&(f.staves[b].pos(cx, cy) - 4.0).abs()))
}

/// 头的位置可以比 [`POS_MIN`] / [`POS_MAX`]（四条加线）再远这么多条加线：矢量的头是字形，不靠扫，远处的头（柳琴、高胡的高音区）
/// 只要真印着加线就收（[`far_ledger`]）。
const FAR_LEDGERS: i32 = 2;

/// 超出四条加线的头：靠谱表那一侧最外的一条加线在头左右两边都有墨（加线比头宽，两头各探出去一截）。
fn far_ledger(ink: &VecInk, st: &dolce_omr_core::sheet::staff::Staff, x: f64, pos: i32) -> bool {
    let sp = st.space();
    // 头在线上就是那条线，在间里取靠谱表那条
    let l = if pos % 2 == 0 { pos } else if pos < 0 { pos + 1 } else { pos - 1 };
    let y = st.y_of(x, l as f64);
    let dx = (HEAD_W / 2.0 + 0.15) * sp;
    let hit = |x: f64| (-1..=1).any(|d| dolce_omr_core::sheet::element::Probe::at(ink, x.round() as i64, y.round() as i64 + d) == dolce_omr_core::sheet::element::INK);
    hit(x - dx) && hit(x + dx)
}

fn clef_of(name: &str, f: &Layout, si: usize, s: &VSym) -> Option<Clef> {
    Some(match name {
        "gClef" => Clef::TREBLE,
        "gClef8vb" => Clef::TREBLE_8VB,
        "fClef" => Clef::BASS,
        // 中音谱号的中心指着第三线（位置 4）是中音、第四线（位置 2）是次中音
        "cClef" => {
            if f.staves[si].pos(s.cx(), s.cy()) < 3.0 { Clef::TENOR } else { Clef::ALTO }
        }
        "unpitchedPercussionClef1" | "unpitchedPercussionClef2" => Clef::PERCUSSION,
        _ => return None,
    })
}

/// 琶音的波纹字：专用字形，或颤音波纹同一个字竖着叠起来印（Maestro 的 `g`）——竖长的是琶音，横长的是颤音后的波纹线。
fn is_arpeggio(s: &VSym) -> bool {
    s.name.starts_with("wiggleArpeggiato") || s.name == "wiggleTrill" && s.rect.h > s.rect.w
}

fn acc_of(name: &str) -> Option<Acc> {
    match name {
        "accidentalSharp" => Some(Acc::Sharp),
        "accidentalFlat" => Some(Acc::Flat),
        "accidentalNatural" => Some(Acc::Natural),
        _ => None,
    }
}

/// 升降号指着的音级：升号、还原号是中心，降号是肚子（字形框下沿往上半格，同位图的 `acc_pos`）。
fn acc_pos(f: &Layout, si: usize, s: &VSym, kind: Acc) -> f64 {
    let st = &f.staves[si];
    match kind {
        Acc::Flat => st.pos(s.cx(), s.rect.bottom()) - 1.0,
        _ => st.pos(s.cx(), s.cy()),
    }
}

/// 排调号用的谱号：打击乐谱表也有印调号的（八段锦小钗、小鼓随全曲转调），照高音谱号的位置排（升 F 在第五线）。
fn key_clef(c: Clef) -> Clef {
    if c == Clef::PERCUSSION { Clef::TREBLE } else { c }
}

fn is_head(name: &str) -> bool {
    matches!(name, "noteheadBlack" | "noteheadHalf" | "noteheadWhole" | "noteheadDoubleWhole" | "noteheadCircleX") || is_cross(name)
}

/// 打击乐的叉形头（×）：按实心 / 空心 / 全音符同样成音，另记形状。
fn is_cross(name: &str) -> bool {
    matches!(name, "noteheadXBlack" | "noteheadXHalf" | "noteheadXWhole")
}

/// 调号串：从 `start` 起往右按位置自证一个挨一个接（升降都试，取接得多的）；回 (升降数, 右缘, 用掉的字形下标)。
/// 遇到符头（`stop`）或位置对不上就断。
fn key_chain(f: &Layout, si: usize, clef: Clef, syms: &[&VSym], start: f64, first_gap: f64, stop: f64) -> (i8, f64, Vec<usize>) {
    let sp = f.staves[si].space();
    let mut best = (0i8, start, Vec::new());
    for sharp in [true, false] {
        let (mut n, mut right, mut used) = (0usize, start, Vec::new());
        for (k, s) in syms.iter().enumerate() {
            if s.rect.x < start - sp * 0.3 || s.rect.x >= stop {
                continue;
            }
            let Some(kind) = acc_of(s.name) else { continue };
            let gap = if n == 0 { first_gap } else { KEY_GAP };
            // 调号一个比一个靠右（和弦前竖排着的几个临时记号横向叠在一处）
            if s.rect.x - right > sp * gap || n >= 7 || (n > 0 && s.rect.x < right - s.rect.w * 0.5) {
                break;
            }
            let want = clef.key_pos(sharp, n);
            let fits = kind == if sharp { Acc::Sharp } else { Acc::Flat } && want.is_some_and(|w| (acc_pos(f, si, s, kind) - w as f64).abs() <= KEY_POS_TOL);
            if !fits {
                break;
            }
            n += 1;
            right = s.rect.right();
            used.push(k);
        }
        if n > best.0.unsigned_abs() as usize {
            best = (if sharp { n as i8 } else { -(n as i8) }, right, used);
        }
    }
    best
}

/// 拍号：`[x0, x1]` 一带上下叠着的数字（上半在第三线以上、下半在以下），或骑中线的 C / ¢。回 (拍号, 右缘, 用掉的下标)。
fn time_at(f: &Layout, si: usize, syms: &[&VSym], x0: f64, x1: f64) -> Option<(Time, f64, Vec<usize>)> {
    let st = &f.staves[si];
    let cands: Vec<usize> = (0..syms.len()).filter(|&k| syms[k].rect.x >= x0 && syms[k].rect.x <= x1 && (syms[k].name.starts_with("timeSig"))).collect();
    let first = *cands.iter().min_by(|&&a, &&b| syms[a].rect.x.total_cmp(&syms[b].rect.x))?;
    let s0 = syms[first];
    match s0.name {
        "timeSigCommon" => return Some((Time { beats: 4, beat_type: 4, symbol: TimeSymbol::Common }, s0.rect.right(), vec![first])),
        "timeSigCutCommon" => return Some((Time { beats: 2, beat_type: 2, symbol: TimeSymbol::Cut }, s0.rect.right(), vec![first])),
        _ => {}
    }
    // 与第一个数字横向交叠的一列（两位数的分子分母各两个字）
    let col: Vec<usize> = cands.iter().copied().filter(|&k| syms[k].rect.x <= s0.rect.right() + st.space() * 0.6 && syms[k].name.len() == 8).collect();
    let digit = |k: usize| syms[k].name.as_bytes()[7].wrapping_sub(b'0') as u32;
    let (mut top, mut bot): (Vec<usize>, Vec<usize>) = col.iter().partition(|&&k| st.pos(syms[k].cx(), syms[k].cy()) < 4.0);
    top.sort_by(|&a, &b| syms[a].rect.x.total_cmp(&syms[b].rect.x));
    bot.sort_by(|&a, &b| syms[a].rect.x.total_cmp(&syms[b].rect.x));
    let num = |v: &[usize]| v.iter().try_fold(0u32, |acc, &k| (digit(k) <= 9).then(|| acc * 10 + digit(k)));
    let t = crate::attrs::lead::time_from(num(&top).filter(|_| !top.is_empty()), num(&bot).filter(|_| !bot.is_empty()))?;
    let right = col.iter().map(|&k| syms[k].rect.right()).fold(f64::MIN, f64::max);
    Some((t, right, col))
}

/// 一页各行谱的结构信息（行首 + 行中切换），再同系统互证（与位图同一份 `attrs::agree`）。
/// `lead`：字形字典在行首认不出谱号的行（转曲页换了一套字体）改走的行首读法（见 `vector::raster_frame`），读出谱号就用它的谱号 / 调号 / 拍号；
/// 这样的行，行中小节线后字典认不出的拍号也走同一份位图读法（`mid_time(行, 起, 止)`，裴克经文诗歌 036 中途换 3/4），
/// 还原号串后面认不出的调号同样（`mid_key(行, 谱号, 起)`，040 降 B 转 B）。
pub fn page_attrs(f: &Layout, syms: &[VSym], lead: Option<&dyn Fn(usize) -> RowAttrs>, mid_time: Option<&dyn Fn(usize, f64, f64) -> Option<Time>>, mid_key: Option<&dyn Fn(usize, Clef, f64) -> (i8, f64)>) -> Vec<RowAttrs> {
    let mut rows: Vec<RowAttrs> = Vec::with_capacity(f.staves.len());
    for si in 0..f.staves.len() {
        let st = &f.staves[si];
        let sp = st.space();
        let mut mine: Vec<&VSym> = syms.iter().filter(|s| staff_of(f, s, -6.0, 14.0) == Some(si)).collect();
        mine.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
        let head_x = |from: f64| mine.iter().filter(|s| is_head(s.name) && s.rect.x > from).map(|s| s.rect.x).fold(f64::MAX, f64::min);
        // 音或休止：行中换调号后面整行只有休止的（八段锦唢呐换一升后全是休止）也是正文
        let music_x = |from: f64| mine.iter().filter(|s| (is_head(s.name) || s.name.starts_with("rest")) && s.rect.x > from).map(|s| s.rect.x).fold(f64::MAX, f64::min);
        let mut out = RowAttrs { lead_end: st.left, ..Default::default() };
        let mut right = st.left;
        let mut clef = None;
        if let Some(s) = mine.iter().find(|s| s.rect.x <= st.left + sp * CLEF_WITHIN && clef_of(s.name, f, si, s).is_some()) {
            let mut c = clef_of(s.name, f, si, s).unwrap();
            // 高音谱号下面另有一个小 8
            if c == Clef::TREBLE && mine.iter().any(|d| d.name == "clef8" && d.cx() >= s.rect.x && d.cx() <= s.rect.right() && d.cy() > s.cy()) {
                c = Clef::TREBLE_8VB;
            }
            out.clef = Some(c);
            out.clef_sure = true;
            out.clef_box = Some(s.rect);
            right = s.rect.right();
            clef = Some(c);
        }
        let fell = match lead.filter(|_| clef.is_none()).map(|g| g(si)).filter(|r| r.clef.is_some()) {
            Some(r) => {
                clef = r.clef;
                right = r.lead_end;
                out = RowAttrs { changes: Vec::new(), ..r };
                true
            }
            None => false,
        };
        if !fell {
            if let Some(c) = clef {
                let gap = KEY_GAP_FIRST + if c == Clef::PERCUSSION { PERC_KEY_GAP } else { 0.0 };
                let (n, r, _) = key_chain(f, si, key_clef(c), &mine, right, gap, head_x(right));
                out.key = Some(Key { fifths: n });
                out.key_sure = true;
                right = right.max(r);
            }
            let end = f.bars[si].iter().map(|b| b.x0).find(|&x| x > right + sp).unwrap_or(f64::MAX).min(head_x(right)).min(st.left + sp * 14.0);
            if let Some((t, r, _)) = time_at(f, si, &mine, right - sp * 0.2, end.min(right + sp * TIME_GAP)) {
                out.time = Some(t);
                right = right.max(r);
            }
        }
        out.lead_end = right;
        // 行中切换：行首区之后的谱号、小节线（或换谱号）后紧跟的调号串（还原号串清掉旧调）、拍号
        let mut changes: Vec<Change> = Vec::new();
        let mut cur_clef = clef;
        for s in mine.iter().filter(|s| s.rect.x > right + sp * 0.5) {
            if let Some(c) = clef_of(s.name, f, si, s) {
                cur_clef = Some(c);
                changes.push(Change { x: s.cx(), attrs: Attrs { clef: Some(c), key: None, time: None, staff: 0, onset: None } });
            }
        }
        if let Some(c) = cur_clef.or(clef).map(key_clef) {
            for b in f.bars[si].iter().filter(|b| b.x > right + sp) {
                let start = b.x1;
                // 行末的提示调号、拍号（后面本行没有音、没有休止、也没有小节线了，下一行行首自己读）不收；
                // 多小节休止的横杠是路径不是字形，只能靠右边还有一根小节线认出后面是小节
                let next_bar = f.bars[si].iter().map(|b2| b2.x0).filter(|&x| x > start + sp * 2.0).fold(f64::MAX, f64::min);
                let stop = music_x(start).min(next_bar);
                if stop == f64::MAX {
                    continue;
                }
                // 右边紧挨着一个同高符头的升降号是那个音的临时记号，调号串到它为止（C 调曲子小节线后的临时还原 / 升号不当转调）
                let temp = |s: &VSym| {
                    acc_of(s.name).is_some_and(|k| {
                        let p = acc_pos(f, si, s, k);
                        mine.iter().any(|h| is_head(h.name) && h.rect.x >= s.rect.right() - sp * 0.2 && h.rect.x <= s.rect.right() + sp * TEMP_ACC_DX && (st.pos(h.cx(), h.cy()) - p).abs() < TEMP_ACC_POS)
                    })
                };
                let after: Vec<&VSym> = mine.iter().copied().filter(|s| s.rect.x > start && s.rect.x < start + sp * 8.0).take_while(|s| !temp(s)).collect();
                // 还原号串
                let nat: Vec<&&VSym> = after.iter().take_while(|s| s.name == "accidentalNatural").collect();
                let from = nat.last().map_or(start, |s| s.rect.right());
                if nat.first().is_some_and(|s| s.rect.x - start > sp * MID_KEY_GAP) {
                    continue;
                }
                let (mut n, mut r, _) = key_chain(f, si, c, &after, from, if nat.is_empty() { MID_KEY_GAP } else { KEY_GAP }, stop);
                // 还原号后面字典认不出升降号的（转曲页换了一套字体，同行首）：从还原号串右缘起走位图读法
                if n == 0 && !nat.is_empty() && fell {
                    if let Some((n2, r2)) = mid_key.map(|g| g(si, c, from)).filter(|&(n2, r2)| n2 != 0 && r2 < stop) {
                        (n, r) = (n2, r2);
                    }
                }
                if n != 0 && stop - r < sp * MID_KEY_CLEAR {
                    continue;
                }
                if n != 0 || !nat.is_empty() {
                    changes.push(Change { x: b.x + 0.5, attrs: Attrs { clef: None, key: Some(Key { fifths: n }), time: None, staff: 0, onset: None } });
                    if let Some((t, _, _)) = time_at(f, si, &after, r - sp * 0.2, r + sp * TIME_GAP) {
                        changes.push(Change { x: b.x + 0.6, attrs: Attrs { clef: None, key: None, time: Some(t), staff: 0, onset: None } });
                    }
                } else if let Some(t) = time_at(f, si, &after, start, start + sp * TIME_GAP)
                    .map(|(t, _, _)| t)
                    .or_else(|| mid_time.filter(|_| fell).and_then(|g| g(si, start, (start + sp * TIME_GAP).min(stop))))
                {
                    changes.push(Change { x: b.x + 0.6, attrs: Attrs { clef: None, key: None, time: Some(t), staff: 0, onset: None } });
                }
            }
        }
        changes.sort_by(|a, b| a.x.total_cmp(&b.x));
        out.changes = changes;
        rows.push(out);
    }
    crate::attrs::agree::system_agree(f, &mut rows);
    rows
}

/// 一页各行谱的音符：符头、干（位图同一份 `find_stem`，探针换成矢量的）、成和弦、休止、杠与尾、临时记号、附点、贴头奏法。
pub fn page_notes(f: &Layout, ink: &VecInk, attrs: &[RowAttrs], syms: &[VSym]) -> Vec<RowNotes> {
    let claims = Claims::new(f);
    let mut all: Vec<(Head, Option<Stem>)> = Vec::new();
    // 同一个符头印了两遍（同一字形、同一位置）只收一个
    let mut seen: Vec<(i64, i64, &str)> = Vec::new();
    // ⊗ 头的位置（不带干也占二分，不按 [`bare_hollow_whole`] 改全音符）
    let mut circles: Vec<(f64, f64)> = Vec::new();
    // 倚音：字号比本页符头字号的中位数小两成以上（与本页同类比，不设绝对值）；另记下来，成和弦之后挂到右边的主音上。
    // 字号相同、墨迹框比本页同名符头的中位高小两成以上的也是：Guitar Pro 导出的 PDF 倚音与主音同一字号，靠变换矩阵缩小，字号读不出差别
    let ems: Vec<f64> = syms.iter().filter(|s| is_head(s.name)).map(|s| s.em).collect();
    let grace_em = dolce_omr_core::geom::median(&ems, 0.0) * GRACE_EM;
    let head_h = |name: &str| {
        let hs: Vec<f64> = syms.iter().filter(|s| s.name == name).map(|s| s.rect.h).collect();
        dolce_omr_core::geom::median(&hs, 0.0)
    };
    let grace_h: Vec<(&str, f64)> = {
        let mut names: Vec<&str> = syms.iter().filter(|s| is_head(s.name)).map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        names.into_iter().map(|n| (n, head_h(n) * GRACE_EM)).collect()
    };
    let is_grace = |s: &VSym| s.em < grace_em || grace_h.iter().any(|&(n, h)| n == s.name && s.rect.h < h);
    let mut grace_heads: Vec<(usize, f64, i32)> = Vec::new();
    for s in syms.iter().filter(|s| is_head(s.name)) {
        let far = (FAR_LEDGERS * 2) as f64;
        let Some(si) = staff_of(f, s, POS_MIN as f64 - far - 0.5, POS_MAX as f64 + far + 0.5) else { continue };
        let st = &f.staves[si];
        let p = st.pos(s.cx(), s.cy()).round() as i32;
        if !(POS_MIN..=POS_MAX).contains(&p) && !far_ledger(ink, st, s.cx(), p) {
            continue;
        }
        let from = attrs.get(si).map_or(st.left, |a| a.lead_end);
        if s.cx() < from {
            continue;
        }
        if is_grace(s) {
            if std::env::var("OMR_GRACE_DEBUG").is_ok() {
                eprintln!("矢量倚音 si{si} x{:.0} y{:.0} {} em{:.2}/{:.2}", s.cx(), s.cy(), s.name, s.em, grace_em);
            }
            grace_heads.push((si, s.cx(), st.pos(s.cx(), s.cy()).round() as i32));
            continue;
        }
        let key = ((s.cx() * 2.0).round() as i64, (s.cy() * 2.0).round() as i64, s.name);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let (x, y) = (s.cx(), s.cy());
        if s.name == "noteheadCircleX" {
            circles.push((x, y));
        }
        let kind = match s.name {
            "noteheadBlack" | "noteheadXBlack" => HeadKind::Filled,
            // ⊗（圈叉头，打击乐）：八段锦钢片琴吊镲印成不带干的 ⊗、占二分（头形本身模型里还没有写法，照普通头记）
            "noteheadHalf" | "noteheadXHalf" | "noteheadCircleX" => HeadKind::Half,
            _ => HeadKind::Whole,
        };
        let pos = st.pos(x, y).round() as i32;
        let h = Head { staff: si, x, y, pos, kind, fill: 1.0, score: 1.0, acc: None, cross: is_cross(s.name), rid: None };
        let stem = (kind != HeadKind::Whole).then(|| find_stem(ink, &h, st.space(), f.unit.thick, Some((s.rect.x.floor() as i64, s.rect.right().ceil() as i64)), &|x| claims.bar_col(si, x))).flatten();
        all.push((h, stem));
    }
    // 整个音画成一个速度记号字形的（Anastasia 的 `metNote8thUp` 一族：头 + 干 + 尾一体）：按字形几何拆成头与干，尾数照名字。
    // 谱表上方远处的才是速度记号里的音符，不收
    let mut fused_tails: Vec<(f64, f64, u8)> = Vec::new();
    for s in syms.iter().filter(|s| s.name.starts_with("metNote")) {
        let Some(si) = staff_of(f, s, MET_POS_MIN, POS_MAX as f64 + 0.5) else { continue };
        let st = &f.staves[si];
        let sp = st.space();
        if s.cx() < attrs.get(si).map_or(st.left, |a| a.lead_end) {
            continue;
        }
        let up = !s.name.ends_with("Down");
        let (hw, hh) = (HEAD_W * sp, sp);
        let (x, y) = (s.rect.x + hw / 2.0, if up { s.rect.bottom() - hh / 2.0 } else { s.rect.y + hh / 2.0 });
        let kind = if s.name.contains("Half") { HeadKind::Half } else { HeadKind::Filled };
        let pos = st.pos(x, y).round() as i32;
        let h = Head { staff: si, x, y, pos, kind, fill: 1.0, score: 1.0, acc: None, cross: false, rid: None };
        let sx = if up { s.rect.x + hw - f.unit.thick / 2.0 } else { s.rect.x + f.unit.thick / 2.0 };
        let stem = Stem { x: sx.round() as i64, top: s.rect.y.round() as i64, bottom: s.rect.bottom().round() as i64, up };
        let tails = match s.name {
            n if n.contains("8th") => 1,
            n if n.contains("16th") => 2,
            n if n.contains("32nd") => 3,
            _ => 0,
        };
        fused_tails.push((x, y, tails));
        all.push((h, Some(stem)));
    }
    wrong_side_stems(f, ink, &claims, &mut all);
    wall_stems(f, ink, &claims, &mut all);
    unison_twins(f, ink, &claims, &mut all);
    let mut rows = build_rows(f, ink, all, true);
    for (si, row) in rows.iter_mut().enumerate() {
        bare_hollow_whole(row, &circles);
        stemless_chords(row, f.staves[si].space());
        second_pairs(row, f.staves[si].space());
        tremolo_pairs(ink.vp, row, f.staves[si].space());
    }
    // 休止
    for s in syms.iter() {
        // 全休止与二分休止常是同一个方块字形，按位置分：挂在第四线下（顶边贴第四线）的是全休止，坐在第三线上（底边贴第三线）的是二分休止。
        // 有的字体（Sibelius 的 Opus）连这个方块也落在「横条」码位上：横条字形不比一个线距宽多少的就是这个方块，同样按位置分
        let block = |s: &VSym| staff_of(f, s, -6.0, 14.0).is_some_and(|si| s.rect.w < 2.0 * f.staves[si].space());
        let ntype = match s.name {
            "restWhole" | "restHalf" | "restHBar" if s.name != "restHBar" || block(s) => match staff_of(f, s, -6.0, 14.0).map(|si| &f.staves[si]) {
                Some(st) if (s.rect.y - st.y_of(s.cx(), 2.0)).abs() < (s.rect.bottom() - st.y_of(s.cx(), 4.0)).abs() => NoteType::Whole,
                Some(_) => NoteType::Half,
                None if s.name == "restWhole" => NoteType::Whole,
                None => NoteType::Half,
            },
            "restHBar" | "restDoubleWhole" => NoteType::Whole,
            "restQuarter" => NoteType::Quarter,
            "rest8th" => NoteType::Eighth,
            "rest16th" => NoteType::N16th,
            "rest32nd" | "rest64th" => NoteType::N32nd,
            _ => continue,
        };
        let Some(si) = staff_of(f, s, -6.0, 14.0) else { continue };
        let st = &f.staves[si];
        if s.cx() < attrs.get(si).map_or(st.left, |a| a.lead_end) {
            continue;
        }
        let r = &mut rows[si].rests;
        if r.iter().any(|o| (o.x - s.cx()).abs() < 0.5 && (o.y - s.cy()).abs() < 0.5) {
            continue;
        }
        r.push(Rest { staff: si, x: s.cx(), y: s.cy(), ntype, rect: (s.rect.x, s.rect.y, s.rect.w, s.rect.h), dots: 0, arts: Vec::new(), measures: 0, rid: None, pinned: false, tuplet: None });
    }
    for row in rows.iter_mut() {
        row.rests.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
    // 杠与尾：位图同一份数杠；没杠的干，条数只按贴着干端的符尾字形给（字形身份确定；压在干端的连音数字、括线不是尾）
    beams::tails(&ink.bands_only(f.unit.space * BAND_MIN), &mut rows, &f.staves, f.unit.thick);
    for (si, row) in rows.iter_mut().enumerate() {
        let sp = f.staves[si].space();
        for c in row.chords.iter_mut().filter(|c| !c.beamed) {
            let Some(st) = c.stem else { continue };
            let tip = if st.up { st.top } else { st.bottom } as f64;
            let n = syms
                .iter()
                .filter(|s| s.name.starts_with("flag"))
                // 尾字形的根就在干端；干端若被找干时接到了贴着干端的别的墨（干上方的波音、颤音），干端探出了尾字形的外头，
                // 这时尾字形仍贴着干身、朝向与干一致，也是这根干的尾
                .filter(|s| s.rect.x >= st.x as f64 - sp * 0.3 && s.rect.x <= st.x as f64 + sp * 0.3)
                .filter(|s| {
                    (tip >= s.rect.y - sp * 0.5 && tip <= s.rect.bottom() + sp * 0.5)
                        || (s.name.ends_with(if st.up { "Up" } else { "Down" }) && s.rect.y < st.bottom as f64 && s.rect.bottom() > st.top as f64 && (s.rect.y - tip).abs().min((s.rect.bottom() - tip).abs()) <= sp * 1.5)
                })
                .map(|s| match s.name {
                    n if n.starts_with("flag8th") => 1,
                    n if n.starts_with("flag16th") => 2,
                    n if n.starts_with("flag32nd") => 3,
                    _ => 4,
                })
                .max();
            c.tails = n.unwrap_or(0);
            // 头干尾一体的字形：尾数照名字
            if let Some(&(_, _, t)) = fused_tails.iter().find(|(x, y, _)| c.heads.iter().any(|h| (h.x - x).abs() < 0.5 && (h.y - y).abs() < 0.5)) {
                c.tails = c.tails.max(t);
            }
        }
    }
    // 同干混型裁决等符尾 / 符杠定了再做（同位图路）
    for row in rows.iter_mut() {
        for c in row.chords.iter_mut() {
            crate::notes::resolve::resolve_mixed_kinds(c);
        }
    }
    // 临时记号（调号与行中调号串用掉的不算：它们在行首区之内或紧跟小节线，右边挂不上头）、附点、奏法；
    // 挂不上主音的临时记号留着，认出倚音后再挂倚音头
    let mut loose: Vec<(usize, dolce_omr_core::image::Rect, f64, Acc)> = Vec::new();
    let mut stray_arts: Vec<(usize, Art, &VSym)> = Vec::new();
    for (si, row) in rows.iter_mut().enumerate() {
        let st = &f.staves[si];
        let sp = st.space();
        let from = attrs.get(si).map_or(st.left, |a| a.lead_end);
        let mut placed: Vec<(usize, dolce_omr_core::image::Rect)> = Vec::new();
        let mut row_loose: Vec<(dolce_omr_core::image::Rect, f64, Acc)> = Vec::new();
        for s in syms.iter().filter(|s| s.cx() > from) {
            if let Some(kind) = acc_of(s.name) {
                if staff_of(f, s, POS_MIN as f64, POS_MAX as f64) == Some(si) {
                    let got = attach_acc(row, s.rect, acc_pos(f, si, s, kind), kind, sp);
                    let ok = got.is_some();
                    match got {
                        Some(ci) => placed.push((ci, s.rect)),
                        None => row_loose.push((s.rect, acc_pos(f, si, s, kind), kind)),
                    }
                    if std::env::var("OMR_VEC_DEBUG").is_ok() {
                        eprintln!("记号 {} 行{si} x{:.0} y{:.0} 位{:.1} 挂{ok}", s.name, s.cx(), s.cy(), acc_pos(f, si, s, kind));
                    }
                    if !ok && std::env::var("OMR_VEC_DEBUG").is_ok() {
                        let near: Vec<String> = row.chords.iter().flat_map(|c| c.heads.iter()).filter(|h| (h.x - s.rect.right()).abs() < sp * 4.0).map(|h| format!("({:.0},{} gap {:.2})", h.x, h.pos, (h.x - 0.6 * sp - s.rect.right()) / sp)).collect();
                        eprintln!("挂不上 {} 行{si} x{:.0} 位{:.1} 邻头 {near:?}", s.name, s.cx(), acc_pos(f, si, s, kind));
                    }
                }
            }
        }
        loose.extend(attach_acc_stacked(row, &mut placed, row_loose, sp).into_iter().map(|(r, pos, kind)| (si, r, pos, kind)));
        let dots = syms.iter().filter(|s| s.name == "augmentationDot" && s.cx() > from && staff_of(f, s, POS_MIN as f64, POS_MAX as f64) == Some(si)).map(|s| (s.cx(), s.cy()));
        attach_dots(f, si, row, dots);
        for s in syms.iter().filter(|s| s.cx() > from && staff_of(f, s, -12.0, 20.0) == Some(si)) {
            let kind = match s.name {
                n if n.starts_with("articStaccatissimo") => Art::Staccatissimo,
                n if n.starts_with("articStaccato") => Art::Staccato,
                n if n.starts_with("articTenuto") && !n.contains("Staccato") => Art::Tenuto,
                n if n.starts_with("articAccent") || n.starts_with("articMarcato") => Art::Accent,
                "ornamentTrill" => Art::Trill,
                "ornamentMordent" => Art::Mordent,
                "ornamentShortTrill" => Art::InvertedMordent,
                _ => continue,
            };
            let (dx, gap) = art_reach(kind);
            if !attach_art(row, sp, kind, s.cx(), s.cy(), s.rect, dx, gap, true) {
                stray_arts.push((si, kind, s));
            }
        }
        // 琶音：竖着一段接一段的波纹字（[`is_arpeggio`]）并成一列，挂到右边紧挨着、头的纵向范围与这一列交叠的和弦
        let mut wig: Vec<dolce_omr_core::image::Rect> = syms.iter().filter(|s| is_arpeggio(s) && s.cx() > from && staff_of(f, s, -12.0, 20.0) == Some(si)).map(|s| s.rect).collect();
        wig.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        let mut cols: Vec<dolce_omr_core::image::Rect> = Vec::new();
        for r in wig {
            match cols.iter_mut().find(|c| (c.cx() - r.cx()).abs() < ARP_COL_DX * sp && r.y <= c.bottom() + ARP_COL_GAP * sp && r.bottom() >= c.y - ARP_COL_GAP * sp) {
                Some(c) => *c = c.union(&r),
                None => cols.push(r),
            }
        }
        for c in cols {
            let hit = row
                .chords
                .iter_mut()
                .filter(|ch| ch.heads.iter().any(|h| h.y >= c.y - 0.5 * sp && h.y <= c.bottom() + 0.5 * sp))
                .filter_map(|ch| {
                    let left = ch.heads.iter().map(|h| h.x).fold(f64::MAX, f64::min) - HEAD_W / 2.0 * sp;
                    let gap = left - c.right();
                    (gap >= -0.2 * sp && gap <= ARP_GAP * sp).then_some((gap, ch))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, ch)) = hit {
                if !ch.arts.contains(&Art::Arpeggiate) {
                    ch.arts.push(Art::Arpeggiate);
                }
            }
        }
        // 震音：SMuFL 名带道数（tremolo1–4）
        for s in syms.iter().filter(|s| s.cx() > from && staff_of(f, s, -12.0, 20.0) == Some(si)) {
            if let Some(n) = s.name.strip_prefix("tremolo").and_then(|d| d.parse::<u8>().ok()).filter(|n| (1..=4).contains(n)) {
                let ok = attach_tremolo(row, sp, s.rect, n);
                if std::env::var("OMR_VEC_DEBUG").is_ok() {
                    let near: Vec<String> = row.chords.iter().filter(|c| (c.x - s.cx()).abs() < sp * 3.0).map(|c| format!("(x{:.0} 头y{:.0}~{:.0} 干{:?})", c.x, c.heads[0].y, c.heads.last().unwrap().y, c.stem.map(|t| (t.x, t.top, t.bottom)))).collect();
                    eprintln!("震音 {} 行{si} 框{:.0},{:.0} {:.0}×{:.0} 挂{ok} 邻{near:?}", s.name, s.rect.x, s.rect.y, s.rect.w, s.rect.h);
                }
            }
        }
    }
    // 奏法按离得近归行，夹在两行谱之间的会归错（上面那行的干长、重音印在干头下面时离下面那行更近）：
    // 本行挂不上的，再试同系统相邻的行
    for (si, kind, s) in stray_arts {
        let Some(sys) = f.systems.iter().find(|y| y.staves.contains(&si)) else { continue };
        let Some(k) = sys.staves.iter().position(|&i| i == si) else { continue };
        let above = s.cy() < f.staves[si].ys[2];
        let Some(&other) = (if above { k.checked_sub(1) } else { Some(k + 1) }).and_then(|j| sys.staves.get(j)) else { continue };
        let (dx, gap) = art_reach(kind);
        attach_art(&mut rows[other], f.staves[other].space(), kind, s.cx(), s.cy(), s.rect, dx, gap, true);
    }
    // 连音：文字层里的「3」（正文字体）或音乐字体的 tuplet3，按位图同一份成组规则找正对着的三个和弦
    let threes: Vec<dolce_omr_core::image::Rect> = vp_threes(ink.vp).into_iter().chain(syms.iter().filter(|s| s.name == "tuplet3").map(|s| s.rect)).collect();
    for (si, row) in rows.iter_mut().enumerate() {
        let mut found: Vec<crate::notes::tuplets::TupletCand> = Vec::new();
        for r in threes.iter().filter(|r| staff_of_point(f, r.cx(), r.y + r.h / 2.0) == Some(si)) {
            let g = crate::notes::tuplets::group_at(f, si, row, *r, bracket_span(ink.vp, *r));
            if let Some((w, rs)) = g {
                if !found.iter().any(|t| t.chords.iter().any(|i| w.contains(i)) || t.rests.iter().any(|i| rs.contains(i))) {
                    found.push(crate::notes::tuplets::TupletCand { chords: w, rests: rs, actual: 3, normal: 2 });
                }
            }
        }
        row.tuplets = found;
    }
    for s in syms.iter().filter(|s| s.name.starts_with("fermata")) {
        attach_fermata(f, &mut rows, s.rect, s.name == "fermataAbove");
    }
    for (si, row) in rows.iter_mut().enumerate() {
        let hs: Vec<(f64, i32)> = grace_heads.iter().filter(|g| g.0 == si).map(|g| (g.1, g.2)).collect();
        let sp = f.staves[si].space();
        let mut gs = crate::notes::graces::group_by_x(sp, &hs);
        for &(_, r, pos, kind) in loose.iter().filter(|l| l.0 == si) {
            crate::notes::graces::attach_acc(&mut gs, r, pos, kind.alter(), sp);
        }
        crate::notes::graces::attach(row, sp, &gs);
    }
    for (si, row) in rows.iter_mut().enumerate() {
        row.blank = blank_bars(f, ink.vp, si, attrs.get(si).map_or(f.staves[si].left, |a| a.lead_end));
    }
    rows
}

/// 一行谱里什么都没印的小节（左右小节线之间的 x 段）：谱表上下各放 [`BLANK_PAD`] 格、离两边小节线各 [`BLANK_PAD`] 格的框里，
/// 除横贯整小节的（谱线）与正文字体的字（小节号、文字指示）以外一个对象也没有。Guitar Pro 导出的谱空小节不印休止（曲末的空小节），要靠这个补整小节休止；
/// 有墨而一个音都没认出的不算（那是漏认，补休止反把漏音盖住）。
/// 行首第一小节从行首区之后算起：取读出的行首区右缘与「从谱表左缘起一个挨一个（间隙不过 [`BLANK_LEAD_GAP`] 格）的对象串」右缘的大者——
/// Guitar Pro 转曲 PDF 的谱号字形认不出，行首区右缘停在谱表左缘；只在一个音都没认出的小节上用，串多吃进一个音也不会误补。
fn blank_bars(f: &Layout, vp: &dolce_omr_core::source::vector::VecPage, si: usize, lead_end: f64) -> Vec<(f64, f64)> {
    let st = &f.staves[si];
    let sp = st.space();
    let Some(bars) = f.bars.get(si) else { return Vec::new() };
    let (y0, y1) = (st.top(st.left) - BLANK_PAD * sp, st.bottom(st.left) + BLANK_PAD * sp);
    // 框里的对象（横贯 [x0, x1] 的除外；正文字体的字不算：小节号贴在谱表上方，字底伸进框里）
    let text = |o: &dolce_omr_core::source::vector::VObj| vp.char_of(o).is_some_and(|c| super::glyphs::music_family(&c.font).is_none());
    let inside = |x0: f64, x1: f64| -> Vec<(f64, f64)> {
        vp.objs
            .iter()
            .filter(|o| !text(o))
            .map(|o| o.rect)
            .filter(|r| !(r.x <= x0 && r.right() >= x1) && r.right() > x0 && r.x < x1 && r.bottom() > y0 && r.y < y1)
            .map(|r| (r.x, r.right()))
            .collect()
    };
    let mut left = lead_end;
    if let Some(b) = bars.first() {
        let mut objs = inside(st.left + BLANK_PAD * sp, b.x0);
        objs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut right = st.left;
        for (a, z) in objs {
            if a > right + BLANK_LEAD_GAP * sp {
                break;
            }
            right = right.max(z);
        }
        left = left.max(right);
    }
    let mut out = Vec::new();
    for b in bars {
        let (x0, x1) = (left + BLANK_PAD * sp, b.x0 - BLANK_PAD * sp);
        left = b.x1;
        if x1 - x0 >= sp && inside(x0, x1).is_empty() {
            out.push((x0, x1));
        }
    }
    out
}

/// 头挂到了邻音的干上（高低八度交替的十六分：低音头右缘贴着高音朝下的干，干从高音一直伸过它）：
/// 同一根干上的头按整组定朝向（自由端是离头远的那一端），朝上的干头在左、朝下的头在右；
/// 落在另一侧、又不与正侧的头成二度（二度错开）的头不是这根干的，避开这根干重找。
/// 与正侧的头成二度的也可能是邻音（二度相邻的「附点八分 + 十六分」：前一个头右缘贴着后一个头朝下的干）——
/// 二度错开的头只有这一根干，所以避开它在头的正侧（朝下的干在头左、朝上的在头右）另找得到干的，就是挂错了。
fn wrong_side_stems(f: &Layout, ink: &VecInk, claims: &Claims, all: &mut [(Head, Option<Stem>)]) {
    let same = |a: &Stem, b: &Stem, sp: f64| (a.x - b.x).abs() as f64 <= crate::notes::SAME_STEM * sp && a.top <= b.bottom && b.top <= a.bottom;
    // (头, 干列, 是否二度错开)
    let mut redo: Vec<(usize, i64, bool)> = Vec::new();
    for i in 0..all.len() {
        let (h, Some(st)) = (&all[i].0, all[i].1) else { continue };
        let sp = f.staves[h.staff].space();
        let group: Vec<&Head> = all.iter().filter(|(g, s)| g.staff == h.staff && s.is_some_and(|s| same(&s, &st, sp))).map(|(g, _)| g).collect();
        if group.is_empty() {
            continue;
        }
        let hi = group.iter().map(|g| g.y).fold(f64::MAX, f64::min);
        let lo = group.iter().map(|g| g.y).fold(f64::MIN, f64::max);
        let up = hi - st.top as f64 >= st.bottom as f64 - lo;
        let wrong = |g: &Head| if up { g.x > st.x as f64 } else { g.x < st.x as f64 };
        if wrong(h) {
            // 单独一个头挂在反侧（二度一上一下共一列时，下头右缘贴着右邻共头音朝下的干）：重找的干也要在正侧才换，同二度错开
            redo.push((i, st.x, group.len() < 2 || group.iter().any(|g| !wrong(g) && (g.pos - h.pos).abs() == 1)));
        }
    }
    // 避开的只是那一根干的宽度：矢量干的列是准的，二度错开的两根干（上头朝上的、下头朝下的）可能只隔不到 [`SAME_STEM`] 格，
    // 按「同一根干」的容差避开会连这个头自己那根一起避掉
    let tol = |si: usize| ((f.unit.thick.ceil() as i64) + 1).min((crate::notes::SAME_STEM * f.staves[si].space()).round() as i64);
    for (i, sx, second) in redo {
        let h = all[i].0.clone();
        let (si, sp, t) = (h.staff, f.staves[h.staff].space(), tol(h.staff));
        let edges = Some(((h.x - HEAD_W * sp / 2.0).floor() as i64, (h.x + HEAD_W * sp / 2.0).ceil() as i64));
        let avoid = |x: i64| claims.bar_col(si, x) || (x - sx).abs() <= t;
        let other = find_stem(ink, &h, sp, f.unit.thick, edges, &avoid);
        if !second {
            all[i].1 = other;
            continue;
        }
        // 正侧：朝上的干在头右、朝下的在头左。整头找到的是反侧的（左边邻头朝上的干更长，先被挑走），就两半各找一遍
        let proper = |o: &Stem| if o.up { o.x as f64 > h.x } else { (o.x as f64) < h.x };
        let (l, r, c) = (edges.unwrap().0, edges.unwrap().1, h.x.round() as i64);
        let found = other
            .filter(proper)
            .or_else(|| find_stem(ink, &h, sp, f.unit.thick, Some((c, r)), &avoid).filter(|o| o.up && proper(o)))
            .or_else(|| find_stem(ink, &h, sp, f.unit.thick, Some((l, c)), &avoid).filter(|o| !o.up && proper(o)));
        if let Some(o) = found {
            all[i].1 = Some(o);
        }
    }
}

/// 两端都埋在头里的「干」是叠着的空心头侧壁连成的竖墨（Guitar Pro 三度叠起来的二分和弦，右壁一列连通，
/// 最低的头从那里往上量出一截朝上的「干」，上端落在上面那个头里；它自己那根真干从左缘往上穿过整串头、往下又伸出去，
/// 两头差不多长，判成朝上落到反侧，反倒输给了正侧这截壁）。真干总有一端伸出这一列所有的头；避开这一列重找，找不到就是没干。
fn wall_stems(f: &Layout, ink: &VecInk, claims: &Claims, all: &mut [(Head, Option<Stem>)]) {
    let buried = |all: &[(Head, Option<Stem>)], h: &Head, st: &Stem, sp: f64| {
        let in_head = |y: f64| all.iter().any(|(g, _)| g.staff == h.staff && (g.x - h.x).abs() < HEAD_W * sp / 2.0 && (y - g.y).abs() < sp / 2.0 + 1.0);
        in_head(st.top as f64) && in_head(st.bottom as f64)
    };
    for i in 0..all.len() {
        let (h, Some(st)) = (&all[i].0, all[i].1) else { continue };
        let sp = f.staves[h.staff].space();
        if !buried(all, h, &st, sp) {
            continue;
        }
        let si = h.staff;
        let t = (f.unit.thick.ceil() as i64) + 1;
        let edges = Some(((h.x - HEAD_W * sp / 2.0).floor() as i64, (h.x + HEAD_W * sp / 2.0).ceil() as i64));
        let other = find_stem(ink, h, sp, f.unit.thick, edges, &|x| claims.bar_col(si, x) || (x - st.x).abs() <= t);
        // 找不到伸出去的干就是没有干（四音全音符和弦，三度叠头两侧的壁都连成一截）
        all[i].1 = other.filter(|o| !buried(all, h, o, sp));
    }
}

/// 两声部同音共用一个头（上下各一根干）：头的另一侧还有一根反方向、只往远离头那边伸的干，就再出一个音挂那根干
///（位图同一份 `unison_stem`）。别的头已挂的干不算：二度一上一下共一列、右邻共头音朝下的干贴着左邻头的右缘，
/// 那根干是右邻头的，左邻头挂的是它自己左缘那根（[`wrong_side_stems`]）。
fn unison_twins(f: &Layout, ink: &VecInk, claims: &Claims, all: &mut Vec<(Head, Option<Stem>)>) {
    let mut twins = Vec::new();
    for (i, (h, st)) in all.iter().enumerate() {
        let Some(st) = st else { continue };
        let sp = f.staves[h.staff].space();
        let tol = (crate::notes::SAME_STEM * sp).round() as i64;
        let near = |s: &Stem| s.top as f64 <= h.y + sp && s.bottom as f64 >= h.y - sp;
        let owned: Vec<i64> = all.iter().enumerate().filter(|&(j, (g, _))| j != i && g.staff == h.staff).filter_map(|(_, (_, s))| s.filter(near).map(|s| s.x)).collect();
        let edges = Some(((h.x - HEAD_W * sp / 2.0).floor() as i64, (h.x + HEAD_W * sp / 2.0).ceil() as i64));
        let taken = |x: i64| claims.bar_col(h.staff, x) || owned.iter().any(|&o| (o - x).abs() <= tol);
        if let Some(other) = crate::notes::stems::unison_stem(ink, h, sp, f.unit.thick, edges, st, &taken) {
            // 反方向那根伸过去的那段还压着同谱表别的头：这个头不是和弦在那一侧的端头，那截竖墨是叠着的空心头的侧壁
            //（二度错开叠起来的二分和弦，左列空心头的左壁连成一截竖墨）
            let (a, b) = (other.top as f64, other.bottom as f64);
            let crossed = all.iter().any(|(g, _)| g.staff == h.staff && g.pos != h.pos && (g.x - h.x).abs() < HEAD_W * sp && g.y > a && g.y < b);
            if crossed {
                continue;
            }
            twins.push((h.clone(), Some(other)));
        }
    }
    all.extend(twins);
}

/// 没有干的空心头是全音符：二分音符必带干。有的字体全音符与二分头一样宽（Guitar Pro 的全音符只比实心头宽 4%），
/// [`glyphs::hollow_heads`](super::glyphs::hollow_heads) 按宽度分不开、都记成二分头，这里按有没有干改回。
/// 整个和弦都没有干、头都是空心二分头才改（叉形头、⊗ 不带干也照印的时值，`circles` 是 ⊗ 的位置）。
fn bare_hollow_whole(row: &mut RowNotes, circles: &[(f64, f64)]) {
    for c in row.chords.iter_mut().filter(|c| c.stem.is_none()) {
        let hollow = c.heads.iter().all(|h| h.kind == HeadKind::Half && !h.cross && !circles.iter().any(|&(x, y)| (x - h.x).abs() < 1e-6 && (y - h.y).abs() < 1e-6));
        if hollow && !c.heads.is_empty() {
            for h in c.heads.iter_mut() {
                h.kind = HeadKind::Whole;
            }
        }
    }
}

/// 没有干的全音符头各成一个和弦，到整曲装配时并排的会拆成两个声部。本行不是两声部写法的
/// （找不到并排、干朝向相反的两个和弦），同一列的全音符头（八度等）与二度错开的（横向差不到两格、音级相邻）并成一个和弦。
fn stemless_chords(row: &mut RowNotes, sp: f64) {
    let same = crate::notes::SAME_ONSET * sp;
    let stems: Vec<(f64, bool)> = row.chords.iter().filter_map(|c| c.stem.map(|s| (c.x, s.up))).collect();
    if stems.iter().any(|a| stems.iter().any(|b| a.1 && !b.1 && (a.0 - b.0).abs() < same)) {
        return;
    }
    let mut i = 0;
    while i < row.chords.len() {
        if row.chords[i].stem.is_some() || row.chords[i].heads.iter().any(|h| h.kind != HeadKind::Whole) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < row.chords.len() && row.chords[j].x - row.chords[i].x < 2.0 * sp {
            let (a, b) = (&row.chords[i], &row.chords[j]);
            let fits = b.stem.is_none() && b.heads.iter().all(|h| h.kind == HeadKind::Whole) && b.heads.iter().all(|h| a.heads.iter().all(|g| g.pos != h.pos));
            let column = (b.x - a.x).abs() < 0.5 * sp || b.heads.iter().any(|h| a.heads.iter().any(|g| (g.pos - h.pos).abs() == 1));
            if fits && column {
                let b = row.chords.remove(j);
                let a = &mut row.chords[i];
                a.heads.extend(b.heads);
                a.heads.sort_by_key(|h| h.pos);
                a.x = a.heads.iter().map(|h| h.x).sum::<f64>() / a.heads.len() as f64;
            } else {
                j += 1;
            }
        }
        i += 1;
    }
}

/// 全音符与旁边的音差二度、并排时头心横距不到这么多格（相对线距）：中间可能夹着下行干，头不一定贴着。
/// 全音符占满整小节，同一行里紧跟在它两格以内的不会是先后的下一拍。
const WHOLE_SECOND_DX: f64 = 2.0;

/// 两声部差二度、头左右错开：两个和弦各有一个头与对方差二度、横向挨着——都带干的朝向相反、头心横距不过一个头宽 [`HEAD_W`]
///（下声部朝下的在左、上声部朝上的在右，两根干各在外侧，头贴着头；朝下的头要在下，两声部交叉的是先后两音）；一方是不带干的全音符的，横距不到 [`WHOLE_SECOND_DX`]。
/// 是同一拍点，两个和弦的 x 都取左边那个的，不然按 x 排时间线时排成先后两拍、小节超拍。
/// 同向带干的先后两音差二度，矢量分谱量到最近也有一格半多；朝上在左、朝下在右共一列的另见 `notes::same_column`。
fn second_pairs(row: &mut RowNotes, sp: f64) {
    let n = row.chords.len();
    for i in 0..n {
        for j in 0..n {
            let (a, b) = (&row.chords[i], &row.chords[j]);
            if i == j || a.x >= b.x || a.heads[0].staff != b.heads[0].staff {
                continue;
            }
            let lim = match (a.stem, b.stem) {
                (Some(p), Some(q)) if p.up != q.up => crate::notes::HEAD_W,
                (None, None) => continue,
                (None, _) if a.heads.iter().all(|h| h.kind == HeadKind::Whole) => WHOLE_SECOND_DX,
                (_, None) if b.heads.iter().all(|h| h.kind == HeadKind::Whole) => WHOLE_SECOND_DX,
                _ => continue,
            };
            // 都带干的：朝下的那个头在下（音级大）——两声部上下不交叉；朝下的在上、朝上的在下是先后两音（分谱量到挨得也这么近）
            let order = |ha: &crate::notes::heads::Head, hb: &crate::notes::heads::Head| match (a.stem, b.stem) {
                (Some(p), Some(_)) => (ha.pos > hb.pos) == !p.up,
                _ => true,
            };
            if a.heads.iter().any(|ha| b.heads.iter().any(|hb| (ha.pos - hb.pos).abs() == 1 && hb.x - ha.x < lim * sp && order(ha, hb))) {
                row.chords[j].x = row.chords[i].x;
            }
        }
    }
}

/// 双音震音：同一行里前后挨着的两个没有干的全音符和弦之间悬着 1–4 道平行的厚带（不碰符头、两端不接干），
/// 两个和弦各占印的时值的一半（记 2:1、不印括号），记道数。厚带同数杠的口径（填充的平行四边形、不薄于 `BAND_MIN` 线距的线段），
/// 一摞里各道左右对齐、层距不到一格半。
fn tremolo_pairs(vp: &dolce_omr_core::source::vector::VecPage, row: &mut RowNotes, sp: f64) {
    use dolce_omr_core::source::vector::VKind;
    use dolce_omr_core::sheet::score::Tuplet;
    let bare = |c: &crate::notes::Chord| c.stem.is_none() && c.tuplet.is_none() && c.heads.iter().all(|h| h.kind == HeadKind::Whole);
    let mut order: Vec<usize> = (0..row.chords.len()).collect();
    order.sort_by(|&a, &b| row.chords[a].x.total_cmp(&row.chords[b].x));
    for w in order.windows(2) {
        let (ia, ib) = (w[0], w[1]);
        let (a, b) = (&row.chords[ia], &row.chords[ib]);
        if !bare(a) || !bare(b) {
            continue;
        }
        let ax = a.heads.iter().map(|h| h.x).fold(f64::MIN, f64::max);
        let bx = b.heads.iter().map(|h| h.x).fold(f64::MAX, f64::min);
        // 两个和弦之间夹着休止的不是一对
        if bx - ax < 2.0 * sp || row.rests.iter().any(|r| r.x > ax && r.x < bx) {
            continue;
        }
        let top = a.heads.iter().chain(&b.heads).map(|h| h.y).fold(f64::MAX, f64::min);
        let bot = a.heads.iter().chain(&b.heads).map(|h| h.y).fold(f64::MIN, f64::max);
        let (x0, x1) = (ax + 0.5 * sp, bx - 0.5 * sp);
        let region = dolce_omr_core::image::Rect::new(x0, top - 6.0 * sp, x1 - x0, bot - top + 12.0 * sp);
        // 厚带：(左, 右, 上, 下)
        let mut bands: Vec<(f64, f64, f64, f64)> = Vec::new();
        for o in vp.in_rect(&region) {
            let r = o.rect;
            if r.x < x0 || r.right() > x1 || r.y < region.y || r.bottom() > region.bottom() || o.twin_of.is_some() {
                continue;
            }
            match o.kind {
                VKind::Poly if o.fill && !o.curved && r.w >= sp && r.h <= 1.2 * sp && r.w > 2.0 * r.h => bands.push((r.x, r.right(), r.y, r.bottom())),
                VKind::Line => {
                    for l in vp.lines.iter().filter(|l| l.obj == o.id && l.w >= BAND_MIN * sp && l.len() >= sp && (l.b.1 - l.a.1).abs() < 0.5 * (l.b.0 - l.a.0).abs()) {
                        let (ya, yb) = (l.a.1.min(l.b.1), l.a.1.max(l.b.1));
                        bands.push((l.a.0.min(l.b.0), l.a.0.max(l.b.0), ya - l.w / 2.0, yb + l.w / 2.0));
                    }
                }
                _ => {}
            }
        }
        if std::env::var("OMR_VEC_DEBUG").is_ok() && !bands.is_empty() {
            eprintln!("双音震音候选 x{ax:.0}~{bx:.0} 厚带 {:?}", bands.iter().map(|b| format!("{:.0}-{:.0}×{:.0}-{:.0}", b.0, b.1, b.2, b.3)).collect::<Vec<_>>());
        }
        if bands.is_empty() {
            continue;
        }
        bands.sort_by(|p, q| p.2.total_cmp(&q.2));
        // 一摞：左右对齐（各端差不过半格）、相邻两道的层距（上缘之差）不到一格半
        let same = |p: &(f64, f64, f64, f64), q: &(f64, f64, f64, f64)| (p.0 - q.0).abs() < 0.5 * sp && (p.1 - q.1).abs() < 0.5 * sp && q.2 - p.2 < 1.5 * sp;
        if !bands.windows(2).all(|w| same(&w[0], &w[1])) || bands.len() > 4 {
            continue;
        }
        let n = bands.len() as u8;
        for (i, start) in [(ia, true), (ib, false)] {
            let c = &mut row.chords[i];
            c.tuplet = Some(Tuplet { actual: 2, normal: 1, start: false, stop: false });
            c.arts.push(if start { Art::TremoloStart(n) } else { Art::TremoloStop(n) });
        }
    }
}

/// 文字层里单独的「3」（非音乐字体；左右没有紧挨着的字，不是歌词、和弦里的一部分）。
fn vp_threes(vp: &dolce_omr_core::source::vector::VecPage) -> Vec<dolce_omr_core::image::Rect> {
    let cs = &vp.chars;
    (0..cs.len())
        .filter(|&i| cs[i].unicode == '3' as u32 && super::glyphs::music_family(&cs[i].font).is_none())
        .filter(|&i| {
            let c = &cs[i];
            let lone = |j: usize| cs.get(j).is_none_or(|d| d.generated || (d.bbox.x - c.bbox.x).abs() > c.size_scaled * 1.2 || (d.bbox.y - c.bbox.y).abs() > c.size_scaled);
            (i == 0 || lone(i - 1)) && lone(i + 1)
        })
        .map(|i| vp.rect_of(&cs[i].bbox))
        .collect()
}

/// 连音数字 `r` 两边的括线：数字竖向范围里、左右各一段横线，靠数字那端离数字不过一个数字宽。
/// 两边都有才算，回左段左端与右段右端；括线两头往下（上）折的短竖钩不看。
fn bracket_span(vp: &dolce_omr_core::source::vector::VecPage, r: dolce_omr_core::image::Rect) -> Option<(f64, f64)> {
    let gap = r.w.max(r.h * 0.5);
    let hs: Vec<(f64, f64)> = vp
        .lines
        .iter()
        .filter(|l| l.is_h() && l.w < r.h * 0.3)
        .filter(|l| {
            let y = (l.a.1 + l.b.1) / 2.0;
            y >= r.y && y <= r.bottom()
        })
        .map(|l| (l.a.0.min(l.b.0), l.a.0.max(l.b.0)))
        .collect();
    let left = hs.iter().filter(|s| s.1 <= r.x + 1.0 && r.x - s.1 <= gap).map(|s| s.0).min_by(f64::total_cmp)?;
    let right = hs.iter().filter(|s| s.0 >= r.right() - 1.0 && s.0 - r.right() <= gap).map(|s| s.1).max_by(f64::total_cmp)?;
    Some((left, right))
}

/// 点归哪一行谱（音级位置 −12 ~ 20 里离中线最近的）。
fn staff_of_point(f: &Layout, x: f64, y: f64) -> Option<usize> {
    (0..f.staves.len())
        .filter(|&i| {
            let st = &f.staves[i];
            let p = st.pos(x, y);
            x >= st.left - st.space() && x <= st.right + st.space() && (-12.0..=20.0).contains(&p)
        })
        .min_by(|&a, &b| (f.staves[a].pos(x, y) - 4.0).abs().total_cmp(&(f.staves[b].pos(x, y) - 4.0).abs()))
}
