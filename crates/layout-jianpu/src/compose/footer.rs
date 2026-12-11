//! 页脚（BL/BC/BR 模板）的排版。

use dolce_model::base::js::trim;
use dolce_engrave::Env;
use dolce_engrave::scene::Node;
use dolce_engrave::style::ss::Region;
use dolce_engrave::style::template::{layout_region, FieldValue, FontMetricsLike, Placed, RegionEnv};
use dolce_model::view::ast::Metadata;

use super::ctx::{font, rect, text};
use crate::grid::JianpuGrid;
use crate::model::PlacedScore;
use crate::util::max;
use crate::view::LDoc;

/// 页脚要的上下文（[`Ctx`](super::ctx::Ctx) 里的那几样，页脚在建 `Ctx` 之前就要量）
pub struct FootCtx<'a> {
    pub m: &'a JianpuGrid,
    pub env: &'a Env<'a>,
    pub doc: &'a LDoc,
    pub foot: Option<&'a Region>,
    pub page_width: f64,
    pub page_height: f64,
    pub ink: f64,
}

pub struct Footer {
    pub page: usize,
    pub bottom: f64,
    pub items: Vec<Node>,
}

/// 页脚区域：分页时排在本曲末页的页面底部，连续长图跟在本曲最低一行之下
pub fn layout_footers(c: &FootCtx, placed: &PlacedScore, shift_x: f64) -> Vec<Footer> {
    let Some(region) = c.foot else { return vec![] };
    let mut out = vec![];
    for (i, pg) in placed.pages.iter().enumerate() {
        let songs: Vec<usize> = if pg.headers.is_some() {
            let mut s: Vec<usize> = vec![];
            for g in &pg.groups {
                if !s.contains(&g.song) {
                    s.push(g.song);
                }
            }
            s
        } else {
            vec![pg.song]
        };
        for song in songs {
            if pg.headers.is_none() {
                if let Some(next) = placed.pages.get(i + 1) {
                    if next.song == pg.song {
                        continue;
                    }
                }
            }
            let mut low: f64 = 0.0;
            for g in &pg.groups {
                if pg.headers.is_none() || g.song == song {
                    for v in &g.voices {
                        low = max(low, v.y);
                        for &ly in &v.lyric_y {
                            low = max(low, ly);
                        }
                    }
                }
            }
            if pg.headers.is_none() && !c.m.page.long_image {
                let span = footer_at(c, region, song, 0.0, shift_x).map_or(0.0, |f| f.0);
                low = max(low, c.page_height - c.m.page.margin.bottom - span);
            }
            if let Some((bottom, items)) = footer_at(c, region, song, low, shift_x) {
                out.push(Footer { page: i, bottom, items });
            }
        }
    }
    out
}

/// 本曲页脚从最低一行往下占多高（没有页脚为 0）
pub fn footer_span(c: &FootCtx, song: usize) -> f64 {
    let Some(region) = c.foot else { return 0.0 };
    footer_at(c, region, song, 0.0, 0.0).map_or(0.0, |f| f.0)
}

struct FootEnv<'a> {
    m: &'a JianpuGrid,
    env: &'a Env<'a>,
    meta: &'a Metadata,
    content: (f64, f64),
    dy: f64,
}

impl RegionEnv for FootEnv<'_> {
    fn field(&self, path: &str) -> Option<Vec<FieldValue>> {
        // 长过版心的一条折成几行（选本诗歌的词语注释一条一两百字）
        let width = self.content.1 - self.content.0;
        let f = font(&self.m.style.font.text.family, footer_size(self.m, "header"), false);
        let arr = |v: &Vec<String>| Some(v.iter().flat_map(|t| wrap_line(t, width, &|s: &str| f.measure_text(self.env.mc, s))).map(|t| FieldValue::text(&t)).collect());
        match path {
            "pageText.bottomLeft" => arr(&self.meta.bottom_left),
            "pageText.bottomCenter" => arr(&self.meta.bottom_center),
            "pageText.bottomRight" => arr(&self.meta.bottom_right),
            _ => None,
        }
    }
    fn page_no(&self) -> f64 {
        1.0
    }
    fn content(&self) -> (f64, f64) {
        self.content
    }
    fn dy(&self) -> Option<f64> {
        Some(self.dy)
    }
    fn size_of(&self, role: &str) -> f64 {
        footer_size(self.m, role)
    }
    fn measure(&self, _role: &str, t: &str, size: f64) -> f64 {
        font(&self.m.style.font.text.family, size, false).measure_text(self.env.mc, t)
    }
    fn font_metrics(&self, _role: &str, size: f64) -> Option<FontMetricsLike> {
        let fm = font(&self.m.style.font.text.family, size, false).metrics(self.env.mc);
        Some(FontMetricsLike { ascent: -fm.ascent, height: size })
    }
}

/// 一条页脚字按宽折行：逐字往下排，排不下处断开；不断在西文词与数字中间（整词挪到下一行），
/// 句读与右括号不落行首（留在上一行行尾，宁可略出一点）。不超宽的原样返回。
fn wrap_line(t: &str, width: f64, measure: &dyn Fn(&str) -> f64) -> Vec<String> {
    if width <= 0.0 || measure(t) <= width {
        return vec![t.to_string()];
    }
    let cs: Vec<char> = t.chars().collect();
    let word = |c: char| c.is_alphanumeric() && (c as u32) < 0x2000;
    let no_head = |c: char| "，。、；：！？）)」』”’,.;:!?".contains(c);
    let mut out = Vec::new();
    let mut start = 0;
    while start < cs.len() {
        let mut end = start + 1;
        while end < cs.len() && measure(&cs[start..=end].iter().collect::<String>()) <= width {
            end += 1;
        }
        if end < cs.len() {
            // 西文词、数字不拆：退到词头（整行一个长词的照断）
            let mut e = end;
            while e > start + 1 && word(cs[e]) && word(cs[e - 1]) {
                e -= 1;
            }
            if e > start + 1 {
                end = e;
            }
            while end < cs.len() && no_head(cs[end]) {
                end += 1;
            }
        }
        let line: String = cs[start..end].iter().collect();
        if !line.trim().is_empty() {
            out.push(line.trim().to_string());
        }
        start = end;
    }
    out
}

/// 页脚分隔线的粗细（字号的倍数）
pub const RULE_WEIGHT: f64 = 0.05;

/// 一首的页脚：区域顶在 `low` 之下一个歌词字高处。没有页脚文字为 None；有则 (底, 图元)
fn footer_at(c: &FootCtx, region: &Region, song: usize, low: f64, shift_x: f64) -> Option<(f64, Vec<Node>)> {
    let m = c.m;
    let meta = &c.doc.songs.get(song)?.metadata;
    let any = meta.bottom_left.iter().chain(&meta.bottom_center).chain(&meta.bottom_right).any(|t| {
        let t = trim(t);
        !t.is_empty() && t != "-"
    });
    if !any {
        return None;
    }
    let fe = FootEnv {
        m,
        env: c.env,
        meta,
        content: (m.page.margin.left, c.page_width - m.page.margin.right - shift_x),
        dy: low + m.style.size.lyric,
    };
    let res = layout_region(Some(region), &fe).unwrap_or_else(|e| panic!("页脚模板排不出：{}", e.message));
    let mut items = vec![];
    for p in &res.items {
        let Placed::Text(p) = p else { continue };
        // 单独一个「-」的一行是通栏分隔线（文本谱 `BL:-`，选本诗歌附段与注释之间那道）：横贯版心，落在这一行字身中部
        if trim(&p.text) == "-" {
            let th = p.size * RULE_WEIGHT;
            items.push(rect(c.ink, fe.content.0, p.y - p.size * 0.35 - th / 2.0, fe.content.1 - fe.content.0, th));
            continue;
        }
        let f = font(&m.style.font.text.family, p.size, false);
        let w = f.measure_text(c.env.mc, &p.text);
        let x = match p.align.as_str() {
            "center" => p.x - w / 2.0,
            "right" => p.x - w,
            _ => p.x,
        };
        items.push(text(&p.text, x, p.y, f, c.ink, c.env));
    }
    // 模板的 block 流按每行一个字号累计高度，没算进行距；多行（折行的长注释）时底边按实际排出的末行算
    let last = res.items.iter().filter_map(|p| if let Placed::Text(t) = p { Some(t) } else { None }).max_by(|a, b| a.y.total_cmp(&b.y));
    let ink_bottom = last.and_then(|t| fe.font_metrics(&t.role, t.size).map(|fm| t.y + fm.height - fm.ascent)).unwrap_or(0.0);
    Some((max(low + m.style.size.lyric + res.span, ink_bottom), items))
}

/// 模板角色 → 字号：尺子的 `size` 与页眉四项（角色名与字段同名）
fn footer_size(m: &JianpuGrid, role: &str) -> f64 {
    let st = &m.style;
    match role {
        "note" => st.size.note,
        "lyric" => st.size.lyric,
        "chord" => st.size.chord,
        "keyMeter" => st.size.key_meter,
        "verseNum" => st.size.verse_num,
        "ending" => st.size.ending,
        "sectionWord" => st.size.section_word,
        "words" => st.size.words,
        "header" => st.size.header,
        "grace" => st.size.grace,
        "cue" => st.size.cue,
        "title" => st.header.title.size,
        "subtitle" => st.header.subtitle.size,
        "credit" => st.header.credit.size,
        "scripture" => st.header.scripture.size,
        // `.ss` 解析按全部角色表（`is_known_role`：版面角色 + 模板角色）放行，`rights`、`tags`、`footer` 这些这里没有专门的字号：
        // 按页眉页脚小字（`header`）排，不 panic（wasm 里 panic 弄坏整个实例）
        _ => st.size.header,
    }
}
