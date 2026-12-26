//! 排查附点：每个认出附点的和弦，点的尺寸、离头多远、偏离间心多少，连同谱行、小节序，一行一个，供和对账结果拼起来看真假。用法：dbg_dotfit chorus 键子串
#[path = "common/mod.rs"]
mod common;
use common::*;
use dolce_omr_staff::page::{frame_page, recognize_page};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut base = 0usize;
    for_sources(&a[1], &a[2], |k, pn, _snap, src| {
        let (Some(page), Some(f)) = (recognize_page(src, None), frame_page(src, None)) else { return };
        for sys in &f.systems {
            let mut most = 0;
            for (ri, &si) in sys.staves.iter().enumerate() {
                let (s, sp) = (&f.staves[si], f.staves[si].space());
                let from = page.attrs[si].lead_end.max(s.left);
                let xs: Vec<f64> = f.bars[si].iter().map(|b| b.x).filter(|&x| x > from + 2.0 * sp).collect();
                let open = xs.last().is_none_or(|&x| x < s.right - 3.0 * sp);
                most = most.max(xs.len() + open as usize);
                for c in &page.notes[si].chords {
                    let m = xs.iter().filter(|&&x| x < c.x).count();
                    let near: Vec<String> = f.blobs.iter().filter_map(|b| {
                        let (w, h, pos) = (b.rect.w / sp, b.rect.h / sp, s.pos(b.cx, b.cy));
                        let hd = c.heads.iter().map(|hd| (b.cx - hd.x) / sp).fold(f64::MIN, f64::max);
                        let dy = c.heads.iter().map(|hd| (pos - hd.pos as f64).abs()).fold(f64::MAX, f64::min);
                        ((0.7..=2.6).contains(&hd) && dy <= 1.6 && (0.12..=0.8).contains(&w) && (0.12..=0.8).contains(&h))
                            .then(|| format!("{hd:.2},{w:.2},{h:.2},{:.2},{:.2}", b.area as f64 / (b.rect.w * b.rect.h), pos - (((pos - 1.0) / 2.0).round() * 2.0 + 1.0)))
                    }).collect();
                    if c.dots > 0 || !near.is_empty() {
                        println!("{k}\t{pn}\t{ri}\t{}\t{:?}\t{}\t{}\t{:.0}\t{:.0}\t{sp:.1}\t{}", base + m + 1, c.ntype(), c.dots, c.heads.len(), c.x, c.heads[0].y, near.join(" "));
                    }
                }
            }
            base += most;
        }
    });
}
