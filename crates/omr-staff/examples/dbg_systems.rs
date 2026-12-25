//! 粗检系统划分：逐页各系统的行数；汇总行数分布。用法：dbg_systems chorus|solo [曲名子串] [-v]
#[path = "common/mod.rs"]
mod common;
use common::*;
use dolce_omr_staff::frame::bars::{page_barlines, staff_barlines, Barline};
use dolce_omr_staff::frame::ink::InkLayers;
use dolce_omr_staff::frame::staves::find_staves;
use dolce_omr_staff::frame::systems::find_systems;
use std::collections::BTreeMap;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let corpus = a.get(1).cloned().unwrap_or("chorus".into());
    let only = a.get(2).cloned().unwrap_or_default();
    let verbose = a.iter().any(|x| x == "-v");
    let mut hist: BTreeMap<usize, usize> = BTreeMap::new();
    // 基线归档里旧实现的版面摘要（合唱谱）：逐页各系统的行数
    let refdir = dev().join("data/rust-omr/ref-c7c02820/chorus");
    let refs: Vec<(String, serde_json::Value)> = std::fs::read_dir(&refdir)
        .map(|d| d.filter_map(|e| {
            let p = e.ok()?.path();
            let n = p.file_name()?.to_string_lossy().strip_suffix(".rec.json")?.replacen("__", "_", 1);
            Some((n, serde_json::from_str(&std::fs::read_to_string(&p).ok()?).ok()?))
        }).collect())
        .unwrap_or_default();
    let (mut same, mut diff) = (0usize, 0usize);
    for_pages(&corpus, &only, |key, pn, _snap, bin, soft| {
        let Some((unit, staves)) = find_staves(bin) else { return };
        let sys = find_systems(bin, soft, &staves, &unit);
        if std::env::var("OMR_STAFF_ENDS").is_ok() {
            println!("{key} p{pn} 端点 {:?}", staves.iter().map(|s| (s.left as i64, s.right as i64)).collect::<Vec<_>>());
        }
        // OMR_BARS=1：逐系统逐行的小节线，候选（未互证）→ 定稿
        if std::env::var("OMR_BARS").is_ok() {
            let ink = InkLayers::new(bin, &staves, &unit);
            let segs = ink.vsegs((unit.space * 3.0) as usize, unit.thick.ceil().max(2.0) as usize);
            let fin = page_barlines(&ink, &segs, &staves, &sys, &unit);
            for s in &sys {
                println!("{key} p{pn} 系统 y{:.0} 线距 {:.1}", staves[s.staves[0]].ys[0], unit.space);
                for (k, &i) in s.staves.iter().enumerate() {
                    let near = |d: usize, up: bool| if up { k.checked_sub(d).map(|q| &staves[s.staves[q]]) } else { s.staves.get(k + d).map(|&q| &staves[q]) };
                    let xs = |v: &[Barline]| v.iter().map(|b| {
                        // 不是单根细线的带上各笔的左右缘
                        let segs = if b.segs.len() > 1 || b.style != dolce_omr_staff::frame::bars::BarStyle::Regular { format!("[{}]", b.segs.iter().map(|v| format!("{}-{}", v.x0, v.x1)).collect::<Vec<_>>().join(",")) } else { String::new() };
                        format!("{:.0}{}{}{}{segs}", b.x, if b.weak { "?" } else { "" }, if b.repeat_left { ":" } else { "" }, if b.repeat_right { "|:" } else { "" })
                    }).collect::<Vec<_>>().join(" ");
                    println!("  行{} 候选 {} → {}", i + 1, xs(&staff_barlines(&ink, &segs, &staves[i], &unit, near(1, true), near(1, false))), xs(&fin[i]));
                }
            }
        }
        // OMR_COV=1：逐系统找松图上各行都有竖墨的列（覆盖率、两侧墨率）
        if std::env::var("OMR_COV").is_ok() {
            for s in &sys {
                let top = &staves[s.staves[0]];
                println!("{key} p{pn} 覆盖 y{:.0}", top.ys[0]);
                let sp = unit.space;
                let cov = |i: usize, x: i64, w: i64| {
                    let st = &staves[i];
                    let (a, b) = (st.top(x as f64) as i64 + 1, st.bottom(x as f64) as i64 - 1);
                    let ys: Vec<i64> = (a..=b).filter(|&y| (0..5).all(|k| (st.line_y(k, x as f64) - y as f64).abs() > unit.thick * 1.0 + 1.0)).collect();
                    ys.iter().filter(|&&y| (x - w..=x + w).any(|xx| bin.ink(xx, y) || soft.is_some_and(|s| s.ink(xx, y)))).count() as f64 / ys.len().max(1) as f64
                };
                let mut last = -100i64;
                for x in (top.left + sp * 3.0) as i64..(top.right - sp) as i64 {
                    let c: Vec<f64> = s.staves.iter().map(|&i| (-3..=3).map(|d| cov(i, x + d, 1)).fold(0.0, f64::max)).collect();
                    if c.iter().all(|&v| v > 0.55) && x > last + 8 {
                        last = x;
                        let side: Vec<f64> = s.staves.iter().map(|&i| cov(i, x - (sp * 0.5) as i64, 0) + cov(i, x + (sp * 0.5) as i64, 0)).collect();
                        println!("   x{x} {:.2?} 侧 {:.2?}", c, side);
                    }
                }
            }
        }
        let sizes: Vec<usize> = sys.iter().map(|s| s.staves.len()).collect();
        for &n in &sizes {
            *hist.entry(n).or_default() += 1;
        }
        // 同页系统大小不一的列出来（多半是分错）
        let stem = key.rsplit_once('.').map_or(key, |(a, _)| a);
        let ts: Option<Vec<usize>> = refs.iter().find(|(n, _)| n == stem).map(|(_, v)| {
            v["systems"].as_array().into_iter().flatten().filter(|s| s["page"].as_u64() == Some(pn as u64)).map(|s| s["rows"].as_array().map_or(0, |r| r.len())).collect()
        });
        match &ts {
            Some(t) if t == &sizes => same += 1,
            Some(t) => {
                diff += 1;
                println!("{key} p{pn}: Rust {sizes:?} | TS {t:?}");
            }
            None if verbose => println!("{key} p{pn}: {sizes:?}"),
            None => {}
        }
    });
    println!("系统行数分布：{hist:?}；与 TS 版面摘要逐页比：相同 {same} 页，不同 {diff} 页");
}
