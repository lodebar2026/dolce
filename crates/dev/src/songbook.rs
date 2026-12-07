//! `dolce-dev songbook`：混排歌本整本排版（`dolce-layout::book::songbook::layout_mixed_songbook`，系统量字）。

use crate::layout::{flag, font_files, positional};
use dolce_layout::book::songbook::{layout_mixed_songbook, ManifestSong, SongSource, SongbookInput};
use dolce_engrave::Env;
use dolce_engrave::scene::smufl::MetaData;
use dolce_engrave::text::MeasureCtx;
use serde_json::Value;

/// 输入 JSON（`{songs: [{xml, entry}], rules, songStart, families}`）→ `SongbookInput`
fn songbook_input(case: &Value) -> Result<SongbookInput, String> {
    let songs = case["songs"]
        .as_array()
        .ok_or("缺 songs")?
        .iter()
        .map(|s| -> Result<SongSource, String> {
            Ok(SongSource {
                xml: s["xml"].as_str().ok_or("曲子缺 xml")?.to_string(),
                entry: serde_json::from_value::<ManifestSong>(s["entry"].clone()).map_err(|e| format!("清单项读不进：{e}"))?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let rules = dolce_engrave::style::cascade::layer_from_json(&case["rules"]).map_err(|e| format!("规则读不进：{e}"))?;
    let families = case["families"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
    Ok(SongbookInput { songs, rules, song_start: case["songStart"].as_str().map(str::to_string), families })
}

/// `dolce-dev songbook <input.json> --out=<result.json> [--fonts=<族名→文件.json>] [--redist=<目录>]`：混排歌本整本排版（出混排歌本的脚本用）。
/// 输入 `{songs: [{xml, entry}], rules, songStart, families}`（`rules` 是 `.ss` 解析出的规则）；
/// 出 `SongbookResult` JSON（目录页、谱面页、各曲起始页、用到的族…）。量字是系统文字引擎（Chromium 口径），`--fonts` 给的字体文件先注册。
pub fn songbook(args: &[String]) -> i32 {
    let pos = positional(args);
    let (Some(path), Some(out)) = (pos.first(), flag(args, "out")) else {
        eprintln!("用法：dolce-dev songbook <input.json> --out=<result.json> [--fonts=<族名→文件.json>] [--redist=<目录>]");
        return 2;
    };
    let redist = std::path::PathBuf::from(flag(args, "redist").unwrap_or("public/redist"));
    let backend = dolce_engrave::text::native::node_measure(Some(&redist), &font_files(args));
    let mc = MeasureCtx::new(&backend);
    let meta = MetaData::from_json(&std::fs::read_to_string(redist.join("bravura_metadata.json")).expect("读 SMuFL 元数据")).expect("SMuFL 元数据");
    let env = Env { mc: &mc, meta: Some(&meta) };
    let case: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("读输入")).expect("输入不是 JSON");
    let r = songbook_input(&case).and_then(|inp| layout_mixed_songbook(&inp, &env));
    match r {
        Ok(r) => {
            std::fs::write(out, serde_json::to_string(&r).expect("出 JSON")).expect("写出");
            0
        }
        Err(e) => {
            eprintln!("排不出：{e}");
            1
        }
    }
}
