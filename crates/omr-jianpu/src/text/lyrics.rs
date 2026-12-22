//! 歌词：谱行之间的歌词行切行、分段取条送 rec、段号与伪 verse、对到音上；谱后单独排的附段（`stanzas`）、跨音的词拆开、歌词行里的跳转记号。
use super::*;

/// 一个汉字的 OCR 候选、得分与字框
pub(super) type CharAlts = (Vec<String>, Vec<f32>, Rect);

/// 读好、对好音的一行歌词，等同行各段比过对位再写进音里。
pub(super) struct Pending {
    syls: Vec<(usize, String, bool)>,
    /// 与 `syls` 对齐：音节里那个汉字的 OCR 候选、得分与字框
    alts: Vec<Option<CharAlts>>,
    /// 逐音节的源框（识别模式按原位逐字叠加）
    cells: Vec<TextRegion>,
    /// 英文词：(音下标, 字迹左缘, 右缘)，弧认完后按拼写拆（`split_spanning_words`）
    exts: Vec<(usize, f64, f64)>,
    label: Option<String>,
    region: TextRegion,
    ratio: Option<f64>,
    gap: f64,
    /// 印在休止符正下方、不唱的字：(休止的音下标, 连着的几个字)，这行词收下时挂成该休止上的注记
    rest_words: Vec<(usize, String)>,
}

pub(super) const CN_NUM: &str = "一二三四五六七八九十";

/// 行首的边注：汉字段号（`一`、`二、`）与「副」「(副)」，印在首音左边。回 (段号, 去掉边注后的字)。
pub(super) fn margin_label(chars: &[Ch], first_x: f64, h: f64) -> (Option<String>, &[Ch]) {
    // 首音左边带右括号的一小段汉字（「(尾声)」，左括号常读丢）是边注、不入词（青年诗歌 14）；「(副一)」那种走下面记标签
    if let Some(k) = chars.iter().take(6).position(|c| ")）".contains(c.ch)) {
        let body: Vec<&Ch> = chars[..k].iter().filter(|c| is_han(c.ch)).collect();
        if !body.is_empty() && body.len() <= 4 && !body.iter().any(|c| c.ch == '副' || CN_NUM.contains(c.ch)) && chars[..k].iter().all(|c| is_han(c.ch) || "(（ ".contains(c.ch)) && chars[k].cx() < first_x - h * 0.2 {
            return (None, &chars[k + 1..]);
        }
    }
    let mut i = 0;
    while chars.get(i).is_some_and(|c| "(（ ".contains(c.ch)) {
        i += 1;
    }
    let Some(c) = chars.get(i) else { return (None, chars) };
    if !(CN_NUM.contains(c.ch) || c.ch == '副') || c.cx() > first_x - h * 0.4 {
        return (None, chars);
    }
    let mut j = i + 1;
    // 「副一」「副歌」这类两个字的边注
    if c.ch == '副' && chars.get(j).is_some_and(|d| (CN_NUM.contains(d.ch) || d.ch == '歌') && d.cx() < first_x - h * 0.4) {
        j += 1;
    }
    // 段号照谱面记：后面印着的顿号、点一并记（「一、」）
    let sep: String = chars.get(j).filter(|d| "、.．".contains(d.ch)).map(|d| if d.ch == '．' { '.' } else { d.ch }).into_iter().collect();
    while chars.get(j).is_some_and(|c| ")）、.．:： ".contains(c.ch)) {
        j += 1;
    }
    if !chars.get(j).is_some_and(|c| is_han(c.ch) || "“‘\"".contains(c.ch)) {
        return (None, chars);
    }
    // 带序号的副歌标签「(副一)」「(副二)」照原样记成行首标签（分得出几段副歌）；
    // 只有「(副)」「(副歌)」、或不带括号的「副」是边注、不记（青年诗歌 190、192、198、200、202）
    if c.ch == '副' {
        let close = chars[i + 1..j].iter().any(|d| ")）".contains(d.ch));
        // 左括号常读丢（「副二) 因你爱」，青年诗歌 16）：有右括号就算带括号的标签
        if close {
            let body: String = chars[i..j].iter().map(|d| d.ch).filter(|&ch| ch == '副' || ch == '歌' || CN_NUM.contains(ch) || ch.is_ascii_digit()).collect();
            if body.chars().any(|ch| CN_NUM.contains(ch) || ch.is_ascii_digit()) {
                return (Some(format!("({body})")), &chars[j..]);
            }
        }
        return (None, &chars[j..]);
    }
    (Some(format!("{}{sep}", c.ch)), &chars[j..])
}

/// 行中间印着的副歌起点「(副)」「（副歌）」（青年诗歌 177，副歌从行中间起）：带括号的边注，不占音、不入词。左右括号至少读出一个。
pub(super) fn strip_inline_refrain(chars: &[Ch]) -> Vec<Ch> {
    let mut out: Vec<Ch> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let open = "(（".contains(chars[i].ch);
        let k = i + usize::from(open);
        if i > 0 && chars.get(k).is_some_and(|c| c.ch == '副') {
            let mut j = k + 1;
            if chars.get(j).is_some_and(|c| c.ch == '歌' || CN_NUM.contains(c.ch)) {
                j += 1;
            }
            let close = chars.get(j).is_some_and(|c| ")）".contains(c.ch));
            if open || close {
                i = j + usize::from(close);
                continue;
            }
        }
        out.push(chars[i].clone());
        i += 1;
    }
    out
}

/// 附段段号后面的分隔（「二、」「三.」「四·」）。
pub(super) const STANZA_SEP: &str = "、.．:：·•";

/// 一段字中间以「，二.」「。三·」接着另一段段号的（左右两栏的段号在同一行、读成一段，青年诗歌 177）：在段号前切开。
pub(super) fn split_inner_labels(seg: Vec<Ch>) -> Vec<Vec<Ch>> {
    let mut out = Vec::new();
    let mut from = 0;
    for i in 1..seg.len().saturating_sub(2) {
        if "二三四五六七八九十".contains(seg[i].ch) && STANZA_SEP.contains(seg[i + 1].ch) && "，。；！？,;!? ".contains(seg[i - 1].ch) && i > from {
            out.push(seg[from..i].to_vec());
            from = i;
        }
    }
    out.push(seg[from..].to_vec());
    out.into_iter().map(|p| p.into_iter().skip_while(|c| c.ch == ' ').collect::<Vec<_>>()).filter(|p| !p.is_empty()).collect()
}

/// 一行谱的歌词在横向上的范围：词不出行的左右太远（左边留出段号的地方），与短行同排的谱旁附注不收。
pub(super) fn lyric_span(ink: &Ink, row: &RowFrame) -> (i64, i64) {
    let h = row.h();
    match (row.cells.first(), row.cells.last()) {
        (Some(a), Some(b)) => ((a.x0 as f64 - h * 3.0).max(0.0) as i64, ((b.x1 as f64 + h * 2.0) as i64).min(ink.w() as i64)),
        _ => (0, ink.w() as i64),
    }
}

/// 各谱行下面的歌词：切行、读字、对音，写进各音的 `lyrics` 与行的段号。回各行歌词带的行（供叠加与排查）。
/// `stanza_regions`：谱后附段落到音上的那几段，各行原文与源框（识别模式按原位叠加）。
pub fn lyrics(ink: &Ink, rows: &[RowFrame], vruns: &VRuns, notes: &mut [RowNotes], labels: &mut [Vec<String>], ocr: &CachedOcr, regions: &mut Vec<TextRegion>, stanza_regions: &mut Vec<TextRegion>, footnotes: &mut Vec<String>, post: &mut Vec<String>, keys: &mut Vec<KeyMark>) {
    let w = ink.w() as f64;
    let num_h0 = median(&rows.iter().map(|r| r.h()).collect::<Vec<_>>(), 0.0);
    let claims = Claims::new(ink, notes.iter().flat_map(|n| n.claimed.iter().copied())).tall_runs(vruns, num_h0 * 2.2);
    let mut max_verses = 0usize;
    // 写下的各行词：(谱行, 段, 歌词区下标起止, 字数, 汉字数)
    let mut written: Vec<(usize, usize, usize, usize, usize, usize)> = Vec::new();
    // 歌词带里读到的跳转记号：(行, 记号, x, y)
    let mut jumps: Vec<(usize, &'static str, f64, f64)> = Vec::new();
    // 各行歌词头一行顶离谱行底的距离
    let mut first_gaps: Vec<f64> = Vec::new();
    let mut stanza_lines: Vec<(i64, i64)> = Vec::new();
    let zone = |i: usize| {
        let ya = rows[i].bottom_at(w / 2.0).ceil() as i64 + 1;
        let yb = if i + 1 == rows.len() { ink.h() as i64 } else { rows[i + 1].top_at(w / 2.0).floor() as i64 };
        (ya, yb)
    };
    // 本页一行字的高：各词带里够高够密的墨截的中位高（两行挤成一截的、弧与点凑的一截都是少数）
    let all: Vec<f64> = (0..rows.len())
        .flat_map(|i| {
            let (ya, yb) = zone(i);
            // 歌词字不比数字小多少：矮的一截（减时线没认全剩下的、弧与点凑的）不参加估行高
            let h = rows[i].h();
            cut_lines(ink, &claims, rows[i].band.slope, ya, yb, lyric_span(ink, &rows[i]), h * 0.5, None).into_iter().map(|l| (l.1 - l.0 + 1) as f64).filter(move |&v| v >= h * 0.9)
        })
        .collect();
    let num_h = median(&rows.iter().map(|r| r.h()).collect::<Vec<_>>(), 0.0);
    // 几行挤成一截的把中位拉高：取偏矮的分位，且不过 1.8 字号
    let one = if all.is_empty() { num_h * 1.25 } else { dolce_omr_core::geom::quantile(&all, 0.3).min(num_h * 1.8) };
    for i in 0..rows.len() {
        let row = &rows[i];
        let h = row.h();
        let (ya, yb) = zone(i);
        let last = i + 1 == rows.len();
        let (xa, xb) = lyric_span(ink, row);
        let mut lines = cut_lines(ink, &claims, row.band.slope, ya, yb, (xa, xb), h * 0.5, (one > 0.0).then_some(one));
        if last {
            // 谱后：只收紧跟着的几行（行距不过一行高），至多收到前面各行见过的段数
            // 段数从头一截够一行字高的数起：贴着谱行的低音点、没认全的减时线凑成的矮截不占名额
            let (mut keep, mut full) = (0, 0);
            for (k, l) in lines.iter().enumerate() {
                let gap = if k == 0 { l.0 - ya } else { l.0 - lines[k - 1].1 };
                // 头一行离谱行的距离照前面各行歌词头一行的（本页排得疏的，词离谱行一个半字号开外）
                let reach = if k == 0 { (median(&first_gaps, 0.0) * 1.25).max(h * 1.6) } else { h * 1.6 };
                if gap as f64 > reach || (max_verses > 0 && full >= max_verses) {
                    break;
                }
                // 横向只占一小截的（行末的「D.S. al Fine」、注记）也不占：歌词一行铺满大半行（世上所有的民族末行）
                let (mut lo, mut hi) = (i64::MAX, i64::MIN);
                for x in xa.max(0)..xb.min(ink.w() as i64) {
                    if (l.0..=l.1).any(|y| claims.free(ink, x, y + (row.band.slope * (x as f64 - w / 2.0)).round() as i64)) {
                        lo = lo.min(x);
                        hi = hi.max(x);
                    }
                }
                let wide = hi >= lo && (hi - lo) as f64 >= (xb - xa) as f64 * 0.25;
                full += (full > 0 || (((l.1 - l.0 + 1) as f64) >= h * 0.9 && wide)) as usize;
                keep = k + 1;
            }
            lines.truncate(keep);
            // 谱后的诗行另切一遍：独占一行的段号墨少，按字行的密度门进不来
            let from = lines.last().map_or(ya, |l| l.1 + 1);
            stanza_lines = cut_lines_at(ink, &claims, row.band.slope, from, yb, (0, ink.w() as i64), h * 0.25, (one > 0.0).then_some(one), LABEL_INK);
        }
        let note_ix: Vec<usize> = (0..notes[i].nums.len()).filter(|&k| notes[i].nums[k].digit != 0).collect();
        let note_xs: Vec<f64> = note_ix.iter().map(|&k| notes[i].nums[k].bbox.cx()).collect();
        let mut pend: Vec<Pending> = Vec::new();
        for (y0, y1) in lines {
            let mut ranks = LineRanks::default();
            let mut chars: Vec<Ch> = Vec::new();
            let mut foreign = 0;
            for mut seg in read_segs(ink, &claims, ocr, row.band.slope, y0, y1, xa, xb, Some(&mut ranks), Some((one, &mut foreign))) {
                // 跳转记号（Fine、D.S. al Fine）不是词：记下位置挂到音上，从行里拿掉
                if let Some((word, x, cut)) = jump_in(&seg) {
                    jumps.push((i, word, x, (y0 + y1) as f64 / 2.0));
                    seg.drain(cut);
                    if seg.iter().all(|c| c.ch == ' ') {
                        continue;
                    }
                }
                if let Some(l) = chars.last() {
                    let x = l.x1;
                    chars.push(Ch { ch: ' ', x0: x, x1: x });
                }
                chars.extend(seg);
            }
            // 几行挤成一截、按等分切开时，切线会穿过字：下一行读到的是上一行字的下半截（「需在于你」读成「而任了你」）。
            let text: String = chars.iter().map(|c| c.ch).collect();
            if std::env::var("OMR_JP_DEBUG").is_ok() {
                eprintln!("行{i} 词带 y{y0}-{y1}: {text}{}", if foreign > 0 { format!("（剔别行露进来的 {foreign} 段）") } else { String::new() });
            }
            // 带转调记号的一截（「poco rall. 转1=F（前3=后2）」，下一行谱头顶上的说明挤进词带）：不是歌词，转调记下来
            if !last {
                if let Some((a, b, key)) = key_change_in(&text) {
                    keys.push(KeyMark { x: chars[a].x0, x1: chars[b - 1].x1, y: (y0 + y1) as f64 / 2.0, key });
                    continue;
                }
            }
            // 整行只是一组圆括号里的说明（「(4个*小节第3拍和弦可挪至第2.5拍)」）：不是歌词
            if paren_note(&text) {
                continue;
            }
            // 下一行谱头顶上的和弦行、弧与点凑成的一截不是歌词
            let near_next = !last && (yb - y1) as f64 <= h * 1.3;
            // 和弦行夹着段落名（「E 【Chorus】 A D E」）也是：段落名、方括号注记先剔掉再看覆盖率
            let chordish = chords::is_annotation_line(&text);
            // 英文歌词：至少三个三字母以上的小写词（和弦行、跳转记号、段落名到不了）
            let words = text.split(|c: char| !c.is_ascii_lowercase()).filter(|w| w.len() >= 3).count();
            if (!last && chordish) || (near_next && han_count(&text) < 2 && words < 3) {
                continue;
            }
            // 下一行头顶的表情记号行（「17 （合唱）mf poco rit.」，issue 41：缺声部系统的下一截谱行离得远，过了上面的 near_next）
            if !last && expression_line(&text) {
                continue;
            }
            // 没认全的减时线、弧凑成的一截：比一行字矮得多，或读出来只有横杠
            // 英文歌词行比汉字行矮，不按行高丢
            let junk = text.chars().filter(|&c| is_han(c)).all(|c| "一二三".contains(c))
                && ((((y1 - y0 + 1) as f64) < one * 0.75 && words < 3) || !text.chars().any(|c| c.is_ascii_alphabetic()));
            if junk || note_xs.is_empty() {
                continue;
            }
            // 弧、穿过弧的小节线、点凑出来的「字」：读出的汉字多，行里够一个字身大小的块却少（字至少有一块够半个字高）
            let han = han_count(&text);
            if han > 0 {
                let mid = w / 2.0;
                // 画在图框里的字（谱尾的徽标）不算：块落在一个比两行字还大的块的外框里。
                // 外框连本谱行的数字也包住的是整页的边框，不是徽标框（整页带框的谱，字全在页框里）
                let (ra, rb) = (row.top_at(mid), row.bottom_at(mid));
                let (rx0, rx1) = row.cells.first().zip(row.cells.last()).map_or((mid, mid), |(a, b)| (a.x0 as f64, b.x1 as f64));
                let big: Vec<&Rect> = ink
                    .comps()
                    .iter()
                    .filter(|k| k.rect.h >= one * 2.0 && k.rect.w >= one * 2.0)
                    .map(|k| &k.rect)
                    .filter(|b| !(b.x <= rx0 && b.right() >= rx1 && b.y <= ra && b.bottom() >= rb))
                    .collect();
                let blobs = ink
                    .comps()
                    .iter()
                    .filter(|k| {
                        let cy = k.cy - row.band.slope * (k.cx - mid);
                        cy >= y0 as f64 && cy <= y1 as f64 && k.rect.h >= one * 0.4 && k.rect.h <= one * 1.4 && k.rect.w <= one * 1.6
                    })
                    .filter(|k| !big.iter().any(|b| b.x <= k.rect.x && b.right() >= k.rect.right() && b.y <= k.rect.y && b.bottom() >= k.rect.bottom()))
                    .count();
                if blobs * 2 < han {
                    if std::env::var("OMR_JP_DEBUG").is_ok() {
                        eprintln!("  丢：字身块 {blobs}、汉字 {han}");
                    }
                    continue;
                }
            }
            let (margin, body) = margin_label(&chars, note_xs[0] - notes[i].nums[note_ix[0]].bbox.w / 2.0, h);
            let body = strip_inline_refrain(body);
            let mut lr = syllables(&body);
            if margin.is_some() {
                lr.label = margin;
            } else if let Some(l) = lr.label.as_mut() {
                // 数字段号后面的点读丢时一律补了点；回原图看数字与后一个字之间有没有一团墨，没有就照谱面不带点
                if l.ends_with('.') && !chars.iter().any(|c| c.ch == '.' || c.ch == '．') {
                    let k = chars.iter().position(|c| c.ch.is_ascii_digit());
                    if let Some(k) = k {
                        let d = &chars[k + l.len() - 2];
                        if let Some(nx) = chars.get(k + l.len() - 1) {
                            // 数字与后一个字的字心之间、行的下半截有没有一个点大小的独立小块（OCR 字位不准，量空白列会量进邻字）
                            let lh = (y1 - y0 + 1) as f64;
                            let ymid = (y0 + y1) as f64 / 2.0;
                            let mid = w / 2.0;
                            let dot = ink.comps().iter().any(|k| {
                                let cy = k.cy - row.band.slope * (k.cx - mid);
                                k.rect.w <= lh * 0.3 && k.rect.h <= lh * 0.3 && k.cx > d.cx() && k.cx < nx.cx() && cy >= ymid && cy <= y1 as f64 + 2.0
                            });
                            if !dot {
                                l.pop();
                            }
                        }
                    }
                }
            }
            // 印在休止符正下方的字不唱（跟我唱首歌「1̇ 1̇ 6 0 | 0 0 0 0」下面的「拍拍手 (拍手)」，括号里是休止处的拍手声）：
            // 不剔的话对位保序、只认音，这几个字顺到后面的音上，把后一小节的词挤成一团。判法：字心离最近的休止不过 0.4 字号、
            // 离最近的音比离那个休止远一倍以上且不近于 0.8 字号（相邻音之间的字、偏出半个字的字照常对位）。
            // 剔出来的字不丢：连着的几个字并成一条，挂成头一个字底下那个休止的下方注记（`below_mark`）
            let rest_ix: Vec<usize> = (0..notes[i].nums.len()).filter(|&k| notes[i].nums[k].digit == 0).collect();
            let mut rest_words: Vec<(usize, String)> = Vec::new();
            if !rest_ix.is_empty() {
                let near = |x: f64, ks: &[usize]| ks.iter().map(|&k| (k, (notes[i].nums[k].bbox.cx() - x).abs())).min_by(|a, b| a.1.total_cmp(&b.1));
                let mut keep = Vec::with_capacity(lr.syls.len());
                let mut prev_out = false;
                for s in std::mem::take(&mut lr.syls) {
                    let (rk, dr) = near(s.x, &rest_ix).unwrap();
                    let dn = near(s.x, &note_ix).map_or(f64::INFINITY, |p| p.1);
                    if dr <= h * 0.4 && dn >= (dr * 2.0).max(h * 0.8) {
                        match rest_words.last_mut() {
                            Some((_, t)) if prev_out => t.push_str(&s.text),
                            _ => rest_words.push((rk, s.text.clone())),
                        }
                        prev_out = true;
                    } else {
                        keep.push(s);
                        prev_out = false;
                    }
                }
                lr.syls = keep;
                if std::env::var("OMR_JP_DEBUG").is_ok() && !rest_words.is_empty() {
                    eprintln!("  休止下的字记注记 {rest_words:?}");
                }
            }
            if lr.syls.is_empty() {
                continue;
            }
            // 英文按词左缘对位（音节起始 x 对音心；长词的字心常落到后一个音上，`dear` 罩着 `1̲ 1̲`）
            let latin = |s: &dolce_omr_core::text::lyrics::Syl| s.text.chars().any(|c| c.is_ascii_alphabetic()) && !s.text.chars().any(is_han);
            let at0 = align(&lr.syls.iter().map(|s| if latin(s) { s.x - s.w / 2.0 } else { s.x }).collect::<Vec<_>>(), &note_xs);
            // 一个英文词底下罩着几个没人认领的音（整词印在两三个音底下、没印连字符）：等弧认完再按拼写切（`split_spanning_words`），
            // 这里先记下词的字迹范围
            let placed: Vec<(dolce_omr_core::text::lyrics::Syl, usize)> = lr.syls.iter().cloned().zip(at0.iter().copied()).collect();
            let line_h = (y1 - y0 + 1) as f64;
            let at: Vec<usize> = placed.iter().map(|p| p.1).collect();
            lr.syls = placed.into_iter().map(|p| p.0).collect();
            // (音下标, 字, 把握不大)
            let syls: Vec<(usize, String, bool)> = lr
                .syls
                .iter()
                .zip(&at)
                .map(|(s, &k)| {
                    // 英文音节后面印着连字符（接下一个音节）的，字后带「-」（写出端转 `\-`）
                    let hy = matches!(s.syllabic, dolce_omr_core::text::lyrics::Syllabic::Begin | dolce_omr_core::text::lyrics::Syllabic::Middle);
                    let text = if hy { format!("{}-", s.text) } else { s.text.clone() };
                    (note_ix[k], text, s.text.chars().any(is_han) && ranks.doubt_xs.iter().any(|&x| (x - s.x).abs() <= s.w / 2.0 + 0.5))
                })
                .collect();
            // 英文词的字迹范围（左缘、过末字中部的右缘），按音下标
            let exts: Vec<(usize, f64, f64)> = lr
                .syls
                .iter()
                .zip(&at)
                .filter(|(s, _)| s.text.chars().any(|c| c.is_ascii_alphabetic()) && !s.text.chars().any(is_han))
                .map(|(s, &k)| (note_ix[k], s.x - s.w / 2.0 - line_h * 0.3, s.x + s.w / 2.0 - line_h * 0.3))
                .collect();
            // 字落在音正下方（0.4 字号内）的比例：夹在谱行间的普通文字与同行各段词错开（见下）
            let han: Vec<&Ch> = chars.iter().filter(|c| is_han(c.ch)).collect();
            let ratio = (han.len() >= 4).then(|| han.iter().filter(|c| note_xs.iter().any(|&x| (x - c.cx()).abs() <= h * 0.4)).count() as f64 / han.len() as f64);
            let region = TextRegion { text, bbox: Rect::new(chars.first().map_or(0.0, |c| c.x0), y0 as f64, chars.last().map_or(0.0, |c| c.x1) - chars.first().map_or(0.0, |c| c.x0), (y1 - y0 + 1) as f64), chars: Vec::new() };
            // 各音节里汉字的候选（音节里只一个汉字的才挂；按字心就近对上逐字候选）
            let alts: Vec<Option<CharAlts>> = lr
                .syls
                .iter()
                .map(|s| {
                    if han_count(&s.text) != 1 {
                        return None;
                    }
                    let (cx, a, sc) = ranks.chars.iter().filter(|c| (c.0 - s.x).abs() <= s.w / 2.0 + 1.0).min_by(|p, q| (p.0 - s.x).abs().total_cmp(&(q.0 - s.x).abs()))?;
                    let hw = s.w.min((y1 - y0 + 1) as f64) / 2.0;
                    Some((a.clone(), sc.clone(), Rect::new(cx - hw, y0 as f64, hw * 2.0, (y1 - y0 + 1) as f64)))
                })
                .collect();
            let cells: Vec<TextRegion> = lr
                .syls
                .iter()
                .filter(|s| !s.text.trim().is_empty())
                .map(|s| TextRegion { text: s.text.clone(), bbox: Rect::new(s.x - s.w / 2.0, y0 as f64, s.w.max(1.0), (y1 - y0 + 1) as f64), chars: Vec::new() })
                .collect();
            pend.push(Pending { syls, alts, cells, exts, label: lr.label, region, ratio, gap: (y0 - ya) as f64, rest_words });
        }
        // 与同谱行别的歌词行错开、字不落在音下的一行是夹在谱行间的普通文字（青年诗歌 16《神圣罗曼史》第 4 行词下
        // 「(副歌接下一页 注：…)」只有 0.42，同行四段词都是 1.00）。只比同一谱行：四声部谱的词对的是另一声部的音，整行几段一起低
        let ratios: Vec<Option<f64>> = pend.iter().map(|p| p.ratio).collect();
        let misaligned = |k: usize| {
            let Some(a) = ratios[k].filter(|&a| a < 0.6) else { return false };
            let sib: Vec<f64> = ratios.iter().enumerate().filter(|&(j, v)| j != k && v.is_some_and(|v| v >= 0.8)).map(|(_, v)| v.unwrap()).collect();
            sib.len() >= 2 && median(&sib, 0.0) - a >= 0.35
        };
        let mut verse = 0usize;
        for (k, p) in pend.into_iter().enumerate() {
            if misaligned(k) {
                if std::env::var("OMR_JP_DEBUG").is_ok() {
                    eprintln!("  丢：与同行各段词错开 {}", p.region.text);
                }
                continue;
            }
            written.push((i, verse, regions.len(), regions.len() + p.cells.len(), p.syls.iter().map(|x| x.1.chars().count()).sum(), p.syls.iter().map(|x| han_count(&x.1)).sum()));
            for ((ni, t, doubt), alt) in p.syls.into_iter().zip(p.alts) {
                let n = &mut notes[i].nums[ni];
                if n.lyrics.len() <= verse {
                    n.lyrics.resize(verse + 1, String::new());
                }
                if let Some((alts, scores, bbox)) = alt {
                    n.lyric_alts.push(crate::result::LyricAlt { verse, idx: han_count(&n.lyrics[verse]), alts, scores, bbox });
                }
                n.lyrics[verse].push_str(&t);
                if doubt && !n.lyric_doubt.contains(&verse) {
                    n.lyric_doubt.push(verse);
                }
            }
            for (ni, x0, x1) in p.exts {
                notes[i].nums[ni].word_ext.push((verse, x0, x1));
            }
            // 休止下的字：同一个休止下几段各有一条的，分行印、上面一段的在前
            for (ni, t) in p.rest_words {
                let m = &mut notes[i].nums[ni].below_mark;
                *m = Some(match m.take().filter(|w| !w.is_empty()) {
                    Some(w) => format!("{w}\n{t}"),
                    None => t,
                });
            }
            if labels[i].len() <= verse {
                labels[i].resize(verse + 1, String::new());
            }
            labels[i][verse] = p.label.unwrap_or_default();
            if verse == 0 {
                first_gaps.push(p.gap);
            }
            regions.extend(p.cells);
            verse += 1;
        }
        max_verses = max_verses.max(verse);
    }
    drop_pseudo_verses(notes, labels, regions, &written);
    fill_verse_labels(labels);
    // 跳转记号落位：作用于小节末，归 x 处或其左边最近的那个音；行按 y 就近取（`D.C. al Fine` 常印在下一行的右上方），印在音符带下方的记 below
    for (ri, word, x, y) in jumps {
        let mut r = ri;
        if r + 1 < rows.len() && rows[r + 1].top_at(x) - y < y - rows[r].bottom_at(x) {
            r += 1;
        }
        let nums = &mut notes[r].nums;
        if nums.is_empty() {
            continue;
        }
        let mut bi = nums.len() - 1;
        while bi > 0 && nums[bi].bbox.cx() > x {
            bi -= 1;
        }
        if !nums[bi].jump_marks.iter().any(|w| w == word) {
            nums[bi].jump_marks.push(word.to_string());
        }
        if y > rows[r].bottom_at(x) && !nums[bi].jump_below.iter().any(|w| w == word) {
            nums[bi].jump_below.push(word.to_string());
        }
    }
    stanzas(ink, &claims, rows, notes, labels, ocr, &stanza_lines, stanza_regions, footnotes, post);
}

/// 剔伪段：谱行下方的噪声、记号（弧与「渐慢 rit.」凑成的一截，迦南 1775）被当成额外的一段词。真段有字的谱行横跨全曲：
/// 有字谱行数不到主段（有字谱行最多的那段）一半的，在它出现的那一行还得是完整一行——字数到主段同一谱行的六成——才留
/// （多段谱的第 2..N 段只印在主歌那几行）。主段是汉字词的只比汉字数（拉丁碎字凑不成一行中文词）。
/// 段号漏读补齐：一谱行上读出来的阿拉伯段号（≥2 个）都恰好是「行序+1」、印法（后缀）一样，
/// 这一行上别的歌词行没读出号的也照「行序+1」补上——号常与首字或连谱号粘着、读丢（新编赞美诗·四声部 2《三一来临歌》「4圣」）。
pub(super) fn fill_verse_labels(labels: &mut [Vec<String>]) {
    for ls in labels.iter_mut() {
        let read: Vec<(usize, &str)> = ls.iter().enumerate().filter(|(_, l)| !l.is_empty()).map(|(v, l)| (v, l.as_str())).collect();
        if read.len() < 2 || read.len() == ls.len() {
            continue;
        }
        let mut suffix: Option<&str> = None;
        let ok = read.iter().all(|&(v, l)| {
            let d = l.trim_end_matches(|c: char| !c.is_ascii_digit());
            let suf = &l[d.len()..];
            d.parse::<usize>().ok() == Some(v + 1) && *suffix.get_or_insert(suf) == suf
        });
        if !ok {
            continue;
        }
        let suf = suffix.unwrap_or("").to_string();
        for (v, l) in ls.iter_mut().enumerate() {
            if l.is_empty() {
                *l = format!("{}{suf}", v + 1);
            }
        }
    }
}

/// 按视觉行序整体决定去留；剔掉的连歌词区一起去（认弧时按歌词区封顶）。
pub(super) fn drop_pseudo_verses(notes: &mut [RowNotes], labels: &mut [Vec<String>], regions: &mut Vec<TextRegion>, written: &[(usize, usize, usize, usize, usize, usize)]) {
    use std::collections::{HashMap, HashSet};
    let mut rows_of: HashMap<usize, HashSet<usize>> = HashMap::new();
    for &(r, v, _, _, n, _) in written {
        if n > 0 {
            rows_of.entry(v).or_default().insert(r);
        }
    }
    let primary = rows_of.values().map(|s| s.len()).max().unwrap_or(0);
    let Some(pv) = rows_of.iter().max_by_key(|(v, s)| (s.len(), std::cmp::Reverse(**v))).map(|(v, _)| *v) else { return };
    let count = |r: usize, v: usize, han: bool| written.iter().filter(|w| w.0 == r && w.1 == v).map(|w| if han { w.5 } else { w.4 }).sum::<usize>();
    let mut real: HashSet<usize> = HashSet::new();
    for &(r, v, _, _, _, _) in written {
        if rows_of.get(&v).map_or(0, |s| s.len()) * 2 >= primary {
            real.insert(v);
            continue;
        }
        let han = count(r, pv, true) * 2 >= count(r, pv, false);
        let rf = count(r, pv, han);
        if rf > 0 && count(r, v, han) as f64 >= rf as f64 * 0.6 {
            real.insert(v);
        }
    }
    let mut gone: Vec<usize> = Vec::new();
    for &(r, v, ra, rb, _, _) in written {
        if real.contains(&v) {
            continue;
        }
        if std::env::var("OMR_JP_DEBUG").is_ok() {
            eprintln!("  丢伪段 行{r} 段{v}: {}", regions[ra..rb].iter().map(|c| c.text.as_str()).collect::<String>());
        }
        for n in notes[r].nums.iter_mut() {
            if let Some(t) = n.lyrics.get_mut(v) {
                t.clear();
            }
            n.lyric_doubt.retain(|&d| d != v);
            n.word_ext.retain(|e| e.0 != v);
            n.lyric_alts.retain(|a| a.verse != v);
        }
        if let Some(l) = labels[r].get_mut(v) {
            l.clear();
        }
        gone.extend(ra..rb);
    }
    // 各行末尾空下来的段截掉
    for (r, rn) in notes.iter_mut().enumerate() {
        let keep = rn.nums.iter().map(|n| n.lyrics.iter().rposition(|t| !t.is_empty()).map_or(0, |k| k + 1)).max().unwrap_or(0);
        for n in rn.nums.iter_mut() {
            n.lyrics.truncate(keep);
        }
        labels[r].truncate(keep.max(labels[r].iter().rposition(|l| !l.is_empty()).map_or(0, |k| k + 1)).min(labels[r].len()));
    }
    gone.sort_unstable();
    for ri in gone.into_iter().rev() {
        regions.remove(ri);
    }
}

/// 一个英文词底下罩着几个没人认领的音（整词印在两三个音底下、没印连字符）：按拼写切成那么多段。
/// 罩住 = 音的中心落在词的字迹范围里；没人认领 = 本段这个音上没字、不是休止、不是弧 / 延音线的后续音（那是一字多音，本就该空着，
/// `every` 罩着 `2·⌒1̲`）。词心可能落在后一个音上（对音按就近）：往左把字迹范围里空着、不是后续音的也收进来。
/// 罩着的音比切得出的段多（`cono` 罩着 `6̲ 5̲ 6̲`）：从左取能切出的段数，剩下的是一字多音。弧要先认完，故在认弧之后做。
pub fn split_spanning_words(notes: &mut [RowNotes]) {
    for rn in notes.iter_mut() {
        let nums = &mut rn.nums;
        let mut cont = Vec::with_capacity(nums.len());
        let mut depth = 0i64;
        for n in nums.iter() {
            cont.push(depth > 0 || n.tie_stop);
            depth = (depth + n.slur_start as i64 - n.slur_stop as i64).max(0);
        }
        for k in (0..nums.len()).rev() {
            for (v, ex0, ex1) in nums[k].word_ext.clone() {
                let Some(text) = nums[k].lyrics.get(v).cloned() else { continue };
                let empty = |n: &crate::result::JpNum| n.lyrics.get(v).is_none_or(|t| t.is_empty());
                let free = |i: usize, nums: &[crate::result::JpNum]| empty(&nums[i]) && nums[i].digit != 0 && nums[i].digit != crate::result::RHYTHM_DIGIT;
                let mut first = k;
                while first > 0 && !cont[first] && free(first - 1, nums) && nums[first - 1].bbox.cx() >= ex0 {
                    first -= 1;
                }
                let mut span: Vec<usize> = (first..=k).collect();
                let mut i = k + 1;
                while i < nums.len() && nums[i].bbox.cx() < ex1 && free(i, nums) && !cont[i] {
                    span.push(i);
                    i += 1;
                }
                let (word, hy) = match text.strip_suffix('-') {
                    Some(w) => (w.to_string(), true),
                    None => (text.clone(), false),
                };
                let mut parts = None;
                while span.len() >= 2 {
                    parts = dolce_omr_core::text::ensyllable::split_english_word(&word, span.len());
                    if parts.is_some() {
                        break;
                    }
                    span.pop();
                }
                let Some(parts) = parts else { continue };
                let doubt = nums[k].lyric_doubt.contains(&v);
                nums[k].lyrics[v].clear();
                nums[k].lyric_doubt.retain(|&d| d != v);
                let last = parts.len() - 1;
                for (j, (t, &n)) in parts.into_iter().zip(&span).enumerate() {
                    let ly = &mut nums[n].lyrics;
                    if ly.len() <= v {
                        ly.resize(v + 1, String::new());
                    }
                    ly[v] = if j == last && hy { format!("{t}-") } else { t };
                    if doubt && !nums[n].lyric_doubt.contains(&v) {
                        nums[n].lyric_doubt.push(v);
                    }
                }
            }
        }
    }
}

/// 一段字里的跳转记号：整段是记号，或含汉字的段末尾带一个写全的（`远。Fine`、`D.C.`），
/// 或段头一个写全的、后面紧接着词（`D.C.感恩祂爱`：小字记号写在反复回去那句词的左上角，读进同一段）。
/// 回 (记号, 起始 x, 段里要拿掉的字区间)。`D.S. al Fine` 记成 `D.S.`（收尾 Fine 由写出端推）。
pub(super) fn jump_in(seg: &[Ch]) -> Option<(&'static str, f64, std::ops::Range<usize>)> {
    let text: String = seg.iter().map(|c| c.ch).collect();
    let m = chords::JUMP.find_iter(&text).next()?;
    let han = text.chars().any(is_han);
    let full = m.as_str().contains("Fine") || m.as_str().matches(['.', '·']).count() >= 2;
    let before = text[..m.start()].chars().count();
    let after = text[m.end()..].trim();
    let lead = text[..m.start()].trim().is_empty();
    let cut = if han && full && lead && !after.is_empty() {
        before..text[..m.end()].chars().count()
    } else {
        before..seg.len()
    };
    if han && !(full && (after.is_empty() || lead)) {
        return None;
    }
    if !han && !lead {
        return None;
    }
    let t: String = m.as_str().chars().filter(|c| !c.is_whitespace() && !".,·".contains(*c)).collect::<String>().to_uppercase();
    let word = if t.starts_with("FINE") {
        "Fine"
    } else if t.starts_with("TO") {
        "To Coda"
    } else if t.starts_with("DS") {
        "D.S."
    } else {
        "D.C."
    };
    Some((word, seg.get(before).map_or(0.0, |c| c.x0), cut))
}

/// 谱后单独排版的附段歌词（诗行，不跟音符对齐）：以段号起头的一段，字数与第 1 段前几行谱的字位数对得上（差不过 2）时，
/// 按第 1 段的字位骨架逐字落到音上。分栏排的按栏从左到右、栏内从上到下读。
pub(super) fn stanzas(ink: &Ink, claims: &Claims, rows: &[RowFrame], notes: &mut [RowNotes], labels: &mut [Vec<String>], ocr: &CachedOcr, lines: &[(i64, i64)], regions: &mut Vec<TextRegion>, footnotes: &mut Vec<String>, post: &mut Vec<String>) {
    if lines.is_empty() || rows.is_empty() {
        return;
    }
    let slope = rows[rows.len() - 1].band.slope;
    let hh = median(&lines.iter().map(|l| (l.1 - l.0 + 1) as f64).collect::<Vec<_>>(), 1.0);
    // 谱后横贯版心的一道细横线（选本诗歌 712 附段与注释之间）：线下各行是页脚注释，不当附段
    let rule = foot_rule(ink, rows, lines, hh);
    if std::env::var("OMR_JP_DEBUG").is_ok() {
        eprintln!("谱后分隔线 {rule:?}");
    }
    let mut foot_lines: Vec<(i64, Vec<Ch>)> = Vec::new();
    // 各段文字，带栏位（段左缘）与行的上下沿
    let mut segs: Vec<(f64, i64, Vec<Ch>, i64)> = Vec::new();
    for &(y0, y1) in lines {
        for seg in read_segs(ink, claims, ocr, slope, y0, y1, 0, ink.w() as i64, None, None) {
            if std::env::var("OMR_JP_DEBUG").is_ok() {
                eprintln!("谱后 y{y0}: {}", seg.iter().map(|c| c.ch).collect::<String>());
            }
            if rule.is_some_and(|r| y0 > r) {
                // 同一行读成几截的按左右接上
                match foot_lines.last_mut() {
                    Some((y, l)) if *y == y0 => {
                        let x = l.last().map_or(0.0, |c| c.x1);
                        l.push(Ch { ch: ' ', x0: x, x1: x });
                        l.extend(seg);
                    }
                    _ => foot_lines.push((y0, seg)),
                }
                continue;
            }
            for part in split_inner_labels(seg) {
                if let Some(x) = part.first().map(|c| c.x0) {
                    segs.push((x, y0, part, y1));
                }
            }
        }
    }
    if rule.is_some() && !foot_lines.is_empty() {
        footnotes.push("-".to_string());
        footnotes.extend(footnote_items(&foot_lines.iter().map(|(_, l)| l.iter().map(|c| c.ch).collect::<String>()).collect::<Vec<_>>()));
    }
    // 分栏排的附段（青年诗歌 177「二.」「三.」、202「二」「四」左右两栏各是一段）：同一行有两段以段号「二」以上起头，
    // 这些段号的左缘是栏首，栏首上的段不当前一栏诗句的后半句接回去（左右半行连读的〔190〕每块只有一个段号，不受影响）
    let labelish = |seg: &[Ch]| {
        let t: Vec<char> = seg.iter().map(|c| c.ch).filter(|c| !" (（".contains(*c)).collect();
        t.first().is_some_and(|c| CN_NUM.contains(*c) && *c != '一') && t.get(1).is_none_or(|c| STANZA_SEP.contains(*c) || is_han(*c))
    };
    let mut label_cols: Vec<f64> = Vec::new();
    for s in &segs {
        let same: Vec<f64> = segs.iter().filter(|t| t.1 == s.1 && labelish(&t.2)).map(|t| t.0).collect();
        if same.len() >= 2 {
            label_cols.extend(same);
        }
    }
    // 同一行里隔着不大空当的后一段是诗句中间断开的后半句（不是另一栏），接回左边那段——除非它以带分隔的段号起头；
    // 本页没有并排段号的不分栏，空当再大也是同一句的后半（选本诗歌 712 附段上下半句之间空出三个多字）
    let strict_start = |seg: &[Ch]| {
        let t: Vec<char> = seg.iter().map(|c| c.ch).filter(|c| !" (（".contains(*c)).collect();
        t.first().is_some_and(|c| CN_NUM.contains(*c) || c.is_ascii_digit()) && t.get(1).is_some_and(|c| STANZA_SEP.contains(*c) || ")）".contains(*c) || c.is_ascii_digit())
    };
    // 栏里不带段号的行（177「四」「五」两栏末行同排）：起点与别的两行以上的右段起点对齐（一个行高内）的也是栏首——只在本页有并排段号时看
    let mut right_xs: Vec<f64> = Vec::new();
    if !label_cols.is_empty() {
        for s in &segs {
            if segs.iter().any(|t| t.1 == s.1 && t.0 < s.0 && s.0 - t.2.last().map_or(0.0, |c| c.x1) > hh) {
                right_xs.push(s.0);
            }
        }
    }
    let aligned_right = |x: f64| right_xs.iter().filter(|&&rx| (rx - x).abs() <= hh).count() >= 3;
    // 两栏末行读成一整段的（字间空当不大）：在对齐右栏起点（离段首三个行高开外）、且前面空出半个行高的字间切开
    if !right_xs.is_empty() {
        let mut out = Vec::with_capacity(segs.len());
        for (x, y0, seg, y1) in std::mem::take(&mut segs) {
            let cut = (1..seg.len()).find(|&i| seg[i].ch != ' ' && seg[i].x0 - x > hh * 3.0 && aligned_right(seg[i].x0) && seg[i].x0 - seg[..i].iter().rev().find(|c| c.ch != ' ').map_or(seg[i].x0, |c| c.x1) > hh * 0.5);
            match cut {
                Some(i) => {
                    let (a, b) = seg.split_at(i);
                    let a: Vec<Ch> = a.to_vec();
                    out.push((x, y0, a, y1));
                    out.push((b[0].x0, y0, b.to_vec(), y1));
                }
                None => out.push((x, y0, seg, y1)),
            }
        }
        segs = out;
    }
    let col_head = |x: f64, from: f64| (label_cols.iter().any(|&lx| (lx - x).abs() <= hh * 3.0) || aligned_right(x)) && (x - from).abs() > hh * 3.0;
    segs.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.total_cmp(&b.0)));
    let mut kept: Vec<(f64, i64, Vec<Ch>, i64)> = Vec::new();
    for s in segs {
        match kept.last_mut() {
            Some(k) if k.1 == s.1 && (label_cols.is_empty() || s.0 - k.2.last().map_or(0.0, |c| c.x1) <= hh * 3.0) && !strict_start(&s.2) && !col_head(s.0, k.0) => {
                let x = k.2.last().map_or(0.0, |c| c.x1);
                k.2.push(Ch { ch: ' ', x0: x, x1: x });
                k.2.extend(s.2);
            }
            _ => kept.push(s),
        }
    }
    let mut segs = kept;
    // 分栏：左缘相差不过 3 行高的归一栏；本页没有并排段号的不分栏，只按上下读（段号行比续行往左凸出几个字，〔选本诗歌 712〕）
    let mut cols: Vec<f64> = Vec::new();
    for s in &segs {
        if !cols.iter().any(|&c| label_cols.is_empty() || (c - s.0).abs() <= hh * 3.0) {
            cols.push(s.0);
        }
    }
    cols.sort_by(f64::total_cmp);
    let col_of = |x: f64| cols.iter().position(|&c| label_cols.is_empty() || (c - x).abs() <= hh * 3.0).unwrap_or(0);
    segs.sort_by(|a, b| col_of(a.0).cmp(&col_of(b.0)).then(a.1.cmp(&b.1)));
    // 谱里已有的段数（各音歌词段数的最大）
    let score_verses = notes.iter().flat_map(|rn| rn.nums.iter().map(|n| n.lyrics.len())).max().unwrap_or(1).max(1);
    // 以段号起头的切成段（带各行原文与源框）
    let mut blocks: Vec<(String, Vec<Ch>, Vec<TextRegion>)> = Vec::new();
    let mut prev_bot: Option<i64> = None;
    // 分隔线下的注释已先记进 footnotes；这里只看本轮读到的「注：」
    let notes_before = footnotes.len();
    for (_, y0, seg, y1) in segs {
        let text: String = seg.iter().map(|c| c.ch).collect();
        let (xa, xb) = (seg.first().map_or(0.0, |c| c.x0), seg.last().map_or(0.0, |c| c.x1));
        let region = TextRegion { text: text.clone(), bbox: Rect::new(xa, y0 as f64, xb - xa, (y1 - y0 + 1) as f64), chars: Vec::new() };
        // 「注：…」起头的整段是页脚注：从这一行起，行距不过 1.5 倍行高的接续行并成一条；隔开的下一个「注」另起一条
        if FOOTNOTE.is_match(text.trim_start()) || footnotes.len() > notes_before {
            let t = text.trim().to_string();
            if FOOTNOTE.is_match(&t) {
                footnotes.push(t);
            } else if prev_bot.is_some_and(|b| (y0 - b) as f64 <= hh * 1.5) {
                if let Some(f) = footnotes.last_mut() {
                    f.push_str(&t);
                }
            } else {
                prev_bot = None;
                continue;
            }
            prev_bot = Some(y1);
            continue;
        }
        let lead = seg.iter().position(|c| c.ch != ' ' && c.ch != '(' && c.ch != '（').unwrap_or(0);
        let c0 = seg[lead].ch;
        let digits = seg[lead..].iter().take_while(|c| c.ch.is_ascii_digit()).count();
        // 段号独占一行的（「二」底下才是诗行）也起一段
        let alone = seg[lead + 1..].iter().all(|c| STANZA_SEP.contains(c.ch) || " )）".contains(c.ch));
        // 汉字段号后面跟着分隔（「二、」「三.」）或独占一行；直接粘着诗行的（「二我虽忘祂」）得是接下来该到的那个段号——
        // 诗行本身常以「一」起头（「一面运行」）。头一段该到的是谱里已有段数的下一个
        let cn_sep = seg.get(lead + 1).is_some_and(|c| STANZA_SEP.contains(c.ch) || " )）".contains(c.ch));
        let cn: Vec<char> = CN_NUM.chars().collect();
        let expect = match blocks.last() {
            Some(b) => b.0.chars().next().and_then(|c| cn.iter().position(|&d| d == c)).map(|k| k + 1),
            None => Some(score_verses),
        };
        let glued = expect.and_then(|k| cn.get(k)).is_some_and(|&c| c == c0);
        let label = if CN_NUM.contains(c0) && ((seg.len() > lead + 2 && (cn_sep || glued)) || alone) {
            // 段号照谱面记（同谱下行首的段号）：后面印着的顿号、点一并记（「二、」）
            let sep = seg.get(lead + 1).map(|c| c.ch).filter(|&c| STANZA_SEP.contains(c));
            Some((sep.map_or(c0.to_string(), |c| format!("{c0}{c}")), lead + 1))
        } else if (1..=2).contains(&digits) && seg.get(lead + digits).is_some_and(|c| ".．、 ".contains(c.ch) || is_han(c.ch)) {
            Some((seg[lead..lead + digits].iter().map(|c| c.ch).collect::<String>() + if seg[lead + digits].ch == '.' { "." } else { "" }, lead + digits))
        } else {
            None
        };
        match label {
            Some((l, n)) => {
                let mut body = &seg[n..];
                while body.first().is_some_and(|c| STANZA_SEP.contains(c.ch) || ")） ".contains(c.ch)) {
                    body = &body[1..];
                }
                blocks.push((l, body.to_vec(), vec![region]));
            }
            None => {
                if let Some(b) = blocks.last_mut() {
                    b.1.push(Ch { ch: ' ', x0: 0.0, x1: 0.0 });
                    b.1.extend(seg);
                    b.2.push(region);
                }
            }
        }
    }
    // 分栏排的按栏读出来是「二 四 三 五」：段号都认得出时按段号排
    let label_value = |l: &str| -> Option<usize> {
        let c = l.chars().next()?;
        CN_NUM.chars().position(|d| d == c).map(|k| k + 1).or_else(|| l.trim_end_matches('.').parse().ok())
    };
    if blocks.iter().all(|b| label_value(&b.0).is_some()) {
        blocks.sort_by_key(|b| label_value(&b.0));
    }
    // 第 1 段的字位骨架：各行里第 1 段有字的音
    let slots: Vec<Vec<usize>> = notes.iter().map(|rn| (0..rn.nums.len()).filter(|&k| rn.nums[k].lyrics.first().is_some_and(|t| !t.is_empty())).collect()).collect();
    let base = notes.iter().find(|rn| !rn.nums.is_empty()).map_or(1, |rn| rn.nums.iter().map(|n| n.lyrics.len()).max().unwrap_or(1)).max(1);
    // 第 1 段逐字：(行, 音, 字)，按句对用
    let base_syls: Vec<(usize, usize, String)> = slots.iter().enumerate().flat_map(|(ri, s)| s.iter().map(move |&ni| (ri, ni))).map(|(ri, ni)| (ri, ni, notes[ri].nums[ni].lyrics[0].clone())).collect();
    let base_phr = phrase_lens(base_syls.iter().map(|b| b.2.as_str()));
    // 附段能收在第 1 段的哪些句后：强句读（。！？；）或一行谱的末字（句读印法各段不一，逗号处不算收住）
    let base_ends: Vec<bool> = {
        let mut out = vec![false];
        let mut k = 0;
        for &l in &base_phr {
            k += l;
            let (ri, _, t) = &base_syls[k - 1];
            let row_end = base_syls.get(k).is_none_or(|b| b.0 != *ri);
            out.push(row_end || t.trim_end_matches(['”', '’', '"', ')', '）']).ends_with(['。', '！', '？', '；', '.', '!', '?', ';']));
        }
        out
    };
    let mut v = base;
    for (label, chars, rs) in &blocks {
        let syls = syllables(chars).syls;
        let n = syls.len();
        if n < 4 {
            continue;
        }
        // 各字落到第 1 段第几个字位（同一字位可收几个字）
        let mut place: Vec<(usize, String)> = Vec::new();
        let st_phr = phrase_lens(syls.iter().map(|s| s.text.as_str()));
        if base_phr.len() >= 2 && st_phr.len() >= 2 {
            // 按句对：差错关在句里，不往后错位
            if let Some(groups) = align_phrases(&base_phr, &st_phr, &base_ends) {
                let start = |lens: &[usize], k: usize| lens[..k].iter().sum::<usize>();
                // 组里附段多出的字并进组末的音；末组多出的是段后粘上的页码之类（「第375首」），丢掉
                let last = groups.len() - 1;
                for (gi, (br, sr)) in groups.into_iter().enumerate() {
                    let (b0, b1) = (start(&base_phr, br.start), start(&base_phr, br.end));
                    let (s0, s1) = (start(&st_phr, sr.start), start(&st_phr, sr.end));
                    let take = if gi == last { (s1 - s0).min(b1 - b0) } else { s1 - s0 };
                    for k in 0..take {
                        place.push(((b0 + k).min(b1 - 1), syls[s0 + k].text.clone()));
                    }
                }
            }
        } else {
            // 没有句读可切：取前几行谱，字位数的累计最接近这段的字数（相差不过 2）就逐字落
            let mut sum = 0usize;
            let mut best: Option<(usize, usize)> = None;
            for s in &slots {
                sum += s.len();
                if best.is_none_or(|b| sum.abs_diff(n) < b.1) {
                    best = Some((sum, sum.abs_diff(n)));
                }
            }
            if let Some((total, _)) = best.filter(|b| b.1 <= 2) {
                place = syls.iter().take(total).enumerate().map(|(k, s)| (k, s.text.clone())).collect();
            }
        }
        regions.extend(rs.iter().cloned());
        if place.is_empty() {
            // 对不上音：照印的行原样记成曲末歌词
            post.extend(rs.iter().map(|r| r.text.trim().to_string()).filter(|t| !t.is_empty()));
            continue;
        }
        v += 1;
        let mut first_row: Option<usize> = None;
        for (k, text) in place {
            let Some(&(ri, ni, _)) = base_syls.get(k) else { break };
            let num = &mut notes[ri].nums[ni];
            if num.lyrics.len() < v {
                num.lyrics.resize(v, String::new());
            }
            num.lyrics[v - 1].push_str(&text);
            first_row.get_or_insert(ri);
        }
        if let Some(ri) = first_row {
            if labels[ri].len() < v {
                labels[ri].resize(v, String::new());
            }
            labels[ri][v - 1] = label.clone();
        }
    }
}
