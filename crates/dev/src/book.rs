//! `dolce-dev book-rebuild <目录> --out=<目录>`：成书 B 路整本排版（出书脚本用）。目录里只要 `input.json`（样式表原文、曲目与 musicxml、书级元数据行）；
//! 产物 `rebuild-drawlist.json` / `rebuild-lines.json` 写进 `--out`。
//!
//! 排版量字是系统文字引擎（Chromium 口径，`node_measure`），书级量字是原生 `dolce_layout::export::book::BookFonts`
//! （读样式表指的字体文件、整形 + 挤压，与 PDF 写出端同一份）。`--native` / `--book-native` 照旧接受、不起作用（量字只有原生一路）。
//! 选项：`--redist=<目录>`（缺省 `public/redist`）、`--fonts=<族名→文件.json>`（排版量字先注册这些字体文件，同 PDF 嵌入的那份）。

use crate::layout::{flag, font_files, positional};
use dolce_engrave::scene::smufl::MetaData;
use dolce_engrave::text::MeasureCtx;
use dolce_engrave::Env;
use dolce_layout::book::rebuild::{rebuild, RebuildInput};
use std::path::Path;

pub fn book_rebuild(args: &[String]) -> i32 {
    let pos = positional(args);
    let (Some(dir), Some(out_dir)) = (pos.first().map(Path::new), flag(args, "out")) else {
        eprintln!("用法：dolce-dev book-rebuild <目录> --out=<目录> [--redist=<目录>] [--fonts=<族名→文件.json>]");
        return 2;
    };
    let redist = std::path::PathBuf::from(flag(args, "redist").unwrap_or("public/redist"));
    let meta = MetaData::from_json(&std::fs::read_to_string(redist.join("bravura_metadata.json")).expect("读 SMuFL 元数据")).expect("SMuFL 元数据");
    let backend = dolce_engrave::text::native::node_measure(Some(&redist), &font_files(args));
    let mc = MeasureCtx::new(&backend);
    let env = Env { mc: &mc, meta: Some(&meta) };
    let path = dir.join("input.json");
    let input: RebuildInput = serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读 {}：{e}", path.display()))).expect("input.json");
    let font_book = dolce_layout::export::fonts::FontBook::system();
    let (_, st) = dolce_layout::book::rebuild::book_style_files(&input.style_files).expect("成书样式");
    let bm = dolce_layout::export::book::BookFonts::resolve(&st, &font_book, Path::new("."));
    for (id, fam, why) in &bm.missing {
        println!("⚠ 字体 {id}（{fam}）：{why}");
    }
    std::panic::set_hook(Box::new(|_| {}));
    let t0 = std::time::Instant::now();
    let out = match rebuild(&input, &env, &bm) {
        Ok(o) => o,
        Err(e) => {
            println!("✗ 排不出：{e}");
            return 1;
        }
    };
    println!("排完 {:.1} s", t0.elapsed().as_secs_f64());
    for l in &out.log {
        println!("{l}");
    }
    let o = Path::new(out_dir);
    std::fs::create_dir_all(o).expect("建输出目录");
    std::fs::write(o.join("rebuild-drawlist.json"), serde_json::to_string(&out.drawlist).unwrap()).expect("写 drawlist");
    std::fs::write(o.join("rebuild-lines.json"), serde_json::to_string(&out.lines).unwrap()).expect("写 lines");
    0
}
