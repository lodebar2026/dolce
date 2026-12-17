//! 排查：某页某谱行认出的和弦（头的位置、音级、头型，干的列与朝向，杠层数）。用法：dbg_chords chorus|solo 键子串 页 [谱行（页内下标，缺省全部） [x0 x1]]
#[path = "common/mod.rs"]
mod common;
use common::*;
use dolce_omr_staff::page::recognize_page;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let page_no: usize = a[3].parse().unwrap();
    let row: Option<usize> = a.get(4).map(|s| s.parse().unwrap());
    let (x0, x1): (f64, f64) = (a.get(5).map_or(f64::MIN, |s| s.parse().unwrap()), a.get(6).map_or(f64::MAX, |s| s.parse().unwrap()));
    for_sources(&a[1], &a[2], |_k, pn, _snap, src| {
        if pn != page_no {
            return;
        }
        let Some(page) = recognize_page(src, None) else { return };
        for (si, rn) in page.notes.iter().enumerate() {
            if row.is_some_and(|r| r != si) {
                continue;
            }
            let st = &page.layout.staves[si];
            println!("谱行 {si}（线距 {:.2}）", st.space());
            for c in rn.chords.iter().filter(|c| c.x >= x0 && c.x <= x1) {
                let hs: Vec<String> = c.heads.iter().map(|h| format!("{:?}@({:.0},{:.0}) 位{} 分{:.2}{}", h.kind, h.x, h.y, h.pos, h.score, h.acc.map_or(String::new(), |a| format!(" {a:?}")))).collect();
                let stem = c.stem.as_ref().map_or("无干".to_string(), |s| format!("干 x{} {}..{} {}", s.x, s.top, s.bottom, if s.up { "上" } else { "下" }));
                println!("  x{:.0} {stem} 尾{} 杠{} | {}", c.x, c.tails, c.beam, hs.join("  "));
            }
        }
    });
}
