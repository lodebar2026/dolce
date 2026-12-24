//! 排查附点：某页各谱行没认出附点的头，右边够得着的小墨块各是什么尺寸、在哪个间。用法：dbg_dots chorus 键子串 页 [谱行]
#[path = "common/mod.rs"]
mod common;
use common::*;
use dolce_omr_staff::page::{frame_page, recognize_page};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let page_no: usize = a[3].parse().unwrap();
    let only: Option<usize> = a.get(4).and_then(|s| s.parse().ok());
    for_sources(&a[1], &a[2], |_k, pn, _snap, src| {
        if pn != page_no {
            return;
        }
        let (Some(page), Some(f)) = (recognize_page(src, None), frame_page(src, None)) else { return };
        for (si, row) in page.notes.iter().enumerate().filter(|(i, _)| only.is_none_or(|o| o == *i)) {
            let s = &f.staves[si];
            let sp = s.space();
            println!("谱行 {si} y{:.0} 线距 {sp:.1}", s.ys[0]);
            for c in row.chords.iter() {
                let near = f.blobs.iter().filter_map(|b| {
                    let (dx, w, h) = ((b.cx - c.x) / sp, b.rect.w / sp, b.rect.h / sp);
                    let dy = c.heads.iter().map(|hd| ((b.cy - hd.y) / sp).abs()).fold(f64::MAX, f64::min);
                    ((0.5..=2.8).contains(&dx) && dy <= 0.9 && w <= 0.9 && h <= 0.9 && w >= 0.1 && h >= 0.1)
                        .then(|| format!("[dx{dx:.2} {}×{}px {w:.2}×{h:.2} 填{:.2} 位{:.2}]", b.rect.w, b.rect.h, b.area as f64 / (b.rect.w * b.rect.h), s.pos(b.cx, b.cy)))
                });
                let v: Vec<String> = near.collect();
                println!("  x{:.0} 位{:?} {:?} 点{} {}", c.x, c.heads.iter().map(|h| h.pos).collect::<Vec<_>>(), c.ntype(), c.dots, v.join(" "));
            }
        }
    });
}
