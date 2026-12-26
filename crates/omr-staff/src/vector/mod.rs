//! **矢量证据的取原语**：这里只把对象库（`omr-core::source::vector`）化成原语与探针，不放识别判据——
//! 判据在框架、结构信息、音符、文字、线性符号各模块里，像素页、矢量页同一份。
//!
//! - [`VecInk`]：矢量页的探针。逐点按对象几何作答：落在谱线对象上、又不在别的对象里的点是「只属于谱线的墨」，其余有对象的点是符号墨。
//! - [`frame_vector`]：横线段成谱表（`frame::staves::staves_from_hsegs`）→ 竖线段 → 系统（`frame::systems`）→ 小节线（`frame::bars`），
//!   系统与小节线是位图那份代码，只是探针与竖段换成矢量的。
pub mod glyphs;
pub mod mixed;
pub mod notes;
pub mod spans;
pub mod text;

use crate::frame::bars::page_barlines;
use crate::frame::staves::staves_from_hsegs;
use crate::frame::systems::find_systems;
use crate::page::{Layout, Paper};
use dolce_omr_core::geom::median;
use dolce_omr_core::sheet::element::{Probe, BG, INK, LINE};
use dolce_omr_core::sheet::prims::{HSeg, VSeg};
use dolce_omr_core::sheet::Unit;
use dolce_omr_core::source::vector::{VKind, VLine, VecPage};

/// 竖线段至少这么长（相对线距）才进小节线 / 系统线候选（同位图的竖段下限）。
const VSEG_MIN: f64 = 3.0;

/// 矢量页的探针。
pub struct VecInk<'a> {
    pub vp: &'a VecPage,
    /// 各对象的直线段（线对象逐段作答：一个对象里可能画了整行谱线连同别的线）。
    obj_lines: Vec<Vec<usize>>,
    /// 谱线段（`vp.lines` 的下标）。
    staff_line: Vec<bool>,
    /// 只看这几种对象（None 全看）：数杠时只看厚带原语（平行四边形填充），连音括线、数字不冒充杠。
    only: Option<&'static [VKind]>,
    /// 线对象里只看不薄于这么多的线段（厚带模式；0 全看）。
    min_w: f64,
}

impl<'a> VecInk<'a> {
    pub fn new(vp: &'a VecPage, staff_lines: &[usize]) -> Self {
        let mut obj_lines = vec![Vec::new(); vp.objs.len()];
        for (i, l) in vp.lines.iter().enumerate() {
            obj_lines[l.obj as usize].push(i);
        }
        let mut staff_line = vec![false; vp.lines.len()];
        for &i in staff_lines {
            staff_line[i] = true;
        }
        VecInk { vp, obj_lines, staff_line, only: None, min_w: 0.0 }
    }

    /// 只看厚带原语的探针（符杠）：平行四边形填充，与不薄于 `min_w` 的线段（画成细长填充矩形的杠）。
    pub fn bands_only(&self, min_w: f64) -> VecInk<'a> {
        VecInk { vp: self.vp, obj_lines: self.obj_lines.clone(), staff_line: self.staff_line.clone(), only: Some(&[VKind::Poly, VKind::Line]), min_w }
    }

    /// 点 (x, y)（工作坐标的实数点）的状态。
    pub fn at_f(&self, x: f64, y: f64) -> u8 {
        let mut line = false;
        for o in self.vp.hits(x, y) {
            if self.only.is_some_and(|k| !k.contains(&o.kind)) {
                continue;
            }
            if o.kind == VKind::Line && !self.obj_lines[o.id as usize].is_empty() {
                for &li in &self.obj_lines[o.id as usize] {
                    if self.vp.lines[li].w >= self.min_w && on_line(&self.vp.lines[li], x, y) {
                        if self.staff_line[li] {
                            line = true;
                        } else {
                            return INK;
                        }
                    }
                }
                continue;
            }
            return INK;
        }
        if line { LINE } else { BG }
    }
}

impl Probe for VecInk<'_> {
    fn width(&self) -> usize {
        self.vp.w
    }
    fn height(&self) -> usize {
        self.vp.h
    }
    /// 像素格 (x, y) 按格心取样。
    fn at(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 {
            return BG;
        }
        self.at_f(x as f64 + 0.5, y as f64 + 0.5)
    }
    fn exact(&self) -> bool {
        true
    }
}

/// 点在线段的墨里（到中线不过半个线宽，至少半个单位）。
fn on_line(l: &VLine, x: f64, y: f64) -> bool {
    let half = (l.w / 2.0).max(0.5);
    let (dx, dy) = (l.b.0 - l.a.0, l.b.1 - l.a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 <= 0.0 { 0.0 } else { (((x - l.a.0) * dx + (y - l.a.1) * dy) / l2).clamp(0.0, 1.0) };
    let (qx, qy) = (l.a.0 + t * dx, l.a.1 + t * dy);
    (x - qx).powi(2) + (y - qy).powi(2) <= half * half
}

/// 矢量页的框架结构。
pub struct VecFrame {
    pub layout: Layout,
    /// 谱线段（`vp.lines` 的下标）。
    pub staff_lines: Vec<usize>,
    /// 竖段（不短于三格，小节线 / 系统线候选）。
    pub segs: Vec<VSeg>,
    /// 六线谱（还没配谱表、没读品位；[`recognize_vector`] 里认领）。
    pub tabs: Vec<crate::tab::TabStaff>,
}

/// 横线原语。
pub fn hsegs(vp: &VecPage) -> Vec<HSeg> {
    joined_hsegs(vp).into_iter().map(|(h, _)| h).collect()
}

/// 横线原语与各自由 `vp.lines` 里哪几段并成：同高（差不过线宽的一半）、同宽、首尾相接或交叠的段并成一条——
/// 平铺的谱线字形（`staff5Lines` 一块块排过去）、按小节分段画的谱线都是这样。
fn joined_hsegs(vp: &VecPage) -> Vec<(HSeg, Vec<usize>)> {
    let mut idx: Vec<usize> = (0..vp.lines.len()).filter(|&i| vp.lines[i].is_h()).collect();
    let y = |i: usize| (vp.lines[i].a.1 + vp.lines[i].b.1) / 2.0;
    let x0 = |i: usize| vp.lines[i].a.0.min(vp.lines[i].b.0);
    let x1 = |i: usize| vp.lines[i].a.0.max(vp.lines[i].b.0);
    idx.sort_by(|&a, &b| y(a).total_cmp(&y(b)).then(x0(a).total_cmp(&x0(b))));
    let mut out: Vec<(HSeg, Vec<usize>)> = Vec::new();
    for i in idx {
        let l = &vp.lines[i];
        let tol = (l.w / 2.0).max(0.5);
        let hit = out.iter_mut().rev().take_while(|(h, _)| y(i) - h.y <= tol).find(|(h, _)| {
            (h.y - y(i)).abs() <= tol && (h.w - l.w).abs() <= 0.5 * h.w.max(l.w) && x0(i) <= h.x1 + tol && x1(i) >= h.x0 - tol
        });
        match hit {
            Some((h, m)) => {
                h.x0 = h.x0.min(x0(i));
                h.x1 = h.x1.max(x1(i));
                m.push(i);
            }
            None => out.push((HSeg { x0: x0(i), x1: x1(i), y: y(i), w: l.w, obj: l.obj }, vec![i])),
        }
    }
    out
}

/// 竖线原语（`vp.lines` 里竖的，至少 `min_len` 长）。
pub fn vsegs(vp: &VecPage, min_len: f64) -> Vec<VSeg> {
    vp.lines.iter().filter(|l| l.is_v() && l.len() >= min_len).filter_map(|l| VSeg::from_exact((l.a.0 + l.b.0) / 2.0, l.a.1.min(l.b.1), l.a.1.max(l.b.1), l.w)).collect()
}

/// 谱表高的估计：音乐字体的字号中位数（1 em = 4 线距 = 谱表高）；没有音乐字体按页宽估。
fn staff_height(vp: &VecPage) -> f64 {
    let sizes: Vec<f64> = vp.chars.iter().filter(|c| glyphs::music_family(&c.font).is_some() && c.size_scaled > 0.0).map(|c| c.size_scaled * vp.scale).collect();
    if sizes.is_empty() { vp.w as f64 / 25.0 } else { median(&sizes, 0.0) }
}

/// 矢量页的框架结构；页上没有谱表回 None。
pub fn frame_vector(vp: &VecPage) -> Option<VecFrame> {
    let joined = joined_hsegs(vp);
    let hs: Vec<HSeg> = joined.iter().map(|(h, _)| *h).collect();
    let height = staff_height(vp);
    let (found, tab_groups) = staves_from_hsegs(&hs, height);
    if found.is_empty() {
        return None;
    }
    // 横段 → 并成它的 `vp.lines` 下标（TAB 的弦线也记作谱线：探针上不算符号墨）
    let staff_lines: Vec<usize> = found.iter().flat_map(|(_, five)| five.iter().flatten().copied()).chain(tab_groups.iter().flatten().flatten().copied()).flat_map(|k| joined[k].1.iter().copied()).collect();
    let tabs: Vec<crate::tab::TabStaff> = tab_groups.iter().map(|g| crate::tab::from_hsegs(&hs, g)).collect();
    let staves: Vec<_> = found.into_iter().map(|(s, _)| s).collect();
    let spaces: Vec<f64> = staves.iter().map(|s| s.space()).collect();
    let thicks: Vec<f64> = staves.iter().flat_map(|s| s.thick).collect();
    let unit = Unit { space: median(&spaces, 0.0), thick: median(&thicks, 1.0) };
    let ink = VecInk::new(vp, &staff_lines);
    let mut segs = vsegs(vp, unit.space * VSEG_MIN);
    // 吉他谱：小节线、系统线从谱表一直画到 TAB 底（位图那边连墨一起划掉）。伸进 TAB 的竖段截在谱表末线，整段在谱表之下的丢掉
    for t in &tabs {
        let Some(si) = crate::tab::anchor(t, &tabs, &staves) else { continue };
        let st = &staves[si];
        let below = |y: f64, x: f64| y > st.bottom(x) + unit.space * 0.5;
        segs.retain_mut(|g| {
            let x = g.cx();
            if x < t.left - t.space || x > t.right + t.space || (g.y1 as f64) < t.top(x) - t.space {
                return true;
            }
            if below(g.y0 as f64, x) {
                return (g.y0 as f64) >= t.bottom(x) + t.space;
            }
            g.y1 = st.bottom(x).round().max(g.y0 as f64) as usize;
            true
        });
    }
    let mut systems = find_systems(&ink, None, &staves, &unit);
    mark_brackets(vp, &staves, &mut systems);
    let bars = page_barlines(&ink, &segs, &staves, &systems, &unit);
    let paper = Paper { pt: 1.0 / vp.scale, origin: vp.origin, w: vp.origin.0 + vp.w as f64 / vp.scale, h: vp.origin.1 + vp.h as f64 / vp.scale };
    let layout = Layout { up: vp.scale, unit, staves, systems, bars, bands: Vec::new(), jianpu: Vec::new(), tabs: Vec::new(), stray_tabs: Vec::new(), vector: true, clean: false, paper };
    Some(VecFrame { layout, staff_lines, segs, tabs })
}

/// 一个路径对象在外框 `r` 里的那部分画成白底黑字的小图（四周垫白，同位图读数字的 `attrs::lead::cell`）：只画这一个对象，
/// 压着的谱线、穿过的干都不进图。
pub(crate) fn piece_cell(vp: &VecPage, o: &dolce_omr_core::source::vector::VObj, r: &dolce_omr_core::image::Rect) -> dolce_omr_core::ocr::surface::Gray {
    let (x0, y0) = (r.x.floor() as i64, r.y.floor() as i64);
    let (w, h) = ((r.right().ceil() as i64 - x0 + 1).max(1) as usize, (r.bottom().ceil() as i64 - y0 + 1).max(1) as usize);
    let pad = (h / 5).max(2);
    let mut g = dolce_omr_core::ocr::surface::Gray::new(w + 2 * pad, h + 2 * pad, 255);
    let gw = g.w;
    dolce_omr_core::source::vector::draw_obj(vp, o, x0 as f64, y0 as f64, 1.0, w, h, &mut |x, y| g.data[(y + pad) * gw + x + pad] = 0);
    g
}

/// 矢量页画成像素的页框：`keep` 收下的对象按工作坐标画进二值图，版面照搬矢量的。
/// 字形字典在行首认不出谱号的行（转曲页换了一套字体，谱号、调号、拍号都不在字典里）把整页（简谱带里的不画）画成像素，
/// 行首读法（谱号自举、调号按竖笔数、拍号读数字）与行中拍号走位图同一份 `attrs::lead`，不另写一套矢量判据。
fn raster_frame(vp: &VecPage, f: &Layout, keep: &dyn Fn(&dolce_omr_core::source::vector::VObj) -> bool) -> crate::page::PageFrame {
    use dolce_omr_core::image::Binary;
    let (w, h) = (vp.w.max(1), vp.h.max(1));
    let mut bin = Binary::new(w, h);
    for o in vp.objs.iter().filter(|o| o.twin_of.is_none() && keep(o)) {
        dolce_omr_core::source::vector::draw_obj(vp, o, 0.0, 0.0, 1.0, w, h, &mut |x, y| bin.data[y * w + x] = 1);
    }
    let unit = f.unit;
    let ink = crate::frame::ink::InkLayers::new(&bin, &f.staves, &unit);
    let segs = ink.vsegs((unit.space * VSEG_MIN) as usize, unit.thick.ceil().max(2.0) as usize);
    let (blobs, labels) = ink.blobs(4.0);
    crate::page::PageFrame { layout: f.clone(), bin, soft: None, ink, segs, blobs, labels, band_ink: None }
}

/// 转曲页读字用的像素页框：只画字大小的块（简谱带里的不画）。
///
/// 对象按子路径外框相交拆块（一个对象画一串字的照样一字一块），字的尺度按本页统计：离开谱线一格以上、字身高（[`TEXT_BODY_H`] 格起）
/// 不过 [`TEXT_BODY_W`] 格宽的块，宽高各取 85 分位；宽或高过它 [`TEXT_BLOCK`] 倍的块不画——谱线、符杠、小节线、符干、
/// 弧与延音线都比字大，画进去反倒与贴着的字粘成一块大墨块被剔掉（裴克经文诗歌 003 末字「美。」压着延音线）。
/// 不按对象种类挑：直笔画的字归成多边形、单笔轮廓的字与叹号归成弧类。
fn text_frame(vp: &VecPage, f: &Layout, in_band: &dyn Fn(&dolce_omr_core::image::Rect) -> bool) -> crate::page::PageFrame {
    use dolce_omr_core::geom::quantile;
    use dolce_omr_core::image::Rect;
    let sp = f.unit.space;
    let off_lines = |r: &Rect| {
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        f.staves.iter().all(|st| cx < st.left - st.space() || cx > st.right + st.space() || cy < st.ys[0] - st.space() || cy > st.ys[4] + st.space())
    };
    // 整个落在谱线范围内的不画（位图读法本就剔掉贴着谱表的墨块，字不在谱表里）
    let in_staff = |r: &Rect| f.staves.iter().any(|st| r.x >= st.left - st.space() && r.right() <= st.right + st.space() && r.y >= st.ys[0] && r.bottom() <= st.ys[4]);
    let objs: Vec<(&dolce_omr_core::source::vector::VObj, Vec<glyphs::GlyphPiece>)> =
        vp.objs.iter().filter(|o| o.twin_of.is_none() && !in_band(&o.rect) && !in_staff(&o.rect)).map(|o| (o, dolce_omr_core::source::vector::obj_pieces(o))).collect();
    let body: Vec<&Rect> = objs.iter().flat_map(|(_, ps)| ps.iter().map(|p| &p.rect)).filter(|r| r.h >= sp * TEXT_BODY_H && r.w <= sp * TEXT_BODY_W && off_lines(r)).collect();
    let (qw, qh) = (quantile(&body.iter().map(|r| r.w).collect::<Vec<_>>(), 0.85), quantile(&body.iter().map(|r| r.h).collect::<Vec<_>>(), 0.85));
    let fits = |r: &Rect| body.is_empty() || (r.w <= qw * TEXT_BLOCK && r.h <= qh * TEXT_BLOCK);
    let (w, h) = (vp.w.max(1), vp.h.max(1));
    let mut bin = dolce_omr_core::image::Binary::new(w, h);
    for (o, ps) in &objs {
        let keep: Vec<&glyphs::GlyphPiece> = ps.iter().filter(|p| fits(&p.rect)).collect();
        if keep.len() == ps.len() {
            dolce_omr_core::source::vector::draw_obj(vp, o, 0.0, 0.0, 1.0, w, h, &mut |x, y| bin.data[y * w + x] = 1);
        } else if o.fill {
            for p in keep {
                dolce_omr_core::geom::fill_rings(&p.rings, w, h, &mut |x, y| bin.data[y * w + x] = 1);
            }
        }
    }
    let unit = f.unit;
    let ink = crate::frame::ink::InkLayers::new(&bin, &f.staves, &unit);
    let segs = ink.vsegs((unit.space * VSEG_MIN) as usize, unit.thick.ceil().max(2.0) as usize);
    let (blobs, labels) = ink.blobs(4.0);
    crate::page::PageFrame { layout: f.clone(), bin, soft: None, ink, segs, blobs, labels, band_ink: None }
}

/// [`text_frame`] 的尺度（线距 / 倍数）。
const TEXT_BODY_H: f64 = 0.8;
const TEXT_BODY_W: f64 = 8.0;
const TEXT_BLOCK: f64 = 2.0;

/// 谱表区：字形落在谱表上下这么多线距以内才当音乐符号认（加线上的低音、谱表上方的附点与符尾）。
const STAFF_ZONE_ABOVE: f64 = 4.5;
const STAFF_ZONE_BELOW: f64 = 4.0;

/// 识别一页纯矢量页；没有谱表回 None。
pub fn recognize_vector(pc: &dolce_omr_core::source::PageContent, rendered: Option<&dolce_omr_core::ocr::surface::Gray>, ocr: Option<&dyn crate::attrs::DigitReader>) -> Option<crate::page::Page> {
    let vp = VecPage::build(pc, dolce_omr_core::sheet::prims::VEC_SCALE, (0.0, 0.0));
    let mut f = frame_vector(&vp)?;
    let ink = VecInk::new(&vp, &f.staff_lines);
    // 混排：简谱行（定位、认领、互证同位图；条只画落在带里的对象）
    if let Some(c) = ocr.and_then(|o| o.cached()) {
        let (bands, jianpu) = mixed::claim(&vp, &ink, &f.layout, c);
        f.layout.bands = bands;
        f.layout.jianpu = jianpu;
    }
    // 吉他谱：TAB 配谱表、读品位；TAB 一带的字与路径块不进字形、文字候选（同简谱带）
    let all_pieces = glyphs::path_pieces(&vp);
    (f.layout.tabs, f.layout.stray_tabs) = crate::tab::claim_vector(&vp, std::mem::take(&mut f.tabs), &f.layout.staves, &all_pieces, ocr);
    let in_band = |r: &dolce_omr_core::image::Rect| f.layout.bands.iter().any(|b| mixed::inside(b, &f.layout.staves[b.anchor], r)) || f.layout.tabs.iter().any(|t| t.covers(r));
    // 字形：文字层里的音乐字体字，加上路径画的字形块（转曲页）
    // 带里的对象归简谱行，不进字形候选、不读字
    let pieces: Vec<glyphs::GlyphPiece> = all_pieces.into_iter().filter(|p| !in_band(&p.rect)).collect();
    let mut syms: Vec<glyphs::VSym> = glyphs::music_chars(&vp).into_iter().filter(|s| !in_band(&s.rect)).collect();
    let mut path_syms = glyphs::path_glyphs(&pieces, f.layout.unit.space, &vp, pc);
    let staff_zone = |r: &dolce_omr_core::image::Rect| {
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        f.layout.staves.iter().any(|st| {
            let sp = st.space();
            cx > st.left - sp && cx < st.right + sp && cy > st.ys[0] - sp * STAFF_ZONE_ABOVE && cy < st.ys[4] + sp * STAFF_ZONE_BELOW
        })
    };
    glyphs::hollow_heads(&pieces, &mut path_syms, &staff_zone);
    glyphs::cross_heads(&pieces, &mut path_syms, &staff_zone);
    syms.extend(path_syms.iter().filter(|s| !s.name.is_empty()).cloned());
    syms.extend(glyphs::curve_glyphs(&vp, f.layout.unit.space, pc, &in_band));
    syms.extend(glyphs::poly_glyphs(&vp, f.layout.unit.space, pc, &in_band));
    syms.extend(glyphs::block_rests(&vp, &f.layout.staves, &in_band));
    let by_strokes = glyphs::stroke_rests(&vp, &f.layout.staves, &syms, &in_band);
    syms.extend(by_strokes);
    let by_strokes = glyphs::stroke_accidentals(&vp, f.layout.unit.space, &syms, &in_band);
    syms.extend(by_strokes);
    let lead_frame = std::cell::OnceCell::new();
    // 行首读法的图里不画已认出的休止：行首紧跟着的附点四分（弯折一笔加右边一点）骑在中线上、右下空着，像拍号 C，
    // 读成拍号后行首区一直算到附点，这个休止就丢了
    let rests: std::collections::HashSet<u32> = syms.iter().filter(|s| s.name.starts_with("rest")).map(|s| s.obj).collect();
    let lead_frame_of = || lead_frame.get_or_init(|| raster_frame(&vp, &f.layout, &|o| !in_band(&o.rect) && !rests.contains(&o.id)));
    let lead = |si: usize| crate::attrs::lead::read_lead(lead_frame_of(), si, ocr);
    let mid_time = |si: usize, a: f64, b: f64| crate::attrs::lead::read_time_between(lead_frame_of(), si, a, b, ocr);
    let mid_key = |si: usize, c: dolce_omr_core::sheet::music::Clef, a: f64| crate::attrs::lead::read_key_after(lead_frame_of(), si, c, a);
    let attrs = notes::page_attrs(&f.layout, &syms, Some(&lead), Some(&mid_time), Some(&mid_key));
    // 速度记号里的音符字形（「♩ = 120」）右边紧跟等号，不是谱上的音：落在上一行谱表下方时会被当成低音挂进去、顶掉同位置的休止
    let sp = f.layout.unit.space;
    let eqs: Vec<dolce_omr_core::image::Rect> = vp.chars.iter().filter(|c| !c.generated && c.unicode == '=' as u32).map(|c| vp.rect_of(&c.bbox)).collect();
    let tempo_note = |s: &glyphs::VSym| {
        s.name.starts_with("metNote") && eqs.iter().any(|e| e.x >= s.rect.right() - 0.2 * sp && e.x - s.rect.right() <= 2.0 * sp && e.cy() > s.rect.y && e.cy() < s.rect.bottom())
    };
    let note_syms: Vec<glyphs::VSym> = syms.iter().filter(|s| !tempo_note(s)).cloned().collect();
    let mut notes = notes::page_notes(&f.layout, &ink, &attrs, &note_syms);
    // 转曲页（文字层里没有正文的字）：连音的「3」也是路径。候选取路径对象的块（外框精确，不与谱线、干粘连），
    // 读数时只把这一个对象画成小图送 OCR，成组与收不收同位图（`notes::tuplets::add_by_rects`）
    let outlined = !vp.chars.iter().any(|c| !c.generated && glyphs::music_family(&c.font).is_none());
    if let (true, Some(o)) = (outlined, ocr) {
        let rects: Vec<dolce_omr_core::image::Rect> = pieces.iter().map(|p| p.rect).collect();
        let is3 = |r: &dolce_omr_core::image::Rect| {
            let Some(p) = pieces.iter().find(|p| p.rect == *r) else { return false };
            let g = piece_cell(&vp, &vp.objs[p.obj as usize], r);
            o.read_digit(&g).and_then(|alts| crate::attrs::lead::digits_of(&alts, |d| d == 3)) == Some(3)
        };
        for (si, row) in notes.iter_mut().enumerate() {
            crate::notes::tuplets::add_by_rects(&f.layout, si, row, &rects, &is3);
        }
    }
    // 多小节休止：粗横段 + 两端竖段 + 上方的数字（共用判据 `notes::rests::multi_rests`）
    let bars: Vec<dolce_omr_core::image::Rect> = vp
        .lines
        .iter()
        .filter(|l| l.is_h() && l.w >= 0.3 * sp)
        .map(|l| dolce_omr_core::image::Rect::new(l.a.0.min(l.b.0), (l.a.1 + l.b.1) / 2.0 - l.w / 2.0, (l.b.0 - l.a.0).abs(), l.w))
        .collect();
    for r in crate::notes::rests::multi_rests(&f.layout.staves, &bars, &vsegs(&vp, 0.0), &text::numbers(&vp)) {
        let si = r.staff;
        notes[si].rests.push(r);
        notes[si].rests.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
    // 谱表以外的升降号字形（和弦记号里的）插进字行
    let accs: Vec<(char, dolce_omr_core::image::Rect)> = syms
        .iter()
        .filter(|s| matches!(s.name, "accidentalSharp" | "accidentalFlat"))
        .filter(|s| !f.layout.staves.iter().any(|st| st.covers(s.cx(), s.cy(), 1.5) && s.cx() >= st.left && s.cx() <= st.right))
        .map(|s| (if s.name == "accidentalSharp" { '#' } else { 'b' }, s.rect))
        .collect();
    // 转曲页（文字层里没有正文的字）：字都是路径，字大小的块画成像素（[`text_frame`]）走位图同一份文字读法 `text::page_text`
    // ——带里的墨块按字身框收字、投影切行切段、裁条送 OCR，页眉同样
    let text = if outlined {
        let mut full = text_frame(&vp, &f.layout, &in_band);
        // 像素就画在工作坐标上：位图读法按「页内坐标 = 原图像素 × up」裁条，这里 up 是 1
        full.layout.up = 1.0;
        let gray: Vec<u8> = full.bin.data.iter().map(|&v| if v != 0 { 0 } else { 255 }).collect();
        let (w, h) = (full.bin.w, full.bin.h);
        let src = dolce_omr_core::source::raster::SourceImage {
            w,
            h,
            gray,
            rgb: Vec::new(),
            kind: dolce_omr_core::source::model::ImageKind::Mask,
            rect: dolce_omr_core::image::Rect::new(vp.origin.0, vp.origin.1, w as f64 / vp.scale, h as f64 / vp.scale),
            page_w: pc.width,
            page_h: pc.height,
            size_known: true,
        };
        if let Ok(path) = std::env::var("OMR_TEXT_BIN") {
            let _ = std::fs::write(path, [format!("P5 {w} {h} 255\n").as_bytes(), &src.gray].concat());
        }
        let mut t = crate::text::page_text(&full, &src, &notes, ocr);
        text::dynamics(&f.layout, &syms, &mut t.rows);
        t
    } else {
        let tiles = dolce_omr_core::source::raster::side_tiles(pc, None);
        let mut lines = text::text_lines(&vp, ocr, rendered, &tiles, &accs);
        // TAB 上的品位数字不是文字
        for l in lines.iter_mut() {
            l.segs.retain(|s| !f.layout.tabs.iter().any(|t| t.covers(&s.rect)));
        }
        lines.retain(|l| !l.segs.is_empty());
        let (credits, tempo) = text::header(&f.layout, &vp, &lines, 1.0);
        let (running, footer) = text::margins(&f.layout, &vp, &lines, 1.0);
        let labels = crate::text::staff_labels(&f.layout, &lines);
        let lines = crate::text::strip_labels(&f.layout, lines);
        let mut lines = lines;
        let rehearsals = text::take_rehearsals(&f.layout, &mut lines, &text::boxes(&vp, sp));
        let mut bands = text::bands(&f.layout, lines);
        let octaves = crate::text::octaves::take(&f.layout.staves, &ink, &mut bands);
        if std::env::var("OMR_VEC_DEBUG").is_ok() {
            for b in &bands {
                for l in &b.lines {
                    let t: Vec<String> = l.segs.iter().map(|s| format!("{}@{:.0}", s.chars.iter().map(|c| c.ch).collect::<String>(), s.rect.x)).collect();
                    let da = b.above.map(|a| (l.y0 - f.layout.staves[a].ys[4]) / f.layout.staves[a].space());
                    let dz = b.below.map(|z| (f.layout.staves[z].ys[0] - l.y1) / f.layout.staves[z].space());
                    eprintln!("矢量带 上{:?} 下{:?} y{:.0}-{:.0} 距上{da:.1?} 距下{dz:.1?} {t:?}", b.above, b.below, l.y0, l.y1);
                }
            }
        }
        let mut rows = crate::text::classify::classify(&f.layout, &bands, &notes, true);
        text::dynamics(&f.layout, &syms, &mut rows);
        for (si, m) in rehearsals {
            rows[si].marks.push(m);
        }
        crate::text::header::add_tempo(&f.layout, tempo, &mut rows);
        text::beat_units(&vp, &syms, rendered, &mut rows);
        if std::env::var("OMR_VEC_DEBUG").is_ok() {
            for (i, r) in rows.iter().enumerate() {
                let hs: Vec<String> = r.marks.iter().map(|m| format!("{:?}@{:.0}", m.dir, m.x)).collect();
                if !hs.is_empty() {
                    eprintln!("矢量记号 行{i} {hs:?}");
                }
            }
        }
        crate::text::PageText { rows, credits, bands, octaves, false_heads: Vec::new(), labels, running, footer }
    };
    let ps = spans::pieces(&vp, &f.staff_lines, f.layout.unit.space);
    if std::env::var("OMR_VEC_PIECES").is_ok() {
        let sp = f.layout.unit.space;
        for p in ps.iter().filter(|p| p.width() >= 2.0 * sp && p.shape.up.max(p.shape.down) <= 0.2 * sp) {
            eprintln!("直笔画 x{}-{} a{:.0?} b{:.0?} 厚{:.1} 斜{:.2} sp{sp:.1}", p.stroke.x0, p.stroke.x1(), p.shape.a, p.shape.b, p.shape.thick, p.shape.slope());
        }
    }
    let mut notes = notes;
    crate::spans::arcs::grace_slurs(&f.layout, &mut notes, &ps);
    let mut spans = crate::spans::judge(&f.layout, &ink, &attrs, &notes, &text.rows, ps);
    // 两个紧挨着的符头之间挤窄画的延音线（窄而深的 U / ∩）过不了普通弧判据，按对象形状另认；两端与已有的弧重了不再记
    for (r, above) in spans::squeezed(&vp.objs, f.layout.unit.space) {
        let y = if above { r.bottom() } else { r.y };
        if let Some(arc) = crate::spans::arcs::squeezed_tie(&f.layout, &notes, (r.x, r.right()), y, above) {
            if !spans.arcs.iter().any(|o| o.staff == arc.staff && o.start == arc.start && o.end == arc.end) {
                spans.arcs.push(arc);
            }
        }
    }
    if std::env::var("OMR_VEC_DEBUG").is_ok() {
        eprintln!("矢量线性符号 弧{} 松叶{} 房子{}", spans.arcs.len(), spans.wedges.len(), spans.voltas.len());
    }
    Some(crate::page::Page { layout: f.layout, attrs, notes, text, spans })
}

/// 方括号的竖线至少这么粗（相对线距；系统左端那道竖线与谱线一般细）、离谱表左端多远（相对线距）。
const BRACKET_W: f64 = 0.3;
const BRACKET_X: (f64, f64) = (0.25, 2.0);

/// 行首的方括号：谱表左端外一道粗竖线，从某一行的首线画到同一系统下面某一行（或同一行）的末线。
fn mark_brackets(vp: &VecPage, staves: &[dolce_omr_core::sheet::staff::Staff], systems: &mut [crate::frame::systems::System]) {
    for sys in systems {
        for l in vp.lines.iter().filter(|l| (l.a.0 - l.b.0).abs() < 0.5) {
            let (x, y0, y1) = (l.a.0, l.a.1.min(l.b.1), l.a.1.max(l.b.1));
            for &i in &sys.staves {
                let s = &staves[i];
                let sp = s.space();
                let out = s.left - x;
                if l.w >= BRACKET_W * sp && out >= BRACKET_X.0 * sp && out <= BRACKET_X.1 * sp && y0 <= s.ys[0] + 0.5 * sp && y1 >= s.ys[4] - 0.5 * sp && !sys.bracketed.contains(&i) {
                    sys.bracketed.push(i);
                }
            }
        }
        sys.bracketed.sort_unstable();
    }
}
