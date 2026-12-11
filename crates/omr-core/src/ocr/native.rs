//! 原生推理（onnxruntime，经 `ort`）：每个模型一个会话池（缺省 3 会话 × 3 线程，`DOLCE_OCR_SESS` / `DOLCE_OCR_THREADS` 可调）。
//! onnxruntime 在 x86_64 的 Windows / Linux 上运行时加载随包的官方动态库（[`builder`]），其余平台静态链入。
//! 会话池的配法：单会话多线程最差，几个会话各少几个线程好；三会话并发时会话内 1~3 线程吞吐差不多。
//! 回归要确定性时用 1 线程（多线程浮点累加次序不定，末位差会让两可的判断翻转）。
use crate::ocr::{Infer, Model};
use ort::session::Session;
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();

fn env() -> Result<&'static ort::environment::Environment, String> {
    ENV.get_or_init(|| builder()?.build().map_err(|e| e.to_string())).as_ref().map_err(|e| e.clone())
}

/// 静态链入的目标（macOS、arm64）。
#[cfg(not(all(target_arch = "x86_64", any(windows, target_os = "linux"))))]
fn builder() -> Result<ort::environment::EnvironmentBuilder, String> {
    Ok(ort::init())
}

/// x86_64 的 Windows / Linux 运行时加载官方 onnxruntime 动态库（缘由见 Cargo.toml）。按绝对路径加载、不按文件名搜：
/// Windows 11 的 System32 自带一份旧版 onnxruntime.dll，按名字搜会在随包那份缺失时载到它、接口版本对不上。
#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
fn builder() -> Result<ort::environment::EnvironmentBuilder, String> {
    let path = ort_dylib().ok_or_else(|| format!("找不到 {ORT_LIB}（应与程序放在同一目录，或用环境变量 ORT_DYLIB_PATH 指定）"))?;
    ort::init_from(&path).map_err(|e| format!("加载 {} 失败：{e}", path.display()))
}

#[cfg(all(target_arch = "x86_64", windows))]
const ORT_LIB: &str = "onnxruntime.dll";
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
const ORT_LIB: &str = "libonnxruntime.so";

/// 顺序：环境变量 `ORT_DYLIB_PATH` → 可执行文件同目录（命令行分发包；桌面版 Windows 资源装在 exe 旁）→
/// 构建时取来的那份（`DOLCE_ORT_DIR`，开发、回归）。Linux 的 `dlopen` 不搜程序目录，所以程序旁那份也要拼成绝对路径。
/// 官方 Linux 库只要 glibc 2.28；NuGet 包里没有 osx-x64 的库，Intel Mac 仍静态链。
#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
fn ort_dylib() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ORT_DYLIB_PATH") {
        return Some(PathBuf::from(p));
    }
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(ORT_LIB)));
    let baked = option_env!("DOLCE_ORT_DIR").map(|d| Path::new(d).join(ORT_LIB));
    [beside, baked].into_iter().flatten().find(|p| p.exists())
}

/// 模型文件名（web 仓库 `public/redist/ocr/`、桌面版资源目录 `ocr/` 同名）。
pub const REC_FILE: &str = "ch_PP-OCRv6_small_rec_infer.onnx";
pub const DET_FILE: &str = "ch_PP-OCRv4_det_infer.onnx";

pub struct NativeInfer {
    rec: Pool,
    det: Pool,
}

struct Pool {
    path: PathBuf,
    threads: usize,
    slots: Vec<Mutex<Option<Session>>>,
}

impl Pool {
    fn new(path: &Path, sessions: usize, threads: usize) -> Self {
        Pool { path: path.to_path_buf(), threads, slots: (0..sessions.max(1)).map(|_| Mutex::new(None)).collect() }
    }

    fn run(&self, input: Vec<f32>, dims: &[usize]) -> Result<(Vec<f32>, Vec<usize>), String> {
        // 取空闲的会话；都忙就等第一个。中毒的锁照用（槽里只是一个推理会话，上次推理 panic 不影响它）
        use std::sync::{PoisonError, TryLockError};
        let mut guard = self
            .slots
            .iter()
            .find_map(|m| match m.try_lock() {
                Ok(g) => Some(g),
                Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
                Err(TryLockError::WouldBlock) => None,
            })
            .unwrap_or_else(|| self.slots[0].lock().unwrap_or_else(PoisonError::into_inner));
        if guard.is_none() {
            let s = Session::builder(env()?)
                .map_err(|e| e.to_string())?
                .with_intra_threads(self.threads)
                .map_err(|e| e.to_string())?
                .commit_from_file(&self.path)
                .map_err(|e| format!("加载 {} 失败：{e}", self.path.display()))?;
            *guard = Some(s);
        }
        let sess = guard.as_mut().unwrap();
        let iname = sess.inputs()[0].name().to_string();
        let tensor = Tensor::from_array((dims.iter().map(|&d| d as i64).collect::<Vec<_>>(), input)).map_err(|e| e.to_string())?;
        let outputs = sess.run(ort::inputs![iname.as_str() => tensor]).map_err(|e| e.to_string())?;
        let (shape, data) = outputs[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
        Ok((data.to_vec(), shape.iter().map(|&d| d as usize).collect()))
    }
}

impl NativeInfer {
    /// `dir` 里要有 `ch_PP-OCRv6_small_rec_infer.onnx` 与 `ch_PP-OCRv4_det_infer.onnx`（web 仓库 `public/redist/ocr/`）。
    pub fn new(dir: &Path, sessions: usize, threads: usize) -> Self {
        Self::with_paths(&dir.join(REC_FILE), &dir.join(DET_FILE), sessions, threads)
    }

    /// 模型文件各自给路径（桌面版从资源目录取）。
    pub fn with_paths(rec: &Path, det: &Path, sessions: usize, threads: usize) -> Self {
        NativeInfer { rec: Pool::new(rec, sessions, threads), det: Pool::new(det, sessions, threads) }
    }
}

impl Infer for NativeInfer {
    fn run(&self, model: Model, input: Vec<f32>, dims: &[usize]) -> Result<(Vec<f32>, Vec<usize>), String> {
        match model {
            Model::Rec => self.rec.run(input, dims),
            Model::Det => self.det.run(input, dims),
        }
    }
}
