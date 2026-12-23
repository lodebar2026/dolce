//! PDF 文档：打开、逐页取内容（内嵌图、路径、文字层与字形轮廓）、整页渲染。
//! 所有原生调用都在 `crate::source::pdfium::with` 的锁里；交出去的是 `model` 里的纯数据。
use crate::source::model::*;
use crate::source::pdfium::{with, Lib};
use crate::image::Rect;
use pdfium_render::prelude::*;
use std::os::raw::{c_char, c_double, c_float, c_int, c_uint, c_ulong};

/// 打开的 PDF。字节要比文档句柄活得久（PDFium 按引用读），所以存在这里。
pub struct PdfDoc {
    _bytes: Box<[u8]>,
    doc: usize,
    pages: usize,
}

// 句柄只在锁里用
unsafe impl Send for PdfDoc {}
unsafe impl Sync for PdfDoc {}

/// 逐页取什么（字形轮廓与像素都不便宜，只在要用时取）。
#[derive(Clone, Copy, Debug)]
pub struct ContentOpts {
    pub images: bool,
    pub paths: bool,
    pub text: bool,
    pub outlines: bool,
}

impl Default for ContentOpts {
    fn default() -> Self {
        ContentOpts { images: true, paths: true, text: true, outlines: true }
    }
}

/// 整页渲染结果：RGBA，白底。
pub struct Rendered {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

impl PdfDoc {
    pub fn open(bytes: Vec<u8>) -> Result<Self, String> {
        let bytes = bytes.into_boxed_slice();
        with(|l| unsafe {
            let doc = l.b.FPDF_LoadMemDocument64(&bytes, None);
            if doc.is_null() {
                return Err(format!("打不开 PDF（错误码 {}）", l.b.FPDF_GetLastError()));
            }
            let pages = l.b.FPDF_GetPageCount(doc).max(0) as usize;
            Ok((doc as usize, pages))
        })?
        .map(|(doc, pages)| PdfDoc { _bytes: bytes, doc, pages })
    }

    pub fn page_count(&self) -> usize {
        self.pages
    }

    /// 页面尺寸（点）。
    pub fn page_size(&self, i: usize) -> Result<(f64, f64), String> {
        self.with_page(i, |l, page| unsafe { (l.b.FPDF_GetPageWidthF(page) as f64, l.b.FPDF_GetPageHeightF(page) as f64) })
    }

    pub fn content(&self, i: usize, o: ContentOpts) -> Result<PageContent, String> {
        self.with_page(i, |l, page| unsafe {
            let (w, h) = (l.b.FPDF_GetPageWidthF(page) as f64, l.b.FPDF_GetPageHeightF(page) as f64);
            let mut pc = PageContent { width: w, height: h, ..Default::default() };
            if o.images || o.paths {
                let n = l.b.FPDFPage_CountObjects(page);
                for k in 0..n {
                    walk(l, page, l.b.FPDFPage_GetObject(page, k), IDENT, h, o, &mut pc);
                }
            }
            if o.text {
                pc.chars = text_chars(l, page, h, o.outlines);
            }
            pc
        })
    }

    /// 整页渲染（`scale` 倍，1 = 每点一像素），透明处按白纸。
    pub fn render(&self, i: usize, scale: f64) -> Result<Rendered, String> {
        self.with_page(i, |l, page| unsafe { render_page(l, page, scale) })?
    }

    /// 只渲染字体名（去了子集前缀）过得了 `keep` 的文字，其余对象都不画：字与别的记号叠印时，字自己的墨是完整的。
    /// 停用对象只作用在这次载入的页面上。
    pub fn render_text(&self, i: usize, scale: f64, keep: impl Fn(&str) -> bool) -> Result<Rendered, String> {
        self.with_page(i, |l, page| unsafe {
            for k in 0..l.b.FPDFPage_CountObjects(page) {
                keep_text(l, l.b.FPDFPage_GetObject(page, k), &keep);
            }
            render_page(l, page, scale)
        })?
    }

    fn with_page<T>(&self, i: usize, f: impl FnOnce(&Lib, FPDF_PAGE) -> T) -> Result<T, String> {
        if i >= self.pages {
            return Err(format!("第 {i} 页超出（共 {} 页）", self.pages));
        }
        with(|l| unsafe {
            let page = l.b.FPDF_LoadPage(self.doc as FPDF_DOCUMENT, i as c_int);
            if page.is_null() {
                return Err(format!("载不进第 {i} 页"));
            }
            let r = f(l, page);
            l.b.FPDF_ClosePage(page);
            Ok(r)
        })?
    }
}

impl Drop for PdfDoc {
    fn drop(&mut self) {
        let _ = with(|l| unsafe { l.b.FPDF_CloseDocument(self.doc as FPDF_DOCUMENT) });
    }
}

// PDFium 头文件里的枚举值（pdfium-render 的 prelude 不导出这些常量）
const PAGEOBJ_PATH: c_int = 2;
const PAGEOBJ_IMAGE: c_int = 3;
const PAGEOBJ_FORM: c_int = 5;
const SEGMENT_LINETO: c_int = 0;
const SEGMENT_BEZIERTO: c_int = 1;
const SEGMENT_MOVETO: c_int = 2;
const BITMAP_GRAY: c_int = 1;
/// `FPDF_COLORSPACE_UNKNOWN`：图像掩膜没有色彩空间，元数据里报这个。
const COLORSPACE_UNKNOWN: c_int = 0;
const BITMAP_BGR: c_int = 2;
const BITMAP_BGRX: c_int = 3;

type M = [f64; 6];
const IDENT: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// m1 之后再 m2（点先过 m1 再过 m2）。
fn mul(m1: &M, m2: &M) -> M {
    [
        m1[0] * m2[0] + m1[1] * m2[2],
        m1[0] * m2[1] + m1[1] * m2[3],
        m1[2] * m2[0] + m1[3] * m2[2],
        m1[2] * m2[1] + m1[3] * m2[3],
        m1[4] * m2[0] + m1[5] * m2[2] + m2[4],
        m1[4] * m2[1] + m1[5] * m2[3] + m2[5],
    ]
}

fn apply(m: &M, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// PDF 坐标（y 向上）的矩阵 → 页面坐标（y 向下）：再过一道 (x, y) → (x, H − y)。
fn flip(m: &M, h: f64) -> M {
    [m[0], -m[1], m[2], -m[3], m[4], h - m[5]]
}

#[cfg(not(target_arch = "wasm32"))]
unsafe fn obj_matrix(l: &Lib, obj: FPDF_PAGEOBJECT) -> M {
    let mut fm = FS_MATRIX { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
    if l.b.FPDFPageObj_GetMatrix(obj, &mut fm) == 0 {
        return IDENT;
    }
    [fm.a as f64, fm.b as f64, fm.c as f64, fm.d as f64, fm.e as f64, fm.f as f64]
}

/// wasm 下绑定的这一条有毛病，直接调（见 `pdfium_wasm`）。
#[cfg(target_arch = "wasm32")]
unsafe fn obj_matrix(_: &Lib, obj: FPDF_PAGEOBJECT) -> M {
    crate::source::pdfium_wasm::obj_matrix(obj as usize).map_or(IDENT, |m| m.map(|v| v as f64))
}

/// 第 `i` 个字的框（左、右、下、上）。
#[cfg(not(target_arch = "wasm32"))]
unsafe fn char_box(l: &Lib, tp: FPDF_TEXTPAGE, i: c_int) -> [f64; 4] {
    let (mut x0, mut x1, mut y0, mut y1) = (0 as c_double, 0 as c_double, 0 as c_double, 0 as c_double);
    l.b.FPDFText_GetCharBox(tp, i, &mut x0, &mut x1, &mut y0, &mut y1);
    [x0, x1, y0, y1]
}

/// wasm 下绑定的这一条出参次序错，直接调（见 `pdfium_wasm`）。
#[cfg(target_arch = "wasm32")]
unsafe fn char_box(_: &Lib, tp: FPDF_TEXTPAGE, i: c_int) -> [f64; 4] {
    crate::source::pdfium_wasm::char_box(tp as usize, i).unwrap_or([0.0; 4])
}

/// 字形轮廓各点以 `o` 为中心缩放到长边与墨迹框长边一样。
fn rescaled(segs: &[Seg], o: (f64, f64), ink: &Rect) -> Vec<Seg> {
    let b = bbox_of(seg_points(segs));
    let k = ink.w.max(ink.h) / b.w.max(b.h).max(1e-9);
    let p = |x: f64, y: f64| (o.0 + (x - o.0) * k, o.1 + (y - o.1) * k);
    segs.iter()
        .map(|s| match *s {
            Seg::Move(x, y) => {
                let (x, y) = p(x, y);
                Seg::Move(x, y)
            }
            Seg::Line(x, y) => {
                let (x, y) = p(x, y);
                Seg::Line(x, y)
            }
            Seg::Cubic(a, b, c, d, x, y) => {
                let ((a, b), (c, d), (x, y)) = (p(a, b), p(c, d), p(x, y));
                Seg::Cubic(a, b, c, d, x, y)
            }
            Seg::Close => Seg::Close,
        })
        .collect()
}

/// 字形轮廓的外框（端点与控制点）与墨迹框对得上：中心相距不过墨迹框长边的 1/4、长边之比在 0.6~1.6。墨迹框是空的不核。
fn outline_fits(segs: &[Seg], ink: &Rect) -> bool {
    let d = ink.w.max(ink.h);
    if d <= 0.0 {
        return true;
    }
    let o = bbox_of(seg_points(segs));
    let od = o.w.max(o.h);
    (o.cx() - ink.cx()).abs() <= d * 0.25 + 0.5 && (o.cy() - ink.cy()).abs() <= d * 0.25 + 0.5 && od >= d * 0.6 && od <= d * 1.6
}

fn bbox_of(pts: impl Iterator<Item = (f64, f64)>) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in pts {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    if x0 > x1 { Rect::default() } else { Rect::new(x0, y0, x1 - x0, y1 - y0) }
}

/// 页面对象树：Form 往里走（矩阵累乘），路径与图各收各的。`parent` 是 PDF 坐标里外层 Form 的累计矩阵。
unsafe fn walk(l: &Lib, page: FPDF_PAGE, obj: FPDF_PAGEOBJECT, parent: M, h: f64, o: ContentOpts, pc: &mut PageContent) {
    if obj.is_null() {
        return;
    }
    let m = mul(&obj_matrix(l, obj), &parent);
    match l.b.FPDFPageObj_GetType(obj) {
        PAGEOBJ_PATH if o.paths => pc.paths.push(path_obj(l, obj, &flip(&m, h))),
        PAGEOBJ_IMAGE if o.images => {
            if let Some(im) = image_obj(l, page, obj, &flip(&m, h)) {
                pc.images.push(im);
            }
        }
        PAGEOBJ_FORM => {
            let n = l.b.FPDFFormObj_CountObjects(obj);
            for k in 0..n.max(0) {
                walk(l, page, l.b.FPDFFormObj_GetObject(obj, k as c_ulong), m, h, o, pc);
            }
        }
        _ => {}
    }
}

/// 载好的一页画成位图（白底）。
unsafe fn render_page(l: &Lib, page: FPDF_PAGE, scale: f64) -> Result<Rendered, String> {
    let w = (l.b.FPDF_GetPageWidthF(page) as f64 * scale).round().max(1.0) as c_int;
    let h = (l.b.FPDF_GetPageHeightF(page) as f64 * scale).round().max(1.0) as c_int;
    let bmp = l.b.FPDFBitmap_Create(w, h, 0);
    if bmp.is_null() {
        return Err(format!("建 {w}×{h} 位图失败"));
    }
    l.b.FPDFBitmap_FillRect(bmp, 0, 0, w, h, 0xFFFF_FFFF);
    // 1 = FPDF_ANNOT（画注释外观）
    l.b.FPDF_RenderPageBitmap(bmp, page, 0, 0, w, h, 0, 1);
    let out = bitmap_rgba(l, bmp);
    l.b.FPDFBitmap_Destroy(bmp);
    Ok(out)
}

/// 停用一个对象里不要的部分：不是文字的、字体过不了 `keep` 的（Form 逐层进去）。
unsafe fn keep_text(l: &Lib, obj: FPDF_PAGEOBJECT, keep: &dyn Fn(&str) -> bool) {
    let on = match l.b.FPDFPageObj_GetType(obj) {
        PAGEOBJ_FORM => {
            for k in 0..l.b.FPDFFormObj_CountObjects(obj).max(0) {
                keep_text(l, l.b.FPDFFormObj_GetObject(obj, k as c_ulong), keep);
            }
            true
        }
        PAGEOBJ_TEXT => keep(&strip_subset(&font_name(l, l.b.FPDFTextObj_GetFont(obj))).0),
        _ => false,
    };
    if !on {
        l.b.FPDFPageObj_SetIsActive(obj, 0);
    }
}

unsafe fn color(l: &Lib, obj: FPDF_PAGEOBJECT, stroke: bool) -> [u8; 4] {
    let (mut r, mut g, mut b, mut a) = (0 as c_uint, 0 as c_uint, 0 as c_uint, 255 as c_uint);
    if stroke {
        l.b.FPDFPageObj_GetStrokeColor(obj, &mut r, &mut g, &mut b, &mut a);
    } else {
        l.b.FPDFPageObj_GetFillColor(obj, &mut r, &mut g, &mut b, &mut a);
    }
    [r as u8, g as u8, b as u8, a as u8]
}

/// 段的点（局部坐标）→ 页面坐标。PDFium 把一段三次贝塞尔交成连续三个 BEZIERTO 点。
unsafe fn segs_of(l: &Lib, count: c_int, get: impl Fn(c_int) -> FPDF_PATHSEGMENT, m: &M) -> Vec<Seg> {
    let mut out = Vec::with_capacity(count.max(0) as usize);
    let mut bez: Vec<(f64, f64)> = Vec::new();
    for k in 0..count.max(0) {
        let s = get(k);
        if s.is_null() {
            continue;
        }
        let (mut x, mut y) = (0 as c_float, 0 as c_float);
        l.b.FPDFPathSegment_GetPoint(s, &mut x, &mut y);
        let p = apply(m, x as f64, y as f64);
        match l.b.FPDFPathSegment_GetType(s) {
            SEGMENT_MOVETO => out.push(Seg::Move(p.0, p.1)),
            SEGMENT_LINETO => out.push(Seg::Line(p.0, p.1)),
            SEGMENT_BEZIERTO => {
                bez.push(p);
                if bez.len() == 3 {
                    out.push(Seg::Cubic(bez[0].0, bez[0].1, bez[1].0, bez[1].1, bez[2].0, bez[2].1));
                    bez.clear();
                }
            }
            _ => {}
        }
        if l.b.FPDFPathSegment_GetClose(s) != 0 {
            out.push(Seg::Close);
        }
    }
    out
}

fn seg_points(segs: &[Seg]) -> impl Iterator<Item = (f64, f64)> + '_ {
    segs.iter().flat_map(|s| match *s {
        Seg::Move(x, y) | Seg::Line(x, y) => vec![(x, y)],
        Seg::Cubic(a, b, c, d, e, f) => vec![(a, b), (c, d), (e, f)],
        Seg::Close => vec![],
    })
}

unsafe fn path_obj(l: &Lib, obj: FPDF_PAGEOBJECT, m: &M) -> PathObj {
    let segs = segs_of(l, l.b.FPDFPath_CountSegments(obj), |k| l.b.FPDFPath_GetPathSegment(obj, k), m);
    let (mut mode, mut stroke) = (0 as c_int, 0 as FPDF_BOOL);
    l.b.FPDFPath_GetDrawMode(obj, &mut mode, &mut stroke);
    let mut lw = 0 as c_float;
    l.b.FPDFPageObj_GetStrokeWidth(obj, &mut lw);
    let scale = (m[0] * m[3] - m[1] * m[2]).abs().sqrt();
    let bbox = bbox_of(seg_points(&segs));
    PathObj {
        fill: (mode != 0).then(|| color(l, obj, false)),
        stroke: (stroke != 0).then(|| color(l, obj, true)),
        line_width: lw as f64 * scale,
        even_odd: mode == 1,
        dashed: l.b.FPDFPageObj_GetDashCount(obj) > 0,
        bbox,
        segs,
    }
}

unsafe fn image_obj(l: &Lib, page: FPDF_PAGE, obj: FPDF_PAGEOBJECT, m_page: &M) -> Option<PageImage> {
    let mut meta: FPDF_IMAGEOBJ_METADATA = std::mem::zeroed();
    l.b.FPDFImageObj_GetImageMetadata(obj, page, &mut meta);
    let mut filters = Vec::new();
    for k in 0..l.b.FPDFImageObj_GetImageFilterCount(obj).max(0) {
        let mut buf = vec![0u8; 64];
        let n = l.b.FPDFImageObj_GetImageFilter(obj, k, buf.as_mut_ptr() as *mut _, buf.len() as c_ulong) as usize;
        filters.push(String::from_utf8_lossy(&buf[..n.saturating_sub(1).min(buf.len())]).to_string());
    }
    // 原始尺寸、不按页面缩放的位图（已解码；CCITT / DCT（RGB、灰度）/ Flate 实测取得出，JBIG2 语料里没碰到、未验）。
    // 页上位置只认矩阵：一页好几块图拼的各自带矩阵，由取图层按矩阵拼回（`raster::page_image`）
    let bmp = l.b.FPDFImageObj_GetBitmap(obj);
    if bmp.is_null() {
        return None;
    }
    let r = bitmap_rgba(l, bmp);
    let gray_fmt = l.b.FPDFBitmap_GetFormat(bmp) == BITMAP_GRAY;
    l.b.FPDFBitmap_Destroy(bmp);
    let gray = crate::pixel::preprocess::to_gray(&r.rgba, r.w, r.h, 4);
    // 图像掩膜没有色彩空间，pdfium 报 UNKNOWN；扫描件的 1 位图带 DeviceGray
    let kind = if meta.bits_per_pixel == 1 && meta.colorspace == COLORSPACE_UNKNOWN {
        ImageKind::Stencil
    } else if meta.bits_per_pixel == 1 {
        ImageKind::Mask
    } else if gray_fmt {
        ImageKind::Gray
    } else {
        ImageKind::Color
    };
    let rgb = if kind == ImageKind::Color { r.rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect() } else { Vec::new() };
    // 图像空间单位正方形在 PDF 里 (0,0) 是左下；换成 (0,0) 左上、v 向下
    let ctm = [m_page[0], m_page[1], -m_page[2], -m_page[3], m_page[4] + m_page[2], m_page[5] + m_page[3]];
    let rect = bbox_of([(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].into_iter().map(|(u, v)| apply(&ctm, u, v)));
    Some(PageImage { w: r.w, h: r.h, kind, gray, rgb, ctm, rect, bpp: meta.bits_per_pixel, filters })
}

/// PDFium 位图（灰度 / BGR / BGRx / BGRA）→ RGBA。
unsafe fn bitmap_rgba(l: &Lib, bmp: FPDF_BITMAP) -> Rendered {
    let w = l.b.FPDFBitmap_GetWidth(bmp).max(0) as usize;
    let h = l.b.FPDFBitmap_GetHeight(bmp).max(0) as usize;
    let stride = l.b.FPDFBitmap_GetStride(bmp).max(0) as usize;
    let fmt = l.b.FPDFBitmap_GetFormat(bmp);
    // wasm 下 PDFium 在另一块堆上，只能拷一份过来
    #[cfg(not(target_arch = "wasm32"))]
    let buf = l.b.FPDFBitmap_GetBuffer_as_slice(bmp);
    #[cfg(target_arch = "wasm32")]
    let buf = &l.b.FPDFBitmap_GetBuffer_as_vec(bmp)[..];
    if buf.len() < stride * h {
        return Rendered { w: 0, h: 0, rgba: Vec::new() };
    }
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let row = &buf[y * stride..];
        for x in 0..w {
            let o = (y * w + x) * 4;
            let px = match fmt {
                BITMAP_GRAY => [row[x], row[x], row[x], 255],
                BITMAP_BGR => [row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255],
                BITMAP_BGRX => [row[x * 4 + 2], row[x * 4 + 1], row[x * 4], 255],
                _ => [row[x * 4 + 2], row[x * 4 + 1], row[x * 4], row[x * 4 + 3]],
            };
            out[o..o + 4].copy_from_slice(&px);
        }
    }
    Rendered { w, h, rgba: out }
}

unsafe fn font_name(l: &Lib, font: FPDF_FONT) -> String {
    let mut buf = vec![0 as c_char; 256];
    let n = l.b.FPDFFont_GetBaseFontName(font, buf.as_mut_ptr(), buf.len());
    let bytes: Vec<u8> = buf[..n.saturating_sub(1).min(buf.len())].iter().map(|&c| c as u8).collect();
    String::from_utf8_lossy(&bytes).to_string()
}

/// 子集前缀「ABCDEF+」：六个大写字母加加号。
fn strip_subset(name: &str) -> (String, bool) {
    let b = name.as_bytes();
    if b.len() > 7 && b[6] == b'+' && b[..6].iter().all(u8::is_ascii_uppercase) {
        (name[7..].to_string(), true)
    } else {
        (name.to_string(), false)
    }
}

/// 文字层：逐字（PDFium 的文本页，Form 里的字也在内）。
unsafe fn text_chars(l: &Lib, page: FPDF_PAGE, h: f64, outlines: bool) -> Vec<TextChar> {
    let tp = l.b.FPDFText_LoadPage(page);
    if tp.is_null() {
        return Vec::new();
    }
    let n = l.b.FPDFText_CountChars(tp).max(0);
    let mut out = Vec::with_capacity(n as usize);
    let mut objs: Vec<usize> = Vec::with_capacity(n as usize);
    let mut names: Vec<(usize, String, bool)> = Vec::new();
    for i in 0..n {
        // 行尾的连字符 PDFium 换成 U+0002 交出来（给取文字的人续词用）：还原成连字符。不还原的话下游当成没有码位映射的字，
        // 连累整个字体都判成不可靠、歌词全去裁条重读
        let unicode = match l.b.FPDFText_GetUnicode(tp, i) {
            2 if l.b.FPDFText_IsHyphen(tp, i) == 1 => '-' as u32,
            u => u,
        };
        let generated = l.b.FPDFText_IsGenerated(tp, i) == 1;
        let size = l.b.FPDFText_GetFontSize(tp, i);
        let (mut ox, mut oy) = (0 as c_double, 0 as c_double);
        l.b.FPDFText_GetCharOrigin(tp, i, &mut ox, &mut oy);
        let [x0, x1, y0, y1] = char_box(l, tp, i);
        let obj = l.b.FPDFText_GetTextObject(tp, i);
        objs.push(obj as usize);
        let (mut font, mut subset, mut size_scaled, mut outline) = (String::new(), false, size, None);
        if !obj.is_null() {
            let f = l.b.FPDFTextObj_GetFont(obj);
            if !f.is_null() {
                let key = f as usize;
                let (name, sub) = match names.iter().find(|x| x.0 == key) {
                    Some(x) => (x.1.clone(), x.2),
                    None => {
                        let (nm, sb) = strip_subset(&font_name(l, f));
                        names.push((key, nm.clone(), sb));
                        (nm, sb)
                    }
                };
                font = name;
                subset = sub;
                let m = obj_matrix(l, obj);
                size_scaled = size * (m[2] * m[2] + m[3] * m[3]).sqrt();
                if outlines && !generated {
                    // 轮廓直接调原生 `FPDFFont_GetGlyphPath`：它收 Unicode 值、PDFium 内部转字符码。不能用 pdfium-render 的 `font.glyphs()`——
                    // 它拿 0 号字形试探字形数，符号字体（Maestro）试出 0，之后全部取不到。子集字体里没有 Unicode 映射的字（字符码 0x87 之类，
                    // PDFium 回的就是码本身）反查不回字符码、取不到轮廓：下游按字框渲染取位图签名兜底，大量出现再考虑解字体程序（`FPDFFont_GetFontData`）。
                    // 这类字的墨迹框也可能偏（比字宽、左沿越过原点），排字序按框中心、不按左沿。
                    // 字形空间（基线原点、y 向上、已按字号缩放）→ 乘文字对象矩阵的线性部分 → 平移到原点 → 翻成 y 向下
                    let gp = l.b.FPDFFont_GetGlyphPath(f, unicode, size as c_float);
                    if !gp.is_null() {
                        let lin: M = [m[0], m[1], m[2], m[3], ox, oy];
                        let segs = segs_of(l, l.b.FPDFGlyphPath_CountGlyphSegments(gp), |k| l.b.FPDFGlyphPath_GetGlyphPathSegment(gp, k), &flip(&lin, h));
                        // 轮廓外框要与 PDFium 给的墨迹框对得上。有的字体（Word 出的 PDF 里的 CID TrueType）取回的字形没乘字号、只有字号分之一大：
                        // 以基线原点为中心按两框之比放大一次再核；还对不上（反查到别的字形）就不要，下游按墨迹框当填充块
                        let ink = Rect::new(x0, h - y1, x1 - x0, y1 - y0);
                        if !segs.is_empty() {
                            if outline_fits(&segs, &ink) {
                                outline = Some(segs);
                            } else {
                                let big = rescaled(&segs, (ox, h - oy), &ink);
                                if outline_fits(&big, &ink) {
                                    outline = Some(big);
                                }
                            }
                        }
                    }
                }
            }
        }
        out.push(TextChar {
            unicode,
            font,
            subset,
            size,
            size_scaled,
            origin: (ox, h - oy),
            bbox: Rect::new(x0, h - y1, x1 - x0, y1 - y0),
            generated,
            outline,
        });
    }
    restore_overlapped(l, page, &mut out, &objs);
    l.b.FPDFText_ClosePage(tp);
    out
}

const PAGEOBJ_TEXT: c_int = 1;

/// 页面对象的外框宽高（所在空间的点）；取不到为 None。
#[cfg(not(target_arch = "wasm32"))]
unsafe fn obj_size(l: &Lib, obj: FPDF_PAGEOBJECT) -> Option<(f64, f64)> {
    let (mut x0, mut y0, mut x1, mut y1) = (0 as c_float, 0 as c_float, 0 as c_float, 0 as c_float);
    (l.b.FPDFPageObj_GetBounds(obj, &mut x0, &mut y0, &mut x1, &mut y1) != 0).then_some(((x1 - x0) as f64, (y1 - y0) as f64))
}

/// wasm 下直接调（见 `pdfium_wasm`）。
#[cfg(target_arch = "wasm32")]
unsafe fn obj_size(_: &Lib, obj: FPDF_PAGEOBJECT) -> Option<(f64, f64)> {
    crate::source::pdfium_wasm::obj_bounds(obj as usize).map(|[x0, y0, x1, y1]| ((x1 - x0) as f64, (y1 - y0) as f64))
}

/// 页面对象树里的文字对象与累计矩阵（PDF 坐标）。
unsafe fn text_objs(l: &Lib, obj: FPDF_PAGEOBJECT, parent: M, out: &mut Vec<(usize, M)>) {
    if obj.is_null() {
        return;
    }
    let m = mul(&obj_matrix(l, obj), &parent);
    match l.b.FPDFPageObj_GetType(obj) {
        PAGEOBJ_TEXT => out.push((obj as usize, m)),
        PAGEOBJ_FORM => {
            for k in 0..l.b.FPDFFormObj_CountObjects(obj).max(0) {
                text_objs(l, l.b.FPDFFormObj_GetObject(obj, k as c_ulong), m, out);
            }
        }
        _ => {}
    }
}

/// PDFium 的文本页把「字码相同、外框相交、位置差不出字号几分之一」的后一个文字对象当伪粗体的重影丢掉，
/// 谱面上三度和弦的两个符头（同一字形、同一竖列、上下只差一个线距）正好落进去，下面那个就没了。
/// 补回：页面里没进文本页的文字对象，找同字体、同线性变换、横向不动（差不过字号的百分之一）、竖向错开（过字号一成、不出单字高）的已收对象，
/// 照搬它的字并平移。只补单字对象（取不到丢掉的那个对象的字码，多字对象如 Finale 的「加线 + 符头」照搬会凭空多出符头）。伪粗体与 Finale 一类的重画都带横向位移，照旧不收（竖向相交按单个字的高量：多字对象的整串外框不能拿来量）。
/// 补回的也当源、一轮轮补到没有新的：同一竖列叠了三个以上同字（Opus 一道一个字的震音斜道叠三道、三和弦的三个头），
/// 文本页只留最下面一个，离它两格的那个要从补回的中间那个接过去。
unsafe fn restore_overlapped(l: &Lib, page: FPDF_PAGE, out: &mut Vec<TextChar>, objs: &[usize]) {
    let mut all: Vec<(usize, M)> = Vec::new();
    for k in 0..l.b.FPDFPage_CountObjects(page) {
        text_objs(l, l.b.FPDFPage_GetObject(page, k), IDENT, &mut all);
    }
    let font = |o: usize| l.b.FPDFTextObj_GetFont(o as FPDF_PAGEOBJECT) as usize;
    let same_lin = |a: &M, b: &M| (0..4).all(|i| (a[i] - b[i]).abs() < 1e-6);
    // 已收对象：字的下标、单字的最大宽高（页面点）、字号
    let mut kept: Vec<(usize, M, Vec<usize>, (f64, f64), f64)> = Vec::new();
    for &(o, m) in &all {
        let idx: Vec<usize> = (0..out.len()).filter(|&i| objs[i] == o && !out[i].generated).collect();
        if idx.is_empty() {
            continue;
        }
        let b = idx.iter().fold((0.0f64, 0.0f64), |(w, h), &i| (w.max(out[i].bbox.w), h.max(out[i].bbox.h)));
        let size = idx.iter().map(|&i| out[i].size_scaled).fold(0.0, f64::max);
        kept.push((o, m, idx, b, size));
    }
    let mut pending: Vec<(usize, M)> = all.iter().copied().filter(|(o, _)| !objs.contains(o)).collect();
    loop {
        let mut added = false;
        let mut rest: Vec<(usize, M)> = Vec::new();
        for (o, m) in pending {
            let f = font(o);
            // 丢掉的对象取不到字码：外框大小要与源头一致（同一个字形），Finale 一类把加线也画成同字体的字，大小不同
            let Some((w, h)) = obj_size(l, o as FPDF_PAGEOBJECT) else { continue };
            let same_size = |k: usize| obj_size(l, k as FPDF_PAGEOBJECT).is_some_and(|(kw, kh)| (kw - w).abs() <= 0.05 * kw.max(w) && (kh - h).abs() <= 0.05 * kh.max(h));
            let src = kept
                .iter()
                .filter(|k| k.2.len() == 1 && font(k.0) == f && same_lin(&k.1, &m) && same_size(k.0))
                .map(|k| (k, m[4] - k.1[4], k.1[5] - m[5]))
                .filter(|(k, dx, dy)| dx.abs() <= 0.01 * k.4.max(1.0) && dy.abs() > 0.1 * k.4.max(1.0) && dy.abs() < k.3 .1)
                .min_by(|a, b| a.2.abs().total_cmp(&b.2.abs()));
            let Some((k, dx, dy)) = src else {
                rest.push((o, m));
                continue;
            };
            let (b, size) = (k.3, k.4);
            let mut idx = Vec::with_capacity(k.2.len());
            for i in k.2.clone() {
                let c = &out[i];
                let c = TextChar {
                    origin: (c.origin.0 + dx, c.origin.1 + dy),
                    bbox: Rect::new(c.bbox.x + dx, c.bbox.y + dy, c.bbox.w, c.bbox.h),
                    outline: c.outline.as_ref().map(|s| shift_segs(s, dx, dy)),
                    ..c.clone()
                };
                idx.push(out.len());
                out.push(c);
            }
            kept.push((o, m, idx, b, size));
            added = true;
        }
        pending = rest;
        if !added || pending.is_empty() {
            break;
        }
    }
}

fn shift_segs(segs: &[Seg], dx: f64, dy: f64) -> Vec<Seg> {
    segs.iter()
        .map(|s| match *s {
            Seg::Move(x, y) => Seg::Move(x + dx, y + dy),
            Seg::Line(x, y) => Seg::Line(x + dx, y + dy),
            Seg::Cubic(a, b, c, d, e, f) => Seg::Cubic(a + dx, b + dy, c + dx, d + dy, e + dx, f + dy),
            Seg::Close => Seg::Close,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrices() {
        let a: M = [2.0, 0.0, 0.0, 3.0, 10.0, 20.0];
        let b: M = [1.0, 0.0, 0.0, 1.0, 5.0, 0.0];
        let p = apply(&mul(&a, &b), 1.0, 1.0);
        assert_eq!(p, (17.0, 23.0));
        let f = flip(&IDENT, 100.0);
        assert_eq!(apply(&f, 3.0, 10.0), (3.0, 90.0));
        assert_eq!(strip_subset("LNFFGN+Maestro"), ("Maestro".into(), true));
        assert_eq!(strip_subset("Maestro"), ("Maestro".into(), false));
    }
}
