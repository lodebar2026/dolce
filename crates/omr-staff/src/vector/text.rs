//! 矢量页的**字行原语**：文字层的字（非音乐字体）逐字成行、按横向空当分段、按谱表分带，交给与位图同一份的
//! `text::classify`（歌词、和弦、力度、跳转、术语的分类与归属）与 `omr-core::text::header`（页眉分类）。
//!
//! 文字层的字是确定的，不用切条、不用 OCR、不用补词间空格：PDFium 按字距补出的空格（`generated`）就是词界。
//! 音乐字体里的力度字形（`dynamicMF` 等）身份确定，直接出力度记号，归哪行谱同松叶。
use super::glyphs::{music_family, VSym};
use crate::page::Layout;
use crate::spans::wedges::owner_row;
use crate::text::classify::{mark_of, Mark, RowText, MARK_REACH};
use crate::text::header::header_line_ok;
use crate::text::lines::{Band, GeoLine, Seg};
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::score::Dir;
use dolce_omr_core::source::vector::VecPage;
use dolce_omr_core::text::header::{credits, Credit, CreditType, Justify, WordLine};
use dolce_omr_core::text::spaces::{box_ink, recover_spaces, spread_all};
use dolce_omr_core::text::Ch;
use crate::attrs::DigitReader;
use dolce_omr_core::ocr::surface::Gray;
use dolce_omr_core::source::model::PageImage;

/// 同一行：基线相差不过字号的这个比例。
const SAME_BASE: f64 = 0.35;
/// 行内横向空当超过行高这么多倍就分段（同位图）。
const SEG_GAP: f64 = 2.0;
/// 首行上方、末行下方的带伸出去这么多格（同位图）。
const TOP_REACH: f64 = 9.0;
const BOTTOM_REACH: f64 = 24.0;
/// 页眉行底离第一行谱至少这么多格（同位图）。
const CLEAR: f64 = 0.3;
/// 小图并成一行：纵向交叠至少占矮的那块的这个比例、横向缝不过行高的这么多倍。
const TILE_OVERLAP: f64 = 0.5;
const TILE_GAP: f64 = 2.0;
/// 小图成行的字：基线取图底往上这么多个图高（方块字的字身底比基线略低）。
const TILE_DESC: f64 = 0.1;
/// 词界：两边的字隔开至少这么多个字号（PDFium 补出的空格要过它才算；没写空格的空当过它也算）。
const GEN_GAP: f64 = 0.25;
/// 挤着排的行词距也不到 [`GEN_GAP`]：补出的空格处的空当有这么多个字号、又是本段字母间最宽空当的两倍以上，也是词界。
const GEN_TIGHT: f64 = 0.15;
/// 渲染图 / 小图拼条上算墨的灰度门槛。
const INK_GRAY: u8 = 128;
/// 不到一像素宽的细线抗锯齿后至少有这么黑。
const HAIR_GRAY: u8 = 224;
/// 力度字形离所归谱行不过这么多格。
const DYN_REACH: f64 = 7.0;

/// 一个字（工作坐标）。
struct TC {
    /// 从小图 OCR 读出的（字位是按比例摊的，不拿它的空当判词界）。
    read: bool,
    /// 字体不可靠（从渲染图裁条读）。
    bad: bool,
    /// PDFium 按字距补出的空格（不是 PDF 里画的）。
    gen: bool,
    ch: char,
    rect: Rect,
    base: f64,
    size: f64,
    space: bool,
}

/// 文字层逐字成行（工作坐标）。音乐字体的字、页边外的不要。
/// `extra`：要插进字行的音乐字形（和弦里的升降号，记成 `b` / `#`）与外框；只并进纵向交叠、横向贴着（一个字号内）的行。
/// `tiles`：谱面大图以外的小图（页面坐标，逐字贴的汉字图），按行拼条送 `ocr` 读，字并进同基线的文字层行。
/// `rendered`：文字层有不可靠字体时的整页渲染图，那几段从它裁条重读。`over`：可能压在字上的力度字形。
pub fn text_lines(vp: &VecPage, ocr: Option<&dyn DigitReader>, rendered: Option<&Gray>, tiles: &[PageImage], extra: &[(char, Rect)], over: &[&VSym]) -> Vec<GeoLine> {
    // 压在字上的音乐记号（力度贴着歌词印）先从渲染图上抹掉，不然裁条里两样墨混成别的字
    let clean = rendered.filter(|_| !over.is_empty()).map(|g| {
        let mut g = g.clone();
        for s in over {
            erase_rings(&mut g, &vp.objs[s.obj as usize].rings, &s.rect);
        }
        g
    });
    let rendered = clean.as_ref().or(rendered);
    let reread = rendered.zip(ocr);
    let bad_fonts = dolce_omr_core::source::vector::unreliable_fonts_of(&vp.chars);
    let mut cs: Vec<TC> = Vec::new();
    for c in vp.chars.iter() {
        if music_family(&c.font).is_some() {
            continue;
        }
        let Some(ch) = char::from_u32(c.unicode) else { continue };
        // 补出的换行符（`\r\n`，字号 0、框落在行尾字上）不要；只有补出的 U+0020 是候选词界
        let space = ch.is_whitespace();
        if c.generated && ch != ' ' {
            continue;
        }
        let mut rect = vp.rect_of(&c.bbox);
        let base = (c.origin.1 - vp.origin.1) * vp.scale;
        // PDFium 补出的空格框落在前一个字的原点上（按 x 排会插到前一个字前面）、字号是 1：挪到前一个字的右缘，字号与基线借它的。
        // 字号为 0 的空格同样借
        let (size, base) = match cs.last() {
            Some(p) if space && (c.generated || c.size_scaled <= 0.0) => {
                if c.generated {
                    rect = Rect::new(p.rect.right(), p.rect.y, 0.0, p.rect.h);
                }
                (p.size, p.base)
            }
            _ => (c.size_scaled * vp.scale, base),
        };
        cs.push(TC { read: false, gen: c.generated, bad: bad_fonts.contains(&c.font), ch: if space { ' ' } else { ch }, rect, base, size, space });
    }
    let tcs = ocr.map(|o| tile_chars(vp, tiles, o)).unwrap_or_default();
    let n_layer = cs.len();
    cs.extend(tcs);
    // 按基线成行（文字层的次序就是排版次序，同一行的字连着；跨行的另起）。小图读出的字在最后，找全部的行
    let mut rows: Vec<Vec<TC>> = Vec::new();
    for (i, c) in cs.into_iter().enumerate() {
        let look = if i < n_layer { 6 } else { usize::MAX };
        let fit = rows.iter_mut().rev().take(look).find(|r| {
            let r0 = r.iter().find(|t| !t.space).unwrap_or(&r[0]);
            (r0.base - c.base).abs() <= SAME_BASE * r0.size.max(c.size) && (c.space || (r0.size - c.size).abs() <= 0.45 * r0.size.max(c.size))
        });
        match fit {
            Some(r) => r.push(c),
            None if !c.space => rows.push(vec![c]),
            None => {}
        }
    }
    for &(ch, rect) in extra {
        let (cy, cx) = (rect.y + rect.h / 2.0, rect.x + rect.w / 2.0);
        let hit = rows.iter_mut().find(|r| {
            let ink: Vec<&TC> = r.iter().filter(|t| !t.space).collect();
            let (y0, y1) = (ink.iter().map(|t| t.rect.y).fold(f64::MAX, f64::min), ink.iter().map(|t| t.rect.bottom()).fold(f64::MIN, f64::max));
            let size = ink.iter().map(|t| t.size).fold(0.0, f64::max);
            cy >= y0 - size * 0.2 && cy <= y1 + size * 0.2 && ink.iter().any(|t| cx - t.rect.right() <= size * 0.6 && cx - t.rect.right() >= -size * 0.2)
        });
        if let Some(r) = hit {
            let base = r[0].base;
            let size = r[0].size;
            r.push(TC { read: false, gen: false, bad: false, ch, rect, base, size, space: false });
        }
    }
    let mut out = Vec::new();
    for mut r in rows {
        r.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
        let ink: Vec<&TC> = r.iter().filter(|t| !t.space).collect();
        if ink.is_empty() {
            continue;
        }
        let y0 = ink.iter().map(|t| t.rect.y).fold(f64::MAX, f64::min);
        let y1 = ink.iter().map(|t| t.rect.bottom()).fold(f64::MIN, f64::max);
        let h = (y1 - y0).max(1.0);
        // 分段：两字之间空当超过行高的 SEG_GAP 倍
        let mut segs: Vec<Seg> = Vec::new();
        let mut cur: Vec<&TC> = Vec::new();
        let flush = |cur: &mut Vec<&TC>, segs: &mut Vec<Seg>| {
            while cur.last().is_some_and(|t| t.space) {
                cur.pop();
            }
            let ink: Vec<&&TC> = cur.iter().filter(|t| !t.space).collect();
            if !ink.is_empty() {
                let (x0, x1) = (ink.iter().map(|t| t.rect.x).fold(f64::MAX, f64::min), ink.iter().map(|t| t.rect.right()).fold(f64::MIN, f64::max));
                let (a, b) = (ink.iter().map(|t| t.rect.y).fold(f64::MAX, f64::min), ink.iter().map(|t| t.rect.bottom()).fold(f64::MIN, f64::max));
                let mut chars: Vec<Ch> = Vec::new();
                let mut prev_read = false;
                // 这一段自己写了空格的信它的空格；一个都没写的才按空当补词界
                let spaced = cur.iter().any(|t| t.space && !t.gen);
                // 本段里挨着的两个字母（没有空格隔着；连字符、句点两边的空当不算）之间最宽的空当
                let loose = cur.windows(2).filter(|w| w[0].ch.is_alphabetic() && w[1].ch.is_alphabetic()).map(|w| w[1].rect.x - w[0].rect.right()).fold(0.0, f64::max);
                for (k, t) in cur.iter().enumerate() {
                    if t.space && chars.last().is_none_or(|c| c.ch == ' ') {
                        continue;
                    }
                    // 补出来的空格：两边的字隔开不到字号的 GEN_GAP 是字距（字距大的字体），不是词界
                    if t.space && t.gen {
                        let prev = chars.last().map_or(t.rect.x, |c| c.x1);
                        let next = cur[k + 1..].iter().find(|u| !u.space).map_or(prev, |u| u.rect.x);
                        let gap = next - prev;
                        if gap < GEN_GAP * t.size && !(gap >= GEN_TIGHT * t.size && gap > 2.0 * loose) {
                            continue;
                        }
                    }
                    // 中间没有空格字（有的软件词间只留空当、不写空格；小图读的汉字后面接文字层的英文）：空当过 GEN_GAP 个字号补一个。
                    // 小图读的字之间不补（字位是按比例摊的）
                    if !t.space && (if spaced { t.read != prev_read } else { !(t.read && prev_read) }) && chars.last().is_some_and(|c| c.ch != ' ' && t.rect.x - c.x1 >= GEN_GAP * t.size) {
                        let x = chars.last().unwrap().x1;
                        chars.push(Ch { ch: ' ', x0: x, x1: t.rect.x });
                    }
                    chars.push(Ch { ch: t.ch, x0: t.rect.x, x1: t.rect.right().max(t.rect.x + 0.1) });
                    prev_read = t.read;
                }
                let rect = Rect::new(x0, a, x1 - x0, b - a);
                // 段里过半是不可靠字体的字，或夹着控制字符（没有码位映射的字）：整段从渲染图裁条重读
                let bad = ink.iter().filter(|t| t.bad).count() * 2 > ink.len() || ink.iter().any(|t| t.ch.is_control());
                let chars = match (bad, reread) {
                    (true, Some((g, ocr))) => reread_strip(g, ocr, &rect).unwrap_or(chars),
                    _ => chars,
                };
                segs.push(Seg { chars, rect });
            }
            cur.clear();
        };
        let mut last_right = f64::MIN;
        for t in &r {
            if !t.space && !cur.is_empty() && t.rect.x - last_right > SEG_GAP * h {
                flush(&mut cur, &mut segs);
            }
            if t.space && cur.is_empty() {
                continue;
            }
            if !t.space {
                last_right = last_right.max(t.rect.right());
            }
            cur.push(t);
        }
        flush(&mut cur, &mut segs);
        if !segs.is_empty() {
            out.push(GeoLine { y0, y1, segs });
        }
    }
    out
}

/// 字行按谱表分带（同位图 `page_bands` 的带：首行上方、相邻两行之间、末行下方）。压在谱表里的行（连音数字、小节号）不要。
pub fn bands(f: &Layout, lines: Vec<GeoLine>) -> Vec<Band> {
    let n = f.staves.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| f.staves[a].ys[0].total_cmp(&f.staves[b].ys[0]));
    let Some(&first) = order.first() else { return Vec::new() };
    let s0 = &f.staves[first];
    // (上面那行谱, 下面那行谱, y0, y1)
    let mut spans: Vec<(Option<usize>, Option<usize>, f64, f64)> = vec![(None, Some(first), s0.ys[0] - TOP_REACH * s0.space(), s0.ys[0])];
    for (k, &si) in order.iter().enumerate() {
        let s = &f.staves[si];
        let next = order.get(k + 1).copied();
        let y1 = next.map_or(s.ys[4] + BOTTOM_REACH * s.space(), |ni| f.staves[ni].ys[0]);
        spans.push((Some(si), next, s.ys[4], y1));
    }
    let mut out: Vec<Band> = spans.iter().map(|&(a, b, _, _)| Band { above: a, below: b, lines: Vec::new() }).collect();
    for l in lines {
        let cy = (l.y0 + l.y1) / 2.0;
        if let Some(k) = spans.iter().position(|&(_, _, a, b)| cy >= a && cy < b) {
            out[k].lines.push(l);
        }
    }
    for b in out.iter_mut() {
        b.lines.sort_by(|a, c| a.y0.total_cmp(&c.y0));
    }
    out
}

/// 页眉：第一行谱上方（离谱表 `CLEAR` 格以外）的字行，按与位图同一份的筛选与分类。坐标按版面的 `up` 折回源图单位
/// （纯矢量页是页面点；混合页是大图像素，与 OCR 那一路的页眉同一坐标系），字号乘 `pt`（源图单位 → 点）。
pub fn header(f: &Layout, vp: &VecPage, lines: &[GeoLine], pt: f64) -> Vec<Credit> {
    let Some(first) = f.staves.iter().min_by(|a, b| a.ys[0].total_cmp(&b.ys[0])) else { return Vec::new() };
    let sp = first.space();
    let top = first.ys[0] + crate::text::header::band_lift(f, crate::text::header::first_index(f));
    let k = f.up;
    let mut wl: Vec<WordLine> = Vec::new();
    if std::env::var("HDR_DBG").is_ok() {
        let last = f.staves.iter().map(|s| s.ys[4]).fold(f64::MIN, f64::max);
        for l in lines.iter().filter(|l| l.y1 <= top - CLEAR * sp || l.y0 >= last) {
            eprintln!("LINE y{:.0}-{:.0} top{:.0} last{:.0} sp{:.1} w{} segs {:?}", l.y0, l.y1, top, last, sp, vp.w, l.segs.iter().map(|s| (s.text(), s.rect.x as i64)).collect::<Vec<_>>());
        }
    }
    for l in lines.iter().filter(|l| l.y1 <= top - CLEAR * sp) {
        // 页眉的一行里左右几块（标题居中、词曲靠右）各算一条
        for s in &l.segs {
            let t: String = s.chars.iter().map(|c| c.ch).collect();
            let t = t.trim();
            let gap = (top - s.rect.bottom()) / sp;
            // 首行谱上方那条带里认成谱面记号、文字指示的（「【引子】欢快 热烈地 ♩=144」）归谱面，不是页眉
            if !header_line_ok(t, gap) || (gap <= MARK_REACH && !mark_of(s, true, false, true).is_empty()) {
                continue;
            }
            wl.push(WordLine { text: t.to_string(), x: s.rect.x / k, y: s.rect.y / k, w: s.rect.w / k, h: s.rect.h / k });
        }
    }
    let mut out = credits(&wl, 0.0, vp.w as f64 / k);
    for c in out.iter_mut() {
        c.size *= pt;
    }
    out
}

/// 书眉离首行谱至少这么多（相对线距）：再近的是首行谱上方的记号、小节号（「85 ♩=126」「100」）。
const RUNNING_GAP: f64 = 4.0;
/// 页脚落在页面底部这一截里（相对页高）、在末行谱下线以下。
const FOOTER_ZONE: f64 = 0.1;

/// 页边的字：(书眉, 页脚)，各段一条。书眉是首行谱上方、离谱面 [`RUNNING_GAP`] 格以外的段（续页的页码、乐器名；首页那几行另由 [`header`] 认）；
/// 页脚是末行谱下线以下、页底 [`FOOTER_ZONE`] 以内的段。只收有汉字的、纯数字的（页码，`kind` 记 `PageNumber`）、版权声明（`Rights`）——
/// 页底的「V. S.」之类是谱面记号。页脚其余的记 `Rights`，书眉的不定类型（调用方只留页码与乐器名，首行谱上方的中文提示也在这里）。坐标、字号口径同 [`header`]。
pub fn margins(f: &Layout, vp: &VecPage, lines: &[GeoLine], pt: f64) -> (Vec<Credit>, Vec<Credit>) {
    let Some(first) = f.staves.iter().min_by(|a, b| a.ys[0].total_cmp(&b.ys[0])) else { return (Vec::new(), Vec::new()) };
    let sp = first.space();
    let top = first.ys[0] + crate::text::header::band_lift(f, crate::text::header::first_index(f));
    let last = f.staves.iter().map(|s| s.ys[4]).fold(f64::MIN, f64::max);
    let (k, w) = (f.up, vp.w as f64);
    let credit = |s: &crate::text::lines::Seg, foot: bool| -> Option<Credit> {
        let t = s.text();
        let t = t.trim();
        let digits = !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
        let rights = dolce_omr_core::text::header::is_rights(t);
        if !(digits || rights || t.chars().any(dolce_omr_core::text::chars::is_han)) {
            return None;
        }
        let kind = if digits { Some(CreditType::PageNumber) } else if foot || rights { Some(CreditType::Rights) } else { None };
        let cx = s.rect.cx();
        let justify = if (cx - w / 2.0).abs() < w * 0.1 { Justify::Center } else if cx < w / 2.0 { Justify::Left } else { Justify::Right };
        // 文字层按字距补出的空格：两边都是西文字母数字的才留（「一只 鸟仔」「《八段锦》 （ 民乐合奏） 2」去掉）
        let cs: Vec<char> = t.chars().collect();
        let text: String = (0..cs.len())
            .filter(|&i| !cs[i].is_whitespace() || (cs[..i].iter().rev().find(|c| !c.is_whitespace()).is_some_and(char::is_ascii_alphanumeric) && cs[i..].iter().find(|c| !c.is_whitespace()).is_some_and(char::is_ascii_alphanumeric)))
            .map(|i| cs[i])
            .collect();
        Some(Credit { text, kind, justify, rect: (s.rect.x / k, s.rect.y / k, s.rect.w / k, s.rect.h / k), size: s.rect.h / k * pt, page: 0 })
    };
    let running = lines.iter().filter(|l| l.y1 <= top - RUNNING_GAP * sp).flat_map(|l| l.segs.iter()).filter_map(|s| credit(s, false)).collect();
    let footer = lines.iter().filter(|l| l.y0 > last && l.y0 >= vp.h as f64 * (1.0 - FOOTER_ZONE)).flat_map(|l| l.segs.iter()).filter_map(|s| credit(s, true)).collect();
    (running, footer)
}

/// 混合页的页眉：OCR 那一路读出的与文字层的合在一起，框交叠的取文字层的（字是确定的）。
pub fn merge_credits(ocr: Vec<Credit>, layer: Vec<Credit>) -> Vec<Credit> {
    let over = |a: &Credit, b: &Credit| {
        let (ax, ay, aw, ah) = a.rect;
        let (bx, by, bw, bh) = b.rect;
        (ax + aw).min(bx + bw) > ax.max(bx) && (ay + ah).min(by + bh) > ay.max(by)
    };
    let mut out: Vec<Credit> = ocr.into_iter().filter(|c| !layer.iter().any(|v| over(c, v))).collect();
    out.extend(layer);
    out.sort_by(|a, b| a.rect.1.total_cmp(&b.rect.1));
    out
}

/// 音乐字体的力度字形 → 力度记号、𝄋 / ⊕ 字形 → 跳转落点，归哪行谱同松叶（[`row_of`]）。分开画的字母（Doremi 的 m、f）挨着的拼成一个词。
pub fn dynamics(f: &Layout, syms: &[VSym], rows: &mut [RowText]) {
    let letter = |n: &str| -> Option<&'static str> {
        Some(match n.strip_prefix("dynamic")? {
            "Piano" => "p",
            "Forte" => "f",
            "Mezzo" => "m",
            "Rinforzando" => "r",
            "Sforzando" => "sfz",
            "Z" => "z",
            "PP" => "pp",
            "PPP" => "ppp",
            "MP" => "mp",
            "MF" => "mf",
            "FF" => "ff",
            "FFF" => "fff",
            _ => return None,
        })
    };
    let mut ds: Vec<(&VSym, &str)> = syms.iter().filter_map(|s| letter(s.name).map(|t| (s, t))).collect();
    ds.sort_by(|a, b| a.0.rect.x.total_cmp(&b.0.rect.x));
    let mut used = vec![false; ds.len()];
    for i in 0..ds.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let (mut text, mut r) = (ds[i].1.to_string(), ds[i].0.rect);
        for j in i + 1..ds.len() {
            let s = ds[j].0;
            if used[j] || s.rect.x - r.right() > 0.25 * s.em || (s.cy() - (r.y + r.h / 2.0)).abs() > 0.3 * s.em {
                continue;
            }
            if s.rect.x > r.right() + 0.25 * s.em {
                break;
            }
            used[j] = true;
            text.push_str(ds[j].1);
            let (x0, y0) = (r.x.min(s.rect.x), r.y.min(s.rect.y));
            r = Rect::new(x0, y0, r.right().max(s.rect.right()) - x0, r.bottom().max(s.rect.bottom()) - y0);
        }
        let Some(d) = dolce_omr_core::text::words::dynamic(&text) else { continue };
        if let Some(si) = row_of(f, &r) {
            rows[si].marks.push(Mark { x: r.cx(), rect: r, dir: Dir::Dynamics(d.to_string()) });
        }
    }
    // 𝄋 / ⊕ 字形：同样
    use dolce_omr_core::text::words::Jump;
    for s in syms {
        let dir = match s.name {
            "segno" => Dir::Segno,
            "coda" => Dir::Coda,
            _ => continue,
        };
        // 夹在「To Coda ⊕」「D.S. 𝄋 al Coda ⊕」一行字里的是文字的一部分，不是落点
        let inline = rows.iter().flat_map(|r| r.marks.iter()).any(|m| {
            matches!(m.dir, Dir::Words { jump: Some(Jump::DalSegno | Jump::DaCapo | Jump::ToCoda), .. })
                && s.cy() > m.rect.y - 0.5 * m.rect.h
                && s.cy() < m.rect.bottom() + 0.5 * m.rect.h
                && s.rect.right() > m.rect.x - m.rect.h
                && s.rect.x < m.rect.right() + 1.5 * m.rect.h
        });
        if inline {
            continue;
        }
        if let Some(si) = row_of(f, &s.rect) {
            rows[si].marks.push(Mark { x: s.rect.cx(), rect: s.rect, dir });
        }
    }
}

/// 字形框归哪行谱：同松叶（[`owner_row`]），上下离谱表 `DYN_REACH` 格内。
fn row_of(f: &Layout, r: &Rect) -> Option<usize> {
    let (cx, cy) = (r.cx(), r.y + r.h / 2.0);
    let i = owner_row(f, cx, cy, DYN_REACH)?;
    let st = &f.staves[i];
    let x = cx.clamp(st.left, st.right);
    ((st.top(x) - cy).max(cy - st.bottom(x)) <= DYN_REACH * st.space()).then_some(i)
}

/// 方框的边长（线距）：框一两个字的排练号。
const BOX_SIDE: (f64, f64) = (1.5, 8.0);

/// 方框（框起来的排练号）：直边的路径，环都是轴向矩形——描边的一个环，或填充的套着的两个环（框线画成回字形）。
pub fn boxes(vp: &VecPage, sp: f64) -> Vec<Rect> {
    let rect_ring = |g: &[(f64, f64)]| {
        let (x0, x1) = g.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
        let (y0, y1) = g.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        let tol = 0.05 * sp;
        let near = |v: f64, a: f64, b: f64| (v - a).abs() <= tol || (v - b).abs() <= tol;
        g.len() >= 4 && x1 - x0 > tol && y1 - y0 > tol && g.iter().all(|p| near(p.0, x0, x1) && near(p.1, y0, y1))
    };
    let side = |v: f64| v >= BOX_SIDE.0 * sp && v <= BOX_SIDE.1 * sp;
    vp.objs
        .iter()
        .filter(|o| !o.curved && matches!(o.src, dolce_omr_core::source::vector::ObjSrc::Path(_)) && side(o.rect.w) && side(o.rect.h))
        .filter(|o| (if o.fill { o.rings.len() == 2 } else { !o.rings.is_empty() }) && o.rings.iter().all(|g| rect_ring(g)))
        .map(|o| o.rect)
        .collect()
}

/// 方框里一两个字、大写字母打头的段（「A」「B1」，再现段带撇的「A'」）是排练号：从字行里取出来（不再当和弦、文字指示）。回 (下面那行谱, 记号)，x 取框左缘。
pub fn take_rehearsals(f: &Layout, lines: &mut Vec<GeoLine>, boxes: &[Rect]) -> Vec<(usize, Mark)> {
    let mut out = Vec::new();
    for l in lines.iter_mut() {
        l.segs.retain(|s| {
            let t = s.text().trim().to_string();
            let t = t.replace(['’', '′'], "'");
            let core = t.trim_end_matches('\'');
            let letters = (1..=2).contains(&core.chars().count()) && core.starts_with(|c: char| c.is_ascii_uppercase()) && core.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
            let Some(b) = boxes.iter().find(|b| letters && s.rect.x >= b.x && s.rect.right() <= b.right() && s.rect.cy() > b.y && s.rect.cy() < b.bottom()) else { return true };
            let below = (0..f.staves.len()).filter(|&i| f.staves[i].ys[0] > b.y).min_by(|&p, &q| f.staves[p].ys[0].total_cmp(&f.staves[q].ys[0]));
            let Some(si) = below else { return true };
            out.push((si, Mark { x: b.x, rect: *b, dir: Dir::Rehearsal(t) }));
            false
        });
    }
    lines.retain(|l| !l.segs.is_empty());
    out
}

/// 节拍器的拍单位：等号左边的音符字形。音乐字体的字按身份；混在文字字体里的（码位自编）看轮廓：竖长、符头套着一个孔的是二分；
/// 连轮廓也取不出的字体（逐字都是缺字方框）看渲染图。
pub fn beat_units(vp: &VecPage, syms: &[VSym], rendered: Option<&Gray>, rows: &mut [RowText]) {
    use dolce_omr_core::sheet::score::NoteType;
    let bad = dolce_omr_core::source::vector::unreliable_fonts_of(&vp.chars);
    for m in rows.iter_mut().flat_map(|r| r.marks.iter_mut()) {
        let Dir::Metronome { unit, .. } = &mut m.dir else { continue };
        let r = m.rect;
        let level = |q: &Rect| q.cy() > r.y - 0.5 * r.h && q.cy() < r.bottom() + 0.5 * r.h;
        // 音乐字体的音符不在字行里：贴在这一段的左边，或段内
        let sym = syms.iter().filter(|s| s.name.starts_with("metNote") && level(&s.rect) && s.rect.right() > r.x - 2.0 * r.h && s.rect.x < r.right()).max_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
        if let Some(s) = sym {
            *unit = match s.name {
                "metNoteHalfUp" => NoteType::Half,
                "metNote8thUp" => NoteType::Eighth,
                _ => NoteType::Quarter,
            };
            continue;
        }
        let first = vp.objs.iter().filter(|o| matches!(o.src, dolce_omr_core::source::vector::ObjSrc::Char(_)) && level(&o.rect) && o.rect.cx() >= r.x && o.rect.x < r.right()).min_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
        let Some(o) = first.filter(|o| o.curved && o.rings.len() == 2 && o.rect.h >= 1.5 * o.rect.w) else {
            // 字体的码位也是乱的（音符自己就占着「=」的码位），不找等号，直接看这一段打头的那块墨
            let messy = first.and_then(|o| match o.src {
                dolce_omr_core::source::vector::ObjSrc::Char(k) => vp.chars.get(k as usize),
                _ => None,
            });
            if let (true, Some(g), Some(o)) = (messy.is_some_and(|c| bad.contains(&c.font)), rendered, first) {
                // 从第一个字的左缘起看：这一段的左缘是按字数摊出来的，会带进前一个词的尾巴
                if opens_with_half(g, &Rect::new(o.rect.x - 1.0, r.y, r.right() - o.rect.x + 1.0, r.h)) {
                    *unit = NoteType::Half;
                }
            }
            continue;
        };
        let b = |g: &Vec<(f64, f64)>| (g.iter().map(|p| p.1).fold(f64::MAX, f64::min), g.iter().map(|p| p.1).fold(f64::MIN, f64::max));
        let (p, q) = (b(&o.rings[0]), b(&o.rings[1]));
        let (outer, hole) = if p.1 - p.0 >= q.1 - q.0 { (p, q) } else { (q, p) };
        // 孔在下半截（符头），干占着上半截
        if hole.1 <= outer.1 && hole.0 >= outer.0 + 0.5 * (outer.1 - outer.0) {
            *unit = NoteType::Half;
        }
    }
}

/// 渲染图上 `r` 里打头的那块墨是不是空心带干的音符：竖长、被墨围住的白孔全在下半截。
fn opens_with_half(g: &Gray, r: &Rect) -> bool {
    let (x0, x1) = (r.x.max(0.0) as usize, (r.right().max(0.0) as usize).min(g.w));
    let (y0, y1) = ((r.y - 0.25 * r.h).max(0.0) as usize, ((r.bottom() + 0.25 * r.h).max(0.0) as usize).min(g.h));
    // 沾一点灰就算墨：细小音符的轮廓线不到一像素宽，按半灰切会断开、孔漏成外面
    let ink = |x: usize, y: usize| g.data[y * g.w + x] < HAIR_GRAY;
    let col = |x: usize| (y0..y1).any(|y| ink(x, y));
    let Some(a) = (x0..x1).find(|&x| col(x)) else { return false };
    let b = (a..x1).find(|&x| !col(x)).unwrap_or(x1);
    let row = |y: usize| (a..b).any(|x| ink(x, y));
    let (Some(t), Some(d)) = ((y0..y1).find(|&y| row(y)), (y0..y1).rev().find(|&y| row(y))) else { return false };
    let (w, h) = (b - a, d + 1 - t);
    if (h as f64) < 1.5 * w as f64 {
        return false;
    }
    // 从框外一圈的白灌进来，灌不到的白就是孔
    let (pw, ph) = (w + 2, h + 2);
    let mut out = vec![false; pw * ph];
    let mut st = vec![(0usize, 0usize)];
    out[0] = true;
    while let Some((x, y)) = st.pop() {
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx >= pw || ny >= ph || out[ny * pw + nx] {
                continue;
            }
            if (1..=w).contains(&nx) && (1..=h).contains(&ny) && ink(a + nx - 1, t + ny - 1) {
                continue;
            }
            out[ny * pw + nx] = true;
            st.push((nx, ny));
        }
    }
    let holes: Vec<usize> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|&(x, y)| !out[(y + 1) * pw + x + 1] && !ink(a + x, t + y)).map(|(_, y)| y).collect();
    !holes.is_empty() && holes.iter().all(|&y| 2 * y >= h)
}

/// 渲染图上把一组轮廓盖住的地方涂白（扫描线求交，奇偶填充；左右上下各让出一像素的抗锯齿边）。
fn erase_rings(g: &mut Gray, rings: &[Vec<(f64, f64)>], r: &Rect) {
    let (y0, y1) = ((r.y - 1.0).max(0.0) as usize, ((r.bottom() + 2.0).max(0.0) as usize).min(g.h));
    for y in y0..y1 {
        for dy in [-0.5, 0.5, 1.5] {
            let v = y as f64 + dy;
            let mut xs: Vec<f64> = Vec::new();
            for ring in rings {
                for (i, &p) in ring.iter().enumerate() {
                    let q = ring[(i + 1) % ring.len()];
                    if (p.1 <= v) != (q.1 <= v) {
                        xs.push(p.0 + (v - p.1) / (q.1 - p.1) * (q.0 - p.0));
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for c in xs.chunks_exact(2) {
                let (a, b) = ((c[0] - 1.0).max(0.0) as usize, ((c[1] + 1.0).max(0.0).ceil() as usize).min(g.w));
                for x in a..b {
                    g.data[y * g.w + x] = 255;
                }
            }
        }
    }
}

/// 从渲染图（与工作坐标对齐）裁一段字的条送 OCR，字位折回工作坐标。
fn reread_strip(g: &Gray, ocr: &dyn DigitReader, r: &Rect) -> Option<Vec<Ch>> {
    let pad = (r.h * 0.25).max(3.0);
    let (x0, y0) = ((r.x - pad).max(0.0) as usize, (r.y - pad).max(0.0) as usize);
    let (x1, y1) = (((r.right() + pad) as usize).min(g.w), ((r.bottom() + pad) as usize).min(g.h));
    if x1 <= x0 + 2 || y1 <= y0 + 2 {
        return None;
    }
    let mut s = Gray::new(x1 - x0, y1 - y0, 255);
    for y in y0..y1 {
        s.data[(y - y0) * s.w..(y - y0 + 1) * s.w].copy_from_slice(&g.data[y * g.w + x0..y * g.w + x1]);
    }
    let out: Vec<Ch> = read_spaced(&s, ocr)?.into_iter().map(|c| Ch { ch: c.ch, x0: c.x0 + x0 as f64, x1: c.x1 + x0 as f64 }).collect();
    (!out.is_empty()).then_some(out)
}

/// 读一条灰度图：逐字（条内像素坐标），按条里的空白列补词间空格（OCR 不出空格；与位图页眉同一份 `recover_spaces`）。
fn read_spaced(s: &Gray, ocr: &dyn DigitReader) -> Option<Vec<Ch>> {
    let got = ocr.read_line(s)?;
    let w = s.w as f64;
    let out = spread_all(got.iter().map(|c| (c.ch.as_str(), c.x0, c.x1)), |r| r * w, |ch| (!ch.is_whitespace()).then_some(ch));
    let ink = |x: usize, y: usize| s.data[y * s.w + x] < INK_GRAY;
    let col = |x: usize| (0..s.h).any(|y| ink(x, y));
    let Some(bi) = box_ink(0, s.w as i64, 0, s.h as i64, |x| col(x as usize), |y| (0..s.w).any(|x| ink(x, y as usize))) else { return Some(out) };
    Some(recover_spaces(&out, &bi.blanks, bi.height, bi.left, bi.right))
}

/// 谱面大图以外的小图按行拼条（各取原分辨率、最近邻、重叠取深的）送 OCR，读出的字折回工作坐标。
fn tile_chars(vp: &VecPage, tiles: &[PageImage], ocr: &dyn DigitReader) -> Vec<TC> {
    let mut order: Vec<&PageImage> = tiles.iter().collect();
    order.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
    // 成行：每行 (并起来的页上框, 块)
    let mut rows: Vec<(Rect, Vec<&PageImage>)> = Vec::new();
    for t in order {
        let r = t.rect;
        let fit = rows.iter_mut().find(|(u, _)| {
            let ov = r.bottom().min(u.bottom()) - r.y.max(u.y);
            ov >= TILE_OVERLAP * r.h.min(u.h) && r.x - u.right() <= TILE_GAP * r.h.max(u.h) && r.right() >= u.x
        });
        match fit {
            Some((u, ts)) => {
                let (x0, y0) = (u.x.min(r.x), u.y.min(r.y));
                *u = Rect::new(x0, y0, u.right().max(r.right()) - x0, u.bottom().max(r.bottom()) - y0);
                ts.push(t);
            }
            None => rows.push((r, vec![t])),
        }
    }
    let mut out = Vec::new();
    for (u, ts) in rows {
        // 每点几像素：取各块里最细的
        let k = ts.iter().map(|t| t.w as f64 / t.rect.w).fold(0.0, f64::max);
        let pad = 0.25 * u.h;
        let (ox, oy) = (u.x - pad, u.y - pad);
        let (w, h) = (((u.w + 2.0 * pad) * k).ceil() as usize, ((u.h + 2.0 * pad) * k).ceil() as usize);
        if w < 4 || h < 4 || w > 20000 {
            continue;
        }
        let mut g = Gray::new(w, h, 255);
        for t in &ts {
            let (sx, sy) = (t.w as f64 / t.rect.w, t.h as f64 / t.rect.h);
            let (xa, ya) = (((t.rect.x - ox) * k).floor().max(0.0) as usize, ((t.rect.y - oy) * k).floor().max(0.0) as usize);
            let (xb, yb) = ((((t.rect.right() - ox) * k).ceil() as usize).min(w), (((t.rect.bottom() - oy) * k).ceil() as usize).min(h));
            for y in ya..yb {
                let v = ((((y as f64 + 0.5) / k + oy - t.rect.y) * sy) as usize).min(t.h - 1);
                for x in xa..xb {
                    let q = ((((x as f64 + 0.5) / k + ox - t.rect.x) * sx) as usize).min(t.w - 1);
                    let p = &mut g.data[y * w + x];
                    *p = (*p).min(t.gray[v * t.w + q]);
                }
            }
        }
        let Some(got) = read_spaced(&g, ocr) else { continue };
        let ur = vp.rect_of(&u);
        let size = ur.h;
        let base = ur.bottom() - TILE_DESC * size;
        // 条内像素 → 工作坐标
        let to = |x: f64| (x / k + ox - vp.origin.0) * vp.scale;
        for c in got {
            let (x0, x1) = (to(c.x0), to(c.x1));
            let space = c.ch == ' ';
            out.push(TC { read: true, gen: space, bad: false, ch: c.ch, rect: Rect::new(x0, ur.y, (x1 - x0).max(0.1), ur.h), base, size, space });
        }
    }
    out
}

/// 文字层的数（连着的阿拉伯数字并成一个，基线相同、字缝不过半个字号）与外框（工作坐标）：多小节休止上方的小节数之类。
/// 音乐字体的数字也收（Sibelius 的小节数用 Opus 的拍号数字字形印）；拍号数字在谱表里，用的地方按位置筛。
pub fn numbers(vp: &VecPage) -> Vec<(u32, Rect)> {
    let mut out: Vec<(u32, Rect, f64, f64)> = Vec::new();
    for c in vp.chars.iter().filter(|c| !c.generated) {
        let Some(d) = char::from_u32(c.unicode).and_then(|ch| ch.to_digit(10)) else { continue };
        let r = vp.rect_of(&c.bbox);
        let (base, size) = ((c.origin.1 - vp.origin.1) * vp.scale, c.size_scaled * vp.scale);
        match out.last_mut() {
            Some((n, u, b, sz)) if (*b - base).abs() <= SAME_BASE * *sz && r.x - u.right() <= 0.5 * *sz && r.x >= u.x => {
                *n = *n * 10 + d;
                *u = Rect::new(u.x, u.y.min(r.y), r.right() - u.x, u.bottom().max(r.bottom()) - u.y.min(r.y));
            }
            _ => out.push((d, r, base, size)),
        }
    }
    out.into_iter().map(|(n, r, _, _)| (n, r)).collect()
}
