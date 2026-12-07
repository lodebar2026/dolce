//! `dolce-dev`：开发用命令行——排版宿主对账、成书出书与几样小工具（不进分发包；给人用的命令行是 `dolce-cli` 的 `dolce`）。
//!
//! 子命令：
//! - `layout-wire`：按编辑器录下的排版请求原生重排、出各页 SVG（见 `wire.rs`）；`measure-check`：宿主录下的量字逐条对原生（见 `layout.rs`）。
//! - `songbook`：混排歌本整本排版（见 `songbook.rs`）。
//! - `book-rebuild`：成书 B 路整本排版（见 `book.rs`）。
//! - `book-pdf` / `relayout` / `annotation-blocks` / `pdf-compare`：成书 DrawList → PDF、成书 A 路版面规格 → DrawList、注解块逐条排、两份 PDF 栅格比（见 `bookpdf.rs`）。
//! - `pptx`：场景 → `.pptx`（见 `pptx.rs`）。
//! - `font-probe`：导出的字体样本验证（见 `export.rs`）。
//! - `sing-fit`：按参照歌词切段落、排 `%%sing`（见 `singfit.rs`）。
//! - `onnx-fp16`：OCR 模型权重改存 FP16（见 `onnx.rs`）。

mod book;
mod bookpdf;
mod export;
mod layout;
mod onnx;
mod pptx;
mod singfit;
mod songbook;
mod wire;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("layout-wire") => std::process::exit(wire::layout_wire(&args[1..])),
        Some("measure-check") => std::process::exit(layout::measure_check(&args[1..])),
        Some("songbook") => std::process::exit(songbook::songbook(&args[1..])),
        Some("book-rebuild") => std::process::exit(book::book_rebuild(&args[1..])),
        Some("book-pdf") => std::process::exit(bookpdf::book_pdf_cmd(&args[1..])),
        Some("relayout") => std::process::exit(bookpdf::relayout_cmd(&args[1..])),
        Some("annotation-blocks") => std::process::exit(bookpdf::annotation_blocks_cmd(&args[1..])),
        Some("pdf-compare") => std::process::exit(bookpdf::pdf_compare(&args[1..])),
        Some("pptx") => std::process::exit(pptx::pptx_cmd(&args[1..])),
        Some("font-probe") => std::process::exit(export::font_probe(&args[1..])),
        Some("sing-fit") => std::process::exit(singfit::sing_fit(&args[1..])),
        Some("onnx-fp16") => std::process::exit(onnx::onnx_fp16(&args[1..])),
        _ => {
            eprintln!("用法：dolce-dev <layout-wire | measure-check | songbook | book-rebuild | book-pdf | relayout | annotation-blocks | pdf-compare | pptx | font-probe | sing-fit | onnx-fp16> …");
            std::process::exit(2);
        }
    }
}
