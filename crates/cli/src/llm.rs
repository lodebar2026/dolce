//! LLM 复核的命令行入口。`acp-probe`：起 agent、握手、开会话、问一句（带图就看图答），报能力与耗时——接新 agent / 新模型前先跑它。
use dolce_omr::llm::acp::{Agent, AgentSpec, Block};
use std::time::{Duration, Instant};

pub const USAGE: &str = "  dolce acp-probe --llm=<claude|gemini|命令> [--llm-model=模型] [--llm-effort=努力档] [图片]
      claude 的模型 default/opus/sonnet/haiku、努力档 low/medium/high/xhigh/max；
      gemini 优先走 agy acp（Antigravity 命令行），没装才用 gemini --acp（要 GEMINI_API_KEY）
      起 ACP agent、握手、开会话问一句（给了图片就让它看图描述），报 agent 信息、收不收图与耗时
";

/// 从参数里取 `--llm=` / `--llm-model=` / `--llm-effort=`。
pub fn spec_from(args: &[String]) -> Result<Option<AgentSpec>, String> {
    let get = |k: &str| args.iter().find_map(|a| a.strip_prefix(k)).map(str::to_string);
    match get("--llm=") {
        Some(l) => AgentSpec::parse(&l, get("--llm-model=").as_deref(), get("--llm-effort=").as_deref()).map(Some),
        None => Ok(None),
    }
}

pub fn probe(args: &[String]) -> Result<(), String> {
    let spec = spec_from(args)?.ok_or("要 --llm=<claude|gemini|命令>")?;
    let img = args.iter().find(|a| !a.starts_with("--"));
    let t0 = Instant::now();
    let mut a = Agent::spawn(&spec, &|| false)?;
    eprintln!("agent：{}（{}）  收图：{}  握手 {:.1}s", spec.id(), if a.info.is_empty() { "?" } else { &a.info }, a.image, t0.elapsed().as_secs_f64());
    let sid = a.new_session(&|| false)?;
    eprintln!("会话 {sid}  {:.1}s", t0.elapsed().as_secs_f64());
    let mut blocks = Vec::new();
    match img {
        Some(p) => {
            if !a.image {
                return Err("这个 agent 不收图".into());
            }
            let im = image::open(p).map_err(|e| format!("读 {p}：{e}"))?;
            let mut png = Vec::new();
            im.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
            blocks.push(Block::Text("用一句中文描述这张图里是什么（不要调用任何工具）。".into()));
            blocks.push(Block::Png(png));
        }
        None => blocks.push(Block::Text("只回一句中文：你是哪个模型？（不要调用任何工具）".into())),
    }
    let r = a.prompt(&sid, &blocks, Duration::from_secs(180))?;
    eprintln!("回答（{}，{:.1}s）：", r.stop, r.elapsed.as_secs_f64());
    println!("{}", r.text.trim());
    Ok(())
}
