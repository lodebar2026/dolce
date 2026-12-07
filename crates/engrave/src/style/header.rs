//! 页眉四项（标题、副标题、经文、词曲作者）的字体与字号（编辑器侧 `src/style/header.ts` 同口径，改一边要同改另一边）。三档排版器共用一份。
//!
//! **没写的项不报**，各排版器保留自己的出厂值。

use crate::style::fonts::{family_of_role, FamilyMap};
use crate::style::sheet::StyleSheet;
use crate::style::units::{resolve_length, LengthContext};
use dolce_model::pagemeta::HEADER_ROLES;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// 一项页眉文字的字体：族、字号（pt）、粗体。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HeaderFont {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
}

pub type HeaderFonts = IndexMap<String, HeaderFont>;

/// 样式表 → 页眉四项。只报写了的。
pub fn header_fonts_of(sheet: &StyleSheet) -> HeaderFonts {
    let mut out = HeaderFonts::new();
    for role in HEADER_ROLES {
        let role = role.as_str();
        let mut f = HeaderFont::default();
        if let Some((family, bold)) = family_of_role(sheet, role, &FamilyMap::new()) {
            if !family.is_empty() {
                f.family = Some(family);
            }
            if bold {
                f.bold = Some(true);
            }
        }
        if let Some(v) = sheet.role_prop(role, "size").filter(|v| !v.is_null()) {
            let pt = resolve_length(v, LengthContext { em: f64::NAN, sp: f64::NAN, pt: None });
            if let Some(pt) = pt.filter(|p| p.is_finite() && *p > 0.0) {
                f.size = Some(pt);
            }
        }
        if f != HeaderFont::default() {
            out.insert(role.to_string(), f);
        }
    }
    out
}

