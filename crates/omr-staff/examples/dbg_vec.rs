//! 矢量页排查：谱行、力度字形离上下谱行的距离、松叶与像松叶边的直笔画、弧、没认出身份的音乐字形。
//! 用法：`cargo run --release -p dolce-omr-staff --example dbg_vec -- 文件.pdf 页号 [节…]`（节：dyn wedge arc unk text；缺省全出）
use dolce_omr_core::sheet::prims::VEC_SCALE;
use dolce_omr_core::source::vector::VecPage;
use dolce_omr_core::source::{ContentOpts, PdfDoc};
use dolce_omr_staff::vector::{frame_vector, glyphs, recognize_vector, spans};

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().collect();
    let doc = PdfDoc::open(std::fs::read(&a[1]).map_err(|e| e.to_string())?)?;
    let pn: usize = a[2].parse().unwrap();
    let want = |s: &str| a.len() <= 3 || a[3..].iter().any(|v| v == s);
    let pc = doc.content(pn, ContentOpts::default())?;
    let vp = VecPage::build(&pc, VEC_SCALE, (0.0, 0.0));
    let Some(fr) = frame_vector(&vp) else { return Err("没有谱表".into()) };
    let Some(page) = recognize_vector(&pc, None, None) else { return Err("认不出".into()) };
    let f = &page.layout;
    let sp = f.unit.space;
    println!("线距 {sp:.2}");
    for (i, s) in f.staves.iter().enumerate() {
        println!("行{i} y{:.0}~{:.0} x{:.0}~{:.0} 系统 {:?}", s.ys[0], s.ys[4], s.left, s.right, f.systems.iter().position(|y| y.staves.contains(&i)));
    }
    for y in &f.systems {
        println!("系统 {:?} 花括号 {:?} 方括号 {:?}", y.staves, y.braces, y.bracketed);
    }
    let syms = glyphs::music_chars(&vp);
    if want("dyn") {
        for s in syms.iter().filter(|s| s.name.starts_with("dynamic")) {
            let up = f.staves.iter().enumerate().filter(|(_, t)| t.ys[4] < s.cy()).map(|(i, t)| (i, (s.cy() - t.ys[4]) / sp)).last();
            let dn = f.staves.iter().enumerate().find(|(_, t)| t.ys[0] > s.cy()).map(|(i, t)| (i, (t.ys[0] - s.cy()) / sp));
            let owner = page.text.rows.iter().position(|r| r.marks.iter().any(|m| (m.rect.y - s.rect.y).abs() < 0.5 && m.rect.x <= s.rect.x && m.rect.right() >= s.rect.right()));
            println!("力度 {} x{:.0} y{:.0} 上{up:.1?} 下{dn:.1?} 归{owner:?}", s.name, s.cx(), s.cy());
        }
    }
    if want("wedge") {
        for w in &page.spans.wedges {
            println!("松叶 行{} x{:.0}~{:.0} y{:.0} {}", w.staff, w.x0, w.x1, w.y, if w.cresc { "<" } else { ">" });
        }
        for p in spans::pieces(&vp, &fr.staff_lines, sp).iter().filter(|p| p.width() >= 2.0 * sp && p.shape.up.max(p.shape.down) <= 0.3 * sp && p.shape.slope().abs() > 0.001) {
            println!("直笔画 ({:.1},{:.1})-({:.1},{:.1}) 拱{:.2} 厚{:.2} 斜{:.3}", p.shape.a.0, p.shape.a.1, p.shape.b.0, p.shape.b.1, p.shape.up.max(p.shape.down) / sp, p.shape.thick / sp, p.shape.slope());
        }
    }
    if want("arc") {
        for c in &page.spans.arcs {
            println!("弧 行{}→{} ({:.0},{:.0})-({:.0},{:.0}) {} 起{:?} 止{:?}", c.staff, c.end_staff, c.a.0, c.a.1, c.b.0, c.b.1, if c.above { "上" } else { "下" }, c.start.map(|c| (c.x as i64, c.y as i64)), c.end.map(|c| (c.x as i64, c.y as i64)));
        }
        for p in spans::pieces(&vp, &fr.staff_lines, sp).iter().filter(|p| p.curve) {
            if !page.spans.arcs.iter().any(|c| c.a == p.shape.a && c.b == p.shape.b) {
                let (arch, up) = p.shape.arch();
                println!("没用的曲线 ({:.0},{:.0})-({:.0},{:.0}) 宽{:.1} 拱{:.2}{} 背{:.2} 厚{:.2} 斜{:.2} 顶{:.2}", p.shape.a.0, p.shape.a.1, p.shape.b.0, p.shape.b.1, p.width() / sp, arch / sp, if up { "上" } else { "下" }, p.shape.back() / sp, p.shape.thick / sp, p.shape.slope(), p.shape.peak);
            }
        }
    }
    if want("unk") {
        for s in syms.iter().filter(|s| s.name.is_empty()) {
            let c = vp.char_of(&vp.objs[s.obj as usize]);
            println!("没认出 {:?} x{:.0} y{:.0} {:.2}×{:.2}格", c.map(|c| (c.font.clone(), format!("U+{:04X}", c.unicode))), s.rect.x, s.rect.y, s.rect.w / sp, s.rect.h / sp);
        }
    }
    if want("text") {
        for (i, r) in page.text.rows.iter().enumerate() {
            for l in &r.lyrics {
                println!("词 行{i} 第{} y{:.0}~{:.0} {}", l.number, l.y0, l.y1, l.row.syls.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" "));
            }
            for m in &r.marks {
                println!("记号 行{i} x{:.0}~{:.0} y{:.0}~{:.0} {:?}", m.x, m.rect.right(), m.rect.y, m.rect.bottom(), m.dir);
            }
        }
    }
    Ok(())
}
