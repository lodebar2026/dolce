//! **贴头奏法**：延长记号、断奏点、保持线、重音。都从符号墨的墨块认——形状用记号自身的结构（拱与拱下的点、
//! 圆点、短横、左开口的楔），位置相对它挂的那个和弦（或休止）；尺寸一律按本行线距归一。
//! 单音震音（[`attach_tremolo`]）目前只有矢量路按字形认出斜道后挂。
//!
//! 琶音线见 [`super::arpeggio`]。位图路的震音没做；干端那一侧的断奏点、保持线只认印在谱表外、左右没有字的（见 [`bare`]）；
//! 谱表里压着线（被线切碎）的保持线、重音认不出，断奏点见 [`dripping`]。
//! 倚音见 [`super::graces`]。
use super::RowNotes;
use crate::frame::ink::Blob;
use crate::page::PageFrame;
use dolce_omr_core::sheet::score::Art;

/// 延长记号的拱：宽、高（相对线距）与宽高比。
const FERMATA_W: (f64, f64) = (1.4, 3.8);
const FERMATA_H: (f64, f64) = (0.6, 2.0);
const FERMATA_ASPECT: (f64, f64) = (1.2, 3.4);
/// 拱离它那一行谱最远这么多（相对线距）；拱心与挂的音横向最多差这么多。
const FERMATA_FAR: f64 = 7.0;
const FERMATA_DX: f64 = 1.3;
/// 圆点（延长记号的点、断奏点）：边长范围（相对线距）、宽高比、占包围盒的比例。
const DOT_SIZE: (f64, f64) = (0.25, 0.85);
const DOT_ASPECT: (f64, f64) = (0.65, 1.55);
const DOT_FILL: f64 = 0.65;
/// 干净页上拱下正中的点有拱作证，占比放宽（只有五六个像素宽的点缺一个角就不到上面那个数）；扫描页上弧下常有脏点，不放宽。
const FERMATA_DOT_FILL: f64 = 0.5;
/// 断奏点比这个大的不要（延长记号的点更大）。
const STACC_MAX: f64 = 0.6;
/// 贴头记号离和弦外沿（头缘或干端）的空隙范围、横向离和弦最多多远（相对线距）。
const ART_GAP: (f64, f64) = (0.05, 1.1);
const ART_DX: f64 = 0.35;
/// 矢量路贴头记号离外沿的下限（负值：容外框压进按半格估的头缘一点）。
const EXACT_GAP_MIN: f64 = -0.25;
/// 矢量路记号落在干端一侧时离干端的上限多放这么多（线距）：排版软件把断奏楔统一摆到谱表外，干端在谱表里、外面隔着谱线与符杠（八段锦干端外 1.5 格）。
const EXACT_STEM_GAP: f64 = 0.75;
/// 矢量路横向多放这么多（线距）：八段锦谱表外一排楔有的对着干、偏头心大半格。
const EXACT_DX_SLACK: f64 = 0.5;
/// 装饰音（tr、波音）：字宽一格半到两格半、对着头连符尾居中，横向偏头心一格上下；常印在谱表上方，离头比断奏点远（八段锦的 tr 离头一格半）；
/// 干端一侧的会压着干端、符尾（下限 [`ORN_STEM_GAP_MIN`]）。
const ORN_DX: f64 = 1.3;
const ORN_STEM_GAP_MIN: f64 = -1.0;
const ORN_GAP: f64 = 3.0;
/// 保持线：宽范围、最厚多少（相对线距）、占包围盒的比例。
const TENUTO_W: (f64, f64) = (0.8, 1.7);
const TENUTO_H: f64 = 0.4;
const TENUTO_FILL: f64 = 0.7;
/// 印在谱表外、左右没有字的保持线（见 [`bare`]）：谱面歪一点，一两个像素厚的短横就错成两级，占比放宽；
/// 排版软件摆在头外整一格处，离头缘能到一格半。
const TENUTO_BARE_FILL: f64 = 0.55;
const TENUTO_BARE_GAP: f64 = 1.6;
/// 「decresc. poco a poco – – –」的虚线：左右这么远（相对线距）、同高处另有一样的短横，却不对着任何音头。
const DASH_DX: f64 = 6.0;
const DASH_DY: f64 = 0.5;
/// 重音：宽、高范围（相对线距）、占包围盒的比例上限、横向与空隙放宽到多少。
const ACCENT_W: (f64, f64) = (0.9, 2.0);
const ACCENT_H: (f64, f64) = (0.45, 1.45);
const ACCENT_FILL: f64 = 0.55;
/// 重音总是横着长，宽至少是高的这么多倍（手写在谱上方的简谱数字也有左开口的，近乎方）。
const ACCENT_ASPECT: f64 = 1.15;
const ACCENT_DX: f64 = 0.9;
const ACCENT_GAP: f64 = 2.2;
/// 断奏楔（顿音）：尖朝着音的实心小三角。宽、高范围（相对线距）、高宽比下限；平的那头宽到外框的多少、尖的那头窄到多少（小字号的尖只有两三个像素，放半个像素）；
/// 尖离正中最多偏外框宽的多少。
const SPIKE_W: (f64, f64) = (0.25, 0.7);
const SPIKE_H: (f64, f64) = (0.5, 1.2);
const SPIKE_ASPECT: f64 = 1.3;
const SPIKE_BASE: f64 = 0.8;
const SPIKE_TIP: f64 = 0.4;
const SPIKE_OFF: f64 = 0.2;
/// 水滴形的断奏楔粗的那头收圆，收圆的那一截不过全高的这么多。
const SPIKE_ROUND: f64 = 0.25;
/// 重音、断奏楔是孤零零的一块；四周这么近（相对线距）还有别的碎墨（不比 [`LONE_BIT`] 格大、又不是点）的是字的一笔。
const LONE: f64 = 0.4;
const LONE_BIT: f64 = 2.5;
/// 换气记号（逗号）：宽、高范围（相对线距）、高宽比范围（上限挡手写的「1」）；头是上半截的一粒圆点，尾巴往左下收细：
/// 上半截最宽的一行占外框宽的多少以上、最下一行窄到外框宽的多少以下。
const BREATH_W: (f64, f64) = (0.4, 1.0);
const BREATH_H: (f64, f64) = (0.65, 1.9);
const BREATH_ASPECT: (f64, f64) = (1.25, 2.4);
const BREATH_HEAD: f64 = 0.75;
const BREATH_TAIL: f64 = 0.6;
/// 尾巴从头的右侧甩下来，小号的只剩一截细丝，尾尖最多在头心右边这么远（相对外框宽）。
const BREATH_LEAN: f64 = 0.3;
/// 头是实心的圆（占满外接方的 π/4）：从顶上量一个头宽见方，墨至少占这么多（和弦名的「7」、手写简谱的「7」「3」顶上只是一横笔）。
const BREATH_ROUND: f64 = 0.65;
/// 换气记号印在谱表上沿外，框底离首线最多这么远、最多压进谱表这么多（相对线距）；单行两个声部的下声部印在谱表下沿外，只收紧贴着的
/// （再往下是歌词，词后的逗号同一个样子）。
const BREATH_FAR: f64 = 2.5;
const BREATH_IN: f64 = 0.6;
const BREATH_BELOW: f64 = 0.8;
/// 正对着音头（横向差不过这么多，相对线距）的是断奏楔，换气记号印在两个音之间。
const BREATH_OVER: f64 = 0.4;
/// 逗号左右这么远（相对线距）、同高处有字大小的墨块的，是一行字里的标点。
const BREATH_TEXT: f64 = 1.5;
/// 再远一些、左右有与它一般高（高度比在这个范围里）的墨块的，是音符上方手写的一排简谱数字。
const BREATH_ROW: f64 = 4.0;
const BREATH_PEER: (f64, f64) = (1.0, 1.6);
/// 方块字的一块：宽、高都有逗号高的这么多倍。
const BREATH_WORD: f64 = 1.2;
/// 头右边不过这么远（相对线距）、与头差不多高的，是粘长了的附点；逗号离音头比附点远。
const BREATH_AUG: f64 = 1.8;
/// 附点的位置（与 [`super::marks`] 同）：在头右边这么远、音级差不过这么多的点是附点，不当断奏。
const AUG_DX: (f64, f64) = (0.7, 2.6);
const AUG_POS: f64 = 1.4;
/// 点左边这一截（相对线距，与点同高）里的墨占到这么多的，是挨着头的附点（那个头不一定认出来了），不当断奏。
const AUG_LEFT: (f64, f64) = (0.3, 1.4);
const AUG_LEFT_INK: f64 = 0.15;

/// 墨块 `b` 在第 `x` 列（左右各让一列）自己的墨的上下端。
fn column(f: &PageFrame, b: &Blob, x: i64) -> Option<(i64, i64)> {
    let (y0, y1) = (b.rect.y as i64, b.rect.bottom() as i64);
    let own = |x: i64, y: i64| x >= 0 && y >= 0 && (x as usize) < f.ink.w && (y as usize) < f.ink.h && f.labels[y as usize * f.ink.w + x as usize] == b.id as i32;
    let ys: Vec<i64> = (y0..=y1).filter(|&y| (-1..=1).any(|d| own(x + d, y))).collect();
    Some((*ys.first()?, *ys.last()?))
}

fn is_dot(b: &Blob, sp: f64, max: f64) -> bool {
    dotted(b, sp, max, DOT_FILL)
}

/// 印在谱表里的断奏点，去谱线后上下挂着一截线的残墨：细的那一截（不到最宽一行的一半）削掉再看是不是圆点。
/// 削过的只有真比笔画宽的才算点：宽不过两条谱线的，是干、符尾断在谱线间的一小段。
fn dripping(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, b: &Blob) -> bool {
    let sp = s.space();
    if b.rect.w > STACC_MAX * sp || b.rect.h > 2.0 * STACC_MAX * sp || b.rect.bottom() < s.top(b.cx) || b.rect.y > s.bottom(b.cx) {
        return false;
    }
    let (x0, x1) = (b.rect.x as usize, (b.rect.right() as usize).min(f.ink.w - 1));
    let rows: Vec<usize> = (b.rect.y as usize..(b.rect.bottom() as usize).min(f.ink.h)).map(|y| (x0..=x1).filter(|&x| f.labels[y * f.ink.w + x] == b.id as i32).count()).collect();
    let Some(&wide) = rows.iter().max() else { return false };
    let thick = |&n: &usize| 2 * n >= wide;
    let (Some(i), Some(j)) = (rows.iter().position(thick), rows.iter().rposition(thick)) else { return false };
    let (w, h, area) = (b.rect.w / sp, (j - i + 1) as f64 / sp, rows[i..=j].iter().sum::<usize>() as f64);
    b.rect.w > 2.0 * f.unit.thick && w >= DOT_SIZE.0 && h >= DOT_SIZE.0 && h <= STACC_MAX && w / h >= DOT_ASPECT.0 && w / h <= DOT_ASPECT.1 && area >= DOT_FILL * b.rect.w * (j - i + 1) as f64
}

fn dotted(b: &Blob, sp: f64, max: f64, fill: f64) -> bool {
    let (w, h) = (b.rect.w / sp, b.rect.h / sp);
    w >= DOT_SIZE.0 && w <= max && h >= DOT_SIZE.0 && h <= max && w / h >= DOT_ASPECT.0 && w / h <= DOT_ASPECT.1 && b.area as f64 >= fill * b.rect.w * b.rect.h
}

/// 拱：正中那一列的墨只在靠拱顶的一头，两端的墨离拱顶远。回「拱顶朝上」。
fn arch(f: &PageFrame, b: &Blob, sp: f64) -> Option<bool> {
    let (w, h) = (b.rect.w / sp, b.rect.h / sp);
    if w < FERMATA_W.0 || w > FERMATA_W.1 || h < FERMATA_H.0 || h > FERMATA_H.1 || w / h < FERMATA_ASPECT.0 || w / h > FERMATA_ASPECT.1 {
        return None;
    }
    let (x0, y0) = (b.rect.x, b.rect.y);
    let at = |fx: f64| column(f, b, (x0 + b.rect.w * fx).round() as i64).map(|(a, c)| ((a as f64 - y0) / b.rect.h, (c as f64 - y0) / b.rect.h));
    let (mid, l, r) = (at(0.5)?, at(0.06)?, at(0.94)?);
    if mid.0 <= 0.2 && mid.1 <= 0.6 && l.0 >= 0.3 && r.0 >= 0.3 {
        return Some(true);
    }
    if mid.1 >= 0.8 && mid.0 >= 0.4 && l.1 <= 0.7 && r.1 <= 0.7 {
        return Some(false);
    }
    None
}

/// 重音「>」：左端上下两笔分开、中间是空的，右端收在中间。
fn wedge(f: &PageFrame, b: &Blob, sp: f64) -> bool {
    let (w, h) = (b.rect.w / sp, b.rect.h / sp);
    if w < ACCENT_W.0 || w > ACCENT_W.1 || h < ACCENT_H.0 || h > ACCENT_H.1 || w < ACCENT_ASPECT * h || b.area as f64 > ACCENT_FILL * b.rect.w * b.rect.h {
        return false;
    }
    let (x0, y0) = (b.rect.x, b.rect.y);
    let own = |x: i64, y: i64| x >= 0 && y >= 0 && (x as usize) < f.ink.w && (y as usize) < f.ink.h && f.labels[y as usize * f.ink.w + x as usize] == b.id as i32;
    let at = |fx: f64| column(f, b, (x0 + b.rect.w * fx).round() as i64).map(|(a, c)| ((a as f64 - y0) / b.rect.h, (c as f64 - y0) / b.rect.h));
    let (Some(l), Some(r)) = (at(0.1), at(0.92)) else { return false };
    // 左端正中是空的
    let (lx, my) = ((x0 + b.rect.w * 0.1).round() as i64, (y0 + b.rect.h * 0.5).round() as i64);
    let hollow = !(-1..=1).any(|dx| (-1..=1).any(|dy| own(lx + dx, my + dy)));
    l.0 <= 0.25 && l.1 >= 0.75 && hollow && r.0 >= 0.2 && r.1 <= 0.8
}

/// 断奏楔：一行行从平头往尖头收窄的实心三角。回「尖朝下」（画在音的上方）。
fn spike(f: &PageFrame, b: &Blob, sp: f64) -> Option<bool> {
    let (w, h) = (b.rect.w / sp, b.rect.h / sp);
    if w < SPIKE_W.0 || w > SPIKE_W.1 || h < SPIKE_H.0 || h > SPIKE_H.1 || h < SPIKE_ASPECT * w {
        return None;
    }
    let (x0, x1) = (b.rect.x as usize, b.rect.right() as usize);
    let rows: Vec<(f64, f64)> = (b.rect.y as usize..(b.rect.bottom() as usize).min(f.ink.h))
        .filter_map(|y| {
            let xs: Vec<usize> = (x0..=x1.min(f.ink.w - 1)).filter(|&x| f.labels[y * f.ink.w + x] == b.id as i32).collect();
            Some((*xs.first()? as f64, *xs.last()? as f64 + 1.0)).filter(|r| r.1 - r.0 == xs.len() as f64)
        })
        .collect();
    // 有一行缺墨、断成两截的不是实心的
    if rows.len() < 3 || (rows.len() as f64) < b.rect.h {
        return None;
    }
    let wide = |r: &(f64, f64)| r.1 - r.0;
    let half = |v: &[(f64, f64)]| v.iter().map(wide).sum::<f64>();
    let down = half(&rows[..rows.len() / 2]) > half(&rows[rows.len() - rows.len() / 2..]);
    let mut v: Vec<(f64, f64)> = if down { rows } else { rows.into_iter().rev().collect() };
    // 水滴形的：粗的那头是圆的，从最宽的那行量起
    let round = v.iter().take((v.len() as f64 * SPIKE_ROUND) as usize).position(|r| wide(r) >= SPIKE_BASE * b.rect.w).unwrap_or(0);
    v.drain(..round);
    let tip = v[v.len() - 1];
    let narrowing = v.windows(2).all(|p| wide(&p[1]) <= wide(&p[0]) + 1.0) && wide(&v[v.len() / 2]) < wide(&v[0]);
    let ok = narrowing && wide(&v[0]) >= SPIKE_BASE * b.rect.w && wide(&tip) <= SPIKE_TIP * b.rect.w + 0.5 && ((tip.0 + tip.1) / 2.0 - b.rect.cx()).abs() <= SPIKE_OFF * b.rect.w;
    ok.then_some(down)
}

/// 换气记号的逗号：圆头在上、尾巴往左下收细的一块。
fn comma(f: &PageFrame, b: &Blob, sp: f64) -> bool {
    let (w, h) = (b.rect.w / sp, b.rect.h / sp);
    if w < BREATH_W.0 || w > BREATH_W.1 || h < BREATH_H.0 || h > BREATH_H.1 || h < BREATH_ASPECT.0 * w || h > BREATH_ASPECT.1 * w {
        return false;
    }
    let (x0, x1) = (b.rect.x as usize, (b.rect.right() as usize).min(f.ink.w - 1));
    let rows: Vec<(f64, f64, f64)> = (b.rect.y as usize..(b.rect.bottom() as usize).min(f.ink.h))
        .filter_map(|y| {
            let xs: Vec<usize> = (x0..=x1).filter(|&x| f.labels[y * f.ink.w + x] == b.id as i32).collect();
            Some((*xs.first()? as f64, *xs.last()? as f64, xs.len() as f64))
        })
        .collect();
    if rows.len() < 4 {
        return false;
    }
    let half = rows.len() / 2;
    let Some(head) = rows[..half].iter().max_by(|p, q| p.2.total_cmp(&q.2)) else { return false };
    let tail = &rows[rows.len() - (rows.len() / 6).max(1)..];
    let tail_w = tail.iter().map(|r| r.2).fold(0.0, f64::max);
    let mid = |r: &(f64, f64, f64)| (r.0 + r.1) / 2.0;
    let low = rows[half..].iter().map(|r| r.2).sum::<f64>() / (rows.len() - half) as f64;
    let disc = (head.2 as usize).min(rows.len());
    if rows[..disc].iter().map(|r| r.2).sum::<f64>() < BREATH_ROUND * head.2 * disc as f64 {
        return false;
    }
    // 头是实心的，不是两笔
    head.2 >= BREATH_HEAD * b.rect.w && head.2 >= head.1 - head.0 && tail_w <= BREATH_TAIL * b.rect.w && low < head.2 * BREATH_HEAD && mid(tail.last().unwrap()) <= mid(head) + BREATH_LEAN * b.rect.w
}

/// 换气记号挂到它左边最近的那个音（两个声部同起的，记在朝着它那一边的）。
fn attach_breath(f: &PageFrame, row: &mut RowNotes, s: &dolce_omr_core::sheet::Staff, b: &Blob) -> bool {
    let sp = s.space();
    let (up, down) = (s.top(b.cx) - b.rect.bottom(), b.rect.y - s.bottom(b.cx));
    let above = up >= -BREATH_IN * sp && up <= BREATH_FAR * sp;
    let below = down >= 0.0 && down <= BREATH_BELOW * sp;
    // 正对着音头的是断奏楔；换气记号印在两个音之间
    let over = row.chords.iter().any(|c| (c.x - b.cx).abs() < BREATH_OVER * sp);
    let pos = s.pos(b.cx, b.cy);
    let aug = row.chords.iter().flat_map(|c| &c.heads).any(|h| b.cx > h.x && b.cx - h.x <= BREATH_AUG * sp && (pos - h.pos as f64).abs() <= AUG_POS);
    if !above && !below || aug || !comma(f, b, sp) || spike(f, b, sp).is_some() || over || !lone(f, b, sp) {
        return false;
    }
    let outside = |d: &Blob| d.rect.bottom() < s.top(d.cx) || d.rect.y > s.bottom(d.cx);
    let level = |d: &Blob| d.rect.w <= 4.0 * sp && d.rect.y < b.rect.bottom() && d.rect.bottom() > b.rect.y && outside(d);
    let text = |d: &Blob| {
        let dx = (d.rect.x - b.rect.right()).max(b.rect.x - d.rect.right());
        let near = d.rect.h >= b.rect.h && dx <= BREATH_TEXT * sp;
        let peer = d.rect.h >= BREATH_PEER.0 * b.rect.h && d.rect.h <= BREATH_PEER.1 * b.rect.h;
        // 字距排得疏的歌词（中文配着英文的谱）：离得远一些，一个方块字的大小，逗号在字的上下沿之间（印在歌词与谱表之间的换气记号比字低）
        let word = d.rect.w.min(d.rect.h) >= BREATH_WORD * b.rect.h && (d.rect.y..=d.rect.bottom()).contains(&b.cy);
        d.rect.h <= 4.0 * sp && (near || (peer || word) && dx <= BREATH_ROW * sp) && level(d)
    };
    // 几段词上下排，逗号也排成一列
    let stacked = |d: &Blob| (d.cx - b.cx).abs() <= BREATH_OVER * sp && (d.cy - b.cy).abs() <= BREATH_ROW * sp && outside(d) && comma(f, d, sp);
    if f.blobs.iter().any(|d| d.id != b.id && (text(d) || stacked(d))) {
        return false;
    }
    let left = row.chords.iter().filter(|c| c.x < b.cx - 0.3 * sp).map(|c| c.x).fold(f64::MIN, f64::max);
    let c = row.chords.iter_mut().filter(|c| c.x < b.cx - 0.3 * sp && left - c.x <= 0.8 * sp).min_by_key(|c| (c.stem.is_some_and(|st| st.up != above), ((left - c.x) * 100.0) as i64));
    let Some(c) = c else { return false };
    if !c.arts.contains(&Art::Breath) {
        c.arts.push(Art::Breath);
    }
    true
}

/// 干端一侧的断奏点、保持线：印在谱表外，左右这么远（相对线距）、同高处没有字（歌词的连字线、句点、虚线的一段都有邻字或邻段）。
const BARE_DX: f64 = 2.0;

fn bare(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, b: &Blob) -> bool {
    let (sp, r) = (s.space(), b.rect);
    if r.bottom() > s.top(b.cx) && r.y < s.bottom(b.cx) {
        return false;
    }
    !f.blobs.iter().any(|d| {
        let dx = (d.rect.x - r.right()).max(r.x - d.rect.right());
        d.id != b.id && dx <= BARE_DX * sp && d.rect.w.max(d.rect.h) <= 4.0 * sp && d.rect.y < r.bottom() + LONE * sp && d.rect.bottom() > r.y - LONE * sp && d.rect.h.max(d.rect.w) >= DOT_SIZE.0 * sp && !crossing(s, d)
    })
}

/// 短横是虚线的一段（见 [`DASH_DX`]）。
fn dashed(f: &PageFrame, s: &dolce_omr_core::sheet::Staff, b: &Blob, heads: &[(f64, f64)]) -> bool {
    let sp = s.space();
    let outside = |d: &Blob| d.rect.bottom() < s.top(d.cx) || d.rect.y > s.bottom(d.cx);
    outside(b)
        && f.blobs.iter().any(|d| {
            let same = d.id != b.id && d.rect.h <= TENUTO_H * sp && d.rect.w >= 0.7 * b.rect.w && d.rect.w <= 1.4 * b.rect.w;
            same && outside(d) && (d.cx - b.cx).abs() <= DASH_DX * sp && (d.cy - b.cy).abs() <= DASH_DY * sp && !heads.iter().any(|h| (h.0 - d.cx).abs() <= ART_DX * sp)
        })
}

/// 够着谱表的墨（符头、符干、符杠），不是字。
fn crossing(s: &dolce_omr_core::sheet::Staff, d: &Blob) -> bool {
    d.rect.bottom() >= s.top(d.cx) && d.rect.y <= s.bottom(d.cx)
}

/// 四周没有别的碎墨（低音下面的歌词够得着重音的范围，字的一笔也有左开口的）。
fn lone(f: &PageFrame, b: &Blob, sp: f64) -> bool {
    let r = b.rect;
    let gap = |d: &Blob| (d.rect.x - r.right()).max(r.x - d.rect.right()).max(d.rect.y - r.bottom()).max(r.y - d.rect.bottom());
    !f.blobs.iter().any(|d| d.id != b.id && d.rect.w.max(d.rect.h) <= LONE_BIT * sp && !is_dot(d, sp, DOT_SIZE.1) && gap(d) <= LONE * sp)
}

/// 一页里的延长记号：拱 + 拱下（倒着的在拱上）正中的点。回拱的外框、拱顶朝上、两块墨的号。
pub fn fermatas(f: &PageFrame) -> Vec<(dolce_omr_core::image::Rect, bool, [u32; 2])> {
    let sp = f.unit.space;
    let one = |b: &Blob| {
        let up = arch(f, b, sp)?;
        let cx = b.rect.cx();
        let dot = f.blobs.iter().find(|d| {
            let t = (d.cy - b.rect.y) / b.rect.h;
            d.id != b.id && dotted(d, sp, DOT_SIZE.1, if f.clean { FERMATA_DOT_FILL } else { DOT_FILL }) && (d.cx - cx).abs() <= 0.2 * b.rect.w && if up { (0.35..=1.3).contains(&t) } else { (-0.3..=0.65).contains(&t) }
        })?;
        Some((b.rect, up, [b.id, dot.id]))
    };
    f.blobs.iter().filter_map(one).collect()
}

/// 给一页各行的和弦与休止挂奏法。
pub fn artics(f: &PageFrame, rows: &mut [RowNotes]) {
    let mut used: Vec<u32> = Vec::new();
    for (r, up, ids) in fermatas(f) {
        if attach_fermata(&f.layout, rows, r, up) {
            used.extend(ids);
        }
    }
    // 贴头的：断奏点、保持线、重音。在和弦外沿（头缘或干端）之外
    for (si, row) in rows.iter_mut().enumerate() {
        let s = &f.staves[si];
        let sp = s.space();
        let heads: Vec<(f64, f64)> = row.chords.iter().flat_map(|c| c.heads.iter().map(|h| (h.x, h.pos as f64))).collect();
        let (zone_top, zone_bot) = (s.top(s.left) - 9.0 * sp, s.bottom(s.left) + 9.0 * sp);
        for b in f.blobs.iter().filter(|b| b.cx >= s.left && b.cx <= s.right && b.cy >= zone_top && b.cy <= zone_bot && !used.contains(&b.id)) {
            if attach_breath(f, row, s, b) {
                continue;
            }
            let (w, h) = (b.rect.w / sp, b.rect.h / sp);
            let fill = b.area as f64 / (b.rect.w * b.rect.h).max(1.0);
            let (kind, dx_max, gap_max) = if is_dot(b, sp, STACC_MAX) || dripping(f, s, b) {
                // 附点（在某个头右边、与它差不多高）不当断奏
                let pos = s.pos(b.cx, b.cy);
                if heads.iter().any(|&(hx, hp)| (b.cx - hx) / sp >= AUG_DX.0 && (b.cx - hx) / sp <= AUG_DX.1 && (pos - hp).abs() <= AUG_POS) {
                    continue;
                }
                let (xa, xb) = ((b.rect.x - AUG_LEFT.1 * sp) as i64, (b.rect.x - AUG_LEFT.0 * sp) as i64);
                let (ya, yb) = (b.rect.y as i64, b.rect.bottom() as i64);
                let ink = (ya..=yb).flat_map(|y| (xa..=xb).map(move |x| (x, y))).filter(|&(x, y)| f.ink.at(x, y) == crate::frame::ink::INK).count();
                if ink as f64 > AUG_LEFT_INK * ((xb - xa + 1) * (yb - ya + 1)) as f64 {
                    continue;
                }
                (Art::Staccato, ART_DX, ART_GAP.1)
            } else if w >= TENUTO_W.0 && w <= TENUTO_W.1 && h <= TENUTO_H && !dashed(f, s, b, &heads) && (fill >= TENUTO_FILL || fill >= TENUTO_BARE_FILL && bare(f, s, b)) {
                (Art::Tenuto, ART_DX, if bare(f, s, b) { TENUTO_BARE_GAP } else { ART_GAP.1 })
            } else if wedge(f, b, sp) && lone(f, b, sp) {
                (Art::Accent, ACCENT_DX, ACCENT_GAP)
            } else if let Some(down) = spike(f, b, sp).filter(|_| lone(f, b, sp)) {
                // 尖朝着音：上方的朝下、下方的朝上
                let toward = |c: &super::Chord| c.heads.iter().any(|h| (h.x - b.cx).abs() <= ART_DX * sp) && (b.cy < c.heads[0].y) == down;
                if !row.chords.iter().any(toward) {
                    continue;
                }
                (Art::Staccatissimo, ART_DX, ART_GAP.1)
            } else {
                continue;
            };
            let stem_side = matches!(kind, Art::Accent | Art::Staccatissimo) || bare(f, s, b);
            attach_art(row, sp, kind, b.cx, b.cy, b.rect, dx_max, gap_max, if stem_side { Reach::Both } else { Reach::HeadSide });
        }
    }
}

/// 琶音线右缘到和弦最左头的左缘不过这么远（相对线距）；中间隔着临时记号的多放这么多。
const ARP_GAP: f64 = 1.5;
const ARP_ACC: f64 = 1.2;

/// 琶音线离这个和弦最远多少（相对线距）。
pub fn arpeggio_reach(c: &super::Chord) -> f64 {
    ARP_GAP + if c.heads.iter().any(|h| h.acc.is_some()) { ARP_ACC } else { 0.0 }
}

/// 琶音线（一列波纹的外框）挂到右边紧挨着、头的纵向范围与它交叠的和弦。两种证据共用；挂上了回 true。
pub fn attach_arpeggio(row: &mut RowNotes, sp: f64, r: dolce_omr_core::image::Rect) -> bool {
    let hit = row
        .chords
        .iter_mut()
        .filter(|c| c.heads.iter().any(|h| h.y >= r.y - 0.5 * sp && h.y <= r.bottom() + 0.5 * sp))
        .filter_map(|c| {
            let left = c.heads.iter().map(|h| h.x).fold(f64::MAX, f64::min) - super::HEAD_W / 2.0 * sp;
            let gap = left - r.right();
            (gap >= -0.2 * sp && gap <= arpeggio_reach(c) * sp).then_some((gap, c))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, c)) = hit else { return false };
    if !c.arts.contains(&Art::Arpeggiate) {
        c.arts.push(Art::Arpeggiate);
    }
    true
}

/// 延长记号（拱的外框 `r`、拱顶朝上 `up`）挂到音或休止：拱顶朝上的记在它下面那一行谱上，倒着的记在上面那一行；
/// 横向最近的音，并排两个声部取朝拱那一边的。两种证据共用；挂上了回 true。
pub fn attach_fermata(f: &crate::page::Layout, rows: &mut [RowNotes], r: dolce_omr_core::image::Rect, up: bool) -> bool {
    let cx = r.cx();
    let row = (0..f.staves.len())
        .filter_map(|si| {
            let s = &f.staves[si];
            if cx < s.left - s.space() || cx > s.right + s.space() {
                return None;
            }
            let d = if up { s.top(cx) - r.bottom() } else { r.y - s.bottom(cx) };
            (d >= -0.5 * s.space() && d <= FERMATA_FAR * s.space()).then_some((d, si))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, si)) = row else { return false };
    let ssp = f.staves[si].space();
    let row = &mut rows[si];
    let key = |x: f64, toward: bool| (((x - cx).abs() / ssp > 0.5) as u8, !toward as u8, ((x - cx).abs() * 100.0) as i64);
    let c = row.chords.iter().enumerate().filter(|(_, c)| (c.x - cx).abs() <= FERMATA_DX * ssp).min_by_key(|(_, c)| key(c.x, c.stem.is_none_or(|s| s.up == up))).map(|(i, c)| (i, (c.x - cx).abs()));
    let rr = row.rests.iter().enumerate().filter(|(_, r)| (r.x - cx).abs() <= FERMATA_DX * ssp).min_by_key(|(_, r)| key(r.x, true)).map(|(i, r)| (i, (r.x - cx).abs()));
    let arts = match (c, rr) {
        // 都在正中的（一个声部休止、另一个声部是长音）停在音上
        (Some((i, dc)), Some((_, dr))) if dc <= dr || dc <= 0.5 * ssp => &mut row.chords[i].arts,
        (Some((i, _)), None) => &mut row.chords[i].arts,
        (_, Some((i, _))) => &mut row.rests[i].arts,
        _ => return false,
    };
    if !arts.contains(&Art::Fermata) {
        arts.push(Art::Fermata);
    }
    true
}

/// 贴头记号怎么找它的和弦：只认头那一侧、两侧都认（位图路），或矢量路的放宽（见 [`attach_art`]）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    HeadSide,
    Both,
    Exact,
}

/// 贴头记号（断奏点、保持线、重音、装饰音）挂到和弦外沿（头缘或干端）之外最近的和弦。
/// `reach` 收哪几侧：位图路的断奏点、保持线缺省只认贴着头那一侧的（[`Reach::HeadSide`]；干端一侧的小点多是别的东西：符尾末梢、
/// 邻行的附点），重音、断奏楔形状自己就站得住，两侧都收（[`Reach::Both`]）。
/// [`Reach::Exact`]（矢量路，字形身份与外框都确定）放宽几处，都是排版软件的摆法：
/// - 也收干端一侧的：断奏楔等统一摆在谱表外时，干朝上的音记号落在干端；离干端上限多放 [`EXACT_STEM_GAP`]（中间隔着谱线、符杠）；
/// - 横向取到各头心与干的最近者（二度和弦有头错到干另一边），再多放 [`EXACT_DX_SLACK`]（楔对着干、偏头心大半格的也有）；
/// - 上方 / 下方按头心分（装饰音压着干端、符尾，框心低过干端）；离外沿下限放到 [`EXACT_GAP_MIN`]（贴头印的楔外框底与按半格估的头顶差一两个单位），
///   装饰音在干端一侧放到 [`ORN_STEM_GAP_MIN`]；
/// - 几个和弦都够得着时按「离外沿 + 横距」取最近（谱表外一排楔离各音外沿一样远，只按离外沿取会挂到邻音）。
///
/// `dx_max` / `gap_max`：横向最远、离外沿最远（相对线距）。两种证据共用。
#[allow(clippy::too_many_arguments)]
pub fn attach_art(row: &mut RowNotes, sp: f64, kind: Art, cx: f64, cy: f64, r: dolce_omr_core::image::Rect, dx_max: f64, gap_max: f64, reach: Reach) -> bool {
    let exact = reach == Reach::Exact;
    let orn = matches!(kind, Art::Trill | Art::Mordent | Art::InvertedMordent);
    let dx_lim = (dx_max + if exact { EXACT_DX_SLACK } else { 0.0 }) * sp;
    let hit = row
        .chords
        .iter_mut()
        // 二度和弦两个头错在干两边，和弦心不在任何一个头上：照各头与干量
        .filter(|c| exact_dx(c, cx) <= dx_lim)
        .filter_map(|c| {
            let top = (c.heads[0].y - 0.5 * sp).min(c.stem.map_or(f64::MAX, |st| st.top as f64));
            let bot = (c.heads.last().unwrap().y + 0.5 * sp).max(c.stem.map_or(f64::MIN, |st| st.bottom as f64));
            let above = if exact { cy < c.heads[0].y } else { cy < top };
            // 重音让开干、印在干端旁边：框与干端那一截交叠，露出干端之外，按贴着干端算
            let beside = kind == Art::Accent && !exact && c.stem.is_some_and(|st| (r.x > st.x as f64 || r.right() < st.x as f64) && if st.up { r.y < top && r.bottom() >= top && r.bottom() < c.heads[0].y - 0.5 * sp } else { r.bottom() > bot && r.y <= bot && r.y > c.heads.last().unwrap().y + 0.5 * sp });
            let above = if beside { c.stem.is_some_and(|st| st.up) } else { above };
            let on_stem = c.stem.is_some_and(|st| st.up == above);
            if on_stem && reach == Reach::HeadSide {
                return None;
            }
            // 头那一侧的对着头；干端那一侧的有的对着干、有的对着头
            let dx = if exact || on_stem { exact_dx(c, cx) } else { c.heads.iter().map(|h| (h.x - cx).abs()).fold(f64::MAX, f64::min) };
            if dx > dx_lim {
                return None;
            }
            let gap = if beside { ART_GAP.0 * sp } else if above { top - r.bottom() } else if exact || cy > bot { r.y - bot } else { return None };
            let (lo, hi) = match (exact, on_stem) {
                (false, _) => (ART_GAP.0, gap_max),
                (true, true) => (if orn { ORN_STEM_GAP_MIN } else { EXACT_GAP_MIN }, gap_max + EXACT_STEM_GAP),
                (true, false) => (EXACT_GAP_MIN, gap_max),
            };
            (gap >= lo * sp && gap <= hi * sp).then_some((if exact { gap.max(0.0) + dx } else { gap }, c))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, c)) = hit else { return false };
    if !c.arts.contains(&kind) {
        c.arts.push(kind);
    }
    true
}

/// 矢量路记号心到和弦的横向距离：取到各头心与干的最近者（二度和弦有头错到干另一边，记号对着整个和弦的墨居中）。
fn exact_dx(c: &crate::notes::Chord, cx: f64) -> f64 {
    c.heads.iter().map(|h| (h.x - cx).abs()).chain(c.stem.map(|st| (st.x as f64 - cx).abs())).fold(f64::MAX, f64::min)
}

/// 震音斜道（外框 `r`、`n` 道）挂到和弦。带干的：干的列落在斜道框里（左右各让 `TREM_STEM_X`）、框心在干的上下端之间；
/// 没干的（全音符）：斜道框与头横向相交或空隙不过 `TREM_WHOLE_GAP`（头宽按全音符 `WHOLE_W` 算；有的排版软件画在头的右下方）、
/// 框心纵向在最高头之上到最低头之下 `TREM_WHOLE_DY` 之内。几个和弦都够得着取横向最近的。
/// 一道一个字的字体（Opus `tremolo1`）几个字叠在同一根干上，道数相加，至多 4。两种证据共用；挂上了回 true。
pub fn attach_tremolo(row: &mut RowNotes, sp: f64, r: dolce_omr_core::image::Rect, n: u8) -> bool {
    let (cx, cy) = (r.cx(), r.y + r.h / 2.0);
    let hit = row
        .chords
        .iter_mut()
        .filter_map(|c| {
            let ok = match c.stem {
                Some(st) => {
                    let x = st.x as f64;
                    x >= r.x - TREM_STEM_X * sp && x <= r.right() + TREM_STEM_X * sp && cy >= st.top as f64 && cy <= st.bottom as f64
                }
                None => {
                    let (top, bot) = (c.heads[0].y, c.heads.last().unwrap().y);
                    let gap = (c.x - cx).abs() - r.w / 2.0 - WHOLE_W / 2.0 * sp;
                    gap <= TREM_WHOLE_GAP * sp && cy >= top - TREM_WHOLE_DY * sp && cy <= bot + TREM_WHOLE_DY * sp
                }
            };
            ok.then(|| ((c.stem.map_or(c.x, |s| s.x as f64) - cx).abs(), c))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, c)) = hit else { return false };
    match c.arts.iter_mut().find_map(|a| if let Art::Tremolo(k) = a { Some(k) } else { None }) {
        Some(k) => *k = (*k + n).min(4),
        None => c.arts.push(Art::Tremolo(n.min(4))),
    }
    true
}

/// 震音斜道：干的列在斜道框外最多这么远；全音符头宽、斜道框与全音符头的横向空隙、框心离最高 / 最低头纵向最多这么远（相对线距）。
const TREM_STEM_X: f64 = 0.3;
const WHOLE_W: f64 = 1.8;
const TREM_WHOLE_GAP: f64 = 1.0;
const TREM_WHOLE_DY: f64 = 3.0;

/// 贴头记号的横向与空隙上限（相对线距）：重音放宽。
pub fn art_reach(kind: Art) -> (f64, f64) {
    match kind {
        Art::Accent => (ACCENT_DX, ACCENT_GAP),
        Art::Trill | Art::Mordent | Art::InvertedMordent => (ORN_DX, ORN_GAP),
        _ => (ART_DX, ART_GAP.1),
    }
}
