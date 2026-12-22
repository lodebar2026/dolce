//! 文本谱曲中转调 `"k:2"`：新调主音在主调里的级数 ↔ 小节调号（编辑器侧 `src/model/keyshift.ts` 是同口径的另一份，两边一起改）。按五度圈算。

use crate::doc::{Key, Song};
use crate::base::js;
use crate::jppitch::{key_name, key_name_to_fifth, whole_fifths};

/// 各级（1..7）相对主音的五度数
const DEGREE_FIFTHS: [f64; 7] = [0.0, 2.0, 4.0, -1.0, 1.0, 3.0, 5.0];

/// 级数 `n` 相对主音的五度数。不是 1..7 的整数（越界、小数、NaN）一律按 1 级（主音本身，0）算：
/// 各格式读进来的主音唱名都是单个数字 1..7，别的只会来自外部直接给的模型，按「没写主音唱名」处理最稳，不让 NaN 流进调号。
fn degree_fifths(n: f64) -> f64 {
    if (1.0..=7.0).contains(&n) {
        js::index(n - 1.0).map_or(0.0, |i| DEGREE_FIFTHS[i])
    } else {
        0.0
    }
}

/// 五度数按同音换进 ±7：大于 7 的减 12、小于 -7 的加 12，直到落进区间（一次算出，免得极大值逐次减 12 卡住）。
fn wrap(f: f64) -> f64 {
    if f > 7.0 {
        f - 12.0 * ((f - 7.0) / 12.0).ceil()
    } else if f < -7.0 {
        f + 12.0 * ((-7.0 - f) / 12.0).ceil()
    } else {
        f
    }
}

/// `N=X` 的调号：X 大调退回唱名 N 的五度数。拼写认不出返回 None；越过 ±7 的按同音换回。
pub fn fifths_of_spelling(spelling: &str, tonic_degree: Option<&str>) -> Option<f64> {
    let base = key_name_to_fifth(spelling);
    if !(-7.0..=7.0).contains(&base) {
        return None;
    }
    let n = js::number(tonic_degree.unwrap_or("1"));
    Some(wrap(base - degree_fifths(n)))
}

/// 主音唱名：写了的照写的，没写的由调式推（ABC、MusicXML 只记调式）；大调与没记调式的回 `None`
pub fn tonic_degree_of(k: &Key) -> Option<String> {
    let written = k.tonic_degree.clone().filter(|t| !t.is_empty());
    written.or_else(|| k.mode.as_deref().and_then(mode_degree).filter(|&n| n != 1.0).map(js::num_to_string))
}

/// 调号的 fifths。只记了拼写的按拼写与主音唱名补算；没写主音唱名的看调式（`K:Am` 拼写 A、小调，主音是 6，没有升降号）
pub fn key_fifths(k: &Key) -> f64 {
    match &k.spelling {
        Some(s) if k.fifths == 0.0 && !s.is_empty() && s != "none" => {
            fifths_of_spelling(s, tonic_degree_of(k).as_deref()).unwrap_or(0.0)
        }
        _ => k.fifths,
    }
}

/// 调式 → 主音唱名（MusicXML `<mode>` 全名）
fn mode_degree(mode: &str) -> Option<f64> {
    Some(match mode {
        "major" | "ionian" => 1.0,
        "dorian" => 2.0,
        "phrygian" => 3.0,
        "lydian" => 4.0,
        "mixolydian" => 5.0,
        "minor" | "aeolian" => 6.0,
        "locrian" => 7.0,
        _ => return None,
    })
}

/// 主音的音名（前置升降号形，`bB`）：有拼写用拼写；否则按主音唱名（或调式推出的唱名）在调号里取。
/// 调号 fifths 不是整数（外来 MusicXML `<fifths>1.5`、编辑命令直接给的）先按 `whole_fifths` 取整，总能拼出调名。
pub fn tonic_spelling(k: &Key) -> String {
    if let Some(s) = &k.spelling {
        if !s.is_empty() {
            return s.clone();
        }
    }
    let n = match &k.tonic_degree {
        Some(t) => js::number(t),
        None => mode_degree(k.mode.as_deref().unwrap_or("")).unwrap_or(1.0),
    };
    let f = wrap(whole_fifths(k.fifths) + degree_fifths(n));
    // 整数且在 ±7 内，`key_name` 必有；兜底按 C
    key_name(f).unwrap_or("C").to_owned()
}

/// 首调号的 fifths
pub fn song_fifths(song: &Song) -> f64 {
    song.key.as_ref().map_or(0.0, key_fifths)
}

/// `k:#4` → 新调号（`/^([#b]?)([1-7])$/`）。超出 ±7 的按同音换成 ±7 以内的拼写。
/// `home` 不是整数时先按 `whole_fifths` 取整，新调号总有拼写。
pub fn key_of_degree(home: f64, degree: &str) -> Option<Key> {
    let (acc, d) = match degree.as_bytes() {
        [a @ (b'#' | b'b'), d @ b'1'..=b'7'] => (Some(*a), *d),
        [d @ b'1'..=b'7'] => (None, *d),
        _ => return None,
    };
    let f = whole_fifths(home) + DEGREE_FIFTHS[(d - b'1') as usize] + if acc == Some(b'#') { 7.0 } else if acc == Some(b'b') { -7.0 } else { 0.0 };
    let f = wrap(f);
    let mut k = crate::jianpu::c_major();
    k.fifths = f;
    k.spelling = key_name(f).map(str::to_owned);
    Some(k)
}

/// `key_of_degree` 的逆：新调号 → 级数写法（`2`、`#4`、`b7`）
pub fn degree_of_key(home: f64, fifths: f64) -> String {
    let mut d = fifths - home;
    while d > 12.0 {
        d -= 12.0;
    }
    while d < -8.0 {
        d += 12.0;
    }
    let acc = if d >= 6.0 {
        "#"
    } else if d <= -2.0 {
        "b"
    } else {
        ""
    };
    let base = if acc == "#" {
        d - 7.0
    } else if acc == "b" {
        d + 7.0
    } else {
        d
    };
    let idx = DEGREE_FIFTHS.iter().position(|x| *x == base).map_or(-1.0, |i| i as f64);
    format!("{acc}{}", js::num_to_string(idx + 1.0))
}

/// 是不是小调：调式写了 minor / aeolian，或没写调式、主音唱名是 6
pub fn is_minor_key(k: &Key) -> bool {
    match &k.mode {
        Some(m) => mode_degree(m) == Some(6.0),
        None => k.tonic_degree.as_deref() == Some("6"),
    }
}

/// 移调乐器的记谱调号 → 实际发声的调号
pub fn sounding_fifths(written: f64, chromatic: f64) -> f64 {
    wrap(written + 7.0 * chromatic)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 级数是小数、调号 fifths 是小数或 NaN 时不出 NaN / "undefined"
    #[test]
    fn odd_degree_or_fifths_still_spell() {
        assert_eq!(fifths_of_spelling("D", Some("1.5")), Some(2.0));
        assert_eq!(fifths_of_spelling("D", Some("6")), Some(-1.0));
        let mut k = Key { fifths: 1.5, ..Default::default() };
        assert_eq!(tonic_spelling(&k), "D");
        k.fifths = f64::NAN;
        assert_eq!(tonic_spelling(&k), "C");
        k.fifths = 2.0;
        k.tonic_degree = Some("2.5".into());
        assert_eq!(tonic_spelling(&k), "D");
        let nk = key_of_degree(0.4, "5").unwrap();
        assert_eq!((nk.fifths, nk.spelling.as_deref()), (1.0, Some("G")));
        assert_eq!(key_of_degree(f64::INFINITY, "1").unwrap().spelling.as_deref(), Some("C"));
        assert!(wrap(1e12 + 1.0).abs() <= 7.0);
    }

    /// 没有升降号的各调式：拼写是调式主音，不能当大调算
    #[test]
    fn natural_modes_have_no_accidentals() {
        for (tonic, mode) in [("A", "minor"), ("A", "aeolian"), ("D", "dorian"), ("E", "phrygian"), ("F", "lydian"), ("G", "mixolydian"), ("B", "locrian"), ("C", "major")] {
            let k = Key { spelling: Some(tonic.into()), mode: Some(mode.into()), ..Default::default() };
            assert_eq!(key_fifths(&k), 0.0, "{tonic} {mode}");
        }
        assert_eq!(key_fifths(&Key { spelling: Some("D".into()), ..Default::default() }), 2.0);
    }
}
