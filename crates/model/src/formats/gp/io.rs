//! Guitar Pro 二进制（GP3/4/5）的底层读取：小端整数与 GP 的三种长度前缀串。
//!
//! 文件只能从头顺序读（各段都变长、没有偏移表），所以读错一个字节后面全乱：读过头一律回 `Err`，
//! 由上层报「读不出」，不 panic。
//!
//! 串的三种写法：
//! - **字节长串**（`byte_size_string(n)`）：1 字节实际长度 + 固定 `n` 字节的区（不足补零，按实际长度截）；
//! - **整数长 + 字节长串**（`int_byte_size_string`）：4 字节「区长 + 1」+ 1 字节实际长度 + 区；
//! - **整数长串**（`int_size_string`）：4 字节长度 + 内容（歌词用）。
//!
//! 文字编码：文件里不记，Windows 版按系统代码页写。合法 UTF-8 照读；否则中文系统写的按 GBK，
//! 别的按 Windows-1252。判据见 [`decode_text`]；写出反过来，见 [`encode_text`]。
//!
//! [`Writer`] 是写出端（GP5）的对应物，三种串的写法与读法逐字节对称。

use encoding_rs::{GBK, WINDOWS_1252};

/// 读过头
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Eof;

pub type R<T> = Result<T, Eof>;

pub struct Reader<'a> {
    data: &'a [u8],
    pub pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Reader<'a> {
        Reader { data, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn bytes(&mut self, n: usize) -> R<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(Eof)?;
        let s = self.data.get(self.pos..end).ok_or(Eof)?;
        self.pos = end;
        Ok(s)
    }

    pub fn skip(&mut self, n: usize) -> R<()> {
        self.bytes(n).map(|_| ())
    }

    pub fn u8(&mut self) -> R<u8> {
        Ok(self.bytes(1)?[0])
    }

    pub fn i8(&mut self) -> R<i8> {
        Ok(self.u8()? as i8)
    }

    pub fn bool(&mut self) -> R<bool> {
        Ok(self.u8()? != 0)
    }

    pub fn i16(&mut self) -> R<i16> {
        let b = self.bytes(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    pub fn i32(&mut self) -> R<i32> {
        let b = self.bytes(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn f64(&mut self) -> R<f64> {
        let b = self.bytes(8)?;
        Ok(f64::from_le_bytes(b.try_into().expect("8 字节")))
    }

    /// 字节长串：1 字节实际长度 + 固定 `size` 字节的区
    pub fn byte_size_string(&mut self, size: usize) -> R<String> {
        let len = self.u8()? as usize;
        let area = self.bytes(size)?;
        Ok(decode_text(&area[..len.min(size)]))
    }

    /// 整数长 + 字节长串。区长记的是「区长 + 1」；记 0 的（个别写出端）按实际长度读
    pub fn int_byte_size_string(&mut self) -> R<String> {
        let d = self.i32()?;
        let len = self.u8()? as usize;
        let size = if d > 0 { d as usize - 1 } else { len };
        if size > self.remaining() {
            return Err(Eof);
        }
        let area = self.bytes(size)?;
        Ok(decode_text(&area[..len.min(size)]))
    }

    /// 整数长串
    pub fn int_size_string(&mut self) -> R<String> {
        let n = self.i32()?;
        if n < 0 || n as usize > self.remaining() {
            return Err(Eof);
        }
        Ok(decode_text(self.bytes(n as usize)?))
    }
}

/// 文件里的文字 → 字符串（去掉尾部的 NUL）。
///
/// 合法 UTF-8（含纯 ASCII）照读；否则试 GBK：解出来没有替换字符、而且有汉字的按 GBK
/// （中文 Windows 写的文件），不然按 Windows-1252（西文系统写的带重音字母的文件）。
pub fn decode_text(b: &[u8]) -> String {
    let b = match b.iter().position(|&c| c == 0) {
        Some(i) => &b[..i],
        None => b,
    };
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    let (gbk, _, bad) = GBK.decode(b);
    if !bad && gbk.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
        return gbk.into_owned();
    }
    WINDOWS_1252.decode(b).0.into_owned()
}

/// 字符串 → 文件里的字节。纯 ASCII 照写；Windows-1252 写得下的（西文带重音）按 1252，
/// 再不行的按 GBK（中文系统上的 Guitar Pro 按系统代码页读，写 UTF-8 中文在那边是乱码），GBK 也写不下的才写 UTF-8。
/// 读回时 [`decode_text`] 按同样的次序认得出来。
pub fn encode_text(s: &str) -> Vec<u8> {
    if s.is_ascii() {
        return s.as_bytes().to_vec();
    }
    for enc in [WINDOWS_1252, GBK] {
        let (b, _, bad) = enc.encode(s);
        if !bad && decode_text(&b) == s {
            return b.into_owned();
        }
    }
    s.as_bytes().to_vec()
}

/// 截到 `max` 字节以内，不切断多字节字（逐字编码累加）
fn encode_capped(s: &str, max: usize) -> Vec<u8> {
    let all = encode_text(s);
    if all.len() <= max {
        return all;
    }
    let mut out = String::new();
    for c in s.chars() {
        out.push(c);
        if encode_text(&out).len() > max {
            out.pop();
            break;
        }
    }
    encode_text(&out)
}

/// 小端写出
#[derive(Default)]
pub struct Writer {
    pub buf: Vec<u8>,
}

impl Writer {
    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn i8(&mut self, v: i8) {
        self.buf.push(v as u8);
    }

    pub fn bool(&mut self, v: bool) {
        self.buf.push(v as u8);
    }

    pub fn i16(&mut self, v: i16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn zeros(&mut self, n: usize) {
        self.buf.resize(self.buf.len() + n, 0);
    }

    pub fn bytes(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
    }

    /// 字节长串：1 字节实际长度 + 固定 `size` 字节的区（超长截断）
    pub fn byte_size_string(&mut self, s: &str, size: usize) {
        let b = encode_capped(s, size.min(255));
        self.u8(b.len() as u8);
        self.bytes(&b);
        self.zeros(size - b.len());
    }

    /// 整数长 + 字节长串（区长 = 实际长度，记「区长 + 1」）
    pub fn int_byte_size_string(&mut self, s: &str) {
        let b = encode_capped(s, 255);
        self.i32(b.len() as i32 + 1);
        self.u8(b.len() as u8);
        self.bytes(&b);
    }

    /// 整数长串
    pub fn int_size_string(&mut self, s: &str) {
        let b = encode_text(s);
        self.i32(b.len() as i32);
        self.bytes(&b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings() {
        // 整数长 + 字节长串：区长 + 1 = 4，实际 3
        let mut r = Reader::new(&[4, 0, 0, 0, 3, b'a', b'b', b'c', 9]);
        assert_eq!(r.int_byte_size_string().unwrap(), "abc");
        assert_eq!(r.u8().unwrap(), 9);
        // 字节长串：固定区 5，实际 2
        let mut r = Reader::new(&[2, b'h', b'i', 0, 0, 0, 7]);
        assert_eq!(r.byte_size_string(5).unwrap(), "hi");
        assert_eq!(r.u8().unwrap(), 7);
        let mut r = Reader::new(&[1, 0]);
        assert_eq!(r.i32(), Err(Eof));
    }

    #[test]
    fn decodes_gbk_and_latin() {
        assert_eq!(decode_text(&[0xc4, 0xe3, 0xba, 0xc3]), "你好");
        assert_eq!(decode_text(&[b'c', b'a', b'f', 0xe9]), "café");
        assert_eq!(decode_text("ok".as_bytes()), "ok");
    }

    #[test]
    fn writer_round_trips() {
        let mut w = Writer::default();
        w.int_byte_size_string("你好");
        w.byte_size_string("café", 5);
        w.int_size_string("歌词 la");
        w.byte_size_string("一二三", 5);
        let mut r = Reader::new(&w.buf);
        assert_eq!(r.int_byte_size_string().unwrap(), "你好");
        assert_eq!(r.byte_size_string(5).unwrap(), "café");
        assert_eq!(r.int_size_string().unwrap(), "歌词 la");
        // GBK 两字节一字，5 字节只放得下两个字
        assert_eq!(r.byte_size_string(5).unwrap(), "一二");
        assert_eq!(r.remaining(), 0);
    }
}
