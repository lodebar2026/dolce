//! 和弦：谱行上方的和弦名、段落名（Verse / 副歌）按 x 落到音上。
use super::*;

/// 一行谱头顶上的和弦行：上方带里切行读字，整行是和弦记号的，各记号按左缘挂到它底下（或左边最近）的音上；
/// 一个音上已有和弦的记成这个音时值内后面换的和弦。
pub fn chords_above(ink: &Ink, row: &RowFrame, vruns: &VRuns, rn: &mut RowNotes, ocr: &CachedOcr, y_min: f64, regions: &mut Vec<TextRegion>, keys: &mut Vec<KeyMark>) {
    let h = row.h();
    let w = ink.w() as f64;
    let top = row.top_at(w / 2.0);
    // 上方带从上一行最末一行歌词的底起（有的本子和弦行离谱行四五个字号，青年诗歌 5）；首行上面是页眉，只看近处
    let reach = if y_min > 0.0 { h * 6.0 } else { h * 2.8 };
    let ya = y_min.max(top - reach).max(0.0) as i64;
    let yb = top.floor() as i64 - 1;
    if rn.nums.is_empty() {
        return;
    }
    // 贯穿几行的竖墨（扫描件纸边、连谱号）不算，否则上方带连成一截切不开
    // 弧（扁宽、墨稀，粘连的「Am」墨实）与高音点、附点（小圆块）也不算：和弦字常与下面的弧、点上下挨着连成一截，取条就把弧切进字里读乱
    let marks = ink.comps().iter().filter(|k| {
        let r = &k.rect;
        // 伸进音符带半个字号以上的块是小节线之类（顶上粘着行末半弧，「主祢真伟大」读成 T、整行和弦丢；粘着房内起头的半截弧、
        // 宽过一个半字号的也是，基督是我满足二房那道粗线读成 D）：和弦字不往下伸
        r.bottom() > ya as f64 && r.y < yb as f64 && (r.bottom() > top + h * 0.5 || (r.w >= h * 0.8 && r.h <= r.w * 0.5 && r.h <= h * 0.8 && k.fill() < 0.3) || (r.w <= h * 0.3 && r.h <= h * 0.3))
    });
    // 认出的 segno、延长记号的墨也不读（`·S·D` 读成 `S·D`、和弦 D 跟着丢；延长记号的弧读成 `n`，`G Em nG G` 覆盖率不够整行丢）
    let marks: Vec<&Comp> = marks.chain(ink.comps().iter().filter(|k| rn.mark_ink.contains(&k.id))).collect();
    let mut claims = Claims::comps(ink, marks.iter().copied()).tall_runs(vruns, h * 2.2);
    // 弧顶粘着上方和弦字的块（青年诗歌 91 `F(C)⌒Dm(Am)` 弧尾连着 D，整块 164×44 过不了上面的弧门，D 读成 R、整行和弦全丢）：只扣弧那几像素
    for k in ink.comps().iter().filter(|k| k.rect.bottom() > ya as f64 && k.rect.y < yb as f64 && !marks.iter().any(|m| m.id == k.id)) {
        for (x, y) in under_glyph_arc(ink, k, h) {
            claims.mask[y as usize * claims.w + x as usize] = 1;
        }
    }
    let mut cands: Vec<ChordCand> = Vec::new();
    for (line, (y0, y1)) in cut_lines(ink, &claims, row.band.slope, ya, yb, (0, ink.w() as i64), h * 0.35, None).into_iter().enumerate() {
        let chars = read_line(ink, &claims, ocr, row.band.slope, y0, y1, 0, ink.w() as i64, None);
        let text: String = chars.iter().map(|c| c.ch).collect();
        if std::env::var("OMR_JP_DEBUG").is_ok() {
            eprintln!("上方带 y{y0}-{y1}: {text}");
        }
        // 升号印在小写 m 后面的小调和弦（「Fm♯」= F♯m）：♯ 后面是空格或行末的，原地换成 `#m`（字数不变，下标对得上）
        let mut cs: Vec<char> = text.chars().collect();
        for i in 1..cs.len().saturating_sub(1) {
            if cs[i] == 'm' && "#♯".contains(cs[i + 1]) && ('A'..='G').contains(&cs[i - 1]) && cs.get(i + 2).is_none_or(|c| c.is_whitespace()) {
                cs.swap(i, i + 1);
            }
        }
        let mut text: String = cs.into_iter().collect();
        // 曲中转调（「(副)降A大调」「D大調」）、谱行上方小印的转拍号「4/4」（首行上方带除外：那是页眉的调号拍号）
        if y_min > 0.0 {
            if let Some((a, b, key)) = key_change_in(&text) {
                keys.push(KeyMark { x: chars.get(a).map_or(0.0, |c| c.x0), x1: chars.get(b - 1).map_or(0.0, |c| c.x1), y: (y0 + y1) as f64 / 2.0, key });
                text = text.chars().enumerate().map(|(i, c)| if i >= a && i < b { ' ' } else { c }).collect();
            }
            if let Some(c) = METER_ALONE.captures(&text) {
                let (Ok(bt), Ok(ty)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) else { continue };
                let x = chars.iter().find(|c| !c.ch.is_whitespace()).map_or(0.0, |c| c.x0);
                if (1..=16).contains(&bt) && !rn.meters.iter().any(|m| (m.x - x).abs() < h) {
                    if let Some(n) = rn.nums.iter_mut().find(|n| n.bbox.right() >= x) {
                        if std::env::var("OMR_JP_DEBUG").is_ok() {
                            eprintln!("上方带转拍号 {bt}/{ty} @{x:.0}");
                        }
                        n.time_change.get_or_insert(TimeSig { beats: bt, beat_type: ty });
                        let x1 = chars.iter().rev().find(|c| !c.ch.is_whitespace()).map_or(x, |c| c.x1);
                        rn.meters.push(crate::result::RowMeter { x: (x + x1) / 2.0, beats: bt, beat_type: ty, bbox: Rect::new(x, y0 as f64, x1 - x, (y1 - y0 + 1) as f64) });
                        rn.meters.sort_by(|a, b| a.x.total_cmp(&b.x));
                    }
                }
                continue;
            }
        }
        // 段落词与力度：和弦带也是上一行歌词带的下半截，段落方框（`Chorus`、「(副歌)」）、整块的力度常印在这里（首行上方带除外：
        // 那里收的多是页眉与音符上方的碎块，读出的噪声足以凑成段落词）
        if y_min > 0.0 {
            let x_of = |i: usize| chars.get(i).map_or(0.0, |c| c.x0);
            let cn = CN_SECTION.find(&text).map(|m| (m.start(), m.end(), "(副歌)".to_string()));
            // 方括号里除了段落词还有别的字的是说明（「[接Chorus]」= 接副歌，同「[接第2段]」），不是段落名
            let in_note = |m: &regex::Match| {
                let open = text[..m.start()].rfind(['[', '【', '［']).filter(|&o| !text[o..m.start()].contains([']', '】', '］']));
                let close = text[m.end()..].find([']', '】', '］']).map(|c| m.end() + c);
                match (open, close) {
                    (Some(o), Some(c)) => {
                        let inner = &text[o..c];
                        inner.chars().skip(1).filter(|c| !c.is_whitespace()).count() > m.as_str().chars().count()
                    }
                    _ => false,
                }
            };
            let hit = cn.or_else(|| {
                SECTION.find(&text).filter(|m| !in_note(m)).map(|m| {
                    let before = text[..m.start()].chars().last().unwrap_or(' ');
                    let after = text[m.end()..].chars().next().unwrap_or(' ');
                    let body = if m.as_str().chars().any(|c| c.is_ascii_uppercase()) {
                        m.as_str().to_string()
                    } else {
                        let mut cs = m.as_str().chars();
                        cs.next().map(|c| c.to_ascii_uppercase()).into_iter().chain(cs).collect()
                    };
                    let word = if "【[［".contains(before) && "】]］".contains(after) { format!("{before}{body}{after}") } else { body };
                    (m.start(), m.end(), word)
                })
            });
            if let Some((a, b, word)) = hit {
                let x = x_of(text[..a].chars().count());
                place_section(rn, x, word);
                text = format!("{}{}{}", &text[..a], " ".repeat(text[a..b].chars().count()), &text[b..]);
            }
            let skip = |c: char| c.is_whitespace() || ".,·•'`".contains(c);
            let kept: Vec<(usize, char)> = text.chars().enumerate().filter(|&(_, c)| !skip(c)).collect();
            let t: String = kept.iter().map(|&(_, c)| c).collect();
            let toks: Vec<regex::Match> = DYN_TOKEN.find_iter(&t).collect();
            let ink_w = chars.iter().map(|c| c.x1 - c.x0).sum::<f64>();
            if !t.is_empty() && !toks.is_empty() && toks.iter().map(|m| m.as_str().len()).sum::<usize>() == t.len() && ink_w <= t.len() as f64 * (y1 - y0 + 1) as f64 * 1.6 {
                for m in toks {
                    let x = x_of(kept[t[..m.start()].chars().count()].0);
                    let name = m.as_str().to_lowercase();
                    let name = if name.starts_with("cresc") || name.starts_with("dim") { name + "." } else { name };
                    let best = (0..rn.nums.len()).min_by(|&a, &b| (rn.nums[a].bbox.cx() - x).abs().total_cmp(&(rn.nums[b].bbox.cx() - x).abs())).unwrap();
                    rn.nums[best].dynamics.push(name);
                }
                continue;
            }
        }
        // 有的本子把 Fine / D.C. 就印在和弦行里（青年诗歌 2、48）：写全的 `Fine`、带点的 `D.C.` 和弦名凑不出来，照收成跳转记号再从行里抹掉
        if let Some(m) = CHORD_ROW_JUMP.find(&text) {
            let word = if m.as_str().starts_with('F') { "Fine" } else if m.as_str().contains('S') { "D.S." } else { "D.C." };
            let x = chars.get(text[..m.start()].chars().count()).map_or(0.0, |c| c.x0);
            let nums = &mut rn.nums;
            let mut bi = nums.len() - 1;
            while bi > 0 && nums[bi].bbox.cx() > x {
                bi -= 1;
            }
            if !nums[bi].jump_marks.iter().any(|w| w == word) {
                nums[bi].jump_marks.push(word.to_string());
            }
            let n = m.as_str().chars().count();
            text = format!("{}{}{}", &text[..m.start()], " ".repeat(n), &text[m.end()..]);
        }
        // 括号里的备选和弦（移调的另一套）不收。落单的左括号（右括号读丢、或字读错，青年诗歌 202 行首「C」读成「(」）
        // 只抹到下一个空白：照括号算到行末会把后面整行和弦抹光
        let tcs: Vec<char> = text.chars().collect();
        let mut matched = vec![false; tcs.len()];
        let mut open: Vec<usize> = Vec::new();
        for (i, &c) in tcs.iter().enumerate() {
            if "(（".contains(c) {
                open.push(i);
            } else if ")）".contains(c) {
                if let Some(o) = open.pop() {
                    matched[o] = true;
                    matched[i] = true;
                }
            }
        }
        let mut depth = 0;
        let mut loose = false;
        let no_paren: String = tcs
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                if "(（".contains(c) {
                    if matched[i] {
                        depth += 1;
                    } else {
                        loose = true;
                    }
                }
                if c.is_whitespace() {
                    loose = false;
                }
                let r = if depth > 0 || loose { ' ' } else { c };
                if ")）".contains(c) && depth > 0 {
                    depth -= 1;
                }
                r
            })
            .collect();
        // 和弦行尾印着方框「副歌」这类一小段汉字（诗歌本 1，与「E7」挨着读成「E7副歌」）：共四字以内就把汉字抹掉再判，别让整行和弦丢掉
        let han_n = no_paren.chars().filter(|&c| is_han(c)).count();
        let no_paren: String = if han_n <= 4 { no_paren.chars().map(|c| if is_han(c) { ' ' } else { c }).collect() } else { no_paren };
        let clean = chords::blank_non_chord(&no_paren);
        let (cov, cnt) = chords::coverage(&clean);
        if !chords::is_chord_coverage(cov, cnt) || no_paren.chars().any(is_han) {
            continue;
        }
        let x_at = |i: usize| chars.get(i).map_or(0.0, |c| c.x0);
        for t in chords::split_tokens(&clean, Some(&x_at)) {
            let x = x_at(t.index);
            let x1 = chars.get(t.index + t.tok.chars().count() - 1).map_or(x, |c| c.x1);
            cands.push(ChordCand { tok: chords::normalize(&t.tok), x, bbox: Rect::new(x, y0 as f64, x1 - x, (y1 - y0 + 1) as f64), line });
        }
    }
    let upper = split_upper_row(&mut cands, rn);
    place_chords(rn, cands, regions);
    if !upper.is_empty() {
        place_upper_chords(rn, upper);
    }
}

/// 双排和弦（同一批音上印两套和弦，常见上排另一调、下排本调）：贴谱行的最下一条和弦行是主排，紧挨在它上面的一条
/// 若各和弦大都与主排某个和弦左缘对齐（差不到一个数字高），就是上排，从 `cands` 里拿出来另行落位。
/// 横向错开的两行（一行被段落词切开、上下各印半行）对不上齐，照旧并成一排。
pub(super) fn split_upper_row(cands: &mut Vec<ChordCand>, rn: &RowNotes) -> Vec<ChordCand> {
    let Some(low) = cands.iter().max_by(|a, b| a.bbox.y.total_cmp(&b.bbox.y)).map(|c| c.line) else { return Vec::new() };
    let lows: Vec<&ChordCand> = cands.iter().filter(|c| c.line == low).collect();
    let low_top = lows.iter().map(|c| c.bbox.y).fold(f64::INFINITY, f64::min);
    let Some(up) = cands.iter().filter(|c| c.line != low && c.bbox.bottom() <= low_top).max_by(|a, b| a.bbox.y.total_cmp(&b.bbox.y)).map(|c| c.line) else { return Vec::new() };
    let ups: Vec<&ChordCand> = cands.iter().filter(|c| c.line == up).collect();
    let num_h = median(&rn.nums.iter().map(|n| n.bbox.h).collect::<Vec<_>>(), 1.0);
    let aligned = ups.iter().filter(|u| lows.iter().any(|l| (l.x - u.x).abs() <= num_h)).count();
    if std::env::var("OMR_JP_DEBUG").is_ok() {
        eprintln!("双排和弦候选：上 {} 个、与主排对齐 {aligned}", ups.len());
    }
    if aligned < 2 || aligned * 2 < ups.len() {
        return Vec::new();
    }
    let (upper, rest): (Vec<ChordCand>, Vec<ChordCand>) = std::mem::take(cands).into_iter().partition(|c| c.line == up);
    *cands = rest;
    upper
}

/// 上排照主排同一套规则落位（先腾空主排、落完再换回），再按落点挂到主和弦上；落点上没有主和弦的生成空主和弦只带上排。
pub(super) fn place_upper_chords(rn: &mut RowNotes, upper: Vec<ChordCand>) {
    let saved: Vec<_> = rn.nums.iter_mut().map(|n| (n.chord.take(), n.chord_offset.take(), std::mem::take(&mut n.extra_chords))).collect();
    place_chords(rn, upper, &mut Vec::new());
    for (n, (chord, offset, extra)) in rn.nums.iter_mut().zip(saved) {
        let up_head = std::mem::replace(&mut n.chord, chord).map(|t| (t, n.chord_offset.unwrap_or(0.0)));
        n.chord_offset = offset;
        let up_extra = std::mem::replace(&mut n.extra_chords, extra);
        for (tok, at) in up_head.into_iter().chain(up_extra.into_iter().map(|e| (e.tok, e.offset))) {
            if n.chord.is_none() {
                n.chord = Some(String::new());
                n.chord_offset = (at > 0.0).then_some(at);
                n.chord_upper = Some(tok);
            } else if n.chord_upper.is_none() && (n.chord_offset.unwrap_or(0.0) - at).abs() < 0.1 {
                n.chord_upper = Some(tok);
            } else if let Some(e) = n.extra_chords.iter_mut().find(|e| e.upper.is_none() && (e.offset - at).abs() < 0.1) {
                e.upper = Some(tok);
            } else {
                n.extra_chords.push(crate::result::ExtraChord { tok: String::new(), offset: at, upper: Some(tok) });
            }
        }
    }
}

/// 段落词落位：标记框略偏左于段首音，按 x 找起点音再退回本小节首音；退到休止就停（弱起进段从休止后那个音起）。
pub(super) fn place_section(rn: &mut RowNotes, x: f64, word: String) {
    let nums = &mut rn.nums;
    let num_h = median(&nums.iter().map(|n| n.bbox.h).collect::<Vec<_>>(), 1.0);
    let mut bi = nums.iter().position(|n| n.bbox.cx() >= x - num_h * 0.5).unwrap_or(0);
    let bar_x = rn.barline_xs.iter().copied().filter(|&b| b < nums[bi].bbox.cx()).fold(f64::NEG_INFINITY, f64::max);
    while bi > 0 && nums[bi - 1].bbox.cx() > bar_x && nums[bi - 1].digit != 0 {
        bi -= 1;
    }
    nums[bi].section_mark = Some(word);
}

/// 一个待落位的和弦：记号、左缘 x、源框。
pub(super) struct ChordCand {
    tok: String,
    x: f64,
    bbox: Rect,
    /// 来自上方带的第几条字行（判双排用）
    line: usize,
}

/// 印在增时线上方的和弦按增时线的源图位置定拍：横块与增时线数对得上、本音是四分音才用（一条线一拍，第 k 条在 (1+k)/(1+augment) 处）。
/// 左缘到横块右四分之一以内才算；再往右是下一个音的和弦往左探出来。
pub(super) fn dash_beat(n: &crate::result::JpNum, x: f64) -> Option<f64> {
    let rs = &n.augment_rects;
    if rs.is_empty() || rs.len() != n.augment as usize || n.div > 0 || n.dot > 0 || x <= n.bbox.right() {
        return None;
    }
    rs.iter().enumerate().rev().find(|(_, r)| x >= r.x - r.w * 0.5 && x <= r.x + r.w * 0.75).map(|(k, _)| (1 + k) as f64 / (1 + n.augment) as f64)
}

/// 和弦落到音上。比较基准取**左缘**：和弦的左缘习惯对齐所辖音的左缘。
/// 夹在两音之间的：明显贴右邻（0.65 以后）归右邻；0.35 以后、中间隔着小节线、左缘已到线前 0.3 字号以内的是下一小节的强拍和弦
/// （下一小节首音另有自己的和弦时不动）；其余挂左音 + 拍内偏移。同一音已有和弦：落在本音时值之内的记拍位（长音里换和弦），
/// 长音上方挤着的依次挂到增时线上，再不然顺延给右邻空位（限一格）；同名的不重挂。
pub(super) fn place_chords(rn: &mut RowNotes, mut cands: Vec<ChordCand>, regions: &mut Vec<TextRegion>) {
    let nums = &mut rn.nums;
    if nums.is_empty() {
        return;
    }
    let lefts: Vec<f64> = nums.iter().map(|n| n.bbox.x).collect();
    cands.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut extra_y: std::collections::HashMap<usize, Vec<f64>> = std::collections::HashMap::new();
    let mut placed_x: std::collections::HashMap<usize, f64> = std::collections::HashMap::new();
    for ci in 0..cands.len() {
        let c = &cands[ci];
        let x = c.x;
        // 整个落在首音左边半个字号以外的不是和弦（行首竖排「（副歌）」的括号读成 C，8085）
        if c.bbox.right() < nums[0].bbox.x - nums[0].bbox.h * 0.5 {
            continue;
        }
        let mut i = 0;
        while i + 1 < lefts.len() && lefts[i + 1] <= x {
            i += 1;
        }
        let mut frac = 0.0;
        if let Some(d) = dash_beat(&nums[i], x) {
            frac = d;
        } else if i + 1 < lefts.len() && x > lefts[i] {
            let gap = lefts[i + 1] - lefts[i];
            if gap > 1.0 {
                let t = (x - lefts[i]) / gap;
                let h = nums[i].bbox.h;
                let bar = rn.barline_xs.iter().copied().find(|&bx| bx > nums[i].bbox.right() && bx < lefts[i + 1]);
                let nx = cands.get(ci + 1).map_or(f64::INFINITY, |c| c.x);
                let next_own = if i + 2 < lefts.len() { nx < lefts[i + 2] - (lefts[i + 2] - lefts[i + 1]) * 0.35 } else { nx < f64::INFINITY };
                if t >= 0.65 || (t >= 0.35 && bar.is_some_and(|b| x >= b - h * 0.3) && !next_own) {
                    i += 1;
                } else if t >= 0.35 {
                    frac = t;
                }
            }
        }
        let n = &nums[i];
        let prev_x = placed_x.get(&i).copied();
        if n.chord.as_deref() == Some(c.tok.as_str()) && !(prev_x.is_some_and(|p| x - p > n.bbox.h) && n.augment > 0) {
            continue;
        }
        if frac > 0.0 && n.chord.is_some() {
            let ys = extra_y.entry(i).or_default();
            let n = &mut nums[i];
            if let Some(k) = n.extra_chords.iter().position(|e| (e.offset - frac).abs() < 0.1) {
                // 同一拍位撞车 = 两套并行编配，留贴着谱行的下排
                if c.bbox.y > ys[k] {
                    n.extra_chords[k] = crate::result::ExtraChord { tok: c.tok.clone(), offset: frac, upper: None };
                    ys[k] = c.bbox.y;
                    regions.push(TextRegion { text: c.tok.clone(), bbox: c.bbox, chars: Vec::new() });
                }
            } else if !n.extra_chords.iter().any(|e| e.tok == c.tok) {
                n.extra_chords.push(crate::result::ExtraChord { tok: c.tok.clone(), offset: frac, upper: None });
                ys.push(c.bbox.y);
                regions.push(TextRegion { text: c.tok.clone(), bbox: c.bbox, chars: Vec::new() });
            }
            continue;
        }
        let n0 = &nums[i];
        if n0.chord.is_some() && n0.augment > 0 && n0.div == 0 && n0.dot == 0 && x > n0.bbox.x && (i + 1 >= nums.len() || x < lefts[i + 1]) {
            let aug = n0.augment;
            let n0 = &mut nums[i];
            if (n0.extra_chords.len() as u32) < aug {
                let offset = (1 + n0.extra_chords.len()) as f64 / (1 + aug) as f64;
                n0.extra_chords.push(crate::result::ExtraChord { tok: c.tok.clone(), offset, upper: None });
                regions.push(TextRegion { text: c.tok.clone(), bbox: c.bbox, chars: Vec::new() });
            }
            continue;
        }
        if nums[i].chord.is_some() && i + 1 < nums.len() && nums[i + 1].chord.is_none() {
            i += 1;
            frac = 0.0;
        }
        if nums[i].chord.is_some() {
            continue;
        }
        nums[i].chord = Some(c.tok.clone());
        placed_x.insert(i, x);
        if frac > 0.0 {
            nums[i].chord_offset = Some(frac);
        }
        regions.push(TextRegion { text: c.tok.clone(), bbox: c.bbox, chars: Vec::new() });
    }
}
