//! **ACP 客户端**：起一个 ACP agent 子进程（Agent Client Protocol，stdio 上换行分隔的 JSON-RPC 2.0），开会话、发带图的提问、收回答。
//!
//! 只实现识别复核要用的那一小截：`initialize` → `session/new` →（可选 `session/set_model`）→ `session/prompt`，
//! 拼 `session/update` 里的 `agent_message_chunk` 文本，直到 `session/prompt` 的回应带 `stopReason`。
//! 我们不给 agent 任何本地能力（文件读写、终端都声明为没有），它要权限一律回 `cancelled`；agent 反过来发的别的请求回「没有这个方法」。
//!
//! 同步实现、不引异步运行时：读端单开一个线程把每行 JSON 送进通道，主线程按 id 等回应。
//! 一个 [`Agent`] 一个子进程，可开几个会话；要并行就开几个 [`Agent`]。
//!
//! 平台坑：
//! - agent 往 stdout 混打的非 JSON 行（启动横幅等）直接跳过。stderr 缺省丢掉，`DOLCE_ACP_DEBUG=1` 时透传，并把收发的每条消息打到 stderr（截到 400 字，`=full` 不截）。
//! - Claude 那边的适配器会读会话 cwd 里的 `CLAUDE.md` 等项目配置，所以会话 cwd 用一个空的临时目录。
//! - 从访达 / 程序坞起的桌面版只有系统缺省的 PATH（没有 Homebrew、nvm 装的 `npx`、`node`），起不了 agent：
//!   宿主用 [`set_search_path`] 交一份登录 shell 的 PATH，起子进程时换上（程序本身也按它找）。命令行从终端起，不用。
use dolce_omr_core::progress::CANCELLED;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// 等回应时隔多久看一次有没有取消。
const CANCEL_POLL: Duration = Duration::from_millis(200);

/// 选哪个 agent、用什么模型。
#[derive(Clone, Debug, PartialEq)]
pub struct AgentSpec {
    /// 报告与缓存键里用的名字（`claude`、`gemini`，或自定义命令的首词）。
    pub label: String,
    /// 起子进程的命令与参数。
    pub cmd: Vec<String>,
    /// 指定的模型；Gemini 走命令行 `-m`，别的 agent 走 `session/set_model`。
    pub model: Option<String>,
    /// 开会话前要走的认证方式（`authenticate` 的 `methodId`）；None 即用 agent 已有的登录。
    pub auth: Option<String>,
    /// 模型已经写进命令行参数（Gemini CLI 的 `-m`），开会话后不再设。
    pub model_in_cmd: bool,
    /// 推理努力档（agent 在 `configOptions` 里给了 `effort` 才设，如 Claude 的 low / medium / high）。
    pub effort: Option<String>,
}

impl AgentSpec {
    /// `claude` / `gemini` 两个简称，或一条完整命令（按空白切开）。
    ///
    /// `gemini` 优先走 Antigravity 命令行 `agy acp`（PATH 里或 `~/.gemini/bin/agy`，用它自己的登录，模型走 `session/set_model`）；
    /// 没装 agy 才退回 Gemini CLI `gemini --acp`——它的个人 Google 登录已不给第三方客户端用（session/new 报 no longer supported），
    /// 要设 `GEMINI_API_KEY`（设了就自动走 key 认证），模型走 `-m`。
    pub fn parse(llm: &str, model: Option<&str>, effort: Option<&str>) -> Result<AgentSpec, String> {
        let model = model.filter(|m| !m.is_empty()).map(str::to_string);
        let effort = effort.filter(|m| !m.is_empty()).map(str::to_string);
        let mut auth = std::env::var("DOLCE_ACP_AUTH").ok().filter(|s| !s.is_empty());
        let mut model_in_cmd = false;
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (label, cmd): (String, Vec<String>) = match llm {
            "claude" => ("claude".into(), words(&["npx", "-y", "@agentclientprotocol/claude-agent-acp"])),
            "gemini" => match find_agy() {
                Some(agy) => ("gemini".into(), vec![agy, "acp".into()]),
                None => {
                    let mut cmd = words(&["gemini", "--acp"]);
                    if let Some(m) = &model {
                        cmd.extend(["-m".to_string(), m.clone()]);
                        model_in_cmd = true;
                    }
                    if auth.is_none() && std::env::var_os("GEMINI_API_KEY").is_some() {
                        auth = Some("gemini-api-key".into());
                    }
                    ("gemini".into(), cmd)
                }
            },
            _ => {
                let cmd: Vec<String> = llm.split_whitespace().map(String::from).collect();
                let first = cmd.first().ok_or("--llm 没给命令")?;
                let label = std::path::Path::new(first).file_name().map_or(first.clone(), |s| s.to_string_lossy().into_owned());
                (label, cmd)
            }
        };
        Ok(AgentSpec { label, cmd, model, auth, model_in_cmd, effort })
    }

    /// 缓存键与报告里的「agent/模型[-努力档]」。
    pub fn id(&self) -> String {
        let e = self.effort.as_deref().map_or(String::new(), |e| format!("-{e}"));
        format!("{}/{}{e}", self.label, self.model.as_deref().unwrap_or("default"))
    }
}

/// 提问里的一块内容。
#[derive(Clone, Debug)]
pub enum Block {
    Text(String),
    /// PNG 字节。
    Png(Vec<u8>),
}

impl Block {
    fn to_json(&self) -> Value {
        match self {
            Block::Text(t) => json!({ "type": "text", "text": t }),
            Block::Png(b) => json!({ "type": "image", "mimeType": "image/png", "data": base64(b) }),
        }
    }
}

/// 一个跑着的 agent 子进程。
pub struct Agent {
    pub spec: AgentSpec,
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Value>,
    next_id: u64,
    debug: bool,
    /// `initialize` 回来的 `agentInfo`（名字、版本），没有为空。
    pub info: String,
    /// agent 收不收图（`promptCapabilities.image`）。
    pub image: bool,
    /// 会话 cwd（空临时目录，退出时删）。
    cwd: std::path::PathBuf,
}

/// 一次提问的结果。
#[derive(Clone, Debug)]
pub struct Reply {
    pub text: String,
    pub stop: String,
    pub elapsed: Duration,
}

impl Agent {
    /// 起 agent、握手。`cancelled` 一回真就放弃：头一回起可能要现下载适配器，握手也得能叫停（开会话同）。
    pub fn spawn(spec: &AgentSpec, cancelled: &dyn Fn() -> bool) -> Result<Agent, String> {
        let debug = std::env::var_os("DOLCE_ACP_DEBUG").is_some_and(|v| v != "0");
        let cwd = std::env::temp_dir().join(format!("dolce-acp-{}-{}", std::process::id(), unique()));
        std::fs::create_dir_all(&cwd).map_err(|e| format!("建临时目录：{e}"))?;
        let (prog, args) = spec.cmd.split_first().ok_or("agent 命令为空")?;
        let mut command = Command::new(prog);
        if let Some(p) = SEARCH_PATH.get() {
            // Unix 上换了子进程的 PATH，找 `prog` 也按它
            command.env("PATH", p);
        }
        let mut child = command
            .args(args)
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(if debug { Stdio::inherit() } else { Stdio::null() })
            .spawn()
            .map_err(|e| format!("起 agent「{}」：{e}", spec.cmd.join(" ")))?;
        let stdin = child.stdin.take().ok_or("拿不到 agent 的 stdin")?;
        let stdout = child.stdout.take().ok_or("拿不到 agent 的 stdout")?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                    if tx.send(v).is_err() {
                        break;
                    }
                } else if debug {
                    eprintln!("[acp] 非 JSON：{line}");
                }
            }
        });
        let mut a = Agent { spec: spec.clone(), child, stdin, rx, next_id: 0, debug, info: String::new(), image: false, cwd };
        let init = a.call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                "clientInfo": { "name": "dolce", "version": env!("CARGO_PKG_VERSION") },
            }),
            Duration::from_secs(120),
            &mut String::new(),
            cancelled,
        )?;
        a.image = init.pointer("/agentCapabilities/promptCapabilities/image").and_then(Value::as_bool).unwrap_or(false);
        if let Some(i) = init.get("agentInfo") {
            a.info = format!("{} {}", i.get("name").and_then(Value::as_str).unwrap_or(""), i.get("version").and_then(Value::as_str).unwrap_or("")).trim().to_string();
        }
        if let Some(m) = spec.auth.clone() {
            a.call("authenticate", json!({ "methodId": m }), Duration::from_secs(120), &mut String::new(), cancelled).map_err(|e| format!("认证 {m}：{e}"))?;
        }
        Ok(a)
    }

    /// 开一个会话，返回会话 id；指定了模型 / 努力档就设上，agent 不认就报错。
    ///
    /// 两种设法：会话回应里带 `configOptions`（Claude 适配器：`model`、`effort` 两个选项）就用 `session/set_config_option`；
    /// 否则模型走 `session/set_model`（agy）。模型已写进命令行（Gemini CLI `-m`）的不再设。
    pub fn new_session(&mut self, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
        let r = self.call("session/new", json!({ "cwd": self.cwd.to_string_lossy(), "mcpServers": [] }), Duration::from_secs(120), &mut String::new(), cancelled)?;
        let sid = r.get("sessionId").and_then(Value::as_str).ok_or("session/new 没回 sessionId")?.to_string();
        let options: Vec<&str> = r.get("configOptions").and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter_map(|o| o.get("id").and_then(Value::as_str)).collect());
        let has_model_opt = options.contains(&"model");
        let has_effort_opt = options.contains(&"effort");
        let set_opt = |a: &mut Agent, id: &str, v: &str| {
            a.call("session/set_config_option", json!({ "sessionId": sid, "configId": id, "value": v }), Duration::from_secs(60), &mut String::new(), cancelled).map_err(|e| format!("设 {id}={v}：{e}"))
        };
        if let (Some(m), false) = (self.spec.model.clone(), self.spec.model_in_cmd) {
            if has_model_opt {
                set_opt(self, "model", &m)?;
            } else {
                self.call("session/set_model", json!({ "sessionId": sid, "modelId": m }), Duration::from_secs(60), &mut String::new(), cancelled).map_err(|e| format!("设模型 {m}：{e}"))?;
            }
        }
        if let Some(e) = self.spec.effort.clone() {
            if !has_effort_opt {
                return Err(format!("{} 不支持设努力档", self.spec.label));
            }
            set_opt(self, "effort", &e)?;
        }
        Ok(sid)
    }

    /// 发一问，等它答完。超时先发 `session/cancel`，再等一会儿收尾。
    pub fn prompt(&mut self, sid: &str, blocks: &[Block], timeout: Duration) -> Result<Reply, String> {
        self.prompt_until(sid, blocks, timeout, &|| false)
    }

    /// 同 [`Self::prompt`]，`cancelled` 一回真就叫停（整页转写一问要几分钟，用户得能取消）；叫停后回 [`CANCELLED`]。
    pub fn prompt_until(&mut self, sid: &str, blocks: &[Block], timeout: Duration, cancelled: &dyn Fn() -> bool) -> Result<Reply, String> {
        let t0 = Instant::now();
        let mut text = String::new();
        let prompt: Vec<Value> = blocks.iter().map(Block::to_json).collect();
        let r = self.call("session/prompt", json!({ "sessionId": sid, "prompt": prompt }), timeout, &mut text, cancelled);
        match r {
            Ok(v) => Ok(Reply { text, stop: v.get("stopReason").and_then(Value::as_str).unwrap_or("").to_string(), elapsed: t0.elapsed() }),
            Err(e) => Err(e),
        }
    }

    /// 发一个请求、等同 id 的回应；其间 agent 发来的通知与请求就地处理（回答文本拼进 `text`）。
    fn call(&mut self, method: &str, params: Value, timeout: Duration, text: &mut String, stop: &dyn Fn() -> bool) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let sid = params.get("sessionId").cloned();
        let deadline = Instant::now() + timeout;
        let mut cancelled = false;
        // 叫停后最多再等到这时
        let mut give_up = deadline;
        loop {
            let left = if cancelled { give_up } else { deadline }.saturating_duration_since(Instant::now());
            let msg = match self.rx.recv_timeout(left.min(CANCEL_POLL)) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) if left > CANCEL_POLL && (cancelled || !stop()) => continue,
                Err(RecvTimeoutError::Timeout) if !cancelled && method == "session/prompt" => {
                    // 超时或用户取消：叫停这一问，再给它一点时间回 stopReason
                    give_up = Instant::now() + Duration::from_secs(10);
                    self.send(&json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": sid } }))?;
                    cancelled = true;
                    continue;
                }
                Err(RecvTimeoutError::Timeout) if stop() => return Err(CANCELLED.into()),
                Err(RecvTimeoutError::Timeout) => return Err(format!("{method} 超时（{}s）", timeout.as_secs())),
                Err(RecvTimeoutError::Disconnected) => return Err(format!("{method}：agent 退出了")),
            };
            if self.debug {
                eprintln!("[acp] ← {}", truncate(&msg.to_string(), debug_len()));
            }
            if let Some(m) = msg.get("method").and_then(Value::as_str) {
                self.on_incoming(m, &msg, text)?;
                continue;
            }
            if msg.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(e) = msg.get("error") {
                return Err(format!("{method}：{}", e.get("message").and_then(Value::as_str).unwrap_or(&e.to_string())));
            }
            if cancelled && stop() {
                return Err(CANCELLED.into());
            }
            if cancelled {
                return Err(format!("{method} 超时（{}s），已叫停", timeout.as_secs()));
            }
            return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    fn on_incoming(&mut self, method: &str, msg: &Value, text: &mut String) -> Result<(), String> {
        let id = msg.get("id").cloned();
        match method {
            "session/update" => {
                let u = msg.pointer("/params/update");
                if u.and_then(|u| u.get("sessionUpdate")).and_then(Value::as_str) == Some("agent_message_chunk") {
                    if let Some(t) = u.and_then(|u| u.pointer("/content/text")).and_then(Value::as_str) {
                        text.push_str(t);
                    }
                }
                Ok(())
            }
            "session/request_permission" => match id {
                Some(id) => self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": { "outcome": "cancelled" } } })),
                None => Ok(()),
            },
            _ => match id {
                Some(id) => self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("dolce 不支持 {method}") } })),
                None => Ok(()),
            },
        }
    }

    fn send(&mut self, v: &Value) -> Result<(), String> {
        if self.debug {
            eprintln!("[acp] → {}", truncate(&v.to_string(), debug_len()));
        }
        let mut line = v.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).and_then(|_| self.stdin.flush()).map_err(|e| format!("写给 agent：{e}"))
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.cwd);
    }
}

static SEARCH_PATH: std::sync::OnceLock<std::ffi::OsString> = std::sync::OnceLock::new();

/// 起 agent 时用的 PATH（只能设一次；见模块头「平台坑」）。
pub fn set_search_path(path: std::ffi::OsString) {
    let _ = SEARCH_PATH.set(path);
}

fn search_path() -> Option<std::ffi::OsString> {
    SEARCH_PATH.get().cloned().or_else(|| std::env::var_os("PATH"))
}

/// 找 Antigravity 命令行：PATH 里的 `agy`，再看它的缺省安装处 `~/.gemini/bin/agy`。
fn find_agy() -> Option<String> {
    let in_path = search_path().and_then(|p| std::env::split_paths(&p).map(|d| d.join("agy")).find(|f| f.is_file()));
    let home = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".gemini/bin/agy")).filter(|f| f.is_file());
    in_path.or(home).map(|f| f.to_string_lossy().into_owned())
}

fn unique() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

/// 调试输出每条截到多长（`DOLCE_ACP_DEBUG=full` 不截）。
fn debug_len() -> usize {
    if std::env::var("DOLCE_ACP_DEBUG").is_ok_and(|v| v == "full") { usize::MAX } else { 400 }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

/// 标准 base64（带补位）。只编码，图才几十 KB，不为它引依赖。
pub fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648() {
        for (i, o) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(i.as_bytes()), o);
        }
    }

    #[test]
    fn spec_parse() {
        let g = AgentSpec::parse("gemini", Some("gemini-4-hydrogen-high"), None).unwrap();
        assert_eq!(g.id(), "gemini/gemini-4-hydrogen-high");
        // 装了 agy 走 agy acp + set_model，否则 gemini --acp -m
        assert!(g.cmd.last().unwrap() == "acp" && !g.model_in_cmd || g.cmd.ends_with(&["-m".to_string(), "gemini-4-hydrogen-high".to_string()]) && g.model_in_cmd);
        let c = AgentSpec::parse("claude", None, None).unwrap();
        assert_eq!(c.label, "claude");
        assert_eq!(c.id(), "claude/default");
        assert_eq!(AgentSpec::parse("claude", Some("sonnet"), Some("low")).unwrap().id(), "claude/sonnet-low");
        let x = AgentSpec::parse("/usr/local/bin/my-agent --acp", None, None).unwrap();
        assert_eq!((x.label.as_str(), x.cmd.len()), ("my-agent", 2));
    }

    /// 假 agent：一段 shell 脚本按行回放固定的 JSON-RPC，测握手、分块回答、权限请求。
    #[cfg(unix)]
    #[test]
    fn fake_agent_round_trip() {
        let script = r#"
read l; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"promptCapabilities":{"image":true}},"agentInfo":{"name":"fake","version":"0"}}}'
read l; echo 'banner line'; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
read l
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"[{\"id\":"}}}}'
echo '{"jsonrpc":"2.0","id":99,"method":"session/request_permission","params":{"sessionId":"s1"}}'
read p; case "$p" in *cancelled*) ;; *) exit 1;; esac
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"1}]"}}}}'
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
read l
"#;
        let spec = AgentSpec { label: "fake".into(), cmd: vec!["sh".into(), "-c".into(), script.into()], model: None, auth: None, model_in_cmd: false, effort: None };
        let mut a = Agent::spawn(&spec, &|| false).unwrap();
        assert!(a.image);
        assert_eq!(a.info, "fake 0");
        let sid = a.new_session(&|| false).unwrap();
        assert_eq!(sid, "s1");
        let r = a.prompt(&sid, &[Block::Text("hi".into()), Block::Png(vec![1, 2, 3])], Duration::from_secs(10)).unwrap();
        assert_eq!(r.text, "[{\"id\":1}]");
        assert_eq!(r.stop, "end_turn");
    }

    /// 握手一直没回应时叫停：很快回来，不等到握手超时。
    #[cfg(unix)]
    #[test]
    fn cancel_during_handshake() {
        let spec = AgentSpec { label: "hang".into(), cmd: vec!["sleep".into(), "30".into()], model: None, auth: None, model_in_cmd: false, effort: None };
        let t0 = Instant::now();
        let stop = || t0.elapsed() > Duration::from_millis(100);
        assert!(Agent::spawn(&spec, &stop).is_err());
        assert!(t0.elapsed() < Duration::from_secs(10));
    }
}
