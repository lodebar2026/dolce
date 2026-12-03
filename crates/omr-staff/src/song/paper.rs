//! 原谱版面（[`SourceLayout`]）：纸、谱表大小、各系统的缩进与系统距、谱表距，交写出端写成 `<defaults>` 与行首 `<print>`，
//! 排版端据此进源谱版面档（照原图分行分页）。长度一律折成 tenths：谱表高 = 40，`<scaling>` 取全曲谱表高（点）的中位数。
use super::*;
use dolce_omr_core::geom::median;
use dolce_omr_core::sheet::score::{SourceLayout, SourceSystem};

/// 页边距至少这么多（点，5mm）：墨迹贴边的扫描件量出来的边距是零。
const MIN_MARGIN_PT: f64 = 5.0 * 72.0 / 25.4;

/// 一行谱在页面上的位置（点）。
struct Row {
    part: usize,
    staff: u8,
    top: f64,
    bottom: f64,
    left: f64,
    right: f64,
}

/// `slots`：各系统各行配到的槽位（与 `systems[i].staves` 同序）；`slot_at`：槽位 → (声部, 谱表号)。量不出谱表高回 None。
pub(super) fn source_layout(pages: &[Page], systems: &[SystemLayout], slots: &[Vec<usize>], slot_at: &[(usize, u8)]) -> Option<SourceLayout> {
    if systems.is_empty() || slots.len() != systems.len() {
        return None;
    }
    let page_of = |s: &SystemLayout| pages.get(s.page.wrapping_sub(1));
    let mut rows: Vec<Vec<Row>> = Vec::with_capacity(systems.len());
    for (s, sl) in systems.iter().zip(slots) {
        let p = page_of(s)?;
        let pp = &p.layout.paper;
        let rs = s
            .staves
            .iter()
            .zip(sl)
            .filter_map(|(&i, &slot)| {
                let st = p.layout.staves.get(i)?;
                let (part, staff) = slot_at.get(slot).copied().unwrap_or((slot, 1));
                Some(Row { part, staff, top: pp.y(st.ys[0]), bottom: pp.y(st.ys[4]), left: pp.x(st.left), right: pp.x(st.right) })
            })
            .collect::<Vec<_>>();
        if rs.is_empty() {
            return None;
        }
        rows.push(rs);
    }
    let heights: Vec<f64> = rows.iter().flatten().map(|r| r.bottom - r.top).filter(|h| *h > 0.0).collect();
    let staff_pt = median(&heights, 0.0);
    if staff_pt <= 0.0 {
        return None;
    }
    let t = |pt: f64| (pt * 40.0 / staff_pt).round();
    // 引擎按声部、谱表号自上而下叠谱表（声部次序是识别定的，未必与原图上下一致）：谱表距按这个次序取「上一谱表」，
    // 与原图上下颠倒的（量出负数）用本谱相邻谱表距的中位数
    let gaps: Vec<f64> = rows
        .iter()
        .flat_map(|rs| {
            let mut ys: Vec<(f64, f64)> = rs.iter().map(|r| (r.top, r.bottom)).collect();
            ys.sort_by(|a, b| a.0.total_cmp(&b.0));
            ys.windows(2).map(|w| w[1].0 - w[0].1).collect::<Vec<_>>()
        })
        .filter(|g| *g > 0.0)
        .collect();
    let typical = if gaps.is_empty() { staff_pt * 2.0 } else { median(&gaps, 0.0) };
    let sys_l: Vec<f64> = rows.iter().map(|rs| rs.iter().map(|r| r.left).fold(f64::MAX, f64::min)).collect();
    let sys_r: Vec<f64> = rows.iter().map(|rs| rs.iter().map(|r| r.right).fold(f64::MIN, f64::max)).collect();
    let sys_top: Vec<f64> = rows.iter().map(|rs| rs.iter().map(|r| r.top).fold(f64::MAX, f64::min)).collect();
    let sys_bottom: Vec<f64> = rows.iter().map(|rs| rs.iter().map(|r| r.bottom).fold(f64::MIN, f64::max)).collect();
    let page_w = |s: &SystemLayout| page_of(s).map_or(0.0, |p| p.layout.paper.w);
    let left = sys_l.iter().copied().fold(f64::MAX, f64::min).max(0.0);
    let right = systems.iter().zip(&sys_r).map(|(s, &r)| page_w(s) - r).fold(f64::MAX, f64::min).max(0.0);
    // 上边距：用到的各页墨迹顶（谱表、页眉、书眉）的最小值。下边距一律取最小值：末行的歌词本就印在最低谱表线以下，
    // 识别侧没有可靠的歌词墨迹框，量「最低谱表线到页底」会把末行的歌词当成出界
    let mut ink_top = f64::MAX;
    for (s, &y) in systems.iter().zip(&sys_top) {
        ink_top = ink_top.min(y);
        if let Some(p) = page_of(s) {
            let f = &p.layout;
            for c in p.text.credits.iter().chain(&p.text.running) {
                ink_top = ink_top.min(f.paper.y(c.rect.1 * f.up));
            }
        }
    }
    let top = ink_top.max(MIN_MARGIN_PT);
    let first = page_of(&systems[0])?.layout.paper;
    let out: Vec<SourceSystem> = systems
        .iter()
        .enumerate()
        .map(|(si, s)| {
            let page_top = si == 0 || systems[si - 1].page != s.page;
            let distance = if page_top { t(sys_top[si] - top) } else { t(sys_top[si] - sys_bottom[si - 1]) }.max(0.0);
            let mut order: Vec<&Row> = rows[si].iter().collect();
            order.sort_by_key(|r| (r.part, r.staff));
            order.dedup_by_key(|r| (r.part, r.staff));
            let staves = order.windows(2).map(|w| (w[1].part, w[1].staff, t(if w[1].top - w[0].bottom > 0.0 { w[1].top - w[0].bottom } else { typical }))).collect();
            SourceSystem { left: t(sys_l[si] - left).max(0.0), right: t(page_w(s) - right - sys_r[si]).max(0.0), distance, page_top, staves }
        })
        .collect();
    Some(SourceLayout {
        staff_mm: (staff_pt * 25.4 / 72.0 * 100.0).round() / 100.0,
        page_w: t(first.w),
        page_h: t(first.h),
        margins: [t(left), t(right), t(top), t(MIN_MARGIN_PT)],
        systems: out,
    })
}
