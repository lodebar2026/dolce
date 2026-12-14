//! **回答缓存**：按「agent/模型 + 提问内容（文字与图片字节）」的 SHA-256 寻址，同 OCR 缓存的思路——
//! 回归可复现，第二次跑不起 agent、不花钱；换模型自然换键。文件是一个 JSON 对象（键 → 回答原文），落盘时整份重写。
use super::acp::Block;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct AnswerCache {
    path: Option<PathBuf>,
    map: Mutex<(BTreeMap<String, String>, bool)>,
}

impl AnswerCache {
    pub fn memory() -> AnswerCache {
        AnswerCache { path: None, map: Mutex::new((BTreeMap::new(), false)) }
    }

    /// 打开（文件不在就从空的起）。
    pub fn open(path: PathBuf) -> AnswerCache {
        let map = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        AnswerCache { path: Some(path), map: Mutex::new((map, false)) }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.map.lock().unwrap().0.get(key).cloned()
    }

    pub fn put(&self, key: String, answer: String) {
        let mut m = self.map.lock().unwrap();
        m.0.insert(key, answer);
        m.1 = true;
    }

    pub fn len(&self) -> usize {
        self.map.lock().unwrap().0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 有新回答才写。
    pub fn save(&self) -> Result<(), String> {
        let Some(p) = &self.path else { return Ok(()) };
        let mut m = self.map.lock().unwrap();
        if !m.1 {
            return Ok(());
        }
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("建 {}：{e}", d.display()))?;
        }
        std::fs::write(p, serde_json::to_string_pretty(&m.0).map_err(|e| e.to_string())?).map_err(|e| format!("写 {}：{e}", p.display()))?;
        m.1 = false;
        Ok(())
    }
}

/// 一问的缓存键。
pub fn key_of(agent: &str, blocks: &[Block]) -> String {
    let mut h = Sha256::new();
    h.update(agent.as_bytes());
    for b in blocks {
        match b {
            Block::Text(t) => {
                h.update(b"\0T");
                h.update(t.as_bytes());
            }
            Block::Png(p) => {
                h.update(b"\0P");
                h.update(p);
            }
        }
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_depends_on_agent_and_content() {
        let a = [Block::Text("x".into()), Block::Png(vec![1, 2])];
        let k = key_of("claude/default", &a);
        assert_eq!(k.len(), 64);
        assert_ne!(k, key_of("gemini/default", &a));
        assert_ne!(k, key_of("claude/default", &[Block::Text("x".into()), Block::Png(vec![1, 3])]));
        assert_eq!(k, key_of("claude/default", &a));
    }
}
