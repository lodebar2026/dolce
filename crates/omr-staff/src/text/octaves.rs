//! 八度线：标签（8va / 8vb / 8ba / 15ma）后面同高接着一条横线——实线、虚线都有——罩到右端，多半收着一截朝谱表折的竖钩。
//! 标签由文字行读出（形近字放开：v 读成 u、a 读成 u），横线从原图上接着标签往右描；没有横线作证的不认
//! （小节号、和弦 `Bm`、碎墨也会读成 8 打头的字）。
//! 钩朝哪边折，管的就是哪边那行谱：朝下是下面那行、升八度，朝上是上面那行、降八度；没有钩的看标签（b 打头的是降）。
//! 罩着的音挪八度在整曲拼接时做（[`crate::song`]）：谱面印的是记谱位置，模型里记实际音高。
use super::lines::{Band, Seg};
use dolce_omr_core::image::Rect;
use dolce_omr_core::sheet::element::{Probe, BG};
use dolce_omr_core::sheet::Staff;

/// 横线墨厚上限（相对线距）。
const THIN: f64 = 0.35;
/// 描线时逐列上下偏离不过这么多（相对线距；页面微斜时跟着走）。
const DRIFT: f64 = 0.25;
/// 虚线的白最宽这么多（相对线距）。
const GAP: f64 = 2.0;
/// 从标签末字往右这么远以内要接上横线（相对线距）。
const SEEK: f64 = 3.0;
/// 竖钩至少这么长（相对线距）。
const HOOK: f64 = 0.5;
/// 横线从头到尾至少这么长（相对线距）；带钩的虚线可以很短（只罩一拍），放宽到后一个。
const MIN_LEN: f64 = 2.5;
const MIN_LEN_HOOK: f64 = 1.0;
/// 墨占横线全长的下限：虚线约一半，零星碎墨远不到。
const FILL: f64 = 0.2;

/// 读成连字符的虚线至少这么多个。
const DASHES: usize = 4;

/// 一条八度线：归哪一行谱、罩着的横向范围、横线的高度、实际音高比记谱高几个八度、右端有没有钩、标签连横线的外框。
#[derive(Clone, Debug, PartialEq)]
pub struct Octave {
    pub staff: usize,
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
    pub shift: i8,
    pub closed: bool,
    pub rect: Rect,
}

/// 读出来的标签：几个八度、是不是写着 b（8vb / 8ba / 15mb）、占前几个字。
/// 数字后面没有字母的不认：小节号「15」「31」后面跟着弧、花括号的折角，一样描得出带钩的横线。
/// 例外是紧跟着一串连字符的：长虚线与标签一起送检，小小的上标 va 读丢，只剩「8------」「(8)------」。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Label {
    size: i8,
    low: bool,
    len: usize,
}

fn label(text: &[char]) -> Option<Label> {
    let mut i = text.iter().take_while(|c| matches!(c, ' ' | '(' | '（' | '*')).count();
    let size = match text.get(i..)? {
        ['8', ..] => 1,
        ['1', '5', ..] => 2,
        _ => return None,
    };
    i += size as usize;
    let dashes = text[i..].iter().skip_while(|c| matches!(c, ')' | '）' | '.' | ' ')).take_while(|c| **c == '-').count();
    let tail: Vec<char> = text[i..].iter().take_while(|c| c.is_alphabetic()).map(|c| c.to_ascii_lowercase()).collect();
    let low = match tail.as_slice() {
        [] if dashes >= DASHES => false,
        ['v' | 'u' | 'w' | 'y' | 'm', 'b'] => true,
        // 「8ba」（ottava bassa）
        ['b', 'a' | 'u' | 'o'] => true,
        ['v' | 'u' | 'w' | 'y' | 'm', 'a' | 'u' | 'o' | 'e' | 'n'] | ['v'] => false,
        _ => return None,
    };
    Some(Label { size, low, len: i + tail.len() })
}

/// 描出来的横线：两端、右端高度、墨列数、钩（朝下 `true`）。
#[derive(Clone, Copy, Debug)]
struct Line {
    x0: i64,
    x1: i64,
    y: f64,
    ink: usize,
    hook: Option<bool>,
}

impl Line {
    fn len(&self) -> f64 {
        (self.x1 - self.x0 + 1) as f64
    }
}

/// 从 `(x0, y0)` 起往右描，到钩、到白宽过 [`GAP`] 为止。
fn follow(ink: &dyn Probe, x0: i64, y0: f64, sp: f64) -> Line {
    let near = (DRIFT * sp).ceil() as i64;
    let mut l = Line { x0, x1: x0, y: y0, ink: 0, hook: None };
    let mut x = x0;
    while (x - l.x1) as f64 <= GAP * sp && x < ink.width() as i64 {
        let c = l.y.round() as i64;
        // 离描到的高度最近的一点墨，再往上下数满这一段
        if let Some(y) = (0..=near).flat_map(|d| [c - d, c + d]).find(|&y| ink.at(x, y) != BG) {
            let up = (1..).take_while(|d| ink.at(x, y - d) != BG).count() as i64;
            let down = (1..).take_while(|d| ink.at(x, y + d) != BG).count() as i64;
            let (a, b) = (y - up, y + down);
            if (b - a + 1) as f64 <= THIN * sp {
                // 一列一列地跟着走，抖动按几列平均
                l.y += ((a + b) as f64 / 2.0 - l.y) / 4.0;
                l.x1 = x;
                l.ink += 1;
            } else {
                let (above, below) = (l.y - a as f64, b as f64 - l.y);
                let (long, short) = (above.max(below), above.min(below));
                if long >= HOOK * sp && short <= THIN * sp {
                    // 线还接着往右走的不是钩，是搭在线上的延长记号、弧
                    let from = x + (THIN * sp).ceil() as i64;
                    let rest = (from..=x + (GAP * sp) as i64).find_map(|x| (0..=near).flat_map(|d| [c - d, c + d]).find(|&y| ink.at(x, y) != BG).map(|y| follow(ink, x, y as f64, sp)));
                    if let Some(r) = rest.filter(|r| r.len() >= MIN_LEN_HOOK * sp && r.ink as f64 >= FILL * r.len()) {
                        return Line { x0: l.x0, ink: l.ink + r.ink, ..r };
                    }
                    l.x1 = x;
                    l.hook = Some(below > above);
                    return l;
                }
            }
        }
        x += 1;
    }
    l
}

/// 标签右边接着的横线：在标签的高度范围里逐处起描，取最长的一条。
fn line_after(ink: &dyn Probe, from: f64, (y0, y1): (f64, f64), sp: f64) -> Option<Line> {
    let (a, b) = (y0.floor() as i64, y1.ceil() as i64);
    let mut best: Option<Line> = None;
    for x in from as i64..=(from + SEEK * sp) as i64 {
        for y in a..=b {
            // 每一段墨只从上沿起描一次
            if ink.at(x, y) == BG || ink.at(x, y - 1) != BG || ink.at(x - 1, y) != BG {
                continue;
            }
            let l = follow(ink, x, y as f64, sp);
            let min = if l.hook.is_some() { MIN_LEN_HOOK } else { MIN_LEN };
            if l.len() >= min * sp && l.ink as f64 >= FILL * l.len() && best.is_none_or(|p| l.len() > p.len()) {
                best = Some(l);
            }
        }
    }
    best
}

/// 从文字行里取出八度线：认出的标签与读成字的横线、钩从行里拿掉（不再当歌词、记号分类）。
pub fn take(staves: &[Staff], ink: &dyn Probe, bands: &mut [Band]) -> Vec<Octave> {
    let mut out: Vec<Octave> = Vec::new();
    for b in bands.iter_mut() {
        let mut found: Vec<Octave> = Vec::new();
        for s in b.lines.iter_mut().flat_map(|l| l.segs.iter_mut()).filter(|s| !s.boxed) {
            let text: Vec<char> = s.chars.iter().map(|c| c.ch).collect();
            let Some(m) = label(&text) else { continue };
            let Some(k) = b.below.or(b.above) else { continue };
            let sp = staves[k].space();
            // 标签末字的位置是按字宽估的，从它的左缘找起
            let from = s.chars[m.len - 1].x0;
            let Some(l) = line_after(ink, from, (s.rect.y - DRIFT * sp, s.rect.bottom() + DRIFT * sp), sp) else { continue };
            let up = l.hook.unwrap_or(!m.low);
            let Some(staff) = (if up { b.below } else { b.above }) else { continue };
            let x1 = l.x1 as f64;
            found.push(Octave { staff, x0: s.rect.x, x1, y: l.y, shift: if up { m.size } else { -m.size }, closed: l.hook.is_some(), rect: Rect::new(s.rect.x, s.rect.y, x1 - s.rect.x, s.rect.h) });
            cut(s, x1);
        }
        for l in b.lines.iter_mut() {
            l.segs.retain(|s| !s.chars.is_empty() && !found.iter().any(|o| on_line(o, s, staves[o.staff].space())));
        }
        b.lines.retain(|l| !l.segs.is_empty());
        out.extend(found);
    }
    out.sort_by(|a, b| a.staff.cmp(&b.staff).then(a.x0.total_cmp(&b.x0)));
    out
}

/// 标签那一段里横线右端之后还有字的（「8va - - ┐ loco」连成一段）留下后面的字。
fn cut(s: &mut Seg, x1: f64) {
    s.chars.retain(|c| c.x0 > x1 && c.ch != ' ');
    if let Some(c) = s.chars.first() {
        let right = s.rect.right();
        s.rect = Rect::new(c.x0, s.rect.y, right - c.x0, s.rect.h);
    }
}

/// 读成了字的一截横线、钩：落在横线上，没有字母。
fn on_line(o: &Octave, s: &Seg, sp: f64) -> bool {
    let (cx, cy) = (s.rect.cx(), s.rect.cy());
    cx > o.x0 && cx < o.x1 + sp && (cy - o.y).abs() <= 1.5 * sp && s.rect.h <= 2.5 * sp && !s.chars.iter().any(|c| c.ch.is_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Page(Vec<Vec<bool>>);
    impl Probe for Page {
        fn width(&self) -> usize {
            self.0[0].len()
        }
        fn height(&self) -> usize {
            self.0.len()
        }
        fn at(&self, x: i64, y: i64) -> u8 {
            let on = x >= 0 && y >= 0 && self.0.get(y as usize).and_then(|r| r.get(x as usize)).copied().unwrap_or(false);
            if on { dolce_omr_core::sheet::element::INK } else { BG }
        }
    }
    const SP: f64 = 16.0;

    fn page(dash: usize, gap: usize, hook: i64) -> Page {
        let mut p = Page(vec![vec![false; 600]; 100]);
        for x in 100..400usize {
            if (x - 100) % (dash + gap) < dash {
                p.0[40][x] = true;
                p.0[41][x] = true;
            }
        }
        for d in 0..=hook.abs() {
            let y = (40 + d * hook.signum()) as usize;
            p.0[y][400] = true;
            p.0[y][401] = true;
        }
        p
    }

    fn find(p: &Page) -> Option<Line> {
        line_after(p, 90.0, (30.0, 52.0), SP)
    }

    #[test]
    fn labels() {
        let l = |s: &str| label(&s.chars().collect::<Vec<_>>()).map(|l| (l.size, l.low));
        for t in ["8va", "8vu", "8ua.", "8va------¬", "8va loco", "*8va", "8--------", "(8)------"] {
            assert_eq!(l(t), Some((1, false)), "{t}");
        }
        assert_eq!(l("8ba-----'"), Some((1, true)));
        assert_eq!(l("8vb"), Some((1, true)));
        assert_eq!(l("15ma"), Some((2, false)));
        for t in ["8", "15", "8-", "81", "Sav", "8小節", "18", "8th", "Bm7"] {
            assert_eq!(l(t), None, "{t}");
        }
    }

    /// 实线、虚线都描到钩为止，钩朝哪边也认出来；没有横线的不认。
    #[test]
    fn follows_line_to_hook() {
        for (dash, gap) in [(20, 0), (8, 10), (5, 16)] {
            for (hook, down) in [(14, true), (-14, false)] {
                let l = find(&page(dash, gap, hook)).unwrap();
                assert_eq!((l.x1, l.hook), (400, Some(down)));
            }
            assert!(find(&page(dash, gap, 0)).unwrap().hook.is_none());
        }
        assert!(find(&Page(vec![vec![false; 600]; 100])).is_none());
        // 半路搭着一截竖墨（延长记号的边）：越过去，描到真的钩
        let mut p = page(8, 10, 14);
        (40..60usize).for_each(|y| p.0[y][251] = true);
        assert_eq!(find(&p).map(|l| (l.x1, l.hook)), Some((400, Some(true))));
    }
}
