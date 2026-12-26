//! **裁图 + 编号框**：从源图（灰度原图，不用二值图）裁出要问的那一块，按本页线距缩放到 LLM 看得清的大小，
//! 把要它逐个回答的元素画上红框、在框左边标号（内置 3×5 点阵数字，不依赖字体），编成 PNG。
//!
//! 缩放：让一个线距落在约 [`TARGET_SPACE`] 像素——视觉模型看五线谱，线距十几像素时谱号、升降号、符尾都分得清，
//! 再大只是多花图像 token；结果宽度再封顶 [`MAX_W`]。
use dolce_omr_core::image::Rect;
use image::{imageops, GrayImage, Rgb, RgbImage};

/// 缩放后一个线距的目标像素数。
pub const TARGET_SPACE: f64 = 20.0;
/// 结果图最宽多少像素。
pub const MAX_W: u32 = 1800;

/// 源图与「核对坐标 → 这张图像素」的倍数（位图页是内嵌原图，倍数 1；纯矢量页是按倍数渲的整页）。
#[derive(Clone, Copy)]
pub struct GrayRef<'a> {
    pub w: usize,
    pub h: usize,
    pub data: &'a [u8],
    pub scale: f64,
}

/// 一个编号框（核对坐标）。`frame`：画不画框——框线会压住紧挨的记号（伸出谱表的调号、谱号），
/// 只要指认「第几行」时不画框，号码照样标在框左外侧。
pub struct Mark {
    pub label: usize,
    pub rect: Rect,
    pub frame: bool,
}

/// 按线距算缩放倍数（放大至多 3 倍，缩小至少到 0.4）。
pub fn zoom_for(space: f64) -> f64 {
    if space > 0.0 { (TARGET_SPACE / space).clamp(0.4, 3.0) } else { 1.0 }
}

/// 裁 `view`（核对坐标，超出图的部分截掉）、缩放到核对坐标的 `zoom` 倍、画框标号（框也是核对坐标），回 PNG 字节。
pub fn render(src: GrayRef, view: Rect, zoom: f64, marks: &[Mark]) -> Result<Vec<u8>, String> {
    let k = if src.scale > 0.0 { src.scale } else { 1.0 };
    let px = |r: Rect| Rect::new(r.x * k, r.y * k, r.w * k, r.h * k);
    let (view, zoom) = (px(view), zoom / k);
    let marks: Vec<Mark> = marks.iter().map(|m| Mark { label: m.label, rect: px(m.rect), frame: m.frame }).collect();
    let x0 = view.x.floor().max(0.0) as u32;
    let y0 = view.y.floor().max(0.0) as u32;
    let x1 = ((view.x + view.w).ceil() as usize).min(src.w) as u32;
    let y1 = ((view.y + view.h).ceil() as usize).min(src.h) as u32;
    if x1 <= x0 + 2 || y1 <= y0 + 2 {
        return Err("裁图框太小".into());
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let crop = GrayImage::from_fn(cw, ch, |x, y| image::Luma([src.data[(y0 + y) as usize * src.w + (x0 + x) as usize]]));
    let zoom = zoom.min(MAX_W as f64 / cw as f64);
    let (ow, oh) = (((cw as f64 * zoom).round() as u32).max(1), ((ch as f64 * zoom).round() as u32).max(1));
    let scaled = if (zoom - 1.0).abs() < 1e-3 { crop } else { imageops::resize(&crop, ow, oh, imageops::FilterType::Triangle) };
    let mut img: RgbImage = RgbImage::from_fn(scaled.width(), scaled.height(), |x, y| {
        let v = scaled.get_pixel(x, y)[0];
        Rgb([v, v, v])
    });
    let red = Rgb([220, 30, 30]);
    let cell = ((TARGET_SPACE / 6.0).round() as u32).max(2);
    for m in &marks {
        let rx = ((m.rect.x - x0 as f64) * zoom).round() as i64;
        let ry = ((m.rect.y - y0 as f64) * zoom).round() as i64;
        let rw = (m.rect.w * zoom).round() as i64;
        let rh = (m.rect.h * zoom).round() as i64;
        if m.frame {
            frame(&mut img, rx, ry, rw, rh, 2, red);
        }
        // 号码写在框左外侧（放不下就写在框内左上角），白底
        let text = m.label.to_string();
        let tw = text.len() as i64 * 4 * cell as i64;
        let th = 5 * cell as i64;
        let lx = if rx - tw - 4 >= 0 { rx - tw - 4 } else { rx + 3 };
        let ly = (ry + (rh - th) / 2).max(0);
        fill(&mut img, lx - 2, ly - 2, tw + 3, th + 4, Rgb([255, 255, 255]));
        digits(&mut img, lx, ly, &text, cell, red);
    }
    encode(&img)
}

/// 整页图长边最多多少像素：再大，视觉模型那头也会先缩小，白花传输。
const PAGE_LONG: u32 = 2576;
/// 整页图编码后最多多少字节（常见的一张图 5 MB 上限是按 base64 算的，折回原始字节约四分之三）。
const PAGE_BYTES: usize = 3_700_000;

/// 整页原图 → 灰度 PNG：不裁、不二值化、不放大，太大才缩。
pub fn page_png(src: GrayRef) -> Result<Vec<u8>, String> {
    let page = GrayImage::from_raw(src.w as u32, src.h as u32, src.data.to_vec()).ok_or("整页图尺寸不对")?;
    let mut long = page.width().max(page.height()).min(PAGE_LONG);
    loop {
        let k = long as f64 / page.width().max(page.height()) as f64;
        let side = |v: u32| ((v as f64 * k).round() as u32).max(1);
        let img = if k < 1.0 { imageops::resize(&page, side(page.width()), side(page.height()), imageops::FilterType::Triangle) } else { page.clone() };
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
        if png.len() <= PAGE_BYTES || long < 800 {
            return Ok(png);
        }
        long = long * 4 / 5;
    }
}

fn encode(img: &RgbImage) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(png)
}

/// 裁 `view`、缩放，在图**上方另加一条白带**写标号：`labels` 是（号, 元素中心 x，核对坐标），号写在带里对准元素的 x，
/// 下面一道短竖线指下去；挨得近的号错到第二、三层。谱面上不画任何东西——框线、引线会压住附点、符尾、紧挨的临时记号，
/// 而小节里的元素自左而右排，按 x 对号就认得出。
pub fn render_labeled(src: GrayRef, view: Rect, zoom: f64, labels: &[(usize, f64)]) -> Result<Vec<u8>, String> {
    let k = if src.scale > 0.0 { src.scale } else { 1.0 };
    let body = image::load_from_memory(&render(src, view, zoom, &[])?).map_err(|e| e.to_string())?.to_rgb8();
    // render 里实际用的倍数（封顶宽度后可能变小）与左缘（截到图内）
    let x0 = (view.x * k).floor().max(0.0);
    let cw = ((((view.x + view.w) * k).ceil() as usize).min(src.w) as f64 - x0).max(1.0);
    let z = body.width() as f64 / cw;
    let cell = ((TARGET_SPACE / 6.0).round() as i64).max(2);
    let (th, gap) = (5 * cell, 2 * cell);
    let tiers = 3;
    let band = (tiers * (th + gap) + 3 * cell) as u32;
    let mut img = RgbImage::from_pixel(body.width(), body.height() + band, Rgb([255, 255, 255]));
    imageops::replace(&mut img, &body, 0, band as i64);
    let red = Rgb([220, 30, 30]);
    let mut sorted: Vec<(usize, i64)> = labels.iter().map(|&(n, x)| (n, ((x * k - x0) * z).round() as i64)).collect();
    sorted.sort_by_key(|l| l.1);
    // 每层记最右已占到哪；放不下就往下一层，三层都放不下放最空的那层
    let mut right = vec![i64::MIN; tiers as usize];
    for (n, cx) in sorted {
        let text = n.to_string();
        let tw = text.len() as i64 * 4 * cell - cell;
        let lx = cx - tw / 2;
        let t = (0..tiers as usize).find(|&t| right[t] + cell < lx).unwrap_or_else(|| (0..tiers as usize).min_by_key(|&t| right[t]).unwrap());
        right[t] = lx + tw;
        let ly = t as i64 * (th + gap) + cell;
        digits(&mut img, lx, ly, &text, cell as u32, red);
        fill(&mut img, cx, ly + th + 1, 1, band as i64 - (ly + th + 1), red);
    }
    encode(&img)
}

fn put(img: &mut RgbImage, x: i64, y: i64, c: Rgb<u8>) {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        img.put_pixel(x as u32, y as u32, c);
    }
}

fn fill(img: &mut RgbImage, x: i64, y: i64, w: i64, h: i64, c: Rgb<u8>) {
    for yy in y..y + h {
        for xx in x..x + w {
            put(img, xx, yy, c);
        }
    }
}

fn frame(img: &mut RgbImage, x: i64, y: i64, w: i64, h: i64, t: i64, c: Rgb<u8>) {
    fill(img, x - t, y - t, w + 2 * t, t, c);
    fill(img, x - t, y + h, w + 2 * t, t, c);
    fill(img, x - t, y, t, h, c);
    fill(img, x + w, y, t, h, c);
}

/// 3×5 点阵数字，每行 3 位（高位在左）。
const FONT: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

fn digits(img: &mut RgbImage, x: i64, y: i64, s: &str, cell: u32, c: Rgb<u8>) {
    let cell = cell as i64;
    for (k, ch) in s.chars().enumerate() {
        let Some(d) = ch.to_digit(10) else { continue };
        let ox = x + k as i64 * 4 * cell;
        for (r, bits) in FONT[d as usize].iter().enumerate() {
            for col in 0..3 {
                if bits >> (2 - col) & 1 == 1 {
                    fill(img, ox + col * cell, y + r as i64 * cell, cell, cell, c);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_png_with_marks() {
        let (w, h) = (200, 100);
        let data = vec![255u8; w * h];
        let png = render(GrayRef { w, h, data: &data, scale: 1.0 }, Rect::new(-10.0, 10.0, 150.0, 80.0), 2.0, &[Mark { label: 12, rect: Rect::new(40.0, 30.0, 20.0, 20.0), frame: true }]).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgb8();
        assert_eq!((img.width(), img.height()), (280, 160));
        // 框线是红的
        assert_eq!(img.get_pixel(((40.0 - 0.0) * 2.0) as u32 - 1, 70)[0], 220);
        assert!(render(GrayRef { w, h, data: &data, scale: 1.0 }, Rect::new(300.0, 0.0, 10.0, 10.0), 1.0, &[]).is_err());
    }
}
