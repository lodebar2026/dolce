//! 导出的命令：字体样本验证（`font-probe`），及 PDF 读回与栅格比的小工具（`pdf-compare` 用）。PDF 读回走识别取数层的 PDFium（`dolce-omr-core::source`）。

use dolce_layout::export::fonts::FontBook;
use dolce_omr_core::source::pdf::{ContentOpts, PdfDoc};

fn flag<'a>(args: &'a [String], k: &str) -> Option<&'a str> {
    args.iter().find_map(|a| a.strip_prefix(&format!("--{k}=")))
}

/// 一页读回：文字层（不含 PDFium 补的空格换行）与墨迹像素数（2 倍渲染、灰度 < 128）
pub struct PageBack {
    pub text: String,
    pub ink: usize,
    pub w: usize,
    pub h: usize,
    pub gray: Vec<u8>,
}

pub fn read_back(doc: &PdfDoc, i: usize, scale: f64) -> Result<PageBack, String> {
    let pc = doc.content(i, ContentOpts { images: false, paths: false, text: true, outlines: false })?;
    let text: String = pc.chars.iter().filter(|c| !c.generated).filter_map(|c| char::from_u32(c.unicode)).collect();
    let r = doc.render(i, scale)?;
    let gray: Vec<u8> = r.rgba.chunks(4).map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8).collect();
    let ink = gray.iter().filter(|&&g| g < 128).count();
    Ok(PageBack { text, ink, w: r.w, h: r.h, gray })
}

/// `dolce-dev font-probe [--out=样本.pdf] [--outline] [--font=文件 …] [族:粗:斜:字 …]`（`--outline` 全部转曲，验退路）：缺省样本见 `dolce_layout::export::probe::default_samples`。
/// 每个样本出一行 JSON：定位、轮廓种类、可变、AAT、合成粗斜、能否嵌，外加读回的文字层是否等于样本字、墨迹像素数。
/// `--require=族,族…`（CI 用）：这些族本机必须找得到，找不到也算不过（缺省样本里别的平台的字体找不到不算错）。
pub fn font_probe(args: &[String]) -> i32 {
    let mut book = FontBook::system();
    for f in args.iter().filter_map(|a| a.strip_prefix("--font=")) {
        if let Err(e) = book.add_file(std::path::Path::new(f)) {
            eprintln!("读 {f}：{e}");
        }
    }
    let samples: Vec<_> = {
        let given: Vec<_> = args
            .iter()
            .filter(|a| !a.starts_with("--"))
            .map(|a| {
                let p: Vec<&str> = a.splitn(4, ':').collect();
                dolce_layout::export::probe::Sample::new(p[0], p.get(1) == Some(&"1"), p.get(2) == Some(&"1"), p.get(3).copied().unwrap_or("Abc 一二三"))
            })
            .collect();
        if given.is_empty() { dolce_layout::export::probe::default_samples() } else { given }
    };
    let (rows, bytes, report) = match dolce_layout::export::probe::run(&book, &samples, args.iter().any(|a| a == "--outline")) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    if let Some(out) = flag(args, "out") {
        std::fs::write(out, &bytes).expect("写 PDF");
    }
    let doc = match PdfDoc::open(bytes) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("PDFium 读不回：{e}");
            return 1;
        }
    };
    let required: Vec<&str> = flag(args, "require").map(|s| s.split(',').map(str::trim).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
    let mut bad = 0;
    for f in &required {
        if !rows.iter().any(|r| r.found && r.family == *f) {
            eprintln!("✗ 要求的字体族 {f} 本机没找到（或不在样本里）");
            bad += 1;
        }
    }
    for (i, r) in rows.iter().enumerate() {
        let back = read_back(&doc, i, 2.0).unwrap_or(PageBack { text: String::new(), ink: 0, w: 0, h: 0, gray: Vec::new() });
        let want: String = r.text.chars().filter(|c| !c.is_whitespace()).collect();
        let got: String = back.text.chars().filter(|c| !c.is_whitespace()).collect();
        let ok = !r.found || (back.ink > 0 && got == want);
        if !ok {
            bad += 1;
        }
        let mut v = serde_json::to_value(r).unwrap();
        v["readback"] = serde_json::json!(got);
        v["textOk"] = serde_json::json!(got == want);
        v["ink"] = serde_json::json!(back.ink);
        v["ok"] = serde_json::json!(ok);
        println!("{v}");
    }
    eprintln!("样本 {} 个，不过 {bad} 个（读回不对或要求的族没找到）；嵌入 {} 面、转曲 {} 面、合成 {} 面、重试 {} 次", rows.len(), report.embedded.len(), report.outlined.len(), report.synthesized.len(), report.retries);
    if bad > 0 { 1 } else { 0 }
}

/// 两份栅格的差：(两边都算的墨迹像素, 差过阈值的像素)
pub fn raster_diff(a: &PageBack, b: &PageBack) -> (usize, usize) {
    if a.w != b.w || a.h != b.h {
        return (a.ink.max(b.ink).max(1), a.ink.max(b.ink).max(1));
    }
    let mut ink = 0;
    let mut diff = 0;
    for (x, y) in a.gray.iter().zip(&b.gray) {
        if *x < 128 || *y < 128 {
            ink += 1;
            if (*x as i32 - *y as i32).abs() > 96 {
                diff += 1;
            }
        }
    }
    (ink, diff)
}
