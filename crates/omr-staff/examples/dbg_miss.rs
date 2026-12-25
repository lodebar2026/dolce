//! 排查：漏掉的音各在哪一关被丢。用法：dbg_miss chorus 键子串 清单文件
//! 清单每行：页 页内系统序 系统内行序 系统内小节序 音级（下一线 0、往上每级 +1）
#[path = "common/mod.rs"]
mod common;
use common::*;
use dolce_omr_staff::notes::heads::{seeds, InkSum};
use dolce_omr_staff::notes::hollow::{hollow_heads_traced, page_holes, SLIT_AREA};
use dolce_omr_staff::page::{frame_page, recognize_page};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let list: Vec<Vec<i64>> = std::fs::read_to_string(&a[3]).unwrap().lines().map(|l| l.split_whitespace().map(|v| v.parse().unwrap()).collect()).collect();
    for_sources(&a[1], &a[2], |k, pn, _snap, src| {
        let mine: Vec<&Vec<i64>> = list.iter().filter(|v| v[0] == pn as i64).collect();
        if mine.is_empty() {
            return;
        }
        let Some(page) = recognize_page(src, None) else { return };
        let f = &frame_page(src, None).unwrap();
        let solid = f.ink.sealed((SLIT_AREA * f.unit.space * f.unit.space).round() as usize);
        let sum = InkSum::new(&solid);
        let holes = page_holes(f);
        let scale = dolce_omr_staff::notes::head_scale(f, &page.attrs);
        let claims = dolce_omr_staff::notes::resolve::Claims::new(f);
        for v in mine {
            let head = format!("{} p{pn} 系统{} 行{} 小节{} 位{}", k.chars().take(12).collect::<String>(), v[1], v[2], v[3], v[4]);
            let Some(&si) = f.systems.get(v[1] as usize).and_then(|s| s.staves.get(v[2] as usize)) else {
                println!("{head} | 行对不上");
                continue;
            };
            let (s, sp) = (&f.staves[si], f.staves[si].space());
            let from = page.attrs[si].lead_end.max(s.left);
            let mut xs = vec![s.left];
            xs.extend(f.bars[si].iter().map(|b| b.x).filter(|&x| x > from + 2.0 * sp));
            if xs.last().is_none_or(|&x| x < s.right - 3.0 * sp) {
                xs.push(s.right);
            }
            let (Some(&x0), Some(&x1)) = (xs.get(v[3] as usize), xs.get(v[3] as usize + 1)) else {
                println!("{head} | 小节对不上（{} 节）", xs.len() - 1);
                continue;
            };
            let pos = |x: f64, y: f64| 2.0 * (s.bottom(x) - y) / sp;
            let near = |x: f64, y: f64| x > x0 && x < x1 && (pos(x, y) - v[4] as f64).abs() <= 0.8;
            let mut why = Vec::new();
            for c in &page.notes[si].chords {
                for h in c.heads.iter().filter(|h| near(h.x, h.y)) {
                    why.push(format!("已有 {:?}({:.0},{:.0})", h.kind, h.x, h.y));
                }
            }
            hollow_heads_traced(f, &holes, &claims, si, from, scale, &[], &mut |(hx, hy, hw, hh), w| {
                let (cx, cy) = (hx as f64 + hw as f64 / 2.0, hy as f64 + hh as f64 / 2.0);
                if near(cx, cy) && hw as f64 > 0.3 * sp {
                    why.push(format!("孔({cx:.0},{cy:.0}){w}"));
                }
            });
            for h in seeds(f, &solid, &sum, si, from) {
                if near(h.x, h.y) && !page.notes[si].chords.iter().any(|c| c.heads.iter().any(|k| (k.x - h.x).abs() < 0.5 * sp && (k.y - h.y).abs() < 0.4 * sp)) {
                    why.push(format!("种子丢({:.0},{:.0} 满{:.2})", h.x, h.y, h.fill));
                }
            }
            println!("{head} [{x0:.0}-{x1:.0} y{:.0}] | {}", s.bottom((x0 + x1) / 2.0) - v[4] as f64 * sp / 2.0, if why.is_empty() { "无".into() } else { why.join(" ; ") });
        }
    });
}
