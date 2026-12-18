//! 回归：列曲目（仓库外的列曲脚本，与判分脚本同一套找曲规则）→ 各曲并行识别 → 产物落盘 →
//! 调判分脚本离线读（`--from`）→ 与 `--ref` 指的基线归档逐曲比。
use crate::recognize::{open_ocr, recognize, RecOutput};
use crate::{dev_root, omr_data};
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

pub struct Opts {
    kind: String,
    only: Option<String>,
    jobs: usize,
    out: Option<PathBuf>,
    reference: PathBuf,
    web: PathBuf,
    /// 不识别，把这个目录里同名的识别产物拷过来判（拿归档的产物自测回归流程：结果应与基线逐曲相同）
    replay: Option<PathBuf>,
    /// 只比这一档（结构 / 音符 / 记号 / 歌词 / 文字 / 页眉）
    area: Option<String>,
    /// 不清产物目录、不识别，只重新判分对比
    judge_only: bool,
    /// OCR 结果缓存文件（缺省在同级开发数据目录里按档名取）；缓存按送检画面寻址、不认模型，换模型比较时要另指一份
    ocr_cache: Option<PathBuf>,
    /// LLM 复核：agent（`--llm=`、`--llm-model=`）、并行几个 agent（`--llm-jobs=`，缺省 4）、复核哪几类（`--llm-kinds=`）
    llm: Option<dolce_omr::llm::acp::AgentSpec>,
    llm_jobs: usize,
    llm_kinds: Option<String>,
}

impl Opts {
    pub fn parse(args: &[String]) -> Self {
        let val = |k: &str| args.iter().find_map(|a| a.strip_prefix(&format!("--{k}=")).map(str::to_string));
        Opts {
            kind: args.iter().find(|a| !a.starts_with("--")).cloned().unwrap_or_default(),
            only: val("only"),
            jobs: val("jobs").and_then(|v| v.parse().ok()).unwrap_or(0),
            out: val("out").map(PathBuf::from),
            reference: val("ref").map(PathBuf::from).unwrap_or_else(|| omr_data("ref-87a98ca0")),
            web: val("web").map(PathBuf::from).unwrap_or_else(|| crate::checkout(".").unwrap_or_else(|| PathBuf::from("."))),
            replay: val("replay").map(PathBuf::from),
            area: val("area"),
            judge_only: args.iter().any(|a| a == "--judge-only"),
            ocr_cache: val("ocr-cache").map(PathBuf::from),
            llm: crate::llm::spec_from(args).unwrap_or_else(|e| {
                eprintln!("✗ {e}");
                None
            }),
            llm_jobs: val("llm-jobs").and_then(|v| v.parse().ok()).unwrap_or(4),
            llm_kinds: val("llm-kinds"),
        }
    }
}

#[derive(Deserialize)]
struct Song {
    key: String,
    inputs: Vec<String>,
    rec: String,
}

pub fn run(o: &Opts) -> Result<ExitCode, String> {
    if !["jianpu", "solo", "chorus", "vector", "xinbian", "guitar"].contains(&o.kind.as_str()) {
        return Err(format!("不认识的语料档「{}」", o.kind));
    }
    if o.jobs > 0 {
        let _ = rayon::ThreadPoolBuilder::new().num_threads(o.jobs).build_global();
    }
    // 带 LLM 复核的产物另放一个目录（按 agent/模型分），不冲掉不带复核的那份
    let tag = o.llm.as_ref().map(|s| format!("-llm-{}", s.id().replace('/', "-")));
    let out = o.out.clone().unwrap_or_else(|| omr_data(&format!("runs/{}{}", o.kind, tag.as_deref().unwrap_or(""))));
    let reviewer = o.llm.as_ref().map(|spec| {
        let cache = dolce_omr::llm::cache::AnswerCache::open(omr_data(&format!("llm-cache/{}.json", spec.id().replace('/', "-"))));
        dolce_omr::llm::Reviewer::new(spec.clone(), o.llm_jobs, cache, dolce_omr::llm::Kinds::parse(o.llm_kinds.as_deref()))
    });
    if !o.judge_only {
        let _ = fs::remove_dir_all(&out);
    }
    fs::create_dir_all(&out).map_err(|e| format!("建 {}：{e}", out.display()))?;

    let script = |rel: &str| dev_root().join("scripts").join(rel).to_string_lossy().into_owned();
    let mut songs: Vec<Song> = if o.kind == "guitar" {
        crate::guitar::songs(&o.web)?.into_iter().map(|(key, inputs)| Song { rec: key.clone(), key, inputs }).collect()
    } else {
        let listed = node(&o.web, &[&script("rust-omr/corpus.mjs"), &o.kind])?;
        serde_json::from_str(&listed).map_err(|e| format!("曲目清单：{e}"))?
    };
    if let Some(s) = &o.only {
        songs.retain(|x| matches(&x.key, s));
    }
    println!("{}：{} 首，产物 → {}", o.kind, songs.len(), out.display());

    let cache = o.ocr_cache.clone().unwrap_or_else(|| omr_data(&format!("ocr-cache/{}.json", o.kind)));
    let ocr = open_ocr(Some(&cache), true)?;
    let t0 = Instant::now();
    let fails: Vec<(String, String)> = songs
        .par_iter()
        .filter(|_| !o.judge_only)
        .filter_map(|s| {
            // 排查输出按曲分段（配 --jobs=1）
            if std::env::var("OMR_JP_DEBUG").is_ok() {
                eprintln!("== {}", s.key);
            }
            let r = match &o.replay {
                Some(dir) => replay(dir, &out, &s.rec),
                None => recognize(&o.kind, &s.inputs, &ocr, reviewer.as_ref().map(|r| (r, s.key.as_str()))).and_then(|r| write(&out, &s.rec, r)),
            };
            r.err().map(|e| (s.key.clone(), e))
        })
        .collect();
    ocr.cache().save()?;
    println!("识别 {:.1} s，失败 {} 首", t0.elapsed().as_secs_f64(), fails.len());
    let llm_changed: Vec<String> = match &reviewer {
        Some(rv) => {
            rv.save()?;
            let log = rv.take_log();
            let sum = dolce_omr::llm::Reviewer::summary(&log);
            println!("LLM 复核（{}）：{sum}", rv.spec.id());
            let mut changed: Vec<String> = log.iter().filter(|e| e["ops"].as_array().is_some_and(|a| !a.is_empty())).filter_map(|e| e["song"].as_str().map(String::from)).collect();
            changed.dedup();
            fs::write(out.join("llm-report.json"), serde_json::to_string_pretty(&serde_json::json!({ "agent": rv.spec.id(), "summary": sum, "log": log })).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            changed
        }
        None => Vec::new(),
    };
    for (k, e) in fails.iter().take(5) {
        println!("  ✗ {k}：{e}");
    }

    // 判分（离线读产物）
    let outs = out.to_string_lossy().to_string();
    let report = out.join("ops.json");
    let reps = report.to_string_lossy().to_string();
    let log = match o.kind.as_str() {
        "jianpu" => node(&o.web, &[&script("solo-ops.mjs"), "--jianpu", &format!("--from={outs}"), &format!("--out={reps}")])?,
        "solo" => node(&o.web, &[&script("solo-ops.mjs"), "--staff", &format!("--from={outs}"), &format!("--out={reps}")])?,
        "xinbian" => node_env(&o.web, &[("STAFFIMG", "testdata/新编赞美诗五线谱")], &[&script("solo-ops.mjs"), "--staff", &format!("--from={outs}"), &format!("--out={reps}")])?,
        "guitar" => judge_guitar(&o.web, &songs, &out, &report)?,
        "vector" => node_env(&o.web, &[("CHORUS", "testdata/矢量谱")], &[&script("chorus-ops.mjs"), &format!("--from={outs}"), &format!("--out-dir={outs}")])?,
        _ => node(&o.web, &[&script("chorus-ops.mjs"), &format!("--from={outs}"), &format!("--out-dir={outs}")])?,
    };
    fs::write(out.join("judge.txt"), &log).ok();

    print!("{log}");
    let reference = o.reference.join(ref_name(&o.kind));
    if !llm_changed.is_empty() {
        // 复核改了的曲目逐首对基线（变坏的要回头看日志里那几问）
        if let (Ok(b), Ok(n)) = (rows(&reference, o.area.as_deref()), rows(&report, o.area.as_deref())) {
            println!("LLM 改了的 {} 首（基线 → 本次）：", llm_changed.len());
            for k in &llm_changed {
                if let Some(((bu, _, _), (nu, _, _))) = b.iter().find(|(key, _)| key.starts_with(k.as_str())).map(|x| x.1).zip(n.iter().find(|(key, _)| key.starts_with(k.as_str())).map(|x| x.1)) {
                    println!("  {k}：{bu} → {nu}{}", if nu > bu { "  ↑变坏" } else if nu < bu { "  ↓" } else { "" });
                }
            }
        }
    }
    let code = if reference.exists() {
        compare(&report, &reference, o.only.as_deref(), o.area.as_deref())?
    } else {
        println!("基线 {} 不存在，不比", reference.display());
        ExitCode::SUCCESS
    };
    if o.replay.is_none() {
        let last = out.with_file_name(format!("{}.last.json", out.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string())));
        vs_last(&report, &last, o.area.as_deref(), o.only.is_none())?;
    }
    Ok(code)
}

/// 吉他谱各曲判分（[`crate::guitar::judge`]），报告落 `report`，回逐曲读数与合计。
fn judge_guitar(web: &Path, songs: &[Song], out: &Path, report: &Path) -> Result<String, String> {
    let mut rows = Vec::new();
    let mut log = String::new();
    let mut sum = [0u64; 2];
    for s in songs {
        let r = crate::guitar::judge(&s.key, &out.join(format!("{}.rec.musicxml", s.rec)), &web.join("testdata/吉他").join(&s.key).join("gt.123"))?;
        let (t, z) = (r["total"].as_u64().unwrap_or(0), r["scratch"].as_u64().unwrap_or(0));
        sum[0] += t;
        sum[1] += z;
        log.push_str(&format!("  {}：{t}/{z} 步 {}\n", s.key, r["areas"]));
        rows.push(r);
    }
    let pct = if sum[1] > 0 { (1.0 - sum[0] as f64 / sum[1] as f64) * 100.0 } else { 100.0 };
    log.push_str(&format!("吉他谱合计 {:.2}%（{}/{}）\n", pct, sum[0], sum[1]));
    fs::write(report, serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?).map_err(|e| format!("写 {}：{e}", report.display()))?;
    Ok(log)
}

/// 各档基线报告在归档目录里的文件名（合唱谱是并起来的那份 `chorus-parts/ops.json`）。
fn ref_name(kind: &str) -> String {
    match kind {
        "chorus" | "vector" => format!("{kind}-parts/ops.json"),
        _ => format!("{kind}.ops.json"),
    }
}

fn write(dir: &Path, base: &str, r: RecOutput) -> Result<(), String> {
    let w = |ext: &str, s: &str| fs::write(dir.join(format!("{base}.{ext}")), s).map_err(|e| e.to_string());
    match r {
        RecOutput::Staff { musicxml, layout, parts } => {
            w("rec.musicxml", &musicxml)?;
            // 分谱合订拆开的各份（判分脚本按声部名取同名那份比）
            let p = dir.join(format!("{base}.rec.parts.json"));
            if parts.is_empty() {
                let _ = fs::remove_file(&p);
            } else {
                let v: Vec<_> = parts.iter().map(|(n, x)| serde_json::json!({ "name": n, "xml": x })).collect();
                fs::write(&p, serde_json::to_string(&v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            }
            w("rec.json", &layout)
        }
        RecOutput::Jianpu { recognized, text123 } => {
            w("rec.json", &recognized)?;
            w("rec.123", &text123)
        }
    }
}

/// 拷一首的识别产物（`<base>.rec.*`）。
fn replay(from: &Path, to: &Path, base: &str) -> Result<(), String> {
    let mut n = 0;
    for ext in ["rec.musicxml", "rec.json", "rec.123", "rec.parts.json"] {
        let f = from.join(format!("{base}.{ext}"));
        if f.exists() {
            fs::copy(&f, to.join(format!("{base}.{ext}"))).map_err(|e| e.to_string())?;
            n += 1;
        }
    }
    if n == 0 { Err(format!("{} 里没有 {base}.rec.*", from.display())) } else { Ok(()) }
}

fn node(web: &Path, args: &[&str]) -> Result<String, String> {
    node_env(web, &[], args)
}

fn node_env(web: &Path, env: &[(&str, &str)], args: &[&str]) -> Result<String, String> {
    let mut c = Command::new("node");
    c.current_dir(web).args(args);
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.output().map_err(|e| format!("起 node：{e}"))?;
    let s = String::from_utf8_lossy(&o.stdout).to_string();
    if !o.status.success() && s.is_empty() {
        return Err(format!("node {} 失败：{}", args.join(" "), String::from_utf8_lossy(&o.stderr)));
    }
    Ok(s)
}

/// 报告里一首的（步数, 从零步数, 档别）：solo-ops 的行是 `total` / `scratch` / `areas`，合唱谱的行是 `opsTotal` / `opsScratch` / `opsUsed`。
/// `area` 给了就只取那一档（「结构」「音符」…）。档别：合唱谱分 干净 / 扫描 / 矢量，其余为空。
fn rows(path: &Path, area: Option<&str>) -> Result<BTreeMap<String, (f64, f64, &'static str)>, String> {
    Ok(tally(&raw_rows(path)?, area))
}

/// 报告的各行（原样）。
fn raw_rows(path: &Path) -> Result<Vec<serde_json::Value>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("读 {}：{e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("解 {}：{e}", path.display()))
}

fn row_key(r: &serde_json::Value) -> Option<String> {
    match (r["song"].as_str(), r["file"].as_str()) {
        (Some(s), Some(f)) => Some(format!("{s}/{f}")),
        (Some(s), None) => Some(s.to_string()),
        _ => None,
    }
}

/// 与上一次 Rust 的读数逐曲比（`runs/<档>.last.json` 存各曲最近一次的报告行，按曲合并：`--only` 跑一部分不丢别的），列出变了的，再记下这一次的。
/// `full`（没带 `--only`、整档都跑了）：记下的只留这一次的各行——语料删了、改了目录的曲目不再赖在里面拿旧读数凑合计。
fn vs_last(report: &Path, last: &Path, area: Option<&str>, full: bool) -> Result<(), String> {
    let now = raw_rows(report)?;
    let mut prev: BTreeMap<String, serde_json::Value> = fs::read_to_string(last).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let before = tally(&prev.values().cloned().collect::<Vec<_>>(), area);
    let after = tally(&now, area);
    let mut changed: Vec<(String, f64, f64)> = after.iter().filter_map(|(k, &(n, _, _))| before.get(k).filter(|b| b.0 != n).map(|b| (k.clone(), b.0, n))).collect();
    if !changed.is_empty() || !before.is_empty() {
        let (b, n): (f64, f64) = changed.iter().fold((0.0, 0.0), |a, c| (a.0 + c.1, a.1 + c.2));
        println!("比上次变了的 {} 首（合计 {b} → {n} 步）：", changed.len());
        changed.sort_by(|a, b| (b.2 - b.1).total_cmp(&(a.2 - a.1)));
        for (k, b, n) in &changed {
            println!("  {k}：{b} → {n}");
        }
    }
    if full {
        prev.clear();
    }
    for r in now {
        if let Some(k) = row_key(&r) {
            prev.insert(k, r);
        }
    }
    fs::write(last, serde_json::to_string(&prev).map_err(|e| e.to_string())?).map_err(|e| format!("写 {}：{e}", last.display()))
}

fn tally(rows: &[serde_json::Value], area: Option<&str>) -> BTreeMap<String, (f64, f64, &'static str)> {
    let mut m = BTreeMap::new();
    for r in rows {
        let Some(key) = row_key(r) else { continue };
        let chorus = r.get("opsTotal").is_some();
        let (used, scratch) = match (area, chorus) {
            (None, false) => (r["total"].as_f64(), r["scratch"].as_f64()),
            (None, true) => (r["opsTotal"].as_f64(), r["opsScratch"].as_f64()),
            (Some(a), false) => (r["areas"][a].as_f64(), r["scratchAreas"][a].as_f64()),
            (Some(a), true) => (r["opsUsed"][a].as_f64(), r["opsScratchAreas"][a].as_f64()),
        };
        let class = if !chorus {
            ""
        } else if r["vector"].as_bool() == Some(true) {
            "矢量"
        } else if r["clean"].as_bool() == Some(true) {
            "干净"
        } else {
            "扫描"
        };
        if let (Some(u), Some(s)) = (used, scratch) {
            m.insert(key, (u, s, class));
        }
    }
    m
}

/// `--only`：竖线隔开的几个子串，键含其中之一即中。
fn matches(key: &str, only: &str) -> bool {
    only.split('|').any(|s| key.contains(s))
}

fn compare(report: &Path, reference: &Path, only: Option<&str>, area: Option<&str>) -> Result<ExitCode, String> {
    let base = rows(reference, area)?;
    let now = rows(report, area).unwrap_or_default();
    let keys: Vec<&String> = base.keys().filter(|k| only.is_none_or(|s| matches(k, s))).collect();
    // 档别 → (基线步数, 基线从零, 本次步数, 本次从零, 首数, 缺)
    let mut sums: BTreeMap<&str, [f64; 6]> = BTreeMap::new();
    let mut worse = Vec::new();
    for k in &keys {
        let (bu, bs, class) = base[*k];
        let e = sums.entry(class).or_default();
        e[4] += 1.0;
        match now.get(*k) {
            None => e[5] += 1.0,
            Some(&(nu, ns, _)) => {
                e[0] += bu;
                e[1] += bs;
                e[2] += nu;
                e[3] += ns;
                if nu > bu {
                    worse.push((k.to_string(), bu, nu, bs));
                }
            }
        }
    }
    let pct = |u: f64, s: f64| if s > 0.0 { (1.0 - u / s) * 100.0 } else { 100.0 };
    let what = area.unwrap_or("合计");
    let mut bad = false;
    for (class, e) in &sums {
        println!(
            "{}{what}：基线 {:.2}%（{}/{}）→ 本次 {:.2}%（{}/{}）；{} 首，缺产物 {}（缺的两边都不计）",
            if class.is_empty() { String::new() } else { format!("【{class}】") },
            pct(e[0], e[1]), e[0], e[1], pct(e[2], e[3]), e[2], e[3], e[4], e[5]
        );
        bad |= e[2] > e[0] || e[5] > 0.0;
    }
    println!("比基线步数多的 {} 首：", worse.len());
    worse.sort_by(|a, b| (b.2 - b.1).total_cmp(&(a.2 - a.1)));
    for (k, b, n, s) in worse.iter().take(25) {
        println!("  {k}：{b} → {n} 步（从零 {s}）");
    }
    Ok(if bad { ExitCode::from(1) } else { ExitCode::SUCCESS })
}
