//! 拍号与调号变更：行中斜写 / 上下叠写的拍号，谱里「1=X」「X 调」一类的调号变更及其落位。
use super::*;

/// 曲中斜杠式转拍号（选本 376 副歌行首的小号「4/4」）：斜笔（墨都落在从右上到左下的对角带里）左右各贴一个
/// 同高的块，右下方紧挨着正常大小的音（那一行的首音；页眉里「G调 6/8」离谱行两个字号开外，不算），同高处没有本行的音。
/// 两头按数字读成合法拍号（分子 1~16，分母 2 / 4 / 8 / 16）才收，锚到右边第一个音上。
pub fn slash_meters(ink: &Ink, rows: &[RowFrame], notes: &mut [RowNotes], ocr: &CachedOcr) {
    let num_h = median(&rows.iter().map(|r| r.h()).collect::<Vec<_>>(), 0.0);
    if num_h <= 0.0 {
        return;
    }
    let comps = ink.comps();
    let slash = |b: &Rect| {
        let (mut diag, mut off) = (0usize, 0usize);
        for y in b.y as i64..(b.y + b.h) as i64 {
            for x in b.x as i64..(b.x + b.w) as i64 {
                if !ink.at(x, y) {
                    continue;
                }
                let u = (x as f64 - b.x) / (b.w - 1.0).max(1.0);
                let v = (y as f64 - b.y) / (b.h - 1.0).max(1.0);
                if (u + v - 1.0).abs() <= 0.35 {
                    diag += 1;
                } else {
                    off += 1;
                }
            }
        }
        diag >= 8 && off as f64 <= diag as f64 * 0.15
    };
    let read = |r: &Rect| -> Option<u32> {
        let t = crate::read::cells(ink, ocr, &[*r], |_| crate::frame::digit_cell(ink, r)).ok()?.remove(0);
        let ds: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
        ds.parse().ok()
    };
    for sl in comps.iter().map(|k| k.rect) {
        if sl.h < num_h * 0.5 || sl.h > num_h * 0.95 || sl.w > sl.h * 0.8 || !slash(&sl) {
            continue;
        }
        let gap_of = |k: &Rect, dir: f64| if dir > 0.0 { k.x - sl.right() } else { sl.x - k.right() };
        let mate = |dir: f64| {
            comps
                .iter()
                .map(|k| k.rect)
                .filter(|k| *k != sl && (k.y - sl.y).abs() <= num_h * 0.15 && (k.h - sl.h).abs() <= num_h * 0.15 && gap_of(k, dir) >= -2.0 && gap_of(k, dir) <= num_h * 0.4)
                .min_by(|p, q| gap_of(p, dir).total_cmp(&gap_of(q, dir)))
        };
        let (Some(a), Some(b)) = (mate(-1.0), mate(1.0)) else { continue };
        let band = a.union(&sl).union(&b);
        // 右下方紧挨着本行首音、同高处没有本行的音
        let Some(ri) = (0..rows.len()).find(|&i| {
            let ns = &notes[i].nums;
            ns.iter().any(|n| n.bbox.h >= num_h * 0.85 && n.bbox.y >= band.bottom() - num_h * 0.3 && n.bbox.y <= band.bottom() + num_h * 0.5 && n.bbox.x >= band.x && n.bbox.x <= band.right() + num_h * 1.5)
                && !ns.iter().any(|n| (n.bbox.cy() - band.cy()).abs() <= num_h * 0.3 && (n.bbox.cx() - band.cx()).abs() <= num_h * 3.0)
        }) else {
            continue;
        };
        let (Some(up), Some(dn)) = (read(&a), read(&b)) else { continue };
        if !(1..=16).contains(&up) || ![2, 4, 8, 16].contains(&dn) {
            continue;
        }
        let rn = &mut notes[ri];
        if rn.meters.iter().any(|m| (m.x - band.cx()).abs() < num_h) {
            continue;
        }
        rn.meters.push(crate::result::RowMeter { x: band.cx(), beats: up, beat_type: dn, bbox: band });
        if let Some(n) = rn.nums.iter_mut().find(|n| n.bbox.x > band.cx()) {
            n.time_change = Some(TimeSig { beats: up, beat_type: dn });
        }
    }
}

/// 曲中叠排的转拍号（诗歌本 714 混合拍小节线后的「3/4」）：一道与数字同宽量级的短横（分数线），
/// 正上、正下各紧贴一个字号相当的数字块，都不宽过分数线一半以上；分子、分母各自在同一高度左右 4.5 字号内都有别的数字的，
/// 是四声部谱夹在两声部之间的减时线，不算。读成合法拍号才收；分母常被当成一个带减时线的音，摘掉。锚到右边第一个音上。
pub fn stacked_meters(ink: &Ink, rows: &[RowFrame], notes: &mut [RowNotes], ocr: &CachedOcr) {
    let num_h = median(&rows.iter().map(|r| r.h()).collect::<Vec<_>>(), 0.0);
    if num_h <= 0.0 {
        return;
    }
    let comps = ink.comps();
    let digitish = |k: &Comp| k.rect.h >= num_h * 0.35 && k.rect.h <= num_h * 1.05 && k.rect.w >= num_h * 0.15 && k.rect.w <= num_h * 0.9;
    let read = |r: &Rect| -> Option<u32> {
        let t = crate::read::cells(ink, ocr, &[*r], |_| crate::frame::digit_cell(ink, r)).ok()?.remove(0);
        let ds: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
        ds.parse().ok()
    };
    for (ri, row) in rows.iter().enumerate() {
        let (top, bot) = (row.top_at(0.0).min(row.top_at(ink.w() as f64)), row.bottom_at(0.0).max(row.bottom_at(ink.w() as f64)));
        for l in comps.iter().filter(|l| l.rect.w >= num_h * 0.35 && l.rect.w <= num_h * 1.6 && l.rect.w >= l.rect.h * 2.5 && l.rect.cy() > top - num_h * 0.5 && l.rect.cy() < bot + num_h * 0.5) {
            let hb = &l.rect;
            let near = |k: &Comp| (k.rect.cx() - hb.cx()).abs() <= (num_h * 0.3).max(hb.w * 0.5);
            let pick = |up: bool| {
                comps
                    .iter()
                    .filter(|k| k.id != l.id && digitish(k) && near(k))
                    .filter(|k| {
                        let g = if up { hb.y - k.rect.bottom() } else { k.rect.y - hb.bottom() };
                        g >= -2.0 && g < num_h * 0.55
                    })
                    .min_by(|a, b| {
                        let g = |k: &&Comp| if up { hb.y - k.rect.bottom() } else { k.rect.y - hb.bottom() };
                        g(a).total_cmp(&g(b))
                    })
            };
            let (Some(up), Some(dn)) = (pick(true), pick(false)) else { continue };
            if up.rect.w > hb.w * 1.5 || dn.rect.w > hb.w * 1.5 || up.rect.h.min(dn.rect.h) < up.rect.h.max(dn.rect.h) * 0.8 {
                continue;
            }
            // 上下还叠着一条横线的是双减时线
            if comps.iter().any(|o| o.id != l.id && o.rect.w >= o.rect.h * 2.5 && (o.rect.cx() - hb.cx()).abs() <= hb.w * 0.5 && (o.rect.cy() - hb.cy()).abs() <= num_h * 0.3 && o.rect.cy() != hb.cy()) {
                continue;
            }
            let row_mate = |k: &Comp| comps.iter().any(|o| o.id != k.id && o.id != up.id && o.id != dn.id && digitish(o) && o.rect.h >= k.rect.h * 0.7 && (o.rect.cy() - k.rect.cy()).abs() <= num_h * 0.2 && (o.rect.cx() - k.rect.cx()).abs() <= num_h * 4.5);
            if row_mate(up) && row_mate(dn) {
                continue;
            }
            let (Some(b), Some(t)) = (read(&up.rect), read(&dn.rect)) else { continue };
            if !(1..=16).contains(&b) || ![2, 4, 8, 16].contains(&t) {
                continue;
            }
            let band = up.rect.union(&dn.rect).union(hb);
            let rn = &mut notes[ri];
            if rn.meters.iter().any(|m| (m.x - band.cx()).abs() < num_h) {
                continue;
            }
            if std::env::var("OMR_JP_DEBUG").is_ok() {
                eprintln!("行{ri} 转拍号 {b}/{t} @{:.0}", band.cx());
            }
            rn.nums.retain(|n| {
                let ov = (n.bbox.right().min(band.right()) - n.bbox.x.max(band.x)).max(0.0) * (n.bbox.bottom().min(band.bottom()) - n.bbox.y.max(band.y)).max(0.0);
                ov < n.bbox.w * n.bbox.h * 0.5
            });
            rn.meters.push(crate::result::RowMeter { x: band.cx(), beats: b, beat_type: t, bbox: band });
            if let Some(n) = rn.nums.iter_mut().find(|n| n.bbox.x > band.cx()) {
                n.time_change = Some(TimeSig { beats: b, beat_type: t });
            }
        }
        notes[ri].meters.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
}

pub(super) static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"1\s*[=＝]\s*([b♭#♯降升]?)\s*([A-Ga-g])").unwrap());
/// 不写「1=」的调名：`D4/4`、`bE 4/4`、`G调6/8`、小调 `Em3/4`、中文调名 `E b大調`、`f小調4/4`、`降A大调`（后面紧跟拍号或「调」字才认）。
/// 组：1 前置升降、2 字母、3 后置升降、4 `m`、5「大 / 小」。小写字母只在带「调」字时认（`f小调`）。
pub(super) static KEY_BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([b♭#♯降升]?)\s*([A-Ga-g])\s*([b♭#♯]?)(m?)\s*(?:[/／]\s*[b♭#♯]?[A-G][b♭#♯]?m?\s*)?(?:([大小]?)[调調]|\d{1,2}\s*[/／]\s*\d)").unwrap());
/// 整框只是个调名（可带「/调名」，变调夹谱的另一套调）：`Em/Bm`、`bE`、`d小調`。组同 `KEY_BARE`，6 是「调」字。
pub(super) static KEY_ALONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([b♭#♯降升]?)\s*([A-Ga-g])\s*([b♭#♯]?)(m?)\s*(?:[/／]\s*[b♭#♯]?[A-G][b♭#♯]?m?)?\s*(?:([大小]?)([调調]))?\s*$").unwrap());

/// `KEY_BARE` / `KEY_ALONE` 的捕获 → (五度圈位置〔小调记关系大调的升降号数〕, 是否小调, 调名)。小写字母不带「调」字的不认。
pub(super) fn bare_key(c: &regex::Captures) -> Option<(i32, bool, String)> {
    let alt = |t: &str| match t {
        "b" | "♭" | "降" => -1,
        "#" | "♯" | "升" => 1,
        _ => 0,
    };
    let raw = c[2].chars().next().unwrap();
    let suffix = c.get(5).map(|m| m.as_str());
    let has_diao = c.get(0).is_some_and(|m| m.as_str().contains(['调', '調']));
    if raw.is_ascii_lowercase() && !has_diao {
        return None;
    }
    let letter = raw.to_ascii_uppercase();
    let alter = alt(&c[1]) + alt(&c[3]);
    let minor = &c[4] == "m" || suffix == Some("小");
    let key = format!("{letter}{}{}", if alter < 0 { "b" } else if alter > 0 { "#" } else { "" }, if minor { "m" } else { "" });
    Some((fifths_of(letter, alter) - if minor { 3 } else { 0 }, minor, key))
}
/// 曲中转调写「1=」的：`转1=F`、`1=♭E`、`1=Eb`（只认大写音名）。组：1 前置升降、2 字母、3 后置升降。
pub(super) static KEY_MID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:[转轉]\s*)?1\s*[=＝]\s*([b♭#♯降升]?)\s*([A-G])\s*([b♭#♯]?)").unwrap());
/// 曲中转调写调名的：`D大調`、`降A大调`、`f小調`（必带「调」字）。组同 `KEY_BARE`。
pub(super) static KEY_MID_CN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:[转轉]\s*)?([b♭#♯降升]?)\s*([A-Ga-g])\s*([b♭#♯]?)(m?)\s*([大小]?)[调調]").unwrap());
/// 整截只是一个拍号（谱行上方小印的「4/4」）。
pub(super) static METER_ALONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{1,2})\s*[/／]\s*(16|2|4|8)\s*$").unwrap());

/// 一截字里的转调记号（「转1=F（前3=后2）」「D大調」「(副)降A大调」）：(起止字下标, 调)。
pub(crate) fn key_change_in(text: &str) -> Option<(usize, usize, KeySig)> {
    let at = |m: regex::Match| (text[..m.start()].chars().count(), text[..m.end()].chars().count());
    if let Some(c) = KEY_MID.captures(text) {
        let alt = |t: &str| match t {
            "b" | "♭" | "降" => -1,
            "#" | "♯" | "升" => 1,
            _ => 0,
        };
        let letter = c[2].chars().next().unwrap();
        let (a, b) = at(c.get(0).unwrap());
        return Some((a, b, KeySig { fifths: fifths_of(letter, alt(&c[1]) + alt(&c[3])), minor: false }));
    }
    let c = KEY_MID_CN.captures(text)?;
    let (fifths, minor, _) = bare_key(&c)?;
    let (a, b) = at(c.get(0).unwrap());
    Some((a, b, KeySig { fifths, minor }))
}

/// 谱面上读到的一处转调：调名字的左右缘、所在高度、调。
pub struct KeyMark {
    pub x: f64,
    pub x1: f64,
    pub y: f64,
    pub key: KeySig,
}

/// 转调记号落到音上：印在哪一行谱的头顶上（下面最近的一行；多声部系统里各声部都换），从字左缘底下（或右边）头一个音起换调；
/// 调名的横向范围（左右各放半个字号）罩着一道双纵线的（「转1=F」居中印在段落线上方，圣诞恩典），从线后头一个音起（段落线就是分界，不再往前找弱起）。
/// 那个音是小节首音、前面紧挨着小节线之前是一到三个短音、再往前是休止 / 长音 / 行首（弱起进新段的「5 | 1̇」，字印在 1̇ 上方）：
/// 从弱起音起换。行首的几个音凑不满一小节才是弱起。首行（首系统）头顶上是页眉的调号，不算。
pub fn place_key_changes(rows: &[RowFrame], sys: &[Option<(u32, u32)>], notes: &mut [RowNotes], marks: &[KeyMark], bar_len: i64) {
    for m in marks {
        let Some(ri) = (0..rows.len()).find(|&i| rows[i].top_at(m.x) > m.y) else { continue };
        let head = |i: usize| i == 0 || (sys[i].is_some() && sys[i].map(|s| s.0) == sys[0].map(|s| s.0));
        if head(ri) {
            continue;
        }
        let peers: Vec<usize> = match sys[ri] {
            Some((g, _)) => (0..rows.len()).filter(|&i| sys[i].is_some_and(|s| s.0 == g)).collect(),
            None => vec![ri],
        };
        for i in peers {
            let rn = &mut notes[i];
            let nums = &rn.nums;
            let h = rows[i].h();
            let dbl = rn.double_bar_xs.iter().copied().find(|&d| d >= m.x - h * 0.5 && d <= m.x1 + h * 0.5);
            let Some(a) = (match dbl {
                Some(d) => nums.iter().position(|n| n.bbox.cx() > d),
                None => nums.iter().position(|n| n.bbox.right() >= m.x),
            }) else {
                continue;
            };
            let bar_between = |l: f64, r: f64| rn.barline_xs.iter().any(|&b| b > l && b < r);
            let mut at = a;
            if dbl.is_none() && a > 0 && bar_between(nums[a - 1].bbox.cx(), nums[a].bbox.cx()) {
                let short = |n: &crate::result::JpNum| n.digit != 0 && n.augment == 0 && !n.tie_stop;
                let mut k = a;
                while k > 0 && a - k < 3 && short(&nums[k - 1]) && (k == a || !bar_between(nums[k - 1].bbox.cx(), nums[k].bbox.cx())) {
                    k -= 1;
                }
                let bounded = if k == 0 {
                    (0..a).map(|j| crate::beats::dur(&nums[j])).sum::<i64>() < bar_len
                } else {
                    k < a && !short(&nums[k - 1]) && !bar_between(nums[k - 1].bbox.cx(), nums[k].bbox.cx())
                };
                if k < a && bounded {
                    at = k;
                }
            }
            if std::env::var("OMR_JP_DEBUG").is_ok() {
                eprintln!("行{i} 转调 {:?} @{:.0}-{:.0} → 第 {at} 个音", m.key, m.x, m.x1);
            }
            rn.nums[at].key_change.get_or_insert(m.key.clone());
        }
    }
}
