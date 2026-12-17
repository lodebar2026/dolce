//! 排查：某页某框里的墨块按临时记号读成什么。用法：dbg_acc chorus 键子串 页 x0 y0 x1 y1
#[path = "common/mod.rs"]
mod common;
use common::*;
use dolce_omr_staff::attrs::lead::{acc_kind, acc_sized};
use dolce_omr_staff::attrs::units::single;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let page_no: usize = a[3].parse().unwrap();
    let b: Vec<f64> = a[4..8].iter().map(|s| s.parse().unwrap()).collect();
    for_sources(&a[1], &a[2], |_k, pn, _snap, src| {
        if pn != page_no {
            return;
        }
        let f = dolce_omr_staff::page::frame_page(src, None).unwrap();
        let cy = (b[1] + b[3]) / 2.0;
        let cx = (b[0] + b[2]) / 2.0;
        let si = (0..f.staves.len()).min_by_key(|&i| (((f.staves[i].top(cx) + f.staves[i].bottom(cx)) / 2.0 - cy).abs() * 10.0) as i64).unwrap();
        let s = &f.staves[si];
        let sp = s.space();
        println!("谱行 {si} 线距 {sp:.2}");
        for bl in f.blobs.iter().filter(|bl| bl.rect.right() >= b[0] && bl.rect.x <= b[2] && bl.rect.bottom() >= b[1] && bl.rect.y <= b[3]) {
            let u = single(s, bl.rect, bl.id as i32, bl.area as f64);
            println!("  块{} 框 {:.0},{:.0} {:.0}×{:.0}（{:.2}×{:.2} 格）面{} 尺寸像{} 读 {:?}", bl.id, bl.rect.x, bl.rect.y, bl.rect.w, bl.rect.h, u.w(sp), u.h(sp), bl.area, acc_sized(&u, sp), acc_kind(&f, &u, sp));
        }
    });
}
