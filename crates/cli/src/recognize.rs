//! 一档语料的一首曲子 → 识别产物。五线谱走 `omr-staff`，简谱走 `omr-jianpu`。
use dolce_omr_core::ocr::cache::CachedOcr;
use dolce_omr_core::ocr::native::{NativeInfer, REC_FILE};
use dolce_omr_core::ocr::{Ocr, OcrCache};
use dolce_omr_core::source::raster::SourceImage;
use dolce_omr_core::source::PdfDoc;
use dolce_omr_staff::page::{recognize_source, Page, PageSource};
use dolce_omr_staff::song::assemble;
use dolce_omr_core::todoc::staff::score_to_music_xml;
use rayon::prelude::*;
use std::path::{Path, PathBuf};

/// 识别产物：判分脚本 `--from` 读的那几样文件的内容。
pub enum RecOutput {
    /// 五线谱：MusicXML 与版面摘要（`Song::layout_json`；独唱谱只要 `notes` / `rowSp`）
    /// `parts`：分谱合订拆开的各份（声部名, MusicXML），不是合订为空。
    Staff { musicxml: String, layout: String, parts: Vec<(String, String)> },
    /// 简谱：识别结果（形状同 web `omr/types.ts::RecognizedScore`）与直出模型写成的 123（同编辑器落地：`omr-core::todoc::jianpu` → `emit_123`）
    Jianpu { recognized: String, text123: String },
}

/// 一个输入文件的各页（取数走 `dolce-omr`，与桌面版、网页版同一份）。
pub fn sources(p: &Path) -> Result<Vec<PageSource>, String> {
    let doc = dolce_omr::Doc::open(std::fs::read(p).map_err(|e| format!("读 {}：{e}", p.display()))?)?;
    Ok(doc.sources(&[])?.into_iter().map(|s| s.1).collect())
}

/// `llm`：给了就在识别完后交 LLM 复核（五线谱；(复核器, 这首的键)），复核过的会话出产物。
pub fn recognize(kind: &str, inputs: &[String], ocr: &CachedOcr, llm: Option<(&dolce_omr::llm::Reviewer, &str)>) -> Result<RecOutput, String> {
    let mut srcs = Vec::new();
    for f in inputs {
        srcs.extend(sources(Path::new(f))?);
    }
    if kind == "jianpu" {
        // 没有内嵌图的纯矢量页（转曲简谱）走对象库证据
        if srcs.iter().all(|s| s.raster.is_none()) && srcs.iter().any(|s| s.content.is_some()) {
            let pcs: Vec<_> = srcs.into_iter().filter_map(|s| s.content).collect();
            return jianpu_output(&dolce_omr_jianpu::recognize_vector(&pcs, ocr)?);
        }
        let srcs: Vec<SourceImage> = srcs.into_iter().filter_map(|s| s.raster).collect();
        let mut score = dolce_omr_jianpu::recognize(&srcs, ocr)?;
        if let Some((rv, key)) = llm {
            let g = dolce_omr_jianpu::prep::stacked_gray(&srcs);
            rv.review_jianpu(key, &mut score, dolce_omr::llm::crop::GrayRef { w: g.w, h: g.h, data: &g.data, scale: 1.0 });
        }
        return jianpu_output(&score);
    }
    let found: Vec<(usize, Page)> = srcs.par_iter().enumerate().filter_map(|(i, s)| recognize_source(s, Some(ocr)).map(|p| (i, p))).collect();
    if found.is_empty() {
        return Err("没有找到谱表".into());
    }
    let staff_output = |song: &dolce_omr_staff::song::Song| RecOutput::Staff { musicxml: score_to_music_xml(&song.score), layout: song.layout_json(), parts: dolce_omr_core::todoc::staff::part_music_xmls(&song.score) };
    let Some((rv, key)) = llm else {
        let pages: Vec<Page> = found.into_iter().map(|p| p.1).collect();
        return Ok(staff_output(&assemble(&pages, None)));
    };
    // 复核要裁原图：位图页的源图像素即核对坐标；纯矢量页没有源图，不问
    let (idx, pages): (Vec<usize>, Vec<Page>) = found.into_iter().unzip();
    let grays: Vec<Option<dolce_omr::llm::crop::GrayRef>> = idx.iter().map(|&i| srcs[i].raster.as_ref().map(|r| dolce_omr::llm::crop::GrayRef { w: r.w, h: r.h, data: &r.gray, scale: 1.0 })).collect();
    let mut session = dolce_omr_staff::session::Session::new(pages, None);
    let heads = dolce_omr::llm::s3::Heads::new(idx.iter().map(|&i| srcs[i].raster.as_ref()).collect());
    rv.review_staff(key, &mut session, &grays, &heads, Some(ocr));
    Ok(staff_output(session.song()))
}

fn jianpu_output(score: &dolce_omr_jianpu::result::RecognizedScore) -> Result<RecOutput, String> {
    Ok(RecOutput::Jianpu { recognized: serde_json::to_string(score).map_err(|e| e.to_string())?, text123: jianpu_123(score) })
}

/// 简谱识别结果 → 123（同编辑器识别的缺省输出格式 `convert/targets.ts` 的 123：直出模型、补纸张 meta、`emit_123`）。
pub fn jianpu_123(score: &dolce_omr_jianpu::result::RecognizedScore) -> String {
    let doc = dolce_omr_core::todoc::jianpu::recognized_to_doc(score).doc;
    dolce_model::formats::abc::emit::emit_123(&dolce_model::pagemeta::with_page_meta(&doc, None))
}

/// OCR 模型目录：环境变量 `OMR_MODELS` → 可执行文件旁的 `models/`（分发包）→ 本检出的 `public/redist/ocr`（开发、回归；分发构建无此项）。
pub fn model_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("OMR_MODELS") {
        return PathBuf::from(d);
    }
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("models"))).filter(|d| d.join(REC_FILE).exists()) {
        return d;
    }
    // 分发构建没有检出：仍返回可执行文件旁的 models/，缺模型时报错里给的就是该放的位置
    crate::checkout("public/redist/ocr")
        .or_else(|| std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("models"))))
        .unwrap_or_else(|| PathBuf::from("models"))
}

/// 识别用的 OCR：模型取 [`model_dir`]，给了 `cache` 就把结果按送检画面内容寻址落在那里（第二次起不推理），否则只在内存里。
/// `exact`：回归与开发对拍用，每会话 1 线程（多线程浮点累加次序不定，末位差会让两可的判断翻转，见 omr-core `ocr::native`）；
/// 否则（`omr` / `split` 这些用户命令）同桌面版 3 会话 × 3 线程。`run` 给仓库外的回归脚本用（与回归共用 OCR 缓存），算 exact。
pub fn open_ocr(cache: Option<&Path>, exact: bool) -> Result<CachedOcr, String> {
    let dir = model_dir();
    let dict = std::fs::read_to_string(dir.join("ppocrv6_dict.txt")).map_err(|e| format!("读 OCR 字典（{}）：{e}", dir.display()))?;
    let cache = cache.map_or_else(OcrCache::memory, OcrCache::open);
    // 会话池与桌面版同名的环境变量可调（桌面缺省 3 × 3，见 src-tauri/src/omr.rs）
    let env = |k: &str, d: usize| std::env::var(k).ok().and_then(|v| v.parse().ok()).filter(|&v| v > 0).unwrap_or(d);
    let (sess, threads) = if exact { (8, 1) } else { (3, 3) };
    Ok(CachedOcr::new(Some(Ocr::new(Box::new(NativeInfer::new(&dir, env("DOLCE_OCR_SESS", sess), env("DOLCE_OCR_THREADS", threads))), &dict)), cache))
}

/// `dolce recognize staff 文件 [--out=目录]`：识别一个五线谱文件，写出 `<曲>.musicxml`（带识别 id）与 `<曲>.review.json`（核对 JSON，交 web `omrrust/adapter.ts`）。
fn one_staff(file: &str, out: &str) -> Result<(), String> {
    let ocr = open_ocr(Some(&crate::omr_data("ocr-cache/session.json")), true)?;
    let t0 = std::time::Instant::now();
    let srcs = sources(Path::new(file))?;
    let pages: Vec<Page> = srcs.par_iter().filter_map(|s| recognize_source(s, Some(&ocr))).collect();
    ocr.cache().save()?;
    if pages.is_empty() {
        return Err("没有找到谱表".into());
    }
    let song = assemble(&pages, None);
    let stem = Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "score".into());
    let out = Path::new(out);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    std::fs::write(out.join(format!("{stem}.musicxml")), score_to_music_xml(&song.score)).map_err(|e| e.to_string())?;
    std::fs::write(out.join(format!("{stem}.review.json")), song.review_json()).map_err(|e| e.to_string())?;
    println!("{stem}：{} 页、{} 个声部、{} 个系统，{:.1} s", pages.len(), song.score.parts.len(), song.systems.len(), t0.elapsed().as_secs_f64());
    Ok(())
}

/// `dolce recognize jianpu 文件 [--render] [--out=文件]`：识别一个简谱文件，打出各项计数（没有 GT 时两条路对照用）。
pub fn one(args: &[String]) -> Result<(), String> {
    let (kind, file) = (args.first().ok_or("缺档")?, args.get(1).ok_or("缺文件")?);
    if kind == "staff" {
        return one_staff(file, args.iter().find_map(|a| a.strip_prefix("--out=")).unwrap_or("."));
    }
    if kind != "jianpu" {
        return Err("档只有 jianpu / staff".into());
    }
    let render = args.iter().any(|a| a == "--render");
    let out = args.iter().find_map(|a| a.strip_prefix("--out="));
    let ocr = open_ocr(Some(&crate::omr_data("ocr-cache/jianpu.json")), true)?;
    let path = Path::new(file);
    let t0 = std::time::Instant::now();
    let score = if render {
        let doc = PdfDoc::open(std::fs::read(path).map_err(|e| e.to_string())?)?;
        let srcs: Vec<SourceImage> = (0..doc.page_count())
            .filter_map(|i| {
                let r = doc.render(i, 300.0 / 72.0).ok()?;
                let gray: Vec<u8> = r.rgba.as_chunks::<4>().0.iter().map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8).collect();
                Some(SourceImage { w: r.w, h: r.h, gray, rgb: Vec::new(), kind: dolce_omr_core::source::model::ImageKind::Gray, rect: dolce_omr_core::image::Rect::new(0.0, 0.0, r.w as f64, r.h as f64), page_w: r.w as f64, page_h: r.h as f64, size_known: false })
            })
            .collect();
        dolce_omr_jianpu::recognize(&srcs, &ocr)?
    } else {
        let srcs = sources(path)?;
        if srcs.iter().all(|s| s.raster.is_none()) {
            let pcs: Vec<_> = srcs.into_iter().filter_map(|s| s.content).collect();
            dolce_omr_jianpu::recognize_vector(&pcs, &ocr)?
        } else {
            let srcs: Vec<SourceImage> = srcs.into_iter().filter_map(|s| s.raster).collect();
            dolce_omr_jianpu::recognize(&srcs, &ocr)?
        }
    };
    ocr.cache().save()?;
    let rows = score.rows.len();
    let notes: usize = score.rows.iter().map(|r| r.nums.len()).sum();
    let bars: usize = score.rows.iter().map(|r| r.barline_xs.len()).sum();
    println!("{}：{rows} 行、{notes} 个音、{bars} 条小节线、歌词区 {}、拍号 {}/{}，{:.1} s", if render { "渲染走像素" } else { "矢量" }, score.lyric_regions.len(), score.beats, score.beat_type, t0.elapsed().as_secs_f64());
    if let Some(o) = out {
        std::fs::write(o, serde_json::to_string(&score).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// `dolce session 文件 --ops=操作.jsonl [--out=目录]`：识别一个五线谱文件，开会话，逐条做操作（每行一条 JSON，形状见 `omr-staff::session::Op`），
/// 每一步写出 `<步>.musicxml` 与 `<步>.rec.json`，报声部数、小节数、钉住几条，以及识别 id 比上一步留下 / 没了 / 新出的个数（查号码稳定）。
pub fn session(args: &[String]) -> Result<(), String> {
    use dolce_omr_staff::session::{Op, Session};
    let file = args.first().filter(|a| !a.starts_with("--")).ok_or("缺文件")?;
    let val = |k: &str| args.iter().find_map(|a| a.strip_prefix(&format!("--{k}=")).map(str::to_string));
    let ops: Vec<Op> = match val("ops") {
        Some(p) => std::fs::read_to_string(&p)
            .map_err(|e| format!("读 {p}：{e}"))?
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with("//"))
            .map(|l| serde_json::from_str(l).map_err(|e| format!("操作「{l}」：{e}")))
            .collect::<Result<_, _>>()?,
        None => Vec::new(),
    };
    let out = std::path::PathBuf::from(val("out").unwrap_or_else(|| "session-out".into()));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let ocr = open_ocr(Some(&crate::omr_data("ocr-cache/session.json")), true)?;
    let srcs = sources(Path::new(file))?;
    let pages: Vec<Page> = srcs.par_iter().filter_map(|s| recognize_source(s, Some(&ocr))).collect();
    ocr.cache().save()?;
    if pages.is_empty() {
        return Err("没有找到谱表".into());
    }
    let ids = |x: &str| -> std::collections::BTreeSet<String> { x.split(" id=\"").skip(1).filter_map(|s| s.split('"').next()).map(str::to_string).collect() };
    let mut s = Session::new(pages, None);
    let mut prev = ids(&score_to_music_xml(&s.song().score));
    let dump = |k: usize, s: &Session, prev: &std::collections::BTreeSet<String>, what: &str| -> Result<std::collections::BTreeSet<String>, String> {
        let song = s.song();
        let x = score_to_music_xml(&song.score);
        std::fs::write(out.join(format!("{k}.musicxml")), &x).map_err(|e| e.to_string())?;
        std::fs::write(out.join(format!("{k}.rec.json")), song.layout_json()).map_err(|e| e.to_string())?;
        std::fs::write(out.join(format!("{k}.review.json")), s.review_json()).map_err(|e| e.to_string())?;
        let now = ids(&x);
        let measures = song.score.parts.first().map_or(0, |p| p.measures.len());
        let staves: Vec<u8> = song.score.parts.iter().map(|p| p.staves.max(1)).collect();
        println!(
            "{k} {what}：{} 个声部（谱表 {staves:?}）、{measures} 小节、钉住 {}；id 留 {} 没 {} 新 {}",
            song.score.parts.len(),
            s.constraints().pins.len(),
            now.intersection(prev).count(),
            prev.difference(&now).count(),
            now.difference(prev).count()
        );
        Ok(now)
    };
    prev = dump(0, &s, &prev, "识别")?;
    println!("  关联表 {:?}", s.assignment());
    for (k, op) in ops.into_iter().enumerate() {
        let what = serde_json::to_string(&op).unwrap_or_default();
        s.apply(op)?;
        prev = dump(k + 1, &s, &prev, &what)?;
    }
    Ok(())
}
