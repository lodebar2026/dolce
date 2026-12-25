//! 结构信息：每行谱开头的谱号 → 调号 → 拍号，行中的切换，同系统互证。跨页沿用在 [`crate::song`]。
pub mod agree;
pub mod lead;
pub mod units;

use crate::page::PageFrame;
use dolce_omr_core::ocr::cache::CachedOcr;
use dolce_omr_core::ocr::surface::Gray;
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::music::{Clef, Key, Time};
use dolce_omr_core::sheet::score::Attrs;
use serde::{Deserialize, Serialize};

/// 行中的一处切换。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub x: f64,
    pub attrs: Attrs,
}

/// 一行谱的结构信息。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RowAttrs {
    /// 行首谱号；没认出为 None（整曲拼接时沿用上一行同声部的）。
    pub clef: Option<Clef>,
    pub clef_box: Option<Rect>,
    /// 读数把握大（与沿用值不同时敢改）。
    pub clef_sure: bool,
    /// 行首调号；`None` 是没读出（沿用），`Some(0)` 是确实没印。
    pub key: Option<Key>,
    pub key_sure: bool,
    /// 行首印的拍号。
    pub time: Option<Time>,
    /// 同系统里各自读出这个拍号的行数（互证前）。
    pub time_votes: u8,
    /// 行首区（谱号、调号、拍号）的右缘 x。
    pub lead_end: f64,
    pub changes: Vec<Change>,
    /// 行首拍号那一列（位图；只给同系统否决用）。
    #[serde(skip)]
    pub time_col: Option<TimeCol>,
}

/// 行首读成拍号的那一列墨：左右缘、上下沿（音级位置），与它前面（谱号、调号）的右缘。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TimeCol {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub before: f64,
}

/// 读一个数字格（拍号的上下两个数字）。回 OCR 逐字的候选（每个字按分降序的前若干名）；读不了回 None。
pub trait DigitReader: Sync {
    fn read_digit(&self, cell: &Gray) -> Option<Vec<Vec<String>>>;
    /// 读一条文字：逐字与左右缘（占条宽的比例）。
    fn read_line(&self, _strip: &Gray) -> Option<Vec<dolce_omr_core::ocr::CharPos>> {
        None
    }
    /// 检测画面里的文本行框（画面坐标）。
    fn detect(&self, _image: &Gray) -> Option<Vec<Rect>> {
        None
    }
    /// 带缓存的 OCR 本体（简谱行交简谱路线认时要它）。
    fn cached(&self) -> Option<&CachedOcr> {
        None
    }
}

impl DigitReader for CachedOcr {
    fn read_digit(&self, cell: &Gray) -> Option<Vec<Vec<String>>> {
        Some(self.rank_chars(cell, 40).ok()?.into_iter().map(|c| c.alts).collect())
    }
    fn read_line(&self, strip: &Gray) -> Option<Vec<dolce_omr_core::ocr::CharPos>> {
        CachedOcr::read_line(self, strip).ok()
    }
    fn detect(&self, image: &Gray) -> Option<Vec<Rect>> {
        CachedOcr::detect(self, image).ok()
    }
    fn cached(&self) -> Option<&CachedOcr> {
        Some(self)
    }
}

/// 一页各行谱的结构信息：逐行读行首区，再同系统互证。
pub fn page_attrs(f: &PageFrame, ocr: Option<&dyn DigitReader>) -> Vec<RowAttrs> {
    let mut rows: Vec<RowAttrs> = (0..f.staves.len()).map(|i| lead::read_lead(f, i, ocr)).collect();
    let raw: Vec<_> = rows.iter().map(|r| r.key).collect();
    agree::veto_time(f, &mut rows);
    agree::system_agree(f, &mut rows);
    agree::page_share(f, &raw, &mut rows);
    agree::align_lead(f, &raw, &mut rows);
    rows
}

/// 行中的调号串紧跟在小节线之后这么多格以内（同矢量路 `MID_KEY_GAP`）。
const MID_KEY_GAP: f64 = 2.0;
/// 行中调号串的右缘离后面第一个音至少这么多格：紧贴符头的是那个音的临时记号（同矢量路 `MID_KEY_CLEAR`）。
const MID_KEY_CLEAR: f64 = 0.8;
/// 头的半宽（格）：符头中心往左这么多是它的左缘。
const HEAD_HALF: f64 = 0.6;
/// 拍号的右缘离小节线（或前面调号串右缘）不过这么多格。
const MID_TIME_GAP: f64 = 3.0;
/// 同系统别的行在同一处读到切换：两处 x 差不过这么多格（同一根贯穿的小节线）。
const MID_SAME_X: f64 = 1.5;
/// 拍号列的左缘比小节线左缘再往左让这么多格：认成头的数字左半，头心可以压在小节线左缘上；真音的头心离小节线至少半个多头宽。
const MID_TIME_LAP: f64 = 0.5;
/// 换谱号右缘离后面的小节线不过这么多格的，算贴着小节线，管下一小节起；调号认谱号时，小节线右边这么近的换谱号也算在内。
const MID_CLEF_GAP: f64 = 1.5;
/// 行末预告区（最后一条小节线到谱行右缘）最多这么宽（格）：还原号串、新调号、拍号排满也就这些，再宽的是漏了收尾小节线的一小节。
const TAIL_MAX: f64 = 10.0;
/// 预告区至少这么宽（格）：再窄的只是谱线过了终止线一点。
const TAIL_MIN: f64 = 0.8;

/// 行中换拍号常见的那些：分子 2、3、4、6、9、12，以二分音符为一拍的只配 2~4 拍。行中的读数噪声多（小节线后的休止、和弦列
/// 也能被 OCR 读出两个「数」），读出 5、7 拍、7/2 这类少见的拍号多半是误读，要三行以上且过半的行都读到才收（當預備耶和華的路 5/4 与 3/4 交替）。
fn common_time(t: &Time) -> bool {
    matches!(t.beats, 2 | 3 | 4 | 6 | 9 | 12) && (t.beat_type != 2 || t.beats <= 4)
}

/// 一行的一处候选。
#[derive(Clone, Copy, Debug)]
struct MidCand {
    /// 小节线 x
    bar: f64,
    key: Option<Key>,
    /// 打头的还原号个数
    naturals: usize,
    /// 串上压着误认的头、休止（或是照别的行补的）：要别的行读到一样的才收，收下时把串里头的头、休止摘掉。
    veiled: bool,
    /// 调号串的左右缘。
    span: (f64, f64),
    /// 拍号与拍号列的 [左, 右]
    time: Option<(Time, f64, f64)>,
    /// 行末的预告拍号（数字列后面再没有音与小节线）：下一行行首自己读，这里不记切换，只把数字从音里认领走
    ahead: bool,
}

/// 行末预告区里误认的头、休止摘掉：最后一条小节线之后还有一小截谱行，印的是下一行的还原号、调号、拍号
/// （♭ 的肚子、♮ 的方孔、数字的圈都像空心头，整列常带着「干」）。谱行到小节线为止才算完，后面没有收尾小节线的一截里不会有音。
///
/// 收尾小节线也可能只是漏了，所以要看那一截打头的是什么：紧跟小节线的是升降号、还原号或拍号，且同系统至少两行、过半的行都这样
/// ——预告是整个系统一起印的；真音前的临时记号各行不会一齐出现。单行系统没有旁证，不动。
fn drop_tails(f: &PageFrame, rows: &[RowAttrs], notes: &mut [crate::notes::RowNotes], ocr: Option<&dyn DigitReader>) {
    let dbg = std::env::var("OMR_DBG").is_ok();
    for sys in &f.systems {
        // 各行最后一条小节线右缘；后面的谱行长短像预告区的才算
        let last = |i: usize| f.bars[i].iter().filter(|b| b.x > rows[i].lead_end + f.staves[i].space()).map(|b| b.x1).fold(f64::MIN, f64::max);
        let fits = |i: usize, x: f64| (TAIL_MIN..=TAIL_MAX).contains(&((f.staves[i].right - x) / f.staves[i].space()));
        let Some(col) = sys.staves.iter().map(|&i| (i, last(i))).filter(|&(i, x)| fits(i, x)).map(|t| t.1).max_by(f64::total_cmp) else { continue };
        let tails: Vec<(usize, f64, bool)> = sys
            .staves
            .iter()
            .filter_map(|&i| {
                let sp = f.staves[i].space();
                // 紧挨着数字的小节线这一行可能没认出来：照别的行的位置看
                let x = if (last(i) - col).abs() <= sp * MID_SAME_X { last(i) } else { col };
                if last(i) > x || !fits(i, x) {
                    return None;
                }
                let sign = lead::sign_after(f, i, x, sp * MID_KEY_GAP) || lead::read_time_hit_between(f, i, x - sp * 0.2, x + sp * MID_TIME_GAP, ocr).is_some();
                Some((i, x, sign))
            })
            .collect();
        let signs = tails.iter().filter(|t| t.2).count();
        if dbg && signs > 0 {
            eprintln!("行末预告区 {tails:?}：{signs}/{} 行", sys.staves.len());
        }
        if signs < 2 || signs * 2 <= sys.staves.len() {
            continue;
        }
        for (i, x, _) in tails {
            let n = &mut notes[i];
            for ch in n.chords.iter_mut() {
                ch.heads.retain(|h| h.x < x);
            }
            n.chords.retain(|ch| !ch.heads.is_empty());
            n.rests.retain(|r| r.x < x);
        }
    }
}

/// **行中切换**（位图）：认完音符后补一趟，小节线后紧跟的还原号串 + 调号串、拍号。判据同矢量路 `vector::notes::page_attrs`：
/// - 小节线后面本行要还有音、休止或小节线（行末的提示调号、拍号下一行行首自己读）；
/// - 调号串打头离小节线不过 `MID_KEY_GAP` 格，右缘离后面第一个音至少 `MID_KEY_CLEAR` 格（读进了第一个音的临时记号的过不了）；
/// - 拍号右缘离小节线（或调号串）不过 `MID_TIME_GAP` 格。窗口不截在第一个音上：拍号的数字（「3」的圆肚）常被认成假符头，
///   正落在拍号列里，整列也常被认成一个四分休止；收下的拍号列里的头、休止摘掉（榮耀之主 p5 第 48 小节 3/4）。只收常见拍号（`common_time`）；
/// - 位图上单个小节线后的升降号常是第一个音的临时记号、拍号的两个数字也可能是 OCR 把别的墨读成了数，所以要**同系统别的行同一根小节线后也读到**
///   （调号各行可以不同——移调乐器——只要也读到切换；拍号要读数相同）。只有一行的系统：调号要有还原号串打头或升降过一个，拍号不收。
///
/// - 换谱号：整行里的缩小谱号（`lead::mid_clef`），贴着小节线左边的管下一小节起，小节中间的从它自己起；各行自己的事，不要别的行作证；
///   谱号墨上认出的头、休止摘掉。行末小节线前的预告谱号也记上（落在最后一条小节线之后，排谱时不归这一行），下一系统行首读数与它相同时不照前后改。
///
/// - 行末的预告区（最后一条小节线之后还有一截谱行）：见 [`drop_tails`]。
///
/// 只记 `changes`，行首读数不动。
pub fn mid_changes(f: &PageFrame, rows: &mut [RowAttrs], notes: &mut [crate::notes::RowNotes], ocr: Option<&dyn DigitReader>) {
    drop_tails(f, rows, notes, ocr);
    let mut cands: Vec<Vec<MidCand>> = vec![Vec::new(); f.staves.len()];
    let mut clefs: Vec<Vec<(f64, Clef, Rect)>> = vec![Vec::new(); f.staves.len()];
    for (si, row) in rows.iter().enumerate() {
        let (Some(clef), Some(n)) = (row.clef, notes.get(si)) else { continue };
        if clef == Clef::PERCUSSION {
            continue;
        }
        let st = &f.staves[si];
        let sp = st.space();
        // 音与休止的左缘
        let mut music: Vec<f64> = n.chords.iter().flat_map(|c| c.heads.iter().map(|h| h.x - sp * HEAD_HALF)).chain(n.rests.iter().map(|r| r.rect.0)).collect();
        music.sort_by(f64::total_cmp);
        let bars = &f.bars[si];
        clefs[si] = row_clefs(f, st, bars, row.lead_end + sp);
        // 调号的位置跟着谱号走：行中换过谱号的，后面的调号串按新谱号读
        let clef0 = clef;
        for b in bars.iter().filter(|b| b.x > row.lead_end + sp) {
            let clef = clefs[si].iter().rev().find(|c| c.0 <= b.x + sp * MID_CLEF_GAP).map_or(clef0, |c| c.1);
            let start = b.x1;
            let next_bar = bars.iter().map(|b2| b2.x0).filter(|&x| x > start + sp * 2.0).fold(f64::MAX, f64::min);
            let first = music.iter().copied().find(|&x| x > start).unwrap_or(f64::MAX);
            if first.min(next_bar) == f64::MAX {
                continue;
            }
            let k = lead::read_mid_key(f, si, clef, start, first.min(next_bar));
            // 只有还原号的是清掉原调，个数得与原调的升降数相称：只有一个的是头一个音的临时还原号，除非原调就一个升降号
            let was = cands[si].iter().rev().find_map(|c: &MidCand| c.key).or(row.key).map_or(0, |k| k.fifths);
            let fits = |k: &lead::MidKey, first: f64| (k.fifths != 0 || k.naturals > 1 || (k.naturals == 1 && was.abs() == 1)) && k.left - k.start <= sp * MID_KEY_GAP && first.min(next_bar) - k.right >= sp * MID_KEY_CLEAR;
            let mut key_ok = fits(&k, first);
            let mut k = k;
            // 降号的肚子、并排几笔还原号常被认成空心头、休止，压在串上，离音的距离就过不了。落在串里头的不算，从串后头的第一个音量起；
            // 真的音列也可能碰巧读出几个记号，所以至少两个记号、且要别的行读到一样的才收（见下 `veiled`）
            let mut veiled = false;
            if !key_ok {
                let k2 = lead::read_mid_key(f, si, clef, start, next_bar);
                let after = music.iter().copied().find(|&x| x > k2.right).unwrap_or(f64::MAX);
                if k2.naturals + k2.fifths.unsigned_abs() as usize >= 2 && fits(&k2, after) {
                    (key_ok, veiled, k) = (true, true, k2);
                }
            }
            let from = if key_ok { k.right } else { start };
            let end = (from + sp * MID_TIME_GAP).min(next_bar);
            // 行中的拍号只有常见的（`common_time`）两行读到就收，少见的要过半的行都读到（见下）：小节线后撑着谱表的四分休止，OCR 读得出两个「数」（我愿更忠心 p3 读成 7/2）。
            // 按休止排除不行：真拍号整列也常被认成一个四分休止（宽高都差不多），只是宽些
            let time = if end > from { lead::read_time_hit_between(f, si, from - sp * 0.2, end, ocr) } else { None }
                // 列的左缘取小节线左缘：竖笔贴着数字时「小节线」常连着数字的左半一起记，从右缘起算就漏掉落在它上头的头；再让出 [`MID_TIME_LAP`]
                .map(|(t, r)| (t, if key_ok { from } else { b.x0 - MID_TIME_LAP * sp }, r));
            if key_ok || time.is_some() {
                // 数字常被认成假头，光看「小节线后面有音」分不出预告，要看数字列后面
                let ahead = time.is_some_and(|(_, _, r)| !music.iter().copied().chain(bars.iter().map(|b| b.x0)).any(|x| x > r));
                cands[si].push(MidCand { bar: b.x, key: key_ok.then_some(Key { fifths: k.fifths }), naturals: k.naturals, veiled, span: (k.left, k.right), time, ahead });
            }
        }
    }
    for sys in &f.systems {
        let live: Vec<usize> = sys.staves.iter().copied().filter(|&i| rows[i].clef.is_some_and(|c| c != Clef::PERCUSSION)).collect();
        let alone = live.len() < 2;
        // 读到同一个拍号的行（连自己）至少三行、且过半
        let agreed = |cands: &[Vec<MidCand>], si: usize, bar: f64, t: &Time| {
            let near = f.staves[si].space() * MID_SAME_X;
            let n = live.iter().filter(|&&j| cands[j].iter().any(|o| (o.bar - bar).abs() <= near && o.time.is_some_and(|o| o.0 == *t))).count();
            n >= 3 && n * 2 > live.len()
        };
        // 拍号管整个系统：过半的行（至少两行）读到同一个，没读出的行在自己那条小节线上补一个，列宽照读到的行。
        // 读到别的拍号的行也照补：两边都收只会让同一小节在各行长短不一
        let mut fill: Vec<(usize, MidCand)> = Vec::new();
        for (n, &i) in live.iter().enumerate() {
            for c in &cands[i] {
                let Some((t, _, r)) = c.time else { continue };
                let near = f.staves[i].space() * MID_SAME_X;
                let same = |j: usize| cands[j].iter().any(|o| (o.bar - c.bar).abs() <= near && o.time.is_some_and(|o| o.0 == t));
                let got = live.iter().filter(|&&j| same(j)).count();
                // 每处只由头一个读到的行来补
                if got < 2 || got * 2 < live.len() || live[..n].iter().any(|&j| same(j)) || !(common_time(&t) || agreed(&cands, i, c.bar, &t)) {
                    continue;
                }
                for &j in live.iter().filter(|&&j| !same(j)) {
                    if let Some(b) = f.bars[j].iter().filter(|b| (b.x - c.bar).abs() <= near).min_by(|a, b| (a.x - c.bar).abs().total_cmp(&(b.x - c.bar).abs())) {
                        fill.push((j, MidCand { bar: b.x, key: None, naturals: 0, veiled: false, span: (0.0, 0.0), time: Some((t, b.x0 - MID_TIME_LAP * f.staves[j].space(), b.x + r - c.bar)), ahead: c.ahead }));
                    }
                }
            }
        }
        for (j, c) in fill {
            let near = f.staves[j].space() * MID_SAME_X;
            match cands[j].iter_mut().find(|o| (o.bar - c.bar).abs() <= near) {
                Some(o) => {
                    o.time = c.time;
                    o.ahead = c.ahead;
                }
                None => cands[j].push(c),
            }
        }
        fill_keys(f, rows, &live, &mut cands);
        for &si in &sys.staves {
            let sp = f.staves[si].space();
            let mut changes: Vec<Change> = Vec::new();
            for c in &cands[si] {
                let others = || live.iter().filter(|&&j| j != si).flat_map(|&j| cands[j].iter()).filter(|o| (o.bar - c.bar).abs() <= sp * MID_SAME_X);
                if let Some(k) = c.key {
                    let ok = if alone { k.fifths.abs() > 1 || c.naturals > 0 } else { others().any(|o| o.key.is_some_and(|q| !c.veiled || q == k)) };
                    if ok {
                        if c.veiled {
                            drop_music(&mut notes[si], c.span.0, c.span.1);
                        }
                        changes.push(Change { x: c.bar + 0.5, attrs: Attrs { clef: None, key: Some(k), time: None, staff: 0, onset: None } });
                    }
                }
                if let Some((t, l, r)) = c.time {
                    if !alone && others().any(|o| o.time.is_some_and(|o| o.0 == t)) && (common_time(&t) || agreed(&cands, si, c.bar, &t)) {
                        if !c.ahead {
                            changes.push(Change { x: c.bar + 0.6, attrs: Attrs { clef: None, key: None, time: Some(t), staff: 0, onset: None } });
                        }
                        // 拍号列里的头、休止是数字（整列常被认成一个四分休止）认出来的
                        drop_music(&mut notes[si], l, r);
                    }
                }
            }
            if std::env::var("OMR_DBG").is_ok() && !cands[si].is_empty() {
                eprintln!("行中切换 行{si} y{:.0}：候选 {:?} → 收 {:?}", f.staves[si].top(f.staves[si].left), cands[si], changes.iter().map(|c| (c.x, c.attrs.key, c.attrs.time)).collect::<Vec<_>>());
            }
            for &(x, c, r) in &clefs[si] {
                if changes.iter().any(|o| o.attrs.clef.is_some() && (o.x - x).abs() < sp) {
                    continue;
                }
                changes.push(Change { x, attrs: Attrs { clef: Some(c), key: None, time: None, staff: 0, onset: None } });
                // 谱号的螺旋、两点认成的头与休止摘掉
                let n = &mut notes[si];
                let inside = |x: f64, y: f64| x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom();
                for ch in n.chords.iter_mut() {
                    ch.heads.retain(|h| !inside(h.x, h.y));
                }
                n.chords.retain(|ch| !ch.heads.is_empty());
                n.rests.retain(|x| !inside(x.x, x.y));
            }
            if std::env::var("OMR_DBG").is_ok() && !clefs[si].is_empty() {
                eprintln!("行中换谱号 行{si} y{:.0}：{:?}", f.staves[si].top(f.staves[si].left), clefs[si].iter().map(|c| (c.0 as i64, c.1, c.2.y as i64)).collect::<Vec<_>>());
            }
            changes.sort_by(|a, b| a.x.total_cmp(&b.x));
            rows[si].changes = changes;
        }
    }
}

/// 一行里 `from` 往右的换谱号：(起作用的 x, 谱号, 墨框)，从左到右。贴着小节线左边的管下一小节起，别处的从自己左缘起。
/// 逐小节取单元：小节线那一笔、横跨它的墨块（连着小节线的弧、杠）会把两边的东西并成一大块。
fn row_clefs(f: &PageFrame, st: &dolce_omr_core::sheet::Staff, bars: &[crate::frame::bars::Barline], from: f64) -> Vec<(f64, Clef, Rect)> {
    let sp = st.space();
    let mut out = Vec::new();
    let mut x0 = from;
    let ends = bars.iter().filter(|b| b.x > from).map(|b| (b.x0 - 0.5, b.x1 + 0.5, Some(b.x))).chain([(st.right, f64::MAX, None)]);
    for (x1, next, bar) in ends {
        if x1 > x0 {
            let us = units::units_in_but(f, st, x0, x1, -6.0, 16.0, |r| r.x < x0 - 0.5 || r.right() > x1 + 0.5);
            for i in 0..us.len() {
                let Some((c, r)) = lead::mid_clef(f, st, &us, i) else { continue };
                let at = bar.filter(|_| r.right() >= x1 - sp * MID_CLEF_GAP).map_or(r.x, |b| b + 0.4);
                out.push((at, c, r));
            }
        }
        x0 = next;
    }
    out
}

/// 摘掉中心落在 [l, r] 里的头与休止（数字、升降号认出来的）。
fn drop_music(n: &mut crate::notes::RowNotes, l: f64, r: f64) {
    for ch in n.chords.iter_mut() {
        ch.heads.retain(|h| h.x < l || h.x > r);
    }
    n.chords.retain(|ch| !ch.heads.is_empty());
    n.rests.retain(|x| x.x < l || x.x > r);
}

/// 换调管整个系统：一半以上的行（至少两行）在同一条小节线后读到同一个调号，没读到、读少了的行照补。
/// 移调乐器自成一调，行首调号与读到的行不同的不补。
fn fill_keys(f: &PageFrame, rows: &[RowAttrs], live: &[usize], cands: &mut [Vec<MidCand>]) {
    let near = |i: usize| f.staves[i].space() * MID_SAME_X;
    let find = |cands: &[Vec<MidCand>], i: usize, bar: f64| cands[i].iter().position(|o| (o.bar - bar).abs() <= near(i));
    let mut fill: Vec<(usize, MidCand)> = Vec::new();
    for (n, &i) in live.iter().enumerate() {
        for c in cands[i].iter().filter(|c| c.key.is_some()) {
            let same = |j: usize| find(cands, j, c.bar).is_some_and(|o| cands[j][o].key == c.key);
            let got = live.iter().filter(|&&j| same(j)).count();
            if got < 2 || got * 2 < live.len() || live[..n].iter().any(|&j| same(j)) {
                continue;
            }
            for &j in live.iter().filter(|&&j| !same(j) && rows[j].key == rows[i].key) {
                if let Some(b) = f.bars[j].iter().filter(|b| (b.x - c.bar).abs() <= near(j)).min_by(|a, b| (a.x - c.bar).abs().total_cmp(&(b.x - c.bar).abs())) {
                    let d = b.x - c.bar;
                    fill.push((j, MidCand { bar: b.x, key: c.key, naturals: c.naturals, veiled: true, span: (c.span.0 + d, c.span.1 + d), time: None, ahead: false }));
                }
            }
        }
    }
    for (j, c) in fill {
        match find(cands, j, c.bar) {
            Some(o) => {
                let o = &mut cands[j][o];
                (o.key, o.naturals, o.veiled, o.span) = (c.key, c.naturals, true, c.span);
            }
            None => cands[j].push(c),
        }
    }
}
