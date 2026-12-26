//! 页眉：标题、副标题、署名、曲号、调号、拍号、速度与谱后脚注。
use super::*;

/// 标题中间留了大空当、det 框成两截的（青年诗歌 150B「忘記背后　直奔標杆」，左截被当成标题左边的署名）：
/// 页眉里最大一号的两框、都是汉字、同排（竖向交叠八成以上）、等高（相差一成五以内）、隔不过一个字高，并成一行（照原图不加空格）。
pub(super) fn merge_split_title(rest: &mut Vec<WordLine>) {
    let max_h = rest.iter().map(|l| l.h).fold(0.0, f64::max);
    let big = |l: &WordLine| l.h >= max_h * 0.85 && l.text.trim().chars().count() >= 2 && l.text.trim().chars().all(is_han);
    loop {
        let mut hit = None;
        'find: for i in 0..rest.len() {
            for j in 0..rest.len() {
                let (a, b) = (&rest[i], &rest[j]);
                if i == j || !big(a) || !big(b) || b.x <= a.x {
                    continue;
                }
                let ov = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
                let gap = b.x - (a.x + a.w);
                if ov >= a.h.min(b.h) * 0.8 && (a.h - b.h).abs() <= a.h.max(b.h) * 0.15 && gap >= 0.0 && gap <= a.h.max(b.h) {
                    hit = Some((i, j));
                    break 'find;
                }
            }
        }
        let Some((i, j)) = hit else { break };
        let b = rest.remove(j);
        let a = &mut rest[if j < i { i - 1 } else { i }];
        a.text = format!("{}{}", a.text.trim(), b.text.trim());
        let (x1, y1) = ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h));
        a.y = a.y.min(b.y);
        a.w = x1 - a.x;
        a.h = y1 - a.y;
    }
}

/// 单字符路读出的音名组：可带前后升降号。
/// 和弦行里的跳转记号：只认写全的（`Fine`、D 后带点的 `D.C.` / `D. C`），宽松写法在和弦行多是连写和弦的误检（`G/D C` → `DC`）。
pub(super) static CHORD_ROW_JUMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"D\s*\.\s*[CS]\b\.?|Fine(?:[^a-z]|$)").unwrap());
/// 段落方框里的英文段落词。不用 `omr-core` `text::chords` 里同名的那份：那份是切和弦前要抹掉的词，多收 `fine`
/// （`Fine` 在这里是跳转记号，另由 [`CHORD_ROW_JUMP`] 认，收进来会被当成段落名记下）。
pub(super) static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(intro|verse|chorus|pre-?chorus|bridge|coda|outro|ending|interlude|solo|refrain|tag)\d*").unwrap());
/// 中文段名「(副歌)」：带括号的、或整块只有这两个字的。不用 `text::chords` 里同名的那份：那份收全部中文段落名、括号可缺，
/// 只为切和弦前抹掉；这里认到就记成「(副歌)」，别的段名、正文里夹着的「副歌」二字都不能算。
pub(super) static CN_SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[（(]\s*副\s*歌\s*[)）]|^[\s（(【\[]*副\s*歌[\s)）】\]：:]*$").unwrap());
/// 力度记号（相邻两个常读成一块：`mfdim.`）。
pub(super) static DYN_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)cresc|dim|ppp|pp|p|mp|mf|fff|ff|f").unwrap());
pub(super) static KEY_GLYPHS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([b#♭♯]?)\s*([A-Ga-g])\s*([b#♭♯]?)$").unwrap());
pub(super) static METER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d{1,2})\s*[/／]\s*(16|2|4|8)").unwrap());
/// 标题框开头的曲号：数字后面直接接汉字曲名。
pub(super) static TITLE_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{1,4})\s*[.．、]?\s*([一-鿿].*)$").unwrap());
/// 书眉：书名后接曲号（`青年诗歌—015`），或曲号在前、隔着破折号接书名（`060—青年诗歌`；不带破折号的「1942我们是一家人」是曲号加曲名）。曲号去掉前导零。
pub(super) static BOOK_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:[一-鿿]{2,8}\s*[—\-－–_]*\s*0*(\d{1,4})|0*(\d{1,4})\s*[—\-－–_]+\s*[一-鿿]{2,8})\s*$").unwrap());
/// 页眉一框末尾（或开头）粘着的页码（选本诗歌 712「宝血的洗净　13」「救主耶稣　1」：det 把书眉与页码框成一行）：
/// 框贴着页面左右外缘（外侧一成半以内），外缘那头是一到三位数字（四位的是年份，「合译1932」），与里头的汉字隔着一个字宽上下的空当。去掉页码。
pub(super) fn strip_page_number(chars: &mut Vec<Ch>, b: &Rect, page_w: f64) {
    let solid: Vec<usize> = (0..chars.len()).filter(|&i| chars[i].ch != ' ').collect();
    let hw: Vec<f64> = solid.iter().map(|&i| &chars[i]).filter(|c| is_han(c.ch)).map(|c| c.x1 - c.x0).collect();
    if hw.len() < 2 {
        return;
    }
    let cw = median(&hw, 0.0);
    let run = |idx: &mut dyn Iterator<Item = &usize>| idx.take_while(|&&i| chars[i].ch.is_ascii_digit()).count();
    // 右缘：末尾的数字段
    if b.x + b.w >= page_w * 0.85 {
        let n = run(&mut solid.iter().rev());
        if (1..=3).contains(&n) && n < solid.len() {
            let (d0, prev) = (solid[solid.len() - n], solid[solid.len() - n - 1]);
            if is_han(chars[prev].ch) && chars[d0].x0 - chars[prev].x1 >= cw * 0.8 {
                chars.truncate(prev + 1);
                return;
            }
        }
    }
    // 左缘：开头的数字段
    if b.x <= page_w * 0.15 {
        let n = run(&mut solid.iter());
        if (1..=3).contains(&n) && n < solid.len() {
            let (d1, next) = (solid[n - 1], solid[n]);
            if is_han(chars[next].ch) && chars[next].x0 - chars[d1].x1 >= cw * 0.8 {
                chars.drain(..next);
            }
        }
    }
}

/// 页码紧贴书名、没有破折号的书眉（「018青年诗歌」）：只在框缩在页面一侧、位置在标题上部时才算（与「277从前所珍爱」这种曲号前缀同形）。
pub(super) static RUNNING_HEAD_NODASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\d{1,4}\s*[一-鿿]{2,8}\s*$").unwrap());
/// 署名末尾紧贴汉字的年份（可带「-」接卒年）。
pub(super) static CREDIT_YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([一-鿿])(\d{4}(?:\s*[-–—]\s*\d{4})?)\s*$").unwrap());
pub(super) static AMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*&\s*").unwrap());
/// 署名末尾的职能词组（「词曲」「作词、作曲」「译」）：1 是前面的名字。
pub(super) static CREDIT_ROLE_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*?[^\s：:])((?:[作編编]?[詞词曲譯译])(?:\s*[、，,/／]?\s*(?:[作編编]?[詞词曲譯译]))*)\s*$").unwrap());
pub(super) static BRACKET_NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\[［【].*[\]］】]$").unwrap());
pub(super) static BRACKET_OPEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([\[［])\s*").unwrap());
pub(super) static BRACKET_CLOSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*([\]］])$").unwrap());
pub(super) static NAME_YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([A-Za-z])\((\d{4})\)").unwrap());
/// 谱后横贯版心的细横线（附段与注释之间的分隔线）：末行谱之下、长过页宽四成、不比一笔厚，且线下还有字行。回线底 y。
pub(super) fn foot_rule(ink: &Ink, rows: &[RowFrame], lines: &[(i64, i64)], hh: f64) -> Option<i64> {
    let w = ink.w() as i64;
    let ya = rows.last()?.bottom_at(w as f64 / 2.0).ceil() as i64 + 1;
    crate::notes::hlines(ink, 0, w, ya.max(0), ink.h() as i64, w * 2 / 5)
        .into_iter()
        .filter(|l| ((l.y1 - l.y0 + 1) as f64) <= (hh * 0.2).max(2.0) && lines.iter().any(|t| t.0 > l.y1))
        .map(|l| l.y1)
        .min()
}

/// 题号标签「(18)」：选本诗歌一页的注释按曲分块，块首记本曲题号（前一首的注可能续到这一页）。
pub(super) static FOOT_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[(（]\s*(\d{1,3})\s*[)）]").unwrap());

/// 分隔线下的注释各行 → 一条条注：按题号标签分块，块内各行连读，在块首与句末（。；！？及右括号）之后的「N.」处切成一条条；
/// 块首那条保留题号标签（别首的注也照记，靠标签分）。汉字间的空格去掉、贴着汉字的半角标点改全角。
pub(crate) fn footnote_items(lines: &[String]) -> Vec<String> {
    let mut blocks: Vec<(String, String)> = Vec::new();
    for l in lines {
        let t = l.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(m) = FOOT_TAG.captures(t) {
            blocks.push((format!("({})", &m[1]), t[m.get(0).unwrap().end()..].trim_start().to_string()));
            continue;
        }
        match blocks.last_mut() {
            Some((_, b)) => {
                if b.chars().last().is_some_and(|c| c.is_ascii_alphanumeric()) && t.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) {
                    b.push(' ');
                }
                b.push_str(t);
            }
            None => blocks.push((String::new(), t.to_string())),
        }
    }
    let wide = |c: char| is_han(c) || ('\u{3000}'..='\u{303f}').contains(&c) || ('\u{ff00}'..='\u{ffef}').contains(&c);
    let mut out = Vec::new();
    for (tag, body) in blocks {
        let cs: Vec<char> = body.chars().collect();
        let mut t: Vec<char> = Vec::with_capacity(cs.len());
        for (i, &c) in cs.iter().enumerate() {
            let prev = t.last().copied();
            let next = cs.get(i + 1).copied();
            if c == ' ' && prev.is_some_and(wide) && next.is_some_and(wide) {
                continue;
            }
            let full = match c {
                ':' => Some('：'),
                ';' => Some('；'),
                ',' => Some('，'),
                '?' => Some('？'),
                '!' => Some('！'),
                _ => None,
            };
            match full {
                Some(f) if prev.is_some_and(|p| is_han(p) || ")）".contains(p)) || next.is_some_and(is_han) => t.push(f),
                _ => t.push(c),
            }
        }
        // 条号：块首或句末之后的一两位数字跟一个点，点后不是数字（「(约十八 1、2)」「诗四十 12)」不切）
        let mut cuts = vec![0usize];
        for i in 1..t.len() {
            if !t[i].is_ascii_digit() || t[i - 1].is_ascii_digit() || !"。；！？)）".contains(t[i - 1]) {
                continue;
            }
            let d = t[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            if d <= 2 && t.get(i + d).is_some_and(|c| ".．".contains(*c)) && t.get(i + d + 1).is_some_and(|c| !c.is_ascii_digit()) {
                cuts.push(i);
            }
        }
        cuts.push(t.len());
        for (k, w) in cuts.windows(2).enumerate() {
            let item = t[w[0]..w[1]].iter().collect::<String>().trim().to_string();
            if !item.is_empty() {
                out.push(if k == 0 { format!("{tag}{item}") } else { item });
            }
        }
    }
    out
}

/// 谱后的注：行首「注：」「(注:」（OCR 偶把冒号读成分号）。
pub(super) static FOOTNOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[(（]?注\s*[:：;；]").unwrap());
/// 速度前的音符带附点：`♩.=`、`J.=`（rec 把四分音符读成 J、d）。
pub(super) static DOTTED_BEAT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[♩♪Jjd]\s*[.．·•]\s*[=＝]").unwrap());
pub(super) static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{1,4})\s*[.．、]?\s*$").unwrap());

/// 调名 → 五度圈位置。
pub(super) fn fifths_of(letter: char, alter: i32) -> i32 {
    let base = match letter.to_ascii_uppercase() {
        'C' => 0,
        'G' => 1,
        'D' => 2,
        'A' => 3,
        'E' => 4,
        'B' => 5,
        _ => -1,
    };
    base + alter * 7
}

/// `[x0, x1)` × 行 `[y0, y1]` 里的墨是别行的字露进来的：落在行里的墨，属于块心在行外的字身（够半行高、不过一行半高）的比块心在行里的多。
/// 贯穿几行的竖线（连谱号、小节线）不算哪一行的字；块按外框估行内的墨。
pub(super) fn spills_in(ink: &Ink, slope: f64, (x0, x1): (f64, f64), (y0, y1): (i64, i64), one: f64) -> bool {
    let mid = ink.w() as f64 / 2.0;
    let (y0, y1) = (y0 as f64, y1 as f64 + 1.0);
    let (mut own, mut foreign) = (0.0, 0.0);
    for k in ink.comps() {
        let off = slope * (k.cx - mid);
        let (ka, kb) = (k.rect.y - off, k.rect.bottom() - off);
        if k.rect.right() <= x0 || k.rect.x >= x1 || kb <= y0 || ka >= y1 || k.rect.h > one * 1.6 {
            continue;
        }
        let inside = k.area * ((kb.min(y1) - ka.max(y0)) / k.rect.h).clamp(0.0, 1.0);
        let cy = k.cy - off;
        if cy >= y0 && cy <= y1 {
            own += inside;
        } else if k.rect.h >= one * 0.5 {
            foreign += inside;
        }
    }
    foreign > own
}

/// 整行是一组圆括号括着的说明，里头带数字或星号（`(4个*小节第3拍和弦可挪至第2.5拍)`）：歌词括起来的（`(哈利路亚)`）不带这些。
pub(super) fn paren_note(text: &str) -> bool {
    let t = text.trim();
    let (Some(a), Some(z)) = (t.chars().next(), t.chars().last()) else { return false };
    if t.chars().count() < 3 {
        return false;
    }
    let inner = &t[a.len_utf8()..t.len() - z.len_utf8()];
    "(（".contains(a) && ")）".contains(z) && !inner.contains([')', '）', '(', '（']) && inner.chars().any(|c| c.is_ascii_digit() || c == '*')
}

/// 页眉：首行谱以上。DBNet 检出文本行，逐行读字；调号、拍号、速度、曲号按内容认，其余交 `omr-core::text` 分标题与署名。
/// 整行是表情记号：括号里的说明（`（合唱）`）去掉后，各词都是小节号、力度或速度表情术语（`poco rit.`、`a tempo`），且至少有一个力度或术语。
pub(super) fn expression_line(text: &str) -> bool {
    let mut depth = 0;
    let rest: String = text
        .chars()
        .map(|c| {
            if "(（".contains(c) {
                depth += 1;
            }
            let r = if depth > 0 { ' ' } else { c };
            if ")）".contains(c) && depth > 0 {
                depth -= 1;
            }
            r
        })
        .collect();
    let toks: Vec<&str> = rest.split_whitespace().collect();
    let marked = |t: &str| words::dynamic(t).is_some() || words::has_term(t);
    toks.iter().any(|t| marked(t)) && toks.iter().all(|t| t.chars().all(|c| c.is_ascii_digit()) || marked(t) || *t == "a")
}

/// 页眉区的一框是不是力度：去掉括号里的说明（`(女声)`）后剩下的是力度记号，或只是一两三个小写字母（斜体力度常读错一个字母：`mf`→`mt`）。
pub(super) fn head_dynamic(text: &str) -> bool {
    let mut depth = 0;
    let rest: String = text
        .chars()
        .filter(|&c| {
            if "(（".contains(c) {
                depth += 1;
            }
            let keep = depth == 0 && !c.is_whitespace();
            if ")）".contains(c) && depth > 0 {
                depth -= 1;
            }
            keep
        })
        .collect();
    !rest.is_empty() && (words::dynamic(&rest).is_some() || (rest.chars().count() <= 3 && rest.chars().all(|c| c.is_ascii_lowercase())))
}

/// 页眉：首行谱以上 DBNet 检行、逐行读字，按内容认调号（`1=bB`、`D4/4`、中文调名 [`bare_key`]、与拍号同排的光调名字母）、
/// 拍号、节拍器、纯数字曲号；叠排拍号按「上下两个等高数字、横向对齐」另认（分子读成 8 的按 3，分母只认 2 的幂）；
/// 其余交 `omr-core::text::header` 分标题与署名，印在标题左边、不低于标题的署名记左上。
/// 首行谱头顶三个字号以内的和弦行、力度（[`head_dynamic`]）不进页眉；节拍器后连印的汉字表情只取前段认速度。
pub fn header(ink: &Ink, rows: &[RowFrame], num_h: f64, ocr: &CachedOcr, score: &mut RecognizedScore) {
    let w = ink.w() as f64;
    let top = rows[0].top_at(w / 2.0);
    let HeadBoxes { lines, key_alone_boxes, line_chars } = read_boxes(ink, ocr, top, num_h);
    let lines = join_boxes(ink, ocr, lines);
    let mut lines = split_key_tail(lines);
    extend_spaced_title(ink, ocr, num_h, &mut lines);
    let Sorted { mut rest, mut number, key_found, meter_bands, mixed_word } = sort_lines(ink, lines, num_h, score);
    if !key_found {
        key_beside_meter(&mut rest, &key_alone_boxes, &meter_bands, score);
    }
    stacked_meter(ink, top, num_h, ocr, score);
    // 「混合拍」与调号、速度挤在一框（迦南 1727），拍号是竖排叠印另行读出的
    if mixed_word && score.meters.len() >= 2 && score.meter_note.is_none() {
        score.meter_note = Some("混合拍".into());
    }
    take_bracket_notes(&mut rest, score);
    merge_split_title(&mut rest);
    let title = title_and_credits(ink, &rest, w, &mut number, score);
    attach_region_chars(score, &line_chars);
    space_title(score);
    space_credits(ink, score);
    // det 连「1=」那一行都漏了（迦南 1775 只框出标题、赞美诗歌 946 只框出「bE」）：回连通块里按字形找
    if !key_found {
        let (x_max, y_min) = title.map_or((w / 2.0, 0.0), |t| (t.0 + t.2 / 2.0, t.1));
        if let Some(f) = key_by_glyphs(ink, ocr, x_max, y_min, top - num_h * 0.1, num_h) {
            score.fifths = f;
            score.minor = false;
            score.key = key_name(f);
        }
    }
}

/// 页眉区 det 框逐框读出的行。
pub(super) struct HeadBoxes {
    lines: Vec<WordLine>,
    /// 首行谱头顶上、整框只是个调名的（当和弦行跳过的，留着看是不是与拍号同排的调号）。
    key_alone_boxes: Vec<WordLine>,
    /// 各 det 框的逐字中心（页眉区按框找回来挂 `chars`）。
    line_chars: Vec<(Rect, Vec<crate::result::RegionChar>)>,
}

/// 首行谱以上 DBNet 检行、逐框读字；首行谱头顶上的和弦行、力度不收。
pub(super) fn read_boxes(ink: &Ink, ocr: &CachedOcr, top: f64, num_h: f64) -> HeadBoxes {
    let w = ink.w() as f64;
    let zone = Rect::new(0.0, 0.0, w, (top - num_h * 0.3).max(1.0));
    let crop = ink.strip(&zone, 0);
    let boxes = crate::read::detect(ink, ocr, &crate::read::strip_frame(&zone, 0), || crop.clone()).unwrap_or_default();
    let mut lines: Vec<WordLine> = Vec::new();
    let mut key_alone_boxes: Vec<WordLine> = Vec::new();
    let mut line_chars: Vec<(Rect, Vec<crate::result::RegionChar>)> = Vec::new();
    let none = Claims::new(ink, std::iter::empty());
    for b in boxes {
        if b.h < num_h * 0.35 {
            continue;
        }
        let strip = ink.strip(&b, 0);
        let Ok(got) = crate::read::line(ink, ocr, &crate::read::strip_frame(&b, 0), || strip.clone()) else { continue };
        // 补词间空格（rec 不吐空格，`YouhavemadeapromisetotheLord`）：按框里的空白列；署名里名字与职能词之间的空当照谱面补
        let sw = strip.w as f64;
        let chars = spread_all(got.iter().map(|c| (c.ch.as_str(), c.x0, c.x1)), |r| b.x + r * sw, |c| Some(fold(c)));
        let mut chars = box_spaces(ink, &none, &b, &chars);
        strip_page_number(&mut chars, &b, w);
        let mut text: String = chars.iter().map(|c| c.ch).collect();
        if CREDIT_ROLE.is_match(&text) {
            text = han_gaps(&chars, b.h);
        }
        if std::env::var("OMR_JP_DEBUG").is_ok() {
            eprintln!("页眉 {:.0},{:.0} {:.0}x{:.0}: {text}", b.x, b.y, b.w, b.h);
        }
        // 首行谱头顶上的和弦行不是页眉
        // 调名紧跟拍号的（「Em4/4」「Em 3/4」）是调号拍号，不是和弦
        if top - (b.y + b.h) <= num_h * 3.0 && chords::is_annotation_line(&text) && !(KEY_BARE.is_match(&text) && METER.is_match(&text)) {
            // 整框只是个调名的先留着：与拍号同排的是调号（青年诗歌 204「F」…「4/4（轻快）」），不是和弦
            if KEY_ALONE.captures(&text).is_some_and(|c| bare_key(&c).is_some()) {
                key_alone_boxes.push(WordLine { text, x: b.x, y: b.y, w: b.w, h: b.h });
            }
            continue;
        }
        // 紧贴首行谱头顶的力度（「mf」读成「mt」、「(女声)mf」，issue 41）：括号里的声部说明去掉后只剩力度或两三个小写字母，是谱里的记号不是署名
        if top - (b.y + b.h) <= num_h * 3.0 && head_dynamic(&text) {
            continue;
        }
        if !text.trim().is_empty() {
            line_chars.push((Rect::new(b.x, b.y, b.w, b.h), chars.iter().filter(|c| c.ch != ' ').map(|c| crate::result::RegionChar { text: c.ch.to_string(), cx: c.cx() }).collect()));
            lines.push(WordLine { text, x: b.x, y: b.y, w: b.w, h: b.h });
        }
    }
    HeadBoxes { lines, key_alone_boxes, line_chars }
}

/// det 把一行切成几框的（「祂來」|「過」、「泥土音乐《脚步》」|「（2007）」）：同高、同一横排、挨着的并回一行。
/// 两截汉字中间隔着一道 det 没框进来的破折号（「经历基督」——「作牧人」）的也并，补上「——」。
pub(super) fn join_boxes(ink: &Ink, ocr: &CachedOcr, mut lines: Vec<WordLine>) -> Vec<WordLine> {
    lines.sort_by(|a, b| a.x.total_cmp(&b.x));
    recover_lone_surname(ink, ocr, &mut lines);
    join_letter_spaced(&mut lines);
    let mut joined: Vec<WordLine> = Vec::new();
    for l in lines {
        let mut dashed = false;
        let mut sep = "";
        let hit = joined.iter_mut().find(|j| {
            let ov = (j.y + j.h).min(l.y + l.h) - j.y.max(l.y);
            let hh = j.h.min(l.h);
            let gap = l.x - (j.x + j.w);
            // 两框横向交叠一大截（窄框宽的四分之一以上）的是 det 把一行切开（个人上传 7606「同」57 高、「伴」的框撑到 74），不比高差；
            // 矮框的竖中线落在高框里就算同排。只擦着边的不算（赞美诗歌1384 942 署名框右端伸进标题框 53px，占署名框一成）
            let lapped = -gap >= j.w.min(l.w) * 0.25 && {
                let (ay, ah, by, bh) = if j.h <= l.h { (j.y, j.h, l.y, l.h) } else { (l.y, l.h, j.y, j.h) };
                let cy = ay + ah / 2.0;
                cy >= by && cy <= by + bh
            };
            let same_row = ov >= hh * 0.6 && ((j.h - l.h).abs() <= hh * 0.3 || lapped) && !NUMBER.is_match(&j.text) && !NUMBER.is_match(&l.text);
            // 切开的框是叠着或贴着的（隔开的是两行字：曲号与标题、署名与副标题）
            if same_row && gap <= hh * 0.1 && gap >= -hh {
                return true;
            }
            // 西文标题词距拉得宽、det 在词间切开的（泥土音乐 101「Say」|「Yes to Jesus」，两框间隔约四分之一字高，与框内词距相当）：
            // 两边挨着的都是字母、空当不过半个字高的是同一行，并回时补空格
            if same_row && gap > 0.0 && gap <= hh * 0.5 && j.text.trim_end().chars().last().is_some_and(|c| c.is_ascii_alphabetic()) && l.text.trim_start().chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                return true;
            }
            // 两字名中间空一格（与三字名对齐，「田　汉作词」「聂　耳作曲」，issue 47）：det 把姓单框出来。
            // 左框是一个汉字、右框以职能词收尾、中间空当不过一字半的，是同一条署名
            if same_row && gap > 0.0 && gap <= hh * 1.5 && j.text.trim().chars().count() == 1 && j.text.trim().chars().all(is_han) && l.text.trim().chars().all(is_han) && ends_with_role(&l.text) {
                return true;
            }
            // 两字署名撑开与别行对齐（「词：道　　新」「曲：华　　章」下面是「制谱：心的归回文」）：名字的头一字贴着冒号、
            // 末一字单成一框，空当两三字。冒号后只有一个汉字的不成人名，同排再来一个单字就是它的下半截
            if same_row && gap > 0.0 && gap <= hh * 3.0 && ROLE_ONE_CHAR.is_match(&j.text) && l.text.trim().chars().count() == 1 && l.text.trim().chars().all(is_han) {
                return true;
            }
            // 署名后面紧跟一框只有职能词的（沧海一声笑「黄霑作词」|「作曲」）：det 没框进来的顿号照补
            if same_row && gap > 0.0 && gap <= hh * 1.5 && ends_with_role(&j.text) && ROLE_ONLY.is_match(&l.text) {
                if !l.text.trim_start().starts_with(['、', '，', ',', '/', '／']) && {
                    let (xa, xb) = ((j.x + j.w).ceil() as i64 + 1, l.x.floor() as i64 - 1);
                    let (ya, yb) = (j.y.max(l.y).round() as i64, (j.y + j.h).min(l.y + l.h).round() as i64);
                    (xa..=xb).any(|x| (ya..=yb).any(|y| ink.at(x, y)))
                } {
                    sep = "、";
                }
                return true;
            }
            dashed = same_row && gap > hh * 0.3 && gap <= hh * 3.0 && j.text.chars().last().is_some_and(is_han) && l.text.chars().next().is_some_and(is_han) && dash_between(ink, j.x + j.w, l.x, j.y.max(l.y), (j.y + j.h).min(l.y + l.h));
            dashed
        });
        match hit {
            Some(j) => {
                let latin = j.text.chars().last().is_some_and(|c| c.is_ascii_alphanumeric()) && l.text.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
                j.text = format!("{}{}{}", j.text, if dashed { "——" } else if latin { " " } else { sep }, l.text);
                let (x1, y1) = ((j.x + j.w).max(l.x + l.w), (j.y + j.h).max(l.y + l.h));
                j.y = j.y.min(l.y);
                j.w = x1 - j.x;
                j.h = y1 - j.y;
            }
            None => joined.push(l),
        }
    }
    joined
}

/// det 把署名与紧跟着的调号框成一行（「作词：托普雷迪1=bB 3」）：在「1=」处切成两行，左段汉字、右段调号各归各的。
pub(super) fn split_key_tail(joined: Vec<WordLine>) -> Vec<WordLine> {
    let mut lines: Vec<WordLine> = Vec::new();
    for l in joined {
        let cut = l.text.find("1=").or_else(|| l.text.find("1＝")).filter(|&k| k > 0 && l.text[..k].chars().any(is_han));
        match cut {
            Some(k) => {
                let n = l.text.chars().count() as f64;
                let nk = l.text[..k].chars().count() as f64;
                let xk = l.x + l.w * nk / n;
                lines.push(WordLine { text: l.text[..k].trim().to_string(), x: l.x, y: l.y, w: xk - l.x, h: l.h });
                lines.push(WordLine { text: l.text[k..].to_string(), x: xk, y: l.y, w: l.x + l.w - xk, h: l.h });
            }
            None => lines.push(l),
        }
    }
    lines
}

/// 页眉各行按内容分拣后剩下的：交给标题署名分类的行与认出的曲号等。
pub(super) struct Sorted {
    rest: Vec<WordLine>,
    /// 曲号（文字, 框中心 x, 框高）。
    number: Option<(String, f64, f64)>,
    key_found: bool,
    /// 认出拍号的行的纵向范围。
    meter_bands: Vec<(f64, f64)>,
    /// 有一行带着「混合拍」。
    mixed_word: bool,
}

/// 逐行认书眉、调号、拍号、速度、曲号，认出的记进 `score`，其余留给标题署名分类。
pub(super) fn sort_lines(ink: &Ink, lines: Vec<WordLine>, num_h: f64, score: &mut RecognizedScore) -> Sorted {
    // 曲号不比标题小多少（拍号的分子、速度数字小得多）
    // 调号框不算（竖排叠印的拍号、速度挤进调号框，把框撑到两排字高：迦南 1727 的 90 比曲号 46 高出一倍）
    let max_h = lines.iter().filter(|l| !KEY.is_match(&l.text)).map(|l| l.h).fold(0.0, f64::max);
    // 标题：不是书眉、曲号的行里最大的那行
    let pw = ink.w() as f64;
    let one_side = |l: &WordLine| l.x + l.w < pw / 2.0 || l.x > pw / 2.0;
    let plain = || lines.iter().filter(|l| !BOOK_NUMBER.is_match(&l.text) && !NUMBER.is_match(&l.text) && !(RUNNING_HEAD_NODASH.is_match(&l.text) && one_side(l)));
    let title_h = plain().map(|l| l.h).fold(0.0, f64::max);
    let title_y = plain().find(|l| l.h == title_h).map_or(0.0, |l| l.y);
    let mut rest: Vec<WordLine> = Vec::new();
    let mut number: Option<(String, f64, f64)> = None;
    let mut key_found = false;
    let mut meter_bands: Vec<(f64, f64)> = Vec::new();
    // 不写「1=」的调名框（「D调」，青年诗歌 166）也算：紧贴着它的「4」是叠排拍号
    let key_boxes: Vec<WordLine> = lines
        .iter()
        .filter(|k| KEY.is_match(&k.text) || KEY_BARE.captures(&k.text).or_else(|| KEY_ALONE.captures(&k.text)).is_some_and(|c| bare_key(&c).is_some()))
        .cloned()
        .collect();
    let mixed_word = lines.iter().any(|l| l.text.contains("混合拍"));
    for l in lines {
        // 书眉「青年诗歌—015」「青年诗歌073」「018青年诗歌」：书名带页码，不当标题、也不记曲号（是页码：13 首印在 18 页、53 首在 58 页）
        if BOOK_NUMBER.is_match(&l.text) || (RUNNING_HEAD_NODASH.is_match(&l.text) && one_side(&l)) {
            // 书眉在页顶：整行在最大那行字（标题）顶上（署名「戴克斯曲1861」「合译1932」与标题同排或在下面）
            // 书眉框缩在页面一侧、中线在标题上部（det 把大号斜体页码的框撑到与标题一样高、两框交叠一截：青年诗歌 21「青年诗歌021」）
            let wf = ink.w() as f64;
            let side = l.x + l.w < wf / 2.0 || l.x > wf / 2.0;
            if l.y + l.h <= title_y || (side && l.y + l.h / 2.0 < title_y + title_h * 0.3) {
                continue;
            }
        }
        // 单独一框的「混合拍」（拍号说明，诗歌本 714 印在几个拍号下面）不是署名
        if l.text.trim().trim_matches(|c| "()（）".contains(c)) == "混合拍" {
            score.meter_note = Some("混合拍".into());
            continue;
        }
        let mut used = line_marks(&l, score, &mut key_found, &mut meter_bands);
        // 紧贴调号框右边的纯数字框是叠排拍号（「1=G」后的 4/4 读成一个「4」，诗歌本 1），不是曲号
        let beside_key = key_boxes.iter().any(|k| {
            l.x - (k.x + k.w) <= num_h * 0.5 && l.x + l.w > k.x + k.w && (l.y + l.h).min(k.y + k.h) - l.y.max(k.y) >= l.h.min(k.h) * 0.5
        });
        // 只读出一位数、框高近两倍于宽的也是叠排拍号（赞美诗歌 936「4/4」读成「4」、43×89，比曲号框还高）
        let stacked = l.text.trim().chars().filter(|c| c.is_ascii_digit()).count() == 1 && l.h >= l.w * 1.8;
        if let Some(c) = NUMBER.captures(&l.text).filter(|_| !beside_key && !stacked) {
            if l.h >= num_h * 0.6 && l.h >= max_h * 0.5 && number.as_ref().is_none_or(|n| n.2 < l.h) {
                number = Some((c[1].trim_start_matches('0').to_string(), l.x + l.w / 2.0, l.h));
            }
            used = true;
        }
        if !used {
            rest.push(l);
        }
    }
    Sorted { rest, number, key_found, meter_bands, mixed_word }
}

/// 一行里的调号、拍号、速度：认出的记进 `score`，交回这一行用掉了没有。
pub(super) fn line_marks(l: &WordLine, score: &mut RecognizedScore, key_found: &mut bool, meter_bands: &mut Vec<(f64, f64)>) -> bool {
    let mut used = false;
    if let Some(c) = KEY.captures(&l.text) {
        let alter = match &c[1] {
            "b" | "♭" | "降" => -1,
            "#" | "♯" | "升" => 1,
            _ => 0,
        };
        let letter = c[2].chars().next().unwrap().to_ascii_uppercase();
        score.fifths = fifths_of(letter, alter);
        score.key = format!("{letter}{}", if alter < 0 { "b" } else if alter > 0 { "#" } else { "" });
        used = true;
        *key_found = true;
    }
    if !used {
        if let Some((fifths, minor, key)) = KEY_BARE.captures(&l.text).and_then(|c| bare_key(&c)) {
            score.fifths = fifths;
            score.minor = minor;
            score.key = key;
            used = true;
            *key_found = true;
        }
    }
    // 并排印着几个拍号的是混合拍：头一个作主拍号，全部记进 `meters`；后面跟着的「混合拍」记说明
    let mut first = true;
    for c in METER.captures_iter(&l.text) {
        if let (Ok(a), Ok(b)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) {
            if (1..=12).contains(&a) && [2, 4, 8, 16].contains(&b) {
                if std::mem::take(&mut first) {
                    score.beats = a;
                    score.beat_type = b;
                    score.meters.clear();
                }
                if !score.meters.iter().any(|m| m.beats == a && m.beat_type == b) {
                    score.meters.push(TimeSig { beats: a, beat_type: b });
                }
                score.meter_read = true;
                used = true;
                meter_bands.push((l.y, l.y + l.h));
                if l.text.contains("混合拍") {
                    score.meter_note = Some("混合拍".into());
                }
            }
        }
    }
    // 速度与调号、「混合拍」挤在一框（迦南 1727「1=C 4 混合拍 ♩=75」，rec 在「=」后多读一道「-」）：取最后一个汉字之后那段、去掉「=」后的横
    let tail: String = l.text.rsplit(is_han).next().unwrap_or("").replace("=-", "=").replace("=—", "=");
    // 速度在前、汉字表情跟在后面（「♩=88 富有感情的」，issue 41）：取头一个汉字之前那段
    let head: &str = l.text.split(is_han).next().unwrap_or("");
    let metro = words::metronome(&l.text)
        .or_else(|| if tail.len() < l.text.len() || tail.contains("=") { words::metronome(&tail) } else { None })
        .or_else(|| if head.len() < l.text.len() { words::metronome(head) } else { None });
    if let Some((bpm, _)) = metro {
        score.tempo = Some(bpm);
        // 音符后带附点的（`♩.=60`，rec 读成「J.=60」）：拍单位是附点四分
        if DOTTED_BEAT.is_match(&l.text) {
            score.tempo_beat = Some(crate::result::BeatUnit { num: 3, den: 8 });
        }
        used = true;
    }
    used
}

/// 调名单独一框、拍号在同一排另一框（青年诗歌 79「Em/Bm」…「4/4」）：没读到调号时，与拍号同排、整框只是个调名（可带「/调名」）的认调号。
pub(super) fn key_beside_meter(rest: &mut Vec<WordLine>, key_alone_boxes: &[WordLine], meter_bands: &[(f64, f64)], score: &mut RecognizedScore) {
    let beside_meter = |l: &WordLine| KEY_ALONE.captures(&l.text).is_some_and(|c| bare_key(&c).is_some()) && meter_bands.iter().any(|&(a, b)| (l.y + l.h).min(b) - l.y.max(a) >= l.h.min(b - a) * 0.5);
    let found = match rest.iter().position(beside_meter) {
        Some(k) => Some(rest.remove(k)),
        None => key_alone_boxes.iter().find(|l| beside_meter(l)).cloned(),
    };
    if let Some(l) = found {
        let (fifths, minor, key) = KEY_ALONE.captures(&l.text).and_then(|c| bare_key(&c)).unwrap();
        score.fifths = fifths;
        score.minor = minor;
        score.key = key;
    }
}

/// 整行包在方括号里、带汉字的是谱面说明（`[共2张：A（原调）、G调]`），不是署名、标题。
pub(super) fn take_bracket_notes(rest: &mut Vec<WordLine>, score: &mut RecognizedScore) {
    rest.retain(|l| {
        let t = l.text.trim();
        let note = BRACKET_NOTE.is_match(t) && t.chars().any(is_han);
        if note {
            let n = BRACKET_OPEN.replace(t, "$1 ");
            let n = BRACKET_CLOSE.replace(&n, " $1").into_owned();
            score.header_regions.push(TextRegion { text: n.clone(), bbox: Rect::new(l.x, l.y, l.w, l.h), chars: Vec::new() });
            score.header_notes.push(n);
        }
        !note
    });
}

/// 标题、副标题、署名、曲号记进 `score`。交回标题的框。
pub(super) fn title_and_credits(ink: &Ink, rest: &[WordLine], w: f64, number: &mut Option<(String, f64, f64)>, score: &mut RecognizedScore) -> Option<(f64, f64, f64, f64)> {
    let cs = credits(rest, 0.0, w);
    let title = cs.iter().find(|c| c.kind == Some(CreditType::Title));
    if let Some(t) = title {
        score.title = Some(t.text.clone());
        // 曲号与曲名印在一个框里（「1771你曾向主许下」）：开头的数字是曲号。署名整理时已把行首数字剥掉，回原行找
        let raw = rest.iter().find(|l| l.text.trim_end().ends_with(t.text.trim()) && TITLE_NUMBER.is_match(&l.text)).map(|l| l.text.clone()).unwrap_or_else(|| t.text.clone());
        if let Some(c) = TITLE_NUMBER.captures(&raw) {
            // 标题框里带的曲号优先于比标题矮的单独数字框（传统诗歌选集 1「1圣哉!…」旁边署名下的年份「1861」）
            if number.as_ref().is_none_or(|n| n.2 < t.rect.3 * 0.8) {
                *number = Some((c[1].to_string(), f64::NEG_INFINITY, t.rect.3));
            }
            score.title = Some(c[2].trim().to_string());
        }
        for c in &cs {
            // 引题：标题上方印一行汉字、以破折号引出标题（青年诗歌 77、125「新耶路撒冷——」），不与标题居中；
            // 破折号 det 没框进去，看框右边两个字宽里有没有一道横墨，有就补回「——」记副标题
            let (cx0, cy0, cw, ch) = c.rect;
            if !std::ptr::eq(c, t) && score.subtitle.is_none() && cy0 + ch <= t.rect.1 && c.text.trim().chars().all(is_han) && c.text.trim().chars().count() >= 2 && dash_between(ink, cx0 + cw, cx0 + cw + ch * 2.2, cy0, cy0 + ch) {
                let text = format!("{}——", c.text.trim());
                score.header_regions.push(TextRegion { text: text.clone(), bbox: Rect::new(cx0, cy0, cw, ch), chars: Vec::new() });
                score.subtitle = Some(text);
                continue;
            }
            match c.kind {
                Some(CreditType::Title) if !std::ptr::eq(c, t) && score.subtitle.is_none() => score.subtitle = Some(c.text.clone()),
                Some(CreditType::Subtitle) if score.subtitle.is_none() => score.subtitle = Some(c.text.clone()),
                // 第二行副标题：紧贴第一行下面（心距不过一个半行高）
                Some(CreditType::Subtitle) if score.subtitles_more.is_empty() && {
                    let prev = cs.iter().find(|p| p.kind == Some(CreditType::Subtitle) && Some(&p.text) == score.subtitle.as_ref());
                    prev.is_some_and(|p| {
                        let (pc, cc) = (p.rect.1 + p.rect.3 / 2.0, c.rect.1 + c.rect.3 / 2.0);
                        cc > pc && pc > t.rect.1 + t.rect.3 / 2.0 && cc - pc <= p.rect.3.max(c.rect.3) * 1.5
                    })
                } => score.subtitles_more.push(c.text.clone()),
                // 汉字表情、速度说明（「中速」「稍快」「中速潇酒地」）：没有职能字，不是署名（不收）
                Some(CreditType::Composer) | Some(CreditType::Lyricist) | Some(CreditType::Arranger)
                    if c.text.chars().all(|ch| is_han(ch) || ch.is_whitespace()) && !c.text.chars().any(|ch| "词詞曲译譯编編作配撰".contains(ch)) && c.text.chars().any(|ch| "速快慢地".contains(ch)) => {}
                Some(CreditType::Composer) | Some(CreditType::Lyricist) | Some(CreditType::Arranger) => {
                    // 整块印在标题左边的署名记左上（只比横向，左栏往下排到标题下面的几行也算，马槽歌、三一来临歌）
                    let left_of = c.rect.0 + c.rect.2 <= t.rect.0;
                    // 英文名与括号年份之间 CTC 不吐空格（`Brian Doerksen(2002) 词曲`）
                    let t = NAME_YEAR.replace(&c.text, "$1 ($2)").into_owned();
                    if left_of { score.credits_top_left.push(t) } else { score.credits.push(t) }
                }
                _ => {}
            }
            score.header_regions.push(TextRegion { text: c.text.clone(), bbox: Rect::new(c.rect.0, c.rect.1, c.rect.2, c.rect.3), chars: Vec::new() });
        }
        if let Some((n, x, _)) = number.take() {
            if !x.is_nan() {
                score.number_side = Some(if x > t.rect.0 + t.rect.2 / 2.0 { "right" } else { "left" });
            }
            score.number = Some(n);
        }
    } else if let Some((n, _, _)) = number.take() {
        score.number = Some(n);
    }
    title.map(|t| t.rect)
}

/// 页眉区挂逐字位置：区里的字数与落在区里的那几个 det 框的字数对得上才挂（识别模式逐字对位）。
/// 接续行合成的一条（署名「…&」接下一行）罩着上下两行：按行从上到下、行内从左到右排。
pub(super) fn attach_region_chars(score: &mut RecognizedScore, line_chars: &[(Rect, Vec<crate::result::RegionChar>)]) {
    for r in score.header_regions.iter_mut() {
        let mut boxes: Vec<&(Rect, Vec<crate::result::RegionChar>)> = line_chars
            .iter()
            .filter(|(b, _)| {
                let ov = (b.right().min(r.bbox.right()) - b.x.max(r.bbox.x)).max(0.0) * (b.bottom().min(r.bbox.bottom()) - b.y.max(r.bbox.y)).max(0.0);
                ov >= b.w * b.h * 0.6
            })
            .collect();
        boxes.sort_by(|a, b| a.0.cy().total_cmp(&b.0.cy()));
        let mut rows: Vec<Vec<crate::result::RegionChar>> = Vec::new();
        let mut last: Option<Rect> = None;
        for (b, c) in boxes {
            let same = last.is_some_and(|l| b.bottom().min(l.bottom()) - b.y.max(l.y) >= b.h.min(l.h) * 0.5);
            if !same {
                rows.push(Vec::new());
            }
            last = Some(*b);
            rows.last_mut().unwrap().extend(c.iter().filter(|c| c.cx >= r.bbox.x - 1.0 && c.cx <= r.bbox.right() + 1.0).cloned());
        }
        for row in rows.iter_mut() {
            row.sort_by(|a, b| a.cx.total_cmp(&b.cx));
        }
        let mut cs: Vec<crate::result::RegionChar> = rows.into_iter().flatten().collect();
        if !cs.is_empty() && cs.len() == r.text.chars().filter(|c| !c.is_whitespace()).count() {
            for (c, t) in cs.iter_mut().zip(r.text.chars().filter(|c| !c.is_whitespace())) {
                c.text = t.to_string();
            }
            r.chars = cs;
        }
    }
}

/// 标题词间的空格（「爱 喜乐 生命」「温州的水 温州的山」）：rec 把整行读成连着的字，按逐字位置补——
/// 相邻两字中心距比全行中位大出四成的地方是词间空白。
pub(super) fn space_title(score: &mut RecognizedScore) {
    let spaced = |t: &str, regions: &[TextRegion]| -> Option<String> {
        if t.contains(' ') || t.chars().count() < 4 || !t.chars().any(is_han) {
            return None;
        }
        let r = regions.iter().find(|r| r.chars.len() >= t.chars().count() && r.chars.iter().map(|c| c.text.as_str()).collect::<String>().ends_with(t))?;
        let cs = &r.chars[r.chars.len() - t.chars().count()..];
        let gaps: Vec<f64> = cs.windows(2).map(|p| p[1].cx - p[0].cx).collect();
        let m = median(&gaps, 0.0);
        if m <= 0.0 || !gaps.iter().any(|&g| g > m * 1.4) {
            return None;
        }
        let mut out = String::new();
        for (k, c) in cs.iter().enumerate() {
            if k > 0 && gaps[k - 1] > m * 1.4 {
                out.push(' ');
            }
            out.push_str(&c.text);
        }
        Some(out)
    };
    if let Some(t) = score.title.clone().filter(|t| t.chars().all(is_han)) {
        if let Some(v) = spaced(&t, &score.header_regions) {
            score.title = Some(v);
        }
    }
}

/// 署名里的空格。末尾的年份与汉字之间补空格（「贾迪尼曲 1769」「柯克帕特里克曲 1838-1921」，同 GT 口径）；署名里人名之间的空白按字距切会误切，不切。
/// 连着几个人名的「&」两边照印的留空格（CTC 不吐空格：`Evelyn Kong&Nelson Ng`）。
/// 署名里的空当（回源图量墨列）：名字与职能词之间（「林婉容 词曲」有、沧海一声笑「黄 霑作词」没有）、
/// 全是汉字的署名里两个人名之间（「刘廷芳 杨荫浏合译」）。两字之间最长的空白列比本框字间空白中位宽出八成、又够 0.2 字高才补。
pub(super) fn space_credits(ink: &Ink, score: &mut RecognizedScore) {
    for c in score.credits.iter_mut().chain(score.credits_top_left.iter_mut()) {
        *c = CREDIT_YEAR.replace(c, "$1 $2").into_owned();
        if c.contains('&') {
            *c = AMP.replace_all(c, " & ").into_owned();
        }
    }
    let regions = score.header_regions.clone();
    for c in score.credits.iter_mut().chain(score.credits_top_left.iter_mut()) {
        let compact: Vec<char> = c.chars().filter(|ch| !ch.is_whitespace()).collect();
        let cs: String = compact.iter().collect();
        let Some(r) = regions.iter().find(|r| r.chars.iter().map(|x| x.text.as_str()).collect::<String>() == cs) else { continue };
        // 接续行合成的一条（「Reuben Morgan &」接「Jonas Myrin词曲」）罩着上下两行，字按行排：字心往回跳处是末行起头，
        // 量空当只看末行（职能词在末行），字下标从末行起
        let off = (1..r.chars.len()).rev().find(|&k| r.chars[k].cx < r.chars[k - 1].cx).unwrap_or(0);
        let (y0, y1) = (r.bbox.y.round() as i64, r.bbox.bottom().round() as i64);
        let y0 = if off > 0 { (y0 + y1) / 2 } else { y0 };
        let rc = &r.chars[off..];
        let line_h = if off > 0 { r.bbox.h / 2.0 } else { r.bbox.h };
        let blank = |xa: f64, xb: f64| {
            let (mut best, mut run) = (0, 0);
            for x in xa.round() as i64..=xb.round() as i64 {
                if (y0..y1).any(|y| ink.at(x, y)) {
                    run = 0;
                } else {
                    run += 1;
                    best = best.max(run);
                }
            }
            best as f64
        };
        let han_pair = |k: usize| rc[k - 1].text.chars().all(is_han) && rc[k].text.chars().all(is_han);
        let all: Vec<(usize, f64)> = (1..rc.len()).map(|k| (k, blank(rc[k - 1].cx, rc[k].cx))).collect();
        let latin = c.chars().any(|ch| ch.is_ascii_alphabetic());
        // 汉字署名比汉字字间；带拉丁字母的比全行字间（字母间空白小）
        let gaps: Vec<(usize, f64)> = all.iter().copied().filter(|&(k, _)| latin || han_pair(k)).collect();
        if gaps.len() < 2 {
            continue;
        }
        // 比的是别处字间空白的中位（不含这一处）
        let wide = |k: usize| {
            let typical = median(&gaps.iter().filter(|g| g.0 != k).map(|g| g.1).collect::<Vec<_>>(), 0.0);
            gaps.iter().any(|&(j, g)| j == k && g >= (typical * 1.8).max(line_h * 0.2))
        };
        let role_at = CREDIT_ROLE_TAIL.captures(c).map(|m| m.get(1).unwrap().as_str().chars().filter(|ch| !ch.is_whitespace()).count());
        if off == 0 && c.chars().all(|ch| is_han(ch) || ch.is_ascii_digit() || ch.is_whitespace() || "-–—、，,·".contains(ch)) {
            // 全汉字署名：按空当重排
            let mut out = String::new();
            // 打头单个字后面的空当是两字名拉开对齐（「田　汉作词」，issue 47）：单字成不了人名，不补
            // 职能词里面的空当也不补：分散对齐把「作　　词」拉开，空当落在职能词中间
            for (k, ch) in compact.iter().enumerate() {
                if k > 1 && wide(k) && role_at.is_none_or(|at| k <= at) {
                    out.push(' ');
                }
                out.push(*ch);
            }
            *c = CREDIT_YEAR.replace(&out, "$1 $2").into_owned();
        } else if let Some(at) = role_at.filter(|&at| at > off && at < compact.len() && wide(at - off)) {
            // 带拉丁字母的只补职能词前那一处
            let name_len = c.char_indices().filter(|(_, ch)| !ch.is_whitespace()).nth(at).map_or(c.len(), |(i, _)| i);
            if !c[..name_len].ends_with(' ') {
                *c = format!("{} {}", c[..name_len].trim_end(), &c[name_len..]);
            }
        }
    }
}

/// 拉开字距排的书法体标题，det 只框到其中几个字（青年诗歌 98「唯　一　的　愛」只框到「的愛」：「唯」整个漏、「一」只是一道扁横）。
/// 字距拉开的标题补全：页上最大一号的纯汉字框，两侧同一排上不落在任何 det 框里的墨按横向交叠并成字列，从框边往外逐列收
/// （列中线在框的纵向范围里、上下不出框三成字高、不高过一点二字高，宽或高够四成字高，与当前边缘的空当不过四个字高）；
/// 收到了连同原框重新读，读出的汉字数正好是原来的加上新收的列数才换——读不齐宁可不动。
pub(super) fn extend_spaced_title(ink: &Ink, ocr: &CachedOcr, num_h: f64, lines: &mut [WordLine]) {
    let all_han = |t: &str| !t.trim().is_empty() && t.trim().chars().all(is_han);
    let Some(ti) = (0..lines.len()).filter(|&i| all_han(&lines[i].text)).max_by(|&a, &b| lines[a].h.total_cmp(&lines[b].h)) else { return };
    let t = &lines[ti];
    let h = t.h;
    if h < num_h * 1.3 {
        return;
    }
    let b = Rect::new(t.x, t.y, t.w, t.h);
    let in_any = |k: &Comp| lines.iter().any(|l| k.cx >= l.x && k.cx <= l.x + l.w && k.rect.cy() >= l.y && k.rect.cy() <= l.y + l.h);
    let mut pool: Vec<Rect> = ink
        .comps()
        .iter()
        .filter(|k| !in_any(k) && k.rect.cy() >= b.y && k.rect.cy() <= b.bottom() && k.rect.y >= b.y - h * 0.3 && k.rect.bottom() <= b.bottom() + h * 0.3 && k.rect.h <= h * 1.2)
        .map(|k| k.rect)
        .collect();
    pool.sort_by(|p, q| p.x.total_cmp(&q.x));
    let mut cols: Vec<Rect> = Vec::new();
    for r in pool {
        match cols.last_mut() {
            Some(last) if r.x <= last.right() => *last = last.union(&r),
            _ => cols.push(r),
        }
    }
    let big: Vec<Rect> = cols.into_iter().filter(|r| (r.w >= h * 0.4 || r.h >= h * 0.4) && r.h <= h * 1.2).collect();
    let mut add: Vec<Rect> = Vec::new();
    let (mut lx, mut rx) = (b.x, b.right());
    for r in big.iter().filter(|r| r.right() <= b.x).rev() {
        if lx - r.right() > h * 4.0 {
            break;
        }
        add.push(*r);
        lx = r.x;
    }
    for r in big.iter().filter(|r| r.x >= b.right()) {
        if r.x - rx > h * 4.0 {
            break;
        }
        add.push(*r);
        rx = r.right();
    }
    if add.is_empty() {
        return;
    }
    let u = add.iter().fold(b, |a, r| a.union(r));
    let Ok(got) = crate::read::line(ink, ocr, &crate::read::strip_frame(&u, 2), || ink.strip(&u, 2)) else { return };
    let txt: String = got.into_iter().map(|c| c.ch).collect::<String>().trim().to_string();
    if !all_han(&txt) || txt.chars().count() != t.text.trim().chars().count() + add.len() {
        return;
    }
    lines[ti] = WordLine { text: txt, x: u.x, y: u.y, w: u.w, h: u.h };
}

/// 五度圈位置 → 大调调名（`Bb`、`F#`）。
pub(super) fn key_name(f: i32) -> String {
    dolce_omr_core::jppitch::TONICS[(f + 7).clamp(0, 14) as usize].to_string()
}

/// 调号的单字符读法：页眉里首行谱以上、标题中线左边的字号大小的块中找「=」——两道上下对齐的扁横，
/// 左边紧挨一个读得出 1（或就是一根细竖）的块（`二` `三` 的横笔、`♩=95` 的 `=` 靠这条挡掉）；也有反着印的 `C=1`。
/// 音名组取 `=` 另一侧紧挨着的至多四块（衬线体 E 断成三块再加上标 ♭），碰到拍号的分数线或比字宽的空当就停。
pub(super) fn key_by_glyphs(ink: &Ink, ocr: &CachedOcr, x_max: f64, y_min: f64, y_max: f64, num_h: f64) -> Option<i32> {
    let mut pool: Vec<&Rect> = ink
        .comps()
        .iter()
        .filter(|k| k.rect.cy() >= y_min && k.rect.cy() <= y_max && k.cx < x_max && k.rect.h <= num_h * 2.0 && k.rect.w <= num_h * 2.0)
        .map(|k| &k.rect)
        .collect();
    pool.sort_by(|a, b| a.x.total_cmp(&b.x));
    let is_bar = |r: &Rect| r.w >= r.h * 2.5 && r.h <= num_h * 0.25 && r.w >= num_h * 0.2 && r.w <= num_h * 1.6;
    let ov_x = |a: &Rect, b: &Rect| (a.right().min(b.right()) - a.x.max(b.x)).max(0.0) / a.w.min(b.w).max(1.0);
    let mut eqs: Vec<Rect> = Vec::new();
    for a in pool.iter().filter(|r| is_bar(r)) {
        for b in pool.iter().filter(|r| is_bar(r)) {
            let dy = b.cy() - a.cy();
            if dy > 0.0 && dy <= num_h * 0.5 && ov_x(a, b) >= 0.6 {
                eqs.push(a.union(b));
            }
        }
    }
    for eq in &eqs {
        for dir in [1.0f64, -1.0] {
            let gap_to = |k: &Rect| if dir > 0.0 { eq.x - k.right() } else { k.x - eq.right() };
            let one = pool
                .iter()
                .filter(|k| !is_bar(k) && gap_to(k) >= -1.0 && gap_to(k) <= num_h && k.h >= num_h * 0.4 && eq.cy() >= k.y && eq.cy() <= k.bottom() && k.w <= k.h * 0.75)
                .min_by(|a, b| gap_to(a).total_cmp(&gap_to(b)));
            let Some(one) = one else { continue };
            // 衬线体的「1」只是一根带脚的细竖，数字模型常读不成 1：细竖本身就够
            if one.w > one.h * 0.4 {
                let t = crate::read::cells(ink, ocr, &[**one], |_| crate::frame::digit_cell(ink, one)).ok()?;
                if crate::frame::digit_of(&t[0]) != Some(1) {
                    continue;
                }
            }
            // 音名组：从 `=` 另一侧起紧挨着的块
            let edge0 = if dir > 0.0 { eq.right() } else { eq.x };
            let mut cands: Vec<&&Rect> = pool.iter().filter(|k| !is_bar(k) && (if dir > 0.0 { k.x >= edge0 - 2.0 } else { k.right() <= edge0 + 2.0 }) && k.y <= one.bottom() && k.bottom() >= one.y).collect();
            cands.sort_by(|a, b| if dir > 0.0 { a.x.total_cmp(&b.x) } else { b.x.total_cmp(&a.x) });
            let first_gap = num_h.max(one.h);
            let mut group: Vec<Rect> = Vec::new();
            let mut cur = edge0;
            let mut ok = true;
            for k in cands {
                if k.w >= k.h * 2.5 && k.h <= num_h * 0.25 {
                    break;
                }
                let gap = if dir > 0.0 { k.x - cur } else { cur - k.right() };
                let gh = group.iter().map(|g| g.h).fold(0.0, f64::max);
                if gap > if group.is_empty() { first_gap } else { (gh * 0.6).max(4.0) } {
                    break;
                }
                group.push(**k);
                cur = if dir > 0.0 { cur.max(k.right()) } else { cur.min(k.x) };
                if group.len() > 4 {
                    ok = false;
                    break;
                }
            }
            if !ok || group.is_empty() {
                continue;
            }
            if let Some(f) = read_key_group(ink, ocr, &group) {
                return Some(f);
            }
        }
    }
    None
}

/// 读调号的音名组：底边比其余块高出两成字高、竖长、形状判得出 ♭ / ♯ 的是上标升降号，其余并成一条送读，
/// 读出一个音名（可带升降号）才算。上标号形状看反的（出了五度圈）翻过来。
pub(super) fn read_key_group(ink: &Ink, ocr: &CachedOcr, group: &[Rect]) -> Option<i32> {
    let lowest = group.iter().map(|g| g.bottom()).fold(f64::MIN, f64::max);
    let mut acc = 0i32;
    let mut letters: Vec<Rect> = group.to_vec();
    for (i, g) in group.iter().enumerate() {
        let lh = group.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, o)| o.h).fold(0.0, f64::max);
        if lh <= 0.0 || lowest - g.bottom() < lh * 0.2 || g.h < g.w {
            continue;
        }
        match crate::marks::accidental_of(ink, g) {
            Some("flat") => acc = -1,
            Some("sharp") => acc = 1,
            _ => continue,
        }
        letters.remove(i);
        break;
    }
    let read = |ks: &[Rect]| -> Option<(i32, char)> {
        let r = ks.iter().skip(1).fold(ks[0], |a, b| a.union(b));
        let t: String = crate::read::line(ink, ocr, &crate::read::strip_frame(&r, 2), || ink.strip(&r, 2)).ok()?.into_iter().map(|c| c.ch).collect();
        let c = KEY_GLYPHS.captures(t.trim())?;
        let a = |s: &str| match s {
            "b" | "♭" => -1,
            "#" | "♯" => 1,
            _ => 0,
        };
        let letter = c[2].chars().next()?;
        // 小写音名多半是降号本身读成的 b
        if letter.is_ascii_lowercase() {
            return None;
        }
        Some((a(&c[1]) + a(&c[3]), letter))
    };
    let (mut alt, mut letter) = match read(&letters) {
        Some(v) => v,
        None if acc != 0 => {
            acc = 0;
            read(group)?
        }
        None => return None,
    };
    if acc != 0 {
        alt = acc;
    }
    let mut f = fifths_of(letter, alt);
    if acc != 0 && !(-7..=7).contains(&f) {
        f = fifths_of(letter, -acc);
    }
    letter = letter.to_ascii_uppercase();
    let _ = letter;
    (-7..=7).contains(&f).then_some(f)
}

/// 两框之间（横向 `x0..x1`、纵向 `y0..y1`）只有一道破折号：中间那一截里有一行墨横贯过半个空当，空当里别的墨不多。
pub(super) fn dash_between(ink: &Ink, x0: f64, x1: f64, y0: f64, y1: f64) -> bool {
    let (xa, xb) = (x0.ceil() as i64 + 1, x1.floor() as i64 - 1);
    let (ya, yb) = (y0.round() as i64, y1.round() as i64);
    if xb - xa < 4 || yb - ya < 4 {
        return false;
    }
    let hh = (yb - ya) as f64;
    let mut best = 0usize;
    let mut best_y = 0i64;
    for y in (y0 + hh * 0.3).round() as i64..=(y0 + hh * 0.75).round() as i64 {
        let n = (xa..=xb).filter(|&x| ink.at(x, y)).count();
        if n > best {
            best = n;
            best_y = y;
        }
    }
    if (best as f64) < (xb - xa + 1) as f64 * 0.5 {
        return false;
    }
    // 横墨上下 0.15 行高以外基本是空的（不是一个字）
    let far = (ya..=yb).filter(|&y| (y - best_y).abs() as f64 > hh * 0.15).map(|y| (xa..=xb).filter(|&x| ink.at(x, y)).count()).sum::<usize>();
    (far as f64) <= best as f64 * 0.3
}

/// 框里的字按框里的空白列补词间空格（同 `read_segs` 的读法，字由整框一次 rec 给出）。
pub(super) fn box_spaces(ink: &Ink, none: &Claims, b: &Rect, chars: &[Ch]) -> Vec<Ch> {
    let (x0, x1) = (b.x.floor().max(0.0) as i64, ((b.x + b.w).ceil() as i64).min(ink.w() as i64));
    let (y0, y1) = (b.y.floor().max(0.0) as i64, ((b.y + b.h).ceil() as i64).min(ink.h() as i64) - 1);
    let Some(bi) = box_ink(x0, x1, y0, y1 + 1, |x| (y0..=y1).any(|y| none.free(ink, x, y)), |y| (x0..x1).any(|x| none.free(ink, x, y))) else { return chars.to_vec() };
    if std::env::var("OMR_JP_DEBUG").is_ok() {
        eprintln!("  框空白 墨高{} {:?} 墨{:.0}-{:.0} 字{:?}", bi.height, bi.blanks.iter().map(|b| (b.0 as i64, b.1 as i64)).collect::<Vec<_>>(), bi.left, bi.right, chars.iter().map(|c| (c.ch, c.cx() as i64)).collect::<Vec<_>>());
    }
    recover_spaces(chars, &bi.blanks, bi.height, bi.left, bi.right)
}

/// 署名行里的职能词（有它才在汉字之间按空当补空格）。
pub(super) static CREDIT_ROLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[词詞曲译譯编編]").unwrap());

/// 职能词加冒号后只跟着一个汉字（「词：道」）：名字还缺一截。
pub(super) static ROLE_ONE_CHAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[\p{Han}、/／]*[词詞曲譜谱译譯编編]\s*[:：]\s*\p{Han}\s*$").unwrap());

/// 只有职能词（可带打头的分隔号）的一框：「作曲」「、作曲」「词曲」。
pub(super) static ROLE_ONLY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[、，,/／]?\s*(?:[作編编]?[詞词曲])+\s*$").unwrap());
/// 名字只剩一个字的后缀式署名：「霑作词」「耳作曲」。
pub(super) static LONE_NAME_ROLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\p{Han}\s*(?:[作編编]?[詞词曲])(?:\s*[、，,/／]?\s*(?:[作編编]?[詞词曲]))*\s*$").unwrap());

/// 字距拉开（分散对齐）的署名：右上角几行署名撑成同宽（「祝　国　光作　　词」与下行「旷野歌谱网整理制作」两端对齐），
/// det 一字一框、两字一框地切成一排碎框，字间空当近两个字高，贴着才并、单字姓并那两道门都过不去。
/// 同排、字高相当、每框一两个汉字、相邻空当不过两个字高的一串，前面几框都不以职能词收尾、拼起来以职能词收尾的，
/// 并成一条署名。至少三框：两框的（「田　汉作词」）走单字姓那道门
pub(super) fn join_letter_spaced(lines: &mut Vec<WordLine>) {
    let short = |l: &WordLine| {
        let t = l.text.trim();
        (1..=2).contains(&t.chars().count()) && t.chars().all(is_han)
    };
    let joined_text = |run: &[usize], lines: &[WordLine]| run.iter().map(|&k| lines[k].text.trim()).collect::<String>();
    let mut used = vec![false; lines.len()];
    let mut out: Vec<WordLine> = Vec::new();
    for i in 0..lines.len() {
        if used[i] {
            continue;
        }
        let mut run = vec![i];
        if short(&lines[i]) && !ends_with_role(&lines[i].text) {
            loop {
                let cur = &lines[*run.last().unwrap()];
                let next = (0..lines.len())
                    .filter(|&k| !used[k] && !run.contains(&k) && short(&lines[k]))
                    .map(|k| (k, lines[k].x - (cur.x + cur.w)))
                    .filter(|&(k, gap)| {
                        let l = &lines[k];
                        let hh = cur.h.min(l.h);
                        let ov = (cur.y + cur.h).min(l.y + l.h) - cur.y.max(l.y);
                        ov >= hh * 0.6 && (cur.h - l.h).abs() <= hh * 0.3 && gap > 0.0 && gap <= hh * 2.0
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let Some((k, _)) = next else { break };
                run.push(k);
                if ends_with_role(&joined_text(&run, lines)) {
                    break;
                }
            }
        }
        let text = joined_text(&run, lines);
        if run.len() >= 3 && ends_with_role(&text) {
            let x0 = run.iter().map(|&k| lines[k].x).fold(f64::MAX, f64::min);
            let y0 = run.iter().map(|&k| lines[k].y).fold(f64::MAX, f64::min);
            let x1 = run.iter().map(|&k| lines[k].x + lines[k].w).fold(f64::MIN, f64::max);
            let y1 = run.iter().map(|&k| lines[k].y + lines[k].h).fold(f64::MIN, f64::max);
            run.iter().for_each(|&k| used[k] = true);
            out.push(WordLine { text, x: x0, y: y0, w: x1 - x0, h: y1 - y0 });
        } else {
            used[i] = true;
            out.push(lines[i].clone());
        }
    }
    *lines = out;
}

/// 两字名拉开对齐、det 漏框了打头的姓（沧海一声笑「黄　霑作词」：水印斜压在「黄」上，det 只框到「霑作词」）：
/// 单字成不了人名，往左一个半字高里找一块字大小的墨（不落在别的框里），单独送 rec，读出一个汉字就补到名字前头、框往左扩
pub(super) fn recover_lone_surname(ink: &Ink, ocr: &CachedOcr, lines: &mut [WordLine]) {
    for i in 0..lines.len() {
        let l = &lines[i];
        if !LONE_NAME_ROLE.is_match(&l.text) {
            continue;
        }
        let h = l.h;
        let (ya, yb) = (l.y.round() as i64, (l.y + l.h).round() as i64);
        let (xa, xb) = ((l.x - h * 2.2).round().max(0.0) as i64, (l.x - h * 0.15).round() as i64);
        let col = |x: i64| (ya..yb).any(|y| ink.at(x, y));
        // 从右往左：第一道墨列起，字里的空白列不过 0.3 字高
        let Some(x1) = (xa..=xb).rev().find(|&x| col(x)) else { continue };
        let mut x0 = x1;
        let mut blank = 0;
        for x in (xa..x1).rev() {
            if col(x) {
                x0 = x;
                blank = 0;
            } else {
                blank += 1;
                if blank as f64 > h * 0.3 {
                    break;
                }
            }
        }
        let w = (x1 - x0 + 1) as f64;
        let rows: Vec<i64> = (ya..yb).filter(|&y| (x0..=x1).any(|x| ink.at(x, y))).collect();
        let ink_h = rows.last().map_or(0.0, |&b| (b - rows[0] + 1) as f64);
        if w < h * 0.5 || w > h * 1.3 || ink_h < h * 0.5 {
            continue;
        }
        let r = Rect::new(x0 as f64 - 2.0, l.y, w + 4.0, l.h);
        if lines.iter().enumerate().any(|(k, o)| k != i && o.x < r.x + r.w && o.x + o.w > r.x && o.y < r.y + r.h && o.y + o.h > r.y) {
            continue;
        }
        let strip = ink.strip(&r, 0);
        let Ok(got) = crate::read::line(ink, ocr, &crate::read::strip_frame(&r, 0), || strip.clone()) else { continue };
        let t: String = got.iter().map(|c| c.ch.as_str()).collect();
        if t.chars().count() != 1 || !t.chars().all(is_han) {
            continue;
        }
        let l = &mut lines[i];
        l.text = format!("{}{}", fold(t.chars().next().unwrap()), l.text.trim_start());
        l.w = l.x + l.w - r.x;
        l.x = r.x;
    }
}

/// 汉字与汉字之间的空当比本行字间白的中位宽出一倍、又不窄于四分之一字高的，补一个空格（「盛晓玫 词曲」「刘廷芳 杨荫浏」）。
pub(super) fn han_gaps(chars: &[Ch], h: f64) -> String {
    let pairs: Vec<f64> = chars.windows(2).filter(|p| is_han(p[0].ch) && is_han(p[1].ch)).map(|p| p[1].x0 - p[0].x1).collect();
    let med = median(&pairs, 0.0).max(0.0);
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 {
            let p = &chars[i - 1];
            let gap = c.x0 - p.x1;
            if is_han(p.ch) && is_han(c.ch) && gap >= h * 0.25 && gap >= med * 2.0 + 1.0 {
                out.push(' ');
            }
        }
        out.push(c.ch);
    }
    out
}

/// 叠排的拍号：上下两个数字、横向对齐、中间隔一道横线的空当。只在行内文字没读出 `4/4` 时用。
pub(super) fn stacked_meter(ink: &Ink, top: f64, num_h: f64, ocr: &CachedOcr, score: &mut RecognizedScore) {
    let digitish: Vec<&crate::prep::Comp> = ink.comps().iter().filter(|k| k.rect.bottom() < top && k.rect.h >= num_h * 0.5 && k.rect.h <= num_h * 1.4 && k.rect.w >= k.rect.h * 0.3 && k.rect.w <= k.rect.h * 1.0).collect();
    // (上面那个数字的 y, 中线 x, 分子, 分母)
    let mut found: Vec<(f64, f64, u32, u32)> = Vec::new();
    for a in &digitish {
        for b in &digitish {
            let gap = b.rect.y - a.rect.bottom();
            if gap < num_h * 0.05 || gap > num_h * 0.6 || (a.rect.cx() - b.rect.cx()).abs() > num_h * 0.3 || (a.rect.h - b.rect.h).abs() > a.rect.h * 0.25 {
                continue;
            }
            let Ok(t) = crate::read::cells(ink, ocr, &[a.rect, b.rect], |i| digit_cell(ink, if i == 0 { &a.rect } else { &b.rect })) else { continue };
            let d = |s: &str| s.trim().parse::<u32>().ok();
            if let (Some(x), Some(y)) = (d(&t[0]), d(&t[1])) {
                // 分子读成 8 的按 3（分子几乎不可能是 8），分母只可能是 2 的幂
                let x = if x == 8 { 3 } else { x };
                if (1..=12).contains(&x) && [2, 4, 8].contains(&y) {
                    found.push((a.rect.y, a.rect.cx(), x, y));
                }
            }
        }
    }
    // 取最靠下的那一排；同一排并排几个的是混合拍
    let Some(y0) = found.iter().map(|f| f.0).reduce(f64::max) else { return };
    found.retain(|f| y0 - f.0 < num_h * 0.5);
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    score.beats = found[0].2;
    score.beat_type = found[0].3;
    score.meter_read = true;
    score.meters.clear();
    for f in &found {
        let m = TimeSig { beats: f.2, beat_type: f.3 };
        if !score.meters.contains(&m) {
            score.meters.push(m);
        }
    }
}
