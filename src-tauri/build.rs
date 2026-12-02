//! 打包前把 PDFium 动态库拷进 `pdfium/`（tauri.conf.json 的资源目录；不入库）：库由 crates/omr-core 的构建脚本（pdf 特性）
//! 找到或下载（固定构建号），经 `links = "pdfium"` 交来 `DEP_PDFIUM_DIR`。
//! Windows x64 另把官方 onnxruntime 动态库拷进 `ort/`（同一构建脚本取来，`DEP_PDFIUM_ORT_DIR`；
//! tauri.windows.conf.json 把它装到 exe 旁，识别时按绝对路径加载，见 crates/omr-core/src/ocr/native.rs）。
fn main() {
    if let Ok(dir) = std::env::var("DEP_PDFIUM_ORT_DIR") {
        let dst = std::path::Path::new("ort");
        let _ = std::fs::create_dir_all(dst);
        for name in ["onnxruntime.dll", "libonnxruntime.so"] {
            let src = std::path::Path::new(&dir).join(name);
            if src.exists() {
                let to = dst.join(name);
                if std::fs::metadata(&to).map(|m| m.len()).ok() != std::fs::metadata(&src).map(|m| m.len()).ok() {
                    std::fs::copy(&src, &to).expect("拷 onnxruntime 动态库");
                }
            }
        }
    }
    if let Ok(dir) = std::env::var("DEP_PDFIUM_DIR") {
        let dst = std::path::Path::new("pdfium");
        let _ = std::fs::create_dir_all(dst);
        for name in ["libpdfium.dylib", "pdfium.dll", "libpdfium.so"] {
            let src = std::path::Path::new(&dir).join(name);
            if src.exists() {
                let to = dst.join(name);
                let stale = std::fs::metadata(&to).map(|m| m.len()).ok() != std::fs::metadata(&src).map(|m| m.len()).ok();
                if stale {
                    std::fs::copy(&src, &to).expect("拷 PDFium 动态库");
                }
            }
        }
    }
    tauri_build::build()
}
