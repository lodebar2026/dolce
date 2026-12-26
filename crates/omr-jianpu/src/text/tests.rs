use super::{footnote_items, join_boxes, CachedOcr, WordLine};
use crate::prep::{Comp, JpInk};
use dolce_omr_core::image::Rect;
use dolce_omr_core::ocr::cache::OcrCache;
use dolce_omr_core::ocr::surface::Gray;

#[test]
fn footnote_items_split_by_number_and_tag() {
    let lines = ["(17)1.客西马尼:园名。2.他心如蜡熔化:见", "诗二十二14。", "(18)1.权能是在血:你愿脱罪担免审判吗?奇妙的(彼前一18、19;启一5)。2.这泉:指主宝血。"].map(String::from);
    assert_eq!(footnote_items(&lines), ["(17)1.客西马尼：园名。", "2.他心如蜡熔化：见诗二十二14。", "(18)1.权能是在血：你愿脱罪担免审判吗？奇妙的(彼前一18、19；启一5)。", "2.这泉：指主宝血。"]);
}

/// 没有墨的页（只考并框的几何）。
struct Blank;
impl JpInk for Blank {
    fn w(&self) -> usize {
        1000
    }
    fn h(&self) -> usize {
        200
    }
    fn at(&self, _x: i64, _y: i64) -> bool {
        false
    }
    fn comps(&self) -> &[Comp] {
        &[]
    }
    fn strip(&self, r: &Rect, _pad: i64) -> Gray {
        Gray::new(r.w as usize, r.h as usize, 255)
    }
}

/// 两字署名撑开的并成一条；冒号后已有两个字的、后一框不止一个字的、隔得太远的不并
#[test]
fn spread_name_joins() {
    let ocr = CachedOcr::new(None, OcrCache::memory());
    let n = |a: &str, b: &str, gap: f64| {
        let w = a.chars().count() as f64 * 20.0;
        let line = |t: &str, x: f64, w: f64| WordLine { text: t.into(), x, y: 10.0, w, h: 20.0 };
        join_boxes(&Blank, &ocr, vec![line(a, 100.0, w), line(b, 100.0 + w + gap, b.chars().count() as f64 * 20.0)]).len()
    };
    assert_eq!([n("词：道", "新", 45.0), n("作曲:华", "章", 45.0)], [1, 1]);
    assert_eq!([n("词：道新", "华", 45.0), n("词：道", "华章", 45.0), n("词：道", "新", 90.0)], [2, 2, 2]);
}
