//! 排查：把一页的二值图连同认出的谱线、符头（红实心 / 蓝空心）、干（绿）、休止（橙框）画成 PPM。
//! 用法：dbg_overlay chorus|solo|xinbian 键子串 页（0 为全部） 出图前缀，写 <前缀>-<页>.ppm
#[path = "common/mod.rs"]
mod common;
use common::*;
use dolce_omr_core::ocr::cache::CachedOcr;
use dolce_omr_core::ocr::native::NativeInfer;
use dolce_omr_core::ocr::{Ocr, OcrCache};
use dolce_omr_staff::frame::ink::{INK, LINE};
use dolce_omr_staff::notes::heads::HeadKind;
use dolce_omr_staff::page::{frame_page, recognize_page};

struct Canvas {
    w: i64,
    h: i64,
    px: Vec<u8>,
}

impl Canvas {
    fn dot(&mut self, x: i64, y: i64, c: [u8; 3]) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let i = ((y * self.w + x) * 3) as usize;
            self.px[i..i + 3].copy_from_slice(&c);
        }
    }
    fn frame(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, c: [u8; 3]) {
        for t in 0..2 {
            for x in x0..=x1 {
                self.dot(x, y0 + t, c);
                self.dot(x, y1 - t, c);
            }
            for y in y0..=y1 {
                self.dot(x0 + t, y, c);
                self.dot(x1 - t, y, c);
            }
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let page_no: usize = a[3].parse().unwrap();
    // 拍号、文字行里的假头要读了字才摘得掉：不带 OCR 的图上会多出一批实际没有的头
    let dir = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../public/redist/ocr"));
    let dict = std::fs::read_to_string(dir.join("ppocrv6_dict.txt")).unwrap();
    let ocr = CachedOcr::new(Some(Ocr::new(Box::new(NativeInfer::new(&dir, 1, 4)), &dict)), OcrCache::memory());
    for_sources(&a[1], &a[2], |_k, pn, _snap, src| {
        if page_no != 0 && pn != page_no {
            return;
        }
        let (Some(page), Some(f)) = (recognize_page(src, Some(&ocr)), frame_page(src, Some(&ocr))) else { return };
        let (w, h) = (f.ink.w as i64, f.ink.h as i64);
        let mut cv = Canvas { w, h, px: vec![255; (w * h * 3) as usize] };
        for y in 0..h {
            for x in 0..w {
                match f.ink.at(x, y) {
                    INK => cv.dot(x, y, [90, 90, 90]),
                    LINE => cv.dot(x, y, [190, 190, 190]),
                    0 => {}
                    _ => cv.dot(x, y, [230, 200, 120]),
                }
            }
        }
        for (si, rn) in page.notes.iter().enumerate() {
            let sp = page.layout.staves[si].space();
            for c in &rn.chords {
                if let Some(s) = c.stem.as_ref() {
                    for y in s.top as i64..=s.bottom as i64 {
                        for t in 0..3 {
                            cv.dot(s.x as i64 + t, y, [0, 170, 0]);
                        }
                    }
                }
                for hd in &c.heads {
                    let col = if hd.kind == HeadKind::Filled { [230, 0, 0] } else { [0, 60, 255] };
                    let (rx, ry) = ((sp * 0.65) as i64, (sp * 0.5) as i64);
                    cv.frame(hd.x as i64 - rx, hd.y as i64 - ry, hd.x as i64 + rx, hd.y as i64 + ry, col);
                }
            }
            for r in &rn.rests {
                let q = sp as i64;
                cv.frame(r.x as i64 - q, r.y as i64 - q, r.x as i64 + q, r.y as i64 + q, [255, 140, 0]);
            }
        }
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend(&cv.px);
        std::fs::write(format!("{}-{pn}.ppm", a[4]), out).unwrap();
    });
}
