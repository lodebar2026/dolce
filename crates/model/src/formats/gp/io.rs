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
//! 别的按 Windows-1252。判据见 [`decode_text`]。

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
}
