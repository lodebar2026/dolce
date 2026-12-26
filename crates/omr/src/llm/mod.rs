//! **LLM 复核**（特性 `llm`）：识别里难靠几何判据再提的地方，裁出源图局部、配上当前读法，交视觉 LLM 回有边界的答案，
//! 答案折成会话操作（[`dolce_omr_staff::session::Op`]），再由识别验收。LLM 只提案、不改写整首谱；答不上、解析不了、过不了验收的一律保留原判。
//!
//! | 模块 | 内容 |
//! |---|---|
//! | [`acp`] | ACP 客户端：起 agent 子进程（Claude、Gemini 或任意 ACP agent）提问 |
//! | [`crop`] | 裁图、按线距缩放、画编号框 |
//! | [`cache`] | 回答缓存（按 agent/模型 + 提问内容寻址） |
//! | [`s1`] | S1 行首上下文：谱号、调号、拍号 |
//! | [`s2`] | S2 声部指派：少行系统各行配哪个声部 |
//! | [`s3`] | S3 不满拍小节重读：改时值、删、改音高、补音（回原图找头），满拍验收 |
//! | [`s4`] | S4 候选打平：满拍裁决改过的元素原读 / 改后二选一，可疑的头是不是头 |
//! | [`s5`] | S5 歌词换字：OCR 前 K 名拿不准的字，回答须在前 K 名里 |
//! | [`hand`] | 手写简谱：整页图交 LLM 转写成 123，程序查语法、拍数、歌词对位，有问题带图回问（不走上面的复核） |
//! | [`handalign`] | 手写转写稿与本机识别对齐：借坐标、报读法不同的音 |
//!
//! 每问开一个新会话（不让前一问的上下文串进来）；[`Pool`] 里常驻几个 agent 子进程，几问可并行。
pub mod acp;
pub mod cache;
pub mod crop;
pub mod hand;
pub mod handalign;
pub mod s1;
pub mod s2;
pub mod s3;
pub mod s4;
pub mod s5;

use acp::{Agent, AgentSpec, Block};
use cache::AnswerCache;
use crop::GrayRef;
use dolce_omr_staff::session::Session;
use serde_json::{json, Value};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// 一问最长等多久。
pub const ASK_TIMEOUT: Duration = Duration::from_secs(240);

/// 常驻的几个 agent 子进程：借一个、问完还回来；借不到且没到上限就新起一个。
pub struct Pool {
    spec: AgentSpec,
    max: usize,
    state: Mutex<(Vec<Agent>, usize)>,
    cv: Condvar,
}

impl Pool {
    pub fn new(spec: AgentSpec, max: usize) -> Pool {
        Pool { spec, max: max.max(1), state: Mutex::new((Vec::new(), 0)), cv: Condvar::new() }
    }

    /// 借一个 agent、开新会话问一问；出错的 agent 丢掉（下次重起）。
    pub fn ask(&self, blocks: &[Block], timeout: Duration, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
        let mut agent = {
            let mut s = self.state.lock().unwrap();
            loop {
                if let Some(a) = s.0.pop() {
                    break Some(a);
                }
                if s.1 < self.max {
                    s.1 += 1;
                    break None;
                }
                s = self.cv.wait(s).unwrap();
            }
        };
        if agent.is_none() {
            match Agent::spawn(&self.spec, cancelled) {
                Ok(a) if a.image => agent = Some(a),
                Ok(_) => return Err(self.release(None, format!("{} 不收图", self.spec.id()))),
                Err(e) => return Err(self.release(None, e)),
            }
        }
        let mut a = agent.unwrap();
        let r = a.new_session(cancelled).and_then(|sid| a.prompt_until(&sid, blocks, timeout, cancelled));
        match r {
            Ok(reply) => {
                self.state.lock().unwrap().0.push(a);
                self.cv.notify_one();
                Ok(reply.text)
            }
            Err(e) => Err(self.release(Some(a), e)),
        }
    }

    /// 丢掉一个坏了的（或没起来的）agent，空出名额。
    fn release(&self, a: Option<Agent>, e: String) -> String {
        drop(a);
        self.state.lock().unwrap().1 -= 1;
        self.cv.notify_one();
        e
    }
}

/// 缺省问的几类：采纳率（收下的问 / 问了的问）要过五成才缺省开。S1（读到的不推翻后几乎都收不下）、
/// S4（各选项过得了验收的才问，模型仍多答现状）在独唱谱档都不到两成，要用时 `--llm-kinds=` 明点。
pub const DEFAULT_KINDS: &str = "s2,s3,s5";

/// 复核哪几类问题。
#[derive(Clone, Debug, PartialEq)]
pub struct Kinds {
    pub s1: bool,
    pub s2: bool,
    pub s3: bool,
    pub s4: bool,
    pub s5: bool,
}

impl Kinds {
    /// `s1,s3`；`all` = 全部；空 = 缺省那几类（[`DEFAULT_KINDS`]）。
    pub fn parse(s: Option<&str>) -> Kinds {
        let s = s.filter(|s| !s.trim().is_empty()).unwrap_or(DEFAULT_KINDS);
        let on = |k: &str| s.split(',').any(|x| x.trim().eq_ignore_ascii_case(k) || x.trim().eq_ignore_ascii_case("all"));
        Kinds { s1: on("s1"), s2: on("s2"), s3: on("s3"), s4: on("s4"), s5: on("s5") }
    }
}

/// 复核器：agent 池 + 回答缓存 + 逐问日志。
pub struct Reviewer {
    pub spec: AgentSpec,
    pub kinds: Kinds,
    pool: Pool,
    cache: AnswerCache,
    log: Mutex<Vec<Value>>,
}

/// 一问的回答与出处。
pub struct Answer {
    pub text: String,
    pub cached: bool,
    pub secs: f64,
}

impl Reviewer {
    pub fn new(spec: AgentSpec, jobs: usize, cache: AnswerCache, kinds: Kinds) -> Reviewer {
        Reviewer { pool: Pool::new(spec.clone(), jobs), spec, kinds, cache, log: Mutex::new(Vec::new()) }
    }

    /// 问一问：先查缓存，没有再问 agent（问到的写回缓存）。
    /// 各类复核都要回 JSON 数组；没有的（额度用完、服务出错的提示）不进缓存，下次重问。
    pub fn ask(&self, blocks: &[Block]) -> Result<Answer, String> {
        self.ask_with(blocks, ASK_TIMEOUT, &|t| json_array(t).is_ok(), &|| false)
    }

    /// 同 [`Self::ask`]，等多久、怎样的回答算数（才进缓存）、怎么算取消由调用方定。
    pub fn ask_with(&self, blocks: &[Block], timeout: Duration, valid: &dyn Fn(&str) -> bool, cancelled: &dyn Fn() -> bool) -> Result<Answer, String> {
        let key = cache::key_of(&self.spec.id(), blocks);
        // 排查：DOLCE_LLM_DUMP=目录 时每问的图与提示词落盘（<键前 12 位>-<k>.png / .txt）
        if let Some(dir) = std::env::var_os("DOLCE_LLM_DUMP") {
            let dir = std::path::PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&dir);
            for (k, b) in blocks.iter().enumerate() {
                let _ = match b {
                    Block::Text(t) => std::fs::write(dir.join(format!("{}-{k}.txt", &key[..12])), t),
                    Block::Png(p) => std::fs::write(dir.join(format!("{}-{k}.png", &key[..12])), p),
                };
            }
        }
        if let Some(text) = self.cache.get(&key) {
            return Ok(Answer { text, cached: true, secs: 0.0 });
        }
        // 数问题：DOLCE_LLM_DRY 时缓存没有的不问 agent（报「未问」，回归照常判分），先看一档要问多少
        if std::env::var_os("DOLCE_LLM_DRY").is_some() {
            return Err("未问（DOLCE_LLM_DRY）".into());
        }
        let t0 = Instant::now();
        let text = self.pool.ask(blocks, timeout, cancelled)?;
        if valid(&text) {
            self.cache.put(key, text.clone());
        }
        Ok(Answer { text, cached: false, secs: t0.elapsed().as_secs_f64() })
    }

    /// 复核一首五线谱：逐类出题、问、把答案折成会话操作做掉。`grays` 与会话的结果页一一对应（取不到源图的页为 None，那页不问）。
    /// `heads`：补音时回原图找头（各页源图）。回这首做了几条操作。次序：S2 声部指派最先（换了声部，行首沿用的谱号、调号跟着换），
    /// S1 其次——谱号、拍号改了，小节满不满拍跟着变；S3 补满了拍的小节可能又成了满拍裁决改过的，S4 随后；S5 换字与音符无关，放最后。`ocr`：S5 重排歌词字的前 K 名用（没有就不问 S5）。
    pub fn review_staff(&self, song: &str, session: &mut Session, grays: &[Option<GrayRef>], heads: &s3::Heads, ocr: Option<&dolce_omr_core::ocr::cache::CachedOcr>) -> usize {
        let mut applied = 0;
        if self.kinds.s2 {
            applied += s2::review(self, song, session, grays);
        }
        if self.kinds.s1 {
            applied += s1::review(self, song, session, grays);
        }
        if self.kinds.s3 {
            applied += s3::review(self, song, session, grays, heads);
        }
        if self.kinds.s4 {
            applied += s4::review(self, song, session, grays);
        }
        if self.kinds.s5 {
            applied += s5::review(self, song, session, grays, ocr);
        }
        applied
    }

    /// 复核一首简谱（只有 S5 歌词换字）：换字约束直接落到 `score` 上。`gray`：识别用的拼页灰度图（坐标同结果）。
    pub fn review_jianpu(&self, song: &str, score: &mut dolce_omr_core::sheet::jianpu::RecognizedScore, gray: GrayRef) -> usize {
        if self.kinds.s5 { s5::review_jianpu(self, song, score, gray) } else { 0 }
    }

    pub fn record(&self, entry: Value) {
        self.log.lock().unwrap().push(entry);
    }

    /// 逐问日志（问完一批后取走）。
    pub fn take_log(&self) -> Vec<Value> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }

    pub fn save(&self) -> Result<(), String> {
        self.cache.save()
    }

    /// 日志的合计：各类问了几问、命中缓存、出错、采纳几问、做了几条操作、问 agent 花的秒数。
    pub fn summary(log: &[Value]) -> Value {
        let mut by: std::collections::BTreeMap<String, [f64; 6]> = Default::default();
        for e in log {
            let k = e["kind"].as_str().unwrap_or("?").to_string();
            let s = by.entry(k).or_default();
            s[0] += 1.0;
            s[1] += e["cached"].as_bool().unwrap_or(false) as u8 as f64;
            s[2] += e.get("error").is_some() as u8 as f64;
            let n = e["ops"].as_array().map_or(0, |a| a.len());
            s[3] += (n > 0) as u8 as f64;
            s[4] += n as f64;
            s[5] += e["secs"].as_f64().unwrap_or(0.0);
        }
        json!(by.into_iter().map(|(k, s)| (k, json!({ "asked": s[0], "cached": s[1], "errors": s[2], "changed": s[3], "ops": s[4], "secs": (s[5] * 10.0).round() / 10.0 }))).collect::<serde_json::Map<_, _>>())
    }
}

/// 日志里一问的位置（编辑器的建议列表按它跳过去）：结果页（1 起）与框（核对坐标，同可疑清单的 `rect`）。
pub(crate) fn at_json(page: usize, rect: dolce_omr_core::image::Rect) -> Value {
    json!({ "page": page, "rect": rect })
}

/// 第 `sys` 个系统所在的结果页（1 起）与各行谱合起来的框（核对坐标）。
pub(crate) fn system_at(session: &Session, sys: usize) -> Option<Value> {
    let s = session.song().systems.get(sys)?;
    let page = session.pages().get(s.page - 1)?;
    let up = page.layout.up;
    let r = s.staves.iter().filter_map(|&i| page.layout.staves.get(i)).map(|st| dolce_omr_core::image::Rect::new(st.left / up, st.top(st.left) / up, (st.right - st.left) / up, (st.bottom(st.left) - st.top(st.left)) / up)).reduce(|a, b| a.union(&b))?;
    Some(at_json(s.page, r))
}

/// 第 `sys` 个系统所在的结果页（1 起）配上 `rect`。
pub(crate) fn rect_at(session: &Session, sys: usize, rect: dolce_omr_core::image::Rect) -> Option<Value> {
    Some(at_json(session.song().systems.get(sys)?.page, rect))
}

/// 从回答里取第一个 JSON 数组（模型常在前后加说明或代码围栏）。
pub fn json_array(text: &str) -> Result<Vec<Value>, String> {
    let (a, b) = (text.find('[').ok_or("回答里没有 JSON 数组")?, text.rfind(']').ok_or("回答里没有 JSON 数组")?);
    if b < a {
        return Err("回答里没有 JSON 数组".into());
    }
    serde_json::from_str(&text[a..=b]).map_err(|e| format!("回答的 JSON 解析不了：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_json_array() {
        let v = json_array("好的：\n```json\n[{\"staff\": 1}]\n```").unwrap();
        assert_eq!(v[0]["staff"], 1);
        assert!(json_array("没有").is_err());
    }

    #[test]
    fn kinds_parse() {
        assert!(!Kinds::parse(None).s1);
        assert!(Kinds::parse(Some("all")).s4);
        assert!(Kinds::parse(Some("S1")).s1);
        assert!(!Kinds::parse(Some("s3")).s1);
        assert!(Kinds::parse(Some("s1,s3")).s3);
        assert!(!Kinds::parse(Some("s1,s3")).s4);
        assert!(Kinds::parse(None).s2);
    }
}
