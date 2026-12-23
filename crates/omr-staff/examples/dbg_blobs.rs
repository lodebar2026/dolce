//! 排查：打印某页一块区域里的墨块。用法：dbg_blobs chorus 键子串 页 x0 y0 x1 y1
mod common;
use dolce_omr_staff::page::frame_page;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n = |i: usize| a[i].parse::<f64>().unwrap();
    let page: usize = a[3].parse().unwrap();
    common::for_sources(&a[1], &a[2], |_, pn, _, src| {
        if pn != page {
            return;
        }
        let Some(f) = frame_page(src, None) else { return };
        for b in f.blobs.iter().filter(|b| b.rect.right() >= n(4) && b.rect.x <= n(6) && b.rect.bottom() >= n(5) && b.rect.y <= n(7)) {
            println!("{:6} x{:.0} y{:.0} {:.0}×{:.0} 墨{}", b.id, b.rect.x, b.rect.y, b.rect.w, b.rect.h, b.area);
        }
    });
}
