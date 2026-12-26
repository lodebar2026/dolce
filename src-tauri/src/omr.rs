//! Rust 识别接进桌面版（迁移计划 P12）：文档、识别（进度经 Channel、可取消）、五线谱会话、核对底图。
//! 识别、会话都在 `crates/omr`；这里只管句柄表、线程与 IPC。重活一律 `spawn_blocking`，二进制走 `ipc::Response`。
//!
//! OCR 走一套原生会话池（[`infer`]）。
use dolce_omr_core::progress::{Hook, Step};
use dolce_omr::{Handle, Opts};
use dolce_omr_core::ocr::cache::CachedOcr;
use dolce_omr_core::ocr::native::{NativeInfer, DET_FILE, REC_FILE};
use dolce_omr_core::ocr::{Infer, Model, Ocr, OcrCache};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::ipc::{Channel, Response};
use tauri::Manager;

static INFER: OnceLock<Arc<NativeInfer>> = OnceLock::new();
static OCR: OnceLock<Result<CachedOcr, String>> = OnceLock::new();

fn env_usize(name: &str, def: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).filter(|&v| v > 0).unwrap_or(def)
}

fn res(app: &tauri::AppHandle, rel: &str) -> Result<std::path::PathBuf, String> {
    Ok(app.path().resource_dir().map_err(|e| e.to_string())?.join(rel))
}

/// 原生推理的会话池（每个模型 `DOLCE_OCR_SESS` 个会话 × `DOLCE_OCR_THREADS` 线程，缺省 3 × 3）。
pub fn infer(app: &tauri::AppHandle) -> Result<Arc<NativeInfer>, String> {
    if let Some(i) = INFER.get() {
        return Ok(i.clone());
    }
    let i = Arc::new(NativeInfer::with_paths(&res(app, &format!("ocr/{REC_FILE}"))?, &res(app, &format!("ocr/{DET_FILE}"))?, env_usize("DOLCE_OCR_SESS", 3), env_usize("DOLCE_OCR_THREADS", 3)));
    Ok(INFER.get_or_init(|| i).clone())
}

struct Shared(Arc<NativeInfer>);
impl Infer for Shared {
    fn run(&self, model: Model, input: Vec<f32>, dims: &[usize]) -> Result<(Vec<f32>, Vec<usize>), String> {
        self.0.run(model, input, dims)
    }
}

/// 识别用的 OCR：会话池 + 字典，结果缓存在内存里（同一进程里重认同一份不再推理）。
fn ocr(app: &tauri::AppHandle) -> Result<&'static CachedOcr, String> {
    OCR.get_or_init(|| {
        let dict = std::fs::read_to_string(res(app, "ocr/ppocrv6_dict.txt")?).map_err(|e| format!("读 OCR 字典：{e}"))?;
        Ok(CachedOcr::new(Some(Ocr::new(Box::new(Shared(infer(app)?)), &dict)), OcrCache::memory()))
    })
    .as_ref()
    .map_err(|e| e.clone())
}

/// 启动时调：PDFium 动态库指到资源目录里那份（开发时资源目录里没有就按 omr-core::source 的老顺序找）。
pub fn setup(app: &tauri::AppHandle) {
    if let Ok(dir) = res(app, "pdfium") {
        for name in ["libpdfium.dylib", "pdfium.dll", "libpdfium.so"] {
            let p = dir.join(name);
            if p.exists() {
                dolce_omr_core::source::set_library_path(p);
                break;
            }
        }
    }
}

struct Entry {
    h: Handle,
    cancel: AtomicBool,
}

#[derive(Default)]
pub struct OmrState {
    next: AtomicU32,
    docs: Mutex<HashMap<u32, Arc<Entry>>>,
}

fn entry(state: &OmrState, id: u32) -> Result<Arc<Entry>, String> {
    state.docs.lock().map_err(|e| e.to_string())?.get(&id).cloned().ok_or_else(|| format!("没有文档 {id}"))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// 打开文档（几个文件合成一份）。请求体见 `dolce-omr::split_files`；回 `{id, pdf, sizes}`。
#[tauri::command]
pub async fn omr_open(state: tauri::State<'_, OmrState>, request: tauri::ipc::Request<'_>) -> Result<Value, String> {
    let body = match request.body() {
        tauri::ipc::InvokeBody::Raw(v) => v.clone(),
        _ => return Err("omr_open 需要原始字节请求体".into()),
    };
    let h = blocking(move || Handle::open(&body)).await?;
    let mut info = h.info()?;
    let id = state.next.fetch_add(1, Ordering::Relaxed) + 1;
    state.docs.lock().map_err(|e| e.to_string())?.insert(id, Arc::new(Entry { h, cancel: AtomicBool::new(false) }));
    info["id"] = json!(id);
    Ok(info)
}

#[tauri::command]
pub fn omr_close(state: tauri::State<'_, OmrState>, id: u32) -> Result<(), String> {
    state.docs.lock().map_err(|e| e.to_string())?.remove(&id);
    Ok(())
}

/// 整页渲染（格式见 `dolce-omr::Handle::render_bytes`）。
#[tauri::command]
pub async fn omr_render(state: tauri::State<'_, OmrState>, id: u32, page: usize, scale: f64) -> Result<Response, String> {
    let e = entry(&state, id)?;
    Ok(Response::new(blocking(move || e.h.render_bytes(page, scale)).await?))
}

/// 核对底图（格式见 `dolce-omr::Handle::binary_bytes`）。
#[tauri::command]
pub async fn omr_binary(state: tauri::State<'_, OmrState>, id: u32, page: usize) -> Result<Response, String> {
    let e = entry(&state, id)?;
    Ok(Response::new(blocking(move || e.h.binary_bytes(page)).await?))
}

#[derive(Clone, Serialize)]
pub struct Progress {
    done: usize,
    total: usize,
    stage: String,
}

/// 识别：进度逐步发到 `on_progress`；回应见 `dolce-omr::Handle::recognize`。
#[tauri::command]
pub async fn omr_recognize(app: tauri::AppHandle, state: tauri::State<'_, OmrState>, id: u32, opts: Opts, on_progress: Channel<Progress>) -> Result<Value, String> {
    let e = entry(&state, id)?;
    e.cancel.store(false, Ordering::Relaxed);
    blocking(move || {
        let send = |s: Step| {
            let _ = on_progress.send(Progress { done: s.done, total: s.total, stage: s.stage.to_string() });
        };
        // 分轮预取：各轮缺的 OCR 一批分给会话池的各个会话
        e.h.recognize_rounds(ocr(&app)?, &opts, &Hook { on: Some(&send), cancel: Some(&e.cancel) }, env_usize("DOLCE_OCR_SESS", 3))
    })
    .await
}

#[tauri::command]
pub fn omr_cancel(state: tauri::State<'_, OmrState>, id: u32) -> Result<(), String> {
    entry(&state, id)?.cancel.store(true, Ordering::Relaxed);
    Ok(())
}

/// 会话操作（五线谱；各操作见 `dolce-omr::Handle::session`）。
#[tauri::command]
pub async fn omr_session(app: tauri::AppHandle, state: tauri::State<'_, OmrState>, id: u32, op: Value) -> Result<Value, String> {
    let e = entry(&state, id)?;
    blocking(move || e.h.session(op, || ocr(&app))).await
}

/// 登录 shell 的 PATH 交给 ACP 客户端（见 `dolce-omr::llm::acp` 模块头「平台坑」：从访达起的进程找不到 `npx`、`node`）。
/// 交互式登录 shell 才读全 `.zshrc` 里 nvm 一类的设定；它可能先打出别的东西，PATH 前加记号取记号后面的。
fn login_path() {
    #[cfg(unix)]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            const MARK: &str = "__DOLCE_PATH__";
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            let out = std::process::Command::new(shell).args(["-ilc", &format!("printf '{MARK}%s' \"$PATH\"")]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
            if let Some(p) = out.ok().and_then(|o| String::from_utf8(o.stdout).ok()).and_then(|s| s.rsplit_once(MARK).map(|x| x.1.trim().to_string())).filter(|p| !p.is_empty()) {
                dolce_omr::llm::acp::set_search_path(p.into());
            }
        });
    }
}

/// `omr_llm_suggest` 的请求：`agent` 是 `claude` / `gemini` 或一条 ACP agent 命令，`model` / `effort` 空即 agent 缺省；
/// 简谱另给 `score`（编辑器手里识别时的那份结果）与拼页二值图的尺寸 `size`。
#[derive(serde::Deserialize)]
pub struct LlmReq {
    agent: String,
    model: Option<String>,
    effort: Option<String>,
    score: Option<dolce_omr_core::sheet::jianpu::RecognizedScore>,
    size: Option<(usize, usize)>,
}

/// 按请求里的 agent 开一个问答器：回答缓存在应用数据目录 `llm/` 下（同一份谱再问不重问）。
fn reviewer(app: &tauri::AppHandle, agent: &str, model: Option<&str>, effort: Option<&str>) -> Result<dolce_omr::llm::Reviewer, String> {
    use dolce_omr::llm::{acp::AgentSpec, cache::AnswerCache, Kinds, Reviewer};
    login_path();
    let spec = AgentSpec::parse(agent, model, effort)?;
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("llm");
    let cache = AnswerCache::open(dir.join(format!("{}.json", spec.id().replace(['/', ' '], "-"))));
    Ok(Reviewer::new(spec, 2, cache, Kinds::parse(None)))
}

/// LLM 复核建议。
/// 回应见 `dolce-omr::Handle::llm_suggest`（五线谱）/ `llm_suggest_jianpu`（简谱）。
#[tauri::command]
pub async fn omr_llm_suggest(app: tauri::AppHandle, state: tauri::State<'_, OmrState>, id: u32, req: LlmReq) -> Result<Value, String> {
    let e = entry(&state, id)?;
    blocking(move || {
        let rv = reviewer(&app, &req.agent, req.model.as_deref(), req.effort.as_deref())?;
        let r = match (req.score, req.size) {
            (Some(score), Some(size)) => e.h.llm_suggest_jianpu(&rv, score, size),
            _ => e.h.llm_suggest(&rv, ocr(&app).ok()),
        };
        let _ = rv.save();
        r
    })
    .await
}

/// `omr_hand` 的请求：agent 三项同 [`LlmReq`]；`score` 是编辑器手里本机识别的结果，没有就不借坐标、不互证。
#[derive(serde::Deserialize)]
pub struct HandReq {
    agent: String,
    model: Option<String>,
    effort: Option<String>,
    score: Option<dolce_omr_core::sheet::jianpu::RecognizedScore>,
    /// 界面语言：存疑说明用它写
    lang: String,
}

/// 手写简谱转写（整页图交 agent）：进度发到 `on_progress`，[`omr_cancel`] 可取消；回应见 `dolce-omr::Handle::hand`。
#[tauri::command]
pub async fn omr_hand(app: tauri::AppHandle, state: tauri::State<'_, OmrState>, id: u32, req: HandReq, on_progress: Channel<Progress>) -> Result<Value, String> {
    let e = entry(&state, id)?;
    e.cancel.store(false, Ordering::Relaxed);
    blocking(move || {
        let rv = reviewer(&app, &req.agent, req.model.as_deref(), req.effort.as_deref())?;
        let send = |s: Step| {
            let _ = on_progress.send(Progress { done: s.done, total: s.total, stage: s.stage.to_string() });
        };
        let r = e.h.hand(&rv, req.score.as_ref(), &req.lang, Hook { on: Some(&send), cancel: Some(&e.cancel) });
        // 回问途中取消、出错也存：已答的那几问下回不再问
        let _ = rv.save();
        r
    })
    .await
}
