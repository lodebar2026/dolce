use super::footnote_items;

#[test]
fn footnote_items_split_by_number_and_tag() {
    let lines = ["(17)1.客西马尼:园名。2.他心如蜡熔化:见", "诗二十二14。", "(18)1.权能是在血:你愿脱罪担免审判吗?奇妙的(彼前一18、19;启一5)。2.这泉:指主宝血。"].map(String::from);
    assert_eq!(footnote_items(&lines), ["(17)1.客西马尼：园名。", "2.他心如蜡熔化：见诗二十二14。", "(18)1.权能是在血：你愿脱罪担免审判吗？奇妙的(彼前一18、19；启一5)。", "2.这泉：指主宝血。"]);
}
