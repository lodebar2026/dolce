//! `--hanzi=s2t|t2s`（`convert`、`omr` 共用）：整篇简繁转换。哪些是人读的文字、怎么写回原文在 `dolce_model::hanconv`，
//! 词表用 `dolce_model::hanconv_dict`。

use dolce_model::doc::ScoreDoc;
use dolce_model::hanconv::{convert_score_doc, HanConv, HanDirection};
use dolce_model::hanconv_dict;

/// `--hanzi` 的值 → 方向
pub fn parse_direction(v: &str) -> Result<HanDirection, String> {
    match v.trim().to_ascii_lowercase().as_str() {
        "s2t" => Ok(HanDirection::S2t),
        "t2s" => Ok(HanDirection::T2s),
        _ => Err(format!("未知的 --hanzi 值 {v}，可选：s2t（简→繁）/ t2s（繁→简）")),
    }
}

pub fn dict(d: HanDirection) -> &'static dyn HanConv {
    match d {
        HanDirection::S2t => hanconv_dict::s2t(),
        HanDirection::T2s => hanconv_dict::t2s(),
    }
}

/// 就地转模型里的文字；没给 `--hanzi` 就不动
pub fn convert_doc(doc: &mut ScoreDoc, d: Option<HanDirection>) {
    if let Some(d) = d {
        convert_score_doc(doc, dict(d));
    }
}
