//! 多连音与双音震音的时值。
//!
//! 多连音：组内各音的 `duration.timeMod` 一律按 `tuplet` Mark 补，各解析端收尾时都调这一份。
//! 组内**所有**占时值的元素（音符、休止）都按比例折算，倚音不算；多连音嵌套时比例相乘。

use crate::doc::*;
use crate::base::js::{self, NumKey};
use crate::deconames::tremolo_pair_strokes;
use std::collections::HashMap;

/// 默认比例：n 连音占不大于 n 的最大 2 的幂（3→2、5/6/7→4）；二连音、四连音占 3。同 123 §4.1
pub fn default_tuplet_normal(actual: f64) -> f64 {
    if actual == 2.0 || actual == 4.0 {
        return 3.0;
    }
    2f64.powf(js::max(1.0, actual - 1.0).log2().floor())
}

/// 缺省的比例：Mark 上写的显示数字，没写按组内音数 n、`default_tuplet_normal`
pub fn default_ratio(mk: &Mark, n: usize) -> (f64, f64) {
    let actual = mk.tuplet_actual.unwrap_or(n as f64);
    (actual, mk.tuplet_normal.unwrap_or_else(|| default_tuplet_normal(actual)))
}

/// 按 `marks` 里的 tuplet 给 `seq`（同一声部流里按谱面先后排的元素）中组内各音写 `timeMod`。
/// 只认起止都落在 `seq` 里的组。`ratio` 定一组的比例 `(actual, normal)`。
pub fn apply_tuplet_time_mods(marks: &[Mark], seq: &mut [&mut Element], ratio: impl Fn(&Mark, usize) -> (f64, f64)) {
    let mut pos: HashMap<ElementId, usize> = HashMap::new();
    for (i, el) in seq.iter().enumerate() {
        pos.insert(el.id(), i);
    }
    let timed = |el: &Element| matches!(el, Element::Chord(c) if c.grace.is_none());
    let mut acc: HashMap<ElementId, (f64, f64)> = HashMap::new();
    for mk in marks {
        if mk.kind != MarkType::Tuplet || mk.collapsed == Some(true) {
            continue;
        }
        let (Some(&s), Some(&e)) = (pos.get(&mk.start), pos.get(&mk.end)) else { continue };
        if e < s {
            continue;
        }
        // 同一小节里别的声部（ABC `&` 分支）排在本声部之后：只认与起点同声部的
        let voice = NumKey::new(seq[s].voice());
        let members: Vec<ElementId> =
            seq[s..=e].iter().filter(|el| timed(el) && NumKey::new(el.voice()) == voice).map(|el| el.id()).collect();
        if members.is_empty() {
            continue;
        }
        let (ra, rn) = ratio(mk, members.len());
        for id in members {
            let a = acc.get(&id).copied().unwrap_or((1.0, 1.0));
            acc.insert(id, (a.0 * ra, a.1 * rn));
        }
    }
    for el in seq.iter_mut() {
        let id = el.id();
        let Some(&(actual, normal)) = acc.get(&id) else { continue };
        if let Element::Chord(c) = &mut **el {
            let normal_type = c.duration.time_mod.as_ref().and_then(|t| t.normal_type.clone());
            c.duration.time_mod = Some(TimeMod { actual, normal, normal_type });
        }
    }
}

/// 是双音震音的一头
pub fn in_tremolo_pair(c: &Chord) -> bool {
    c.notations.as_ref().is_some_and(|n| n.tremolo_start.is_some() || n.tremolo_stop.is_some())
}

/// 这个音的**连音**比例 `(actual, normal)`：`time_mod` 去掉双音震音折的那一半（两个二分占一个二分的时值，记 2:1；
/// 三连音里的一对记 6:2）。比例不到 2:1 的说明写出方没把震音折进去，原样返回。没有 `time_mod` 返回 None。
pub fn tuplet_ratio_of(c: &Chord) -> Option<(f64, f64)> {
    let t = c.duration.time_mod.as_ref()?;
    let halved = in_tremolo_pair(c) && t.actual >= 2.0 * t.normal;
    Some((if halved { t.actual / 2.0 } else { t.actual }, t.normal))
}

/// 双音震音：`!trem1!`–`!trem4!` 写在两个音的后一个上（音长都写实际时值），配成 `tremolo_start` / `tremolo_stop`。
///
/// 写法照 abcm2ps / abc2svg：装饰必须在「一对音的后一个」上、两个音等长，音长写实际占的（`C2!trem3!E2` 合起来一个二分），
/// 印五线谱时符头才加倍（它们解析时 `len *= 2`）；abcjs 只认得名字、不画。GB/T 46845 7.8.5 的简谱记法也是
/// 「两组音的时值之和等于总时值、比五线谱短一半」，两边正好一致，所以这一层时值不动、不记 `time_mod`，
/// 加倍留给 `xmlproject`。
///
/// 只在同一小节、同一声部里找前一个音（倚音跳过）；配不上的装饰原名留着（往返不丢、不画），回它们的 id。
pub fn pair_tremolos(m: &mut Measure) -> Vec<ElementId> {
    let mut bad = vec![];
    let mut prev: HashMap<NumKey, usize> = HashMap::new();
    for i in 0..m.elements.len() {
        let c = match &m.elements[i] {
            Element::Chord(c) => c,
            // 隔着不可见休止的不算挨着
            Element::Space(s) => {
                if s.duration.is_some() {
                    prev.remove(&NumKey::new(s.voice));
                }
                continue;
            }
        };
        if c.grace.is_some() {
            continue;
        }
        let before = prev.insert(NumKey::new(c.voice), i);
        let arts = c.notations.as_ref().and_then(|n| n.articulations.as_ref());
        let Some(n) = arts.into_iter().flatten().find_map(|a| tremolo_pair_strokes(a)) else { continue };
        let sounds = |c: &Chord| c.rest.is_none() && c.continued != Some(true);
        let ok = before.filter(|&p| {
            m.elements[p].as_chord().is_some_and(|a| sounds(a) && sounds(c) && !in_tremolo_pair(a) && a.duration.divisions == c.duration.divisions)
        });
        let Some(p) = ok else {
            bad.push(c.id);
            continue;
        };
        if let Element::Chord(a) = &mut m.elements[p] {
            a.notations.get_or_insert_with(Notations::default).tremolo_start = Some(n as f64);
        }
        if let Element::Chord(c) = &mut m.elements[i] {
            let nt = c.notations.get_or_insert_with(Notations::default);
            nt.tremolo_stop = Some(n as f64);
            if let Some(a) = &mut nt.articulations {
                a.retain(|x| tremolo_pair_strokes(x).is_none());
                if a.is_empty() {
                    nt.articulations = None;
                }
            }
        }
    }
    bad
}

/// `ratio` 用缺省口径的 [`apply_tuplet_time_mods`]
pub fn apply_tuplet_time_mods_default(marks: &[Mark], seq: &mut [&mut Element]) {
    apply_tuplet_time_mods(marks, seq, default_ratio)
}
