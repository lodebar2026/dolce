//! 量字核对：`measure-check <measure.jsonl> [--redist=<目录>] [--show=N] [--webview]`——原生量字（系统文字引擎 + 浏览器口径层）把宿主（浏览器 / WebView）
//! 录下的每条调用（编辑器 `src/common/measure.ts::recordMeasure` 录的格式）再量一遍，逐键逐位比（缺省照 Chromium 口径，同 `cli/textmeasure.node.ts::nodeMeasure`；
//! `--webview` 改照本平台桌面版 WebView 的口径）。宿主对账脚本查超差档时用。`--redist` 缺省 `public/redist`（Bravura 字体文件所在）。
//! 另有各子命令共用的参数小工具。

use std::collections::HashMap;
use std::io::BufRead;

use dolce_engrave::text::{MeasureRecord, TextMeasurer};

pub(crate) fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let pre = format!("--{name}=");
    args.iter().find_map(|a| a.strip_prefix(&pre))
}

pub(crate) fn show_n(args: &[String]) -> usize {
    flag(args, "show").and_then(|v| v.parse().ok()).unwrap_or(10)
}

pub(crate) fn positional(args: &[String]) -> Vec<&str> {
    args.iter().filter(|a| !a.starts_with("--")).map(String::as_str).collect()
}

/// `--fonts=<族名→文件.json>`：排版量字先注册的字体文件（同 PDF 嵌入的那份）
pub(crate) fn font_files(args: &[String]) -> Vec<(String, String)> {
    match flag(args, "fonts") {
        Some(f) => {
            let v: std::collections::BTreeMap<String, String> = serde_json::from_str(&std::fs::read_to_string(f).expect("读字体表")).expect("字体表要是 {族名: 路径}");
            v.into_iter().collect()
        }
        None => vec![],
    }
}

pub(crate) fn lines(path: &str) -> impl Iterator<Item = String> {
    let f = std::fs::File::open(path).unwrap_or_else(|e| panic!("读 {path}：{e}"));
    std::io::BufReader::new(f).lines().map(|l| l.expect("读行")).filter(|l| !l.trim().is_empty())
}

fn same_num(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

pub fn measure_check(args: &[String]) -> i32 {
    let pos = positional(args);
    let Some(path) = pos.first() else {
        eprintln!("用法：dolce-dev measure-check <measure.jsonl> [--redist=<目录>] [--show=N] [--webview]");
        return 2;
    };
    if !dolce_engrave::text::native::NativeText::available() {
        eprintln!("本平台没有系统文字引擎");
        return 2;
    }
    let redist = std::path::PathBuf::from(flag(args, "redist").unwrap_or("public/redist"));
    let backend = if args.iter().any(|a| a == "--webview") {
        dolce_engrave::text::native::webview_measure(Some(&redist), &[])
    } else {
        dolce_engrave::text::native::node_measure(Some(&redist), &[])
    };
    let show = show_n(args);
    let mut by_op: HashMap<&'static str, (usize, usize, f64)> = HashMap::new();
    let mut shown = 0;
    let mut total = 0;
    // 差最大的几条（前 N 条之外再列，超容差的病根多半在这里）
    let mut worst: Vec<(f64, String)> = Vec::new();
    for l in lines(path) {
        let rec: MeasureRecord = serde_json::from_str(&l).unwrap_or_else(|e| panic!("{path} 读不进：{e}\n{}", &l[..l.len().min(200)]));
        total += 1;
        let op = match &rec {
            MeasureRecord::Glyph { .. } => "glyph",
            MeasureRecord::Positions { .. } => "positions",
            MeasureRecord::FontMetrics { .. } => "fontMetrics",
            MeasureRecord::PathBounds { .. } => "pathBounds",
        };
        let got = rec.remeasure(&backend as &dyn TextMeasurer);
        let (a, b) = (rec.values(), got.values());
        let e = by_op.entry(op).or_default();
        e.0 += 1;
        let same = a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| same_num(*x, *y));
        if same {
            continue;
        }
        e.1 += 1;
        let d = if a.len() == b.len() { a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) } else { f64::INFINITY };
        e.2 = e.2.max(d);
        if d > 0.5 {
            worst.push((d, format!("✗ 差 {d:.3} {}\n    TS:   {:?}\n    Rust: {:?}", rec.key().replace('\x01', "|"), a, b)));
            worst.sort_by(|x, y| y.0.total_cmp(&x.0));
            worst.truncate(show);
        }
        if shown < show {
            shown += 1;
            println!("✗ {}\n    TS:   {:?}\n    Rust: {:?}", rec.key().replace('\x01', "|"), a, b);
        }
    }
    if !worst.is_empty() {
        println!("  — 差最大的（> 0.5）：");
        for (_, w) in &worst {
            println!("{w}");
        }
    }
    let mut ops: Vec<_> = by_op.into_iter().collect();
    ops.sort_by_key(|(k, _)| *k);
    let bad: usize = ops.iter().map(|(_, v)| v.1).sum();
    for (k, (n, diff, max)) in &ops {
        println!("  {k}: {n} 条，不同 {diff}{}", if *diff > 0 { format!("（最大差 {max}）") } else { String::new() });
    }
    println!("{total} 条量字：逐键相同 {}、不同 {bad}", total - bad);
    i32::from(bad > 0)
}
