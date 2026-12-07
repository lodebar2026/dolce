//! 录下的量字后端调用（`measure.jsonl`，一行一条；编辑器由 `src/common/measure.ts` 的 `recordMeasure` 录）：
//! `dolce-dev measure-check` 拿原生量字把每条再量一遍（[`MeasureRecord::remeasure`]）逐键比，查宿主与原生量得不一样的字。
//!
//! 录的是量字后端那一层（浏览器口径层之上、缓存之下），键见 [`MeasureRecord::key`]。

use dolce_model::base::geom::Rect;
use serde::{Deserialize, Serialize};

use crate::text::{feature_settings, FontStyle, TextMeasurer, Weight};

/// 一条录下的后端调用与结果。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum MeasureRecord {
    Glyph {
        text: String,
        family: String,
        size: f64,
        weight: Weight,
        #[serde(default)]
        features: Vec<String>,
        style: FontStyle,
        width: f64,
        bbox: Rect,
    },
    Positions {
        text: String,
        family: String,
        size: f64,
        weight: Weight,
        #[serde(default)]
        features: Vec<String>,
        xs: Vec<f64>,
        width: f64,
    },
    FontMetrics {
        family: String,
        size: f64,
        weight: Weight,
        style: FontStyle,
        ascent: f64,
        descent: f64,
    },
    PathBounds {
        d: String,
        bbox: Rect,
    },
}

fn num(x: f64) -> String {
    dolce_model::base::js::num_to_string(x)
}

fn glyph_key(text: &str, family: &str, size: f64, weight: Weight, features: &[String], style: FontStyle) -> String {
    format!("g\x01{family}\x01{}\x01{}\x01{}\x01{}\x01{text}", weight.as_str(), style.as_str(), num(size), feature_settings(features))
}
fn pos_key(text: &str, family: &str, size: f64, weight: Weight, features: &[String]) -> String {
    format!("p\x01{family}\x01{}\x01{}\x01{}\x01{text}", weight.as_str(), num(size), feature_settings(features))
}
fn fm_key(family: &str, size: f64, weight: Weight, style: FontStyle) -> String {
    format!("m\x01{family}\x01{}\x01{}\x01{}", weight.as_str(), style.as_str(), num(size))
}

impl MeasureRecord {
    /// 调用的键（同一调用两边同键）。
    pub fn key(&self) -> String {
        match self {
            MeasureRecord::Glyph { text, family, size, weight, features, style, .. } => glyph_key(text, family, *size, *weight, features, *style),
            MeasureRecord::Positions { text, family, size, weight, features, .. } => pos_key(text, family, *size, *weight, features),
            MeasureRecord::FontMetrics { family, size, weight, style, .. } => fm_key(family, *size, *weight, *style),
            MeasureRecord::PathBounds { d, .. } => format!("d\x01{d}"),
        }
    }

    /// 拿另一个后端把同一调用再量一遍（拿原生量字与录下的那份逐键比）。
    pub fn remeasure(&self, b: &dyn TextMeasurer) -> MeasureRecord {
        match self.clone() {
            MeasureRecord::Glyph { text, family, size, weight, features, style, .. } => {
                let m = b.glyph(&text, &family, size, weight, &features, style);
                MeasureRecord::Glyph { text, family, size, weight, features, style, width: m.width, bbox: m.bbox }
            }
            MeasureRecord::Positions { text, family, size, weight, features, .. } => {
                let p = b.positions(&text, &family, size, weight, &features);
                MeasureRecord::Positions { text, family, size, weight, features, xs: p.xs, width: p.width }
            }
            MeasureRecord::FontMetrics { family, size, weight, style, .. } => {
                let m = b.font_metrics(&family, size, weight, style);
                MeasureRecord::FontMetrics { family, size, weight, style, ascent: m.ascent, descent: m.descent }
            }
            MeasureRecord::PathBounds { d, .. } => {
                let bbox = b.path_bounds(&d);
                MeasureRecord::PathBounds { d, bbox }
            }
        }
    }

    /// 结果的数（比对用，按字段次序）。
    pub fn values(&self) -> Vec<f64> {
        match self {
            MeasureRecord::Glyph { width, bbox, .. } => vec![*width, bbox.left, bbox.top, bbox.right, bbox.bottom],
            MeasureRecord::Positions { xs, width, .. } => {
                let mut v = vec![*width];
                v.extend_from_slice(xs);
                v
            }
            MeasureRecord::FontMetrics { ascent, descent, .. } => vec![*ascent, *descent],
            MeasureRecord::PathBounds { bbox, .. } => vec![bbox.left, bbox.top, bbox.right, bbox.bottom],
        }
    }
}
