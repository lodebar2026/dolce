//! 排查：GT 有、识别漏掉的音（判分「补音」）卡在哪一关。按系统与小节线定小节的横向范围、按谱号算音级，
//! 看那里的空心孔（二分 / 全音符）或实心种子（四分及更短）在哪一关被丢，或已认出而后面丢了，全集汇总。
//!
//! 用法：`xb_miss xinbian 漏音表.tsv [曲名子串]`；漏音表每行 `曲名\t声部(1起)\t小节(1起)\t音名八度(G4)\t时值(二分/四分…)`，
//! 可再跟三列 `\t前拍点编号\t后拍点编号\t同`（判分 `solo-ops --list=补音` 行尾的 ` @前|后|同`：补音落在识别侧哪两个拍点之间，
//! 编号是那一拍点各音的识别 `<note id>` 数字，逗号分隔；「同」= 补在已配上的那一拍点里，即与它同时）。
//!
//! 有编号就**按拍位定位**：页与谱行取编号所在处，横向范围取前后两拍点之间（同时的取那一拍点左右各一格）——
//! 不数小节，也不把整小节同音级的别的音当成「已认出」。没有编号（整行补 / 行首行尾都没拍点）才退回按小节：
//! 声部 n 取每个系统里第 n 行谱（新编赞美诗：1 高音谱表、2 低音谱表）；小节号按系统次序、各系统小节线累计数（弱起小节算第 1 小节）。
//! 编号按识别产物逐页续发（[`numbered_notes`]：页内谱行自上而下、行内按 x），这里逐页认、累计前几页的头与休止数折成全曲号。
#[path = "common/mod.rs"]
mod common;
use common::*;
use dolce_omr_core::sheet::music::Pitch;
use dolce_omr_staff::notes::heads::{seeds, InkSum};
use dolce_omr_staff::notes::hollow::{along_stem_heads_traced, hollow_heads_traced, open_cavity_heads_traced, page_holes};
use dolce_omr_staff::notes::ledgers::ledger_ok;
use dolce_omr_staff::notes::stems::find_stem;
use dolce_omr_staff::page::recognize_page;
use dolce_omr_staff::song::numbered_notes;
use std::collections::{BTreeMap, HashMap};

struct Miss {
    part: usize,
    m: usize,
    pitch: Pitch,
    hollow: bool,
    /// 前后拍点的识别编号（全曲号）；`same`：与那一拍点同时。
    prev: Vec<u32>,
    next: Vec<u32>,
    same: bool,
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let corpus = a.get(1).cloned().unwrap_or("xinbian".into());
    let table = std::fs::read_to_string(&a[2]).unwrap();
    let only = a.get(3).cloned().unwrap_or_default();
    let verbose = std::env::var("OMR_V").is_ok();
    let ids = |c: Option<&&str>| -> Vec<u32> { c.map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_default() };
    let mut by_song: BTreeMap<String, Vec<Miss>> = BTreeMap::new();
    for l in table.lines() {
        let c: Vec<&str> = l.split('\t').collect();
        if c.len() < 5 {
            continue;
        }
        let pc: Vec<char> = c[3].chars().collect();
        let step = "CDEFGAB".find(pc[0]).unwrap_or(0) as u8;
        let octave = pc.iter().rev().find(|c| c.is_ascii_digit()).and_then(|c| c.to_digit(10)).unwrap_or(4) as i8;
        by_song.entry(c[0].to_string()).or_default().push(Miss {
            part: c[1].parse().unwrap_or(1),
            m: c[2].parse().unwrap_or(1),
            pitch: Pitch { step, octave, alter: 0 },
            hollow: c[4].contains("二分") || c[4].contains('全'),
            prev: ids(c.get(5)),
            next: ids(c.get(6)),
            same: c.get(7).is_some_and(|s| *s == "同"),
        });
    }
    let mut tally: BTreeMap<String, usize> = BTreeMap::new();
    // 曲 → 已累计的小节数（跨页接着数）
    let mut offset: BTreeMap<String, usize> = BTreeMap::new();
    // 曲 → 前几页已发的音符号数（头 + 休止）
    let mut rid_base: BTreeMap<String, u32> = BTreeMap::new();
    for_sources(&corpus, &only, |key, _pn, _snap, src| {
        let Some(misses) = by_song.get(key) else { return };
        let Some(page) = recognize_page(src, None) else { return };
        let frame = dolce_omr_staff::page::frame_page(src, None).unwrap();
        let f = &frame;
        if verbose {
            println!("@页 {key} {} {}", f.ink.w, f.ink.h);
        }
        let solid = f.ink.sealed((dolce_omr_staff::notes::hollow::SLIT_AREA * f.unit.space * f.unit.space).round() as usize);
        let sum = InkSum::new(&solid);
        let holes = page_holes(f);
        let scale = dolce_omr_staff::notes::head_scale(f, &page.attrs);
        let claims = dolce_omr_staff::notes::resolve::Claims::new(f);
        let mut systems: Vec<&dolce_omr_staff::frame::systems::System> = page.layout.systems.iter().collect();
        systems.sort_by(|p, q| page.layout.staves[p.staves[0]].ys[0].total_cmp(&page.layout.staves[q.staves[0]].ys[0]));
        let base = *offset.get(key).unwrap_or(&0);
        // 各系统的小节：(全曲小节号, 系统, 左, 右)
        let mut measures: Vec<(usize, usize, f64, f64)> = Vec::new();
        let mut n = base;
        for (k, sys) in systems.iter().enumerate() {
            let si = sys.staves[0];
            let s = &page.layout.staves[si];
            let sp = s.space();
            let mut left = page.attrs[si].lead_end.max(s.left);
            let mut xs: Vec<f64> = page.layout.bars[si].iter().map(|b| b.x).filter(|&x| x > left + sp).collect();
            xs.sort_by(f64::total_cmp);
            if xs.last().is_none_or(|&x| x < s.right - sp * 2.0) {
                xs.push(s.right);
            }
            for x in xs {
                n += 1;
                measures.push((n, k, left, x));
                left = x;
            }
        }
        offset.insert(key.to_string(), n);
        // 这一页各识别编号（全曲号）→ (谱行, x)
        let rbase = *rid_base.get(key).unwrap_or(&0);
        let mut at: HashMap<u32, (usize, f64)> = HashMap::new();
        for (i, row) in numbered_notes(std::slice::from_ref(&page))[0].iter().enumerate() {
            for c in &row.chords {
                for h in &c.heads {
                    if let Some(r) = h.rid {
                        at.insert(rbase + r.n, (i, h.x));
                    }
                }
            }
            for r in &row.rests {
                if let Some(id) = r.rid {
                    at.insert(rbase + id.n, (i, r.x));
                }
            }
        }
        rid_base.insert(key.to_string(), rbase + page.notes.iter().map(|r| r.chords.iter().map(|c| c.heads.len()).sum::<usize>() + r.rests.len()).sum::<usize>() as u32);
        for ms in misses {
            // 一拍点的 (谱行, 最左 x, 最右 x)：取这一页上找得到的那些音（同一拍点跨两行谱的取多数那行）
            let slice = |v: &[u32]| -> Option<(usize, f64, f64)> {
                let hits: Vec<(usize, f64)> = v.iter().filter_map(|id| at.get(id).copied()).collect();
                let row = hits.iter().map(|h| h.0).max_by_key(|&r| hits.iter().filter(|h| h.0 == r).count())?;
                let xs = hits.iter().filter(|h| h.0 == row).map(|h| h.1);
                Some((row, xs.clone().fold(f64::MAX, f64::min), xs.fold(f64::MIN, f64::max)))
            };
            let located = !ms.prev.is_empty() || !ms.next.is_empty();
            let (si, x0, x1) = if located {
                // 编号不在这一页：这一条归别的页
                let (p, q) = (slice(&ms.prev), slice(&ms.next));
                let anchor = if ms.prev.is_empty() { q } else { p };
                let Some((si, ..)) = anchor else { continue };
                let s = &page.layout.staves[si];
                let sp = s.space();
                if ms.same {
                    let (_, l, r) = anchor.unwrap();
                    (si, l - sp, r + sp)
                } else {
                    // 前拍点之后、后拍点之前（另一端换了行 / 页就到行首 / 行尾）；拍点本身的头各让 0.3 格
                    let left = match p {
                        Some((r, _, x)) if r == si => x + 0.3 * sp,
                        _ => page.attrs[si].lead_end.max(s.left),
                    };
                    let right = match q {
                        Some((r, x, _)) if r == si => x - 0.3 * sp,
                        _ => s.right,
                    };
                    (si, left, right.max(left))
                }
            } else {
                let Some(&(_, k, x0, x1)) = measures.iter().find(|q| q.0 == ms.m) else { continue };
                let Some(&si) = systems[k].staves.get(ms.part - 1) else {
                    *tally.entry("没有这一行谱".into()).or_default() += 1;
                    continue;
                };
                (si, x0, x1)
            };
            let s = &page.layout.staves[si];
            let sp = s.space();
            let Some(clef) = page.attrs[si].clef else { continue };
            let pos = clef.pos_of(ms.pitch);
            let inside = |x: f64, y: f64| x >= x0 && x <= x1 && (s.pos(x, y) - pos as f64).abs() <= 0.6;
            // 已认出：最终音里那一处有头
            let got = page.notes[si].chords.iter().any(|c| c.heads.iter().any(|h| inside(h.x, h.y)));
            let why = if got {
                // 细分：页里同一处已有两个头（拼整曲时丢）/ 头上另有一根反向的干（共头判据没收）/ 只有一根干（谱面只印了一个音）
                let hits: Vec<(&dolce_omr_staff::notes::Chord, &dolce_omr_staff::notes::heads::Head)> =
                    page.notes[si].chords.iter().flat_map(|c| c.heads.iter().filter(|h| inside(h.x, h.y)).map(move |h| (c, h))).collect();
                if hits.len() >= 2 {
                    "页里已认出两个（拼整曲时丢）".to_string()
                } else {
                    let (c, h) = hits[0];
                    let other = c.stem.as_ref().and_then(|st| {
                        let edges = (h.kind != dolce_omr_staff::notes::heads::HeadKind::Filled).then(|| {
                            let hw = 0.6 * scale * sp;
                            ((h.x - hw).round() as i64, (h.x + hw).round() as i64)
                        });
                        dolce_omr_staff::notes::stems::unison_stem(&f.stem_ink(), h, sp, f.unit.thick, edges, st, &|x| claims.bar_col(si, x))
                    });
                    match (c.stem.is_some(), other) {
                        (_, Some(o)) => format!("页里已认出一个，头上另有反向干（共头没收，干长 {:.1} 格）", ((if o.up { o.top } else { o.bottom }) as f64 - h.y).abs() / sp),
                        (true, None) => "页里已认出一个，只有一根干".to_string(),
                        (false, None) => "页里已认出一个，没有干".to_string(),
                    }
                }
            } else if ms.hollow {
                // 那一处所有孔（几张找孔图各一个）的原因，去掉读数、去重后并列
                let mut why: Vec<String> = Vec::new();
                hollow_heads_traced(f, &holes, &claims, si, x0, scale, &[], &mut |(hx, hy, hw, hh), w| {
                    // 谱线之间的大空当（两条小节线 / 干之间）不是头的孔，不算
                    if (hw as f64) < sp * 1.6 && inside(hx as f64 + hw as f64 / 2.0, hy as f64 + hh as f64 / 2.0) {
                        if verbose {
                            println!("  孔 {key} m{} {}{} {w}", ms.m, ms.pitch.step_name(), ms.pitch.octave);
                        }
                        let c = category(&w);
                        if !why.contains(&c) {
                            why.push(c);
                        }
                    }
                });
                let r = (!why.is_empty()).then(|| format!("孔：{}", why.join(" / ")));
                r.unwrap_or_else(|| {
                    // 没有孔：那一处的实心种子（填死的空心头）
                    let seed = seeds(f, &solid, &sum, si, x0).into_iter().find(|h| inside(h.x, h.y));
                    match seed {
                        Some(h) => format!("没有孔，有实心种子（满 {:.1}）", (h.fill * 10.0).round() / 10.0),
                        None => {
                            if std::env::var_os("OMR_ASCII").is_some() {
                                // 头一带四张找孔图的字符画（# 墨，. 白；四张并排：去线符号墨 / 原图 / 补缝 / 不还墨）
                                let (cx, cy) = (((x0 + x1) / 2.0).round() as i64, s.y_of((x0 + x1) / 2.0, pos as f64).round() as i64);
                                let (rx, ry) = ((1.2 * sp) as i64, (0.9 * sp) as i64);
                                println!("  ascii {key} m{} {}{}", ms.m, ms.pitch.step_name(), ms.pitch.octave);
                                for y in cy - ry..=cy + ry {
                                    let mut line = String::new();
                                    for img in &holes.imgs {
                                        for x in cx - rx..=cx + rx {
                                            line.push(if img.ink(x, y) { '#' } else { '.' });
                                        }
                                        line.push_str("   ");
                                    }
                                    println!("  {line}");
                                }
                            }
                            // 开口内腔那一路在哪一关丢的
                            let taken: Vec<(dolce_omr_staff::notes::heads::Head, Option<dolce_omr_staff::notes::stems::Stem>)> =
                                page.notes.iter().flat_map(|r| r.chords.iter().flat_map(|c| c.heads.iter().map(move |h| (h.clone(), c.stem)))).collect();
                            let mut best: Option<((i64, i64, i64, i64), String)> = None;
                            open_cavity_heads_traced(f, &holes, &claims, si, x0, scale, &taken, &mut |c, w| {
                                if inside(c.0 as f64 + c.2 as f64 / 2.0, c.1 as f64 + c.3 as f64 / 2.0) && best.as_ref().is_none_or(|b| b.0 .2 * b.0 .3 < c.2 * c.3) {
                                    best = Some((c, w));
                                }
                            });
                            let r = best.map(|(c, w)| {
                                if verbose {
                                    println!("  开口 {key} m{} {}{} {w} {:?}", ms.m, ms.pitch.step_name(), ms.pitch.octave, c);
                                }
                                let cat = category(&w);
                                format!("没有孔也没有种子，开口内腔：{}", cat.trim())
                            });
                            let r = r.unwrap_or_else(|| "没有孔也没有种子，也没有开口内腔".into());
                            // 旁边有没有已认出的干（漏的头可能挂在上面）：干列在头宽内、头心在干上下端外一格以内
                            let yc = s.y_of((x0 + x1) / 2.0, pos as f64);
                            let near = page.notes[si].chords.iter().find(|c| {
                                c.stem.as_ref().is_some_and(|st| {
                                    (st.x as f64) >= x0 - 0.8 * sp && (st.x as f64) <= x1 + 0.8 * sp && yc >= st.top as f64 - sp && yc <= st.bottom as f64 + sp
                                })
                            });
                            let tag = match near {
                                None => "，无干",
                                Some(c) if c.heads.iter().any(|h| h.kind != dolce_omr_staff::notes::heads::HeadKind::Filled) => "，干上有空心",
                                Some(_) => "，干上只实心",
                            };
                            // 沿干那一路比出来多像
                            let mut along: Option<String> = None;
                            along_stem_heads_traced(f, &holes, &|_| scale, &taken, &mut |c, w| {
                                if along.is_none() && inside(c.0 as f64 + c.2 as f64 / 2.0, c.1 as f64 + c.3 as f64 / 2.0) {
                                    along = Some(w);
                                }
                            });
                            if verbose {
                                println!("  沿干 {key} m{} {}{} {}", ms.m, ms.pitch.step_name(), ms.pitch.octave, along.as_deref().unwrap_or("-"));
                            }
                            format!("{r}{tag}")
                        }
                    }
                })
            } else {
                match seeds(f, &solid, &sum, si, x0).into_iter().find(|h| inside(h.x, h.y)) {
                    Some(h) => {
                        if !ledger_ok(f, &h, 0.65 * sp) {
                            "种子：加线不成".into()
                        } else if find_stem(&f.ink, &h, sp, f.unit.thick, None, &|x| claims.bar_col(si, x)).is_none() {
                            "种子：没有干".into()
                        } else {
                            "种子：模板或裁决丢".into()
                        }
                    }
                    None => {
                        // 那一音级沿小节最满的种子框（看是差一点还是根本没墨）
                        let (bw, bh) = (((0.8 * sp).round() as i64).max(3), ((0.6 * sp).round() as i64).max(3));
                        let mut best = 0.0f64;
                        for x in x0.round() as i64..=x1.round() as i64 {
                            let yc = s.y_of(x as f64, pos as f64).round() as i64;
                            for dy in -1..=1 {
                                let c = sum.count(x - bw / 2, yc + dy - bh / 2, x - bw / 2 + bw, yc + dy - bh / 2 + bh) as f64 / (bw * bh) as f64;
                                best = best.max(c);
                            }
                        }
                        let bucket = if best >= 0.8 { "满 0.8+" } else if best >= 0.6 { "满 0.6~0.8" } else { "满不到 0.6" };
                        let mut r = format!("没有种子（{bucket}）");
                        hollow_heads_traced(f, &holes, &claims, si, x0, scale, &[], &mut |(hx, hy, hw, hh), w| {
                            if inside(hx as f64 + hw as f64 / 2.0, hy as f64 + hh as f64 / 2.0) && w.starts_with("二分") {
                                r = "没有种子，有空心孔（实心头当成了二分）".into();
                            }
                        });
                        r
                    }
                }
            };
            let kind = match (ms.hollow, located) {
                (true, true) => "空心",
                (false, true) => "实心",
                // 没有编号、按小节定的（整行补 / 前后没拍点）另记
                (true, false) => "〔按小节〕空心",
                (false, false) => "〔按小节〕实心",
            };
            if verbose {
                println!("{key} P{} m{} {}{} {kind}：{why}（x {x0:.0}–{x1:.0}，y {:.0}，行 {si}，位 {pos}{}）", ms.part, ms.m, ms.pitch.step_name(), ms.pitch.octave, s.y_of((x0 + x1) / 2.0, pos as f64), if ms.same { "，同时" } else { "" });
            }
            *tally.entry(format!("{kind} {why}")).or_default() += 1;
        }
    });
    let mut v: Vec<_> = tally.into_iter().collect();
    v.sort_by_key(|p| std::cmp::Reverse(p.1));
    for (k, n) in v {
        println!("{n:6}  {k}");
    }
}

/// 原因去掉读数（数字、括号里的说明）当分类。
fn category(w: &str) -> String {
    let w = w.split(['（', '(', '：']).next().unwrap_or(w);
    let mut out = String::new();
    let mut num = false;
    for c in w.chars() {
        if c.is_ascii_digit() || c == '.' || c == '-' {
            if !num {
                out.push('#');
            }
            num = true;
        } else {
            num = false;
            out.push(c);
        }
    }
    out.trim().to_string()
}
