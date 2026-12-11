//! 坏输入不 panic（wasm 里 panic 会弄坏整个实例）：审计时排版变异 fuzz 打出来的样例。
use dolce_engrave::scene::smufl::MetaData;
use dolce_engrave::text::*;
use dolce_engrave::Env;
use dolce_layout::layout::{layout_jianpu_doc, layout_staff_doc, JianpuRequest, StaffRequest};
use dolce_model::base::geom::Rect;
use dolce_model::doc::ScoreDoc;
use dolce_model::formats::abc::parse::parse_abc;

/// 定宽量字（每字 0.6 em）
struct Fixed;
impl TextMeasurer for Fixed {
    fn glyph(&self, text: &str, _: &str, size: f64, _: Weight, _: &[String], _: FontStyle) -> TextMetrics {
        let n = text.chars().count() as f64;
        if n == 0.0 {
            return TextMetrics::default();
        }
        TextMetrics { width: 0.6 * size * n, bbox: Rect::new(0.1 * size, -0.7 * size, (0.6 * (n - 1.0) + 0.5) * size, 0.0) }
    }
    fn positions(&self, text: &str, _: &str, size: f64, _: Weight, _: &[String]) -> Positions {
        let xs: Vec<f64> = (0..text.chars().count()).map(|i| 0.6 * size * i as f64).collect();
        Positions { width: 0.6 * size * xs.len() as f64, xs }
    }
    fn font_metrics(&self, _: &str, size: f64, _: Weight, _: FontStyle) -> FontMetrics {
        FontMetrics { ascent: -0.9 * size, descent: 0.3 * size }
    }
    fn path_bounds(&self, d: &str) -> Rect {
        browser_path_bounds(d)
    }
}

fn lay_all(doc: &ScoreDoc) {
    let meta = MetaData::from_json(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../public/redist/bravura_metadata.json")).unwrap()).unwrap();
    let mc = MeasureCtx::new(&Fixed);
    let env = Env { mc: &mc, meta: Some(&meta) };
    for view in ["staff", "mixed"] {
        let req: StaffRequest = serde_json::from_str(&format!(r#"{{"view":"{view}"}}"#)).unwrap();
        layout_staff_doc(doc, None, &req, &env).unwrap();
    }
    for view in ["original", "expanded"] {
        layout_jianpu_doc(doc, &JianpuRequest { view: view.into(), ..Default::default() }, &env).unwrap();
    }
}

/// 各声部小节数不齐：版面按系统的小节区间逐声部取小节，原先越界 panic
#[test]
fn parts_with_different_measure_counts() {
    lay_all(&parse_abc("X:1\nK:C\nM:4/4\nL:1/4\nV:1\nC D E F | G A B c | c B A G |]\nV:2\nC, D, E, F, |]\n"));
}

/// 跨三个以上系统的长圆滑线：中段的系统两端都不在本系统，原先 expect panic
#[test]
fn slur_spanning_many_systems() {
    let bars = "C D E F | G A B c | ".repeat(30);
    lay_all(&parse_abc(&format!("X:1\nK:C\nM:4/4\nL:1/4\n({bars}C4) |]\n")));
}
