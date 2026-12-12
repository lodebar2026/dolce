//! `Q:` 速度字段的读法（拍单位、拍数、引号里的速度文字）。格式无关：ABC / 123 读入、MusicXML 写出、记号名表都用，
//! 所以放在模型根，不挂在 `formats::abc` 下（模型根不往格式层引用，见架构 §8.1 依赖方向）。
use crate::base::js;
use serde::Serialize;

/// `\d+\s*\/\s*\d+` 从 `k` 起：回 (分子, 分母, 末尾)
pub(crate) fn frac_at(cs: &[char], k: usize) -> Option<(f64, f64, usize)> {
    let digs = |k: usize| cs[k..].iter().take_while(|c| c.is_ascii_digit()).count();
    let skip = |mut k: usize| {
        while k < cs.len() && js::is_space(cs[k]) {
            k += 1;
        }
        k
    };
    let d1 = digs(k);
    if d1 == 0 {
        return None;
    }
    let mut j = skip(k + d1);
    if cs.get(j) != Some(&'/') {
        return None;
    }
    j = skip(j + 1);
    let d2 = digs(j);
    if d2 == 0 {
        return None;
    }
    let n = |a: usize, b: usize| js::number(&cs[a..b].iter().collect::<String>());
    Some((n(k, k + d1), n(j, j + d2), j + d2))
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum TempoPart {
    Num(f64),
    Text(String),
}

/// 去掉 `"…"`（`replace(/"[^"]*"/g, "")`），并收出各段引号里的文字
fn split_quotes(v: &str) -> (Vec<String>, String) {
    let mut texts = vec![];
    let mut bare = String::new();
    let mut rest = v;
    while let Some(a) = rest.find('"') {
        let after = &rest[a + 1..];
        match after.find('"') {
            Some(b) => {
                bare.push_str(&rest[..a]);
                texts.push(after[..b].to_string());
                rest = &after[b + 1..];
            }
            None => break,
        }
    }
    bare.push_str(rest);
    (texts, bare)
}

/// `(?:\d+\s*\/\s*\d+\s*=\s*)?` 从 `k` 起：回 (分子, 分母, `=` 后跳过空白的位置)
fn beat_prefix(cs: &[char], k: usize) -> Option<(f64, f64, usize)> {
    let (n, d, mut e) = frac_at(cs, k)?;
    while e < cs.len() && js::is_space(cs[e]) {
        e += 1;
    }
    if cs.get(e) != Some(&'=') {
        return None;
    }
    e += 1;
    while e < cs.len() && js::is_space(cs[e]) {
        e += 1;
    }
    Some((n, d, e))
}

/// `Q:1/4=76` / `Q:76` / `Q:"欢快地"` / `Q:1/4=76 "欢快地"`
pub fn parse_tempo(value: &str) -> Vec<TempoPart> {
    let v = js::trim(value);
    let (texts, bare) = split_quotes(v);
    let mut out: Vec<TempoPart> = texts.into_iter().map(TempoPart::Text).collect();
    let cs: Vec<char> = bare.chars().collect();
    let digs = |k: usize| cs[k..].iter().take_while(|c| c.is_ascii_digit()).count();
    for i in 0..cs.len() {
        let at = beat_prefix(&cs, i).map(|(_, _, e)| e).filter(|&e| digs(e) > 0).unwrap_or(i);
        let d = digs(at);
        if d > 0 {
            out.insert(0, TempoPart::Num(js::number(&cs[at..at + d].iter().collect::<String>())));
            break;
        }
    }
    out
}

/// `Q:3/8=60` 的拍单位；没写单位或就是 1/4 时 `None`
pub fn parse_tempo_beat(value: &str) -> Option<(f64, f64)> {
    let (_, bare) = split_quotes(value);
    let cs: Vec<char> = bare.chars().collect();
    for i in 0..cs.len() {
        if let Some((n, d, e)) = beat_prefix(&cs, i) {
            if cs.get(e).is_some_and(|c| c.is_ascii_digit()) {
                return (n > 0.0 && d > 0.0 && n * 4.0 != d).then_some((n, d));
            }
        }
    }
    None
}
