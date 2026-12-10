//! GPX（Guitar Pro 6）的容器：`BCFZ` 压缩流解开后是 `BCFS` 扇区文件系统，里面的 `score.gpif` 才是乐谱。
//!
//! **BCFZ**：魔数后 4 字节小端「解开后的长度」，接着是一条按位读的流（每字节高位先读）。反复：
//! - 读 1 位标志。为 1 是**回指**：再读 4 位定字宽 `w`，然后按**低位先**各读 `w` 位得「往回多远」与「拷几字节」，
//!   从已解出的末尾往回那么远处逐字节拷（拷的长度不超过往回的距离）；
//! - 为 0 是**直接字节**：按低位先读 2 位得个数，再按高位先逐个读 8 位字节。
//!
//! 解出的内容以 `BCFS` 开头。
//!
//! **BCFS**：去掉魔数后按 0x1000 字节分扇区，第 0 扇区不用。扇区开头 4 字节为 2 的是**文件条目**：
//! 0x04 起 127 字节文件名（NUL 结尾），0x8C 处文件长度，0x94 起是数据扇区号表（每项 4 字节，0 结尾），
//! 按表把各扇区接起来、截到文件长度。扫描从文件条目的最后一个数据扇区之后接着往下。

use std::collections::HashMap;

const SECTOR: usize = 0x1000;
/// 解开后的上限（GPX 里除了乐谱还有音色等，乐谱本身很少过几 MB）
const MAX_OUT: usize = 64 * 1024 * 1024;

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let byte = *self.data.get(self.pos)?;
        let v = (byte >> (7 - self.bit)) & 1;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.pos += 1;
        }
        Some(v as u32)
    }

    /// 高位先
    fn bits(&mut self, n: u32) -> Option<u32> {
        let mut v = 0;
        for i in (0..n).rev() {
            v |= self.bit()? << i;
        }
        Some(v)
    }

    /// 低位先
    fn bits_rev(&mut self, n: u32) -> Option<u32> {
        let mut v = 0;
        for i in 0..n {
            v |= self.bit()? << i;
        }
        Some(v)
    }
}

/// 解 `BCFZ`（`data` 含魔数）。回解出的全部字节（含 `BCFS` 魔数）
pub fn decompress(data: &[u8]) -> Option<Vec<u8>> {
    if !data.starts_with(b"BCFZ") || data.len() < 8 {
        return None;
    }
    let expected = u32::from_le_bytes(data[4..8].try_into().ok()?) as usize;
    if expected > MAX_OUT {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(expected);
    let mut r = Bits { data: &data[8..], pos: 0, bit: 0 };
    while out.len() < expected {
        let Some(flag) = r.bit() else { break };
        if flag == 1 {
            let w = r.bits(4)?;
            let offset = r.bits_rev(w)? as usize;
            let size = r.bits_rev(w)? as usize;
            if offset == 0 || offset > out.len() {
                return None;
            }
            let from = out.len() - offset;
            for i in 0..size.min(offset) {
                out.push(out[from + i]);
            }
        } else {
            let n = r.bits_rev(2)?;
            for _ in 0..n {
                out.push(r.bits(8)? as u8);
            }
        }
    }
    out.truncate(expected);
    Some(out)
}

fn int_at(d: &[u8], off: usize) -> Option<usize> {
    d.get(off..off + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// 拆 `BCFS`（`data` 含魔数）→ 文件名 → 内容
pub fn read_bcfs(data: &[u8]) -> Option<HashMap<String, Vec<u8>>> {
    let d = data.strip_prefix(b"BCFS")?;
    let mut files = HashMap::new();
    let mut offset = SECTOR;
    while offset + 3 < d.len() {
        if int_at(d, offset) == Some(2) {
            let name_area = d.get(offset + 4..offset + 4 + 127)?;
            let end = name_area.iter().position(|&c| c == 0).unwrap_or(name_area.len());
            let name = String::from_utf8_lossy(&name_area[..end]).into_owned();
            let size = int_at(d, offset + 0x8c)?;
            let ptrs = offset + 0x94;
            let mut body: Vec<u8> = vec![];
            let mut k = 0;
            while let Some(sector) = int_at(d, ptrs + 4 * k).filter(|&s| s != 0) {
                k += 1;
                offset = sector * SECTOR;
                let chunk = d.get(offset..(offset + SECTOR).min(d.len()))?;
                body.extend_from_slice(chunk);
                if body.len() >= size || body.len() > MAX_OUT {
                    break;
                }
            }
            body.truncate(size);
            files.insert(name, body);
        }
        offset += SECTOR;
    }
    Some(files)
}

/// GPX 文件（`BCFZ` 或未压缩的 `BCFS`）→ 里面的 `score.gpif` 文本
pub fn gpx_score(data: &[u8]) -> Option<Vec<u8>> {
    let fs = if data.starts_with(b"BCFZ") {
        read_bcfs(&decompress(data)?)?
    } else {
        read_bcfs(data)?
    };
    fs.into_iter().find(|(n, _)| n == "score.gpif").map(|(_, b)| b)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 按位写（高位先），测试里搭压缩流用
    struct W {
        out: Vec<u8>,
        n: u32,
    }
    impl W {
        fn bit(&mut self, b: u32) {
            if self.n.is_multiple_of(8) {
                self.out.push(0);
            }
            if b != 0 {
                *self.out.last_mut().unwrap() |= 1 << (7 - self.n % 8);
            }
            self.n += 1;
        }
        fn bits(&mut self, v: u32, n: u32) {
            for i in (0..n).rev() {
                self.bit((v >> i) & 1);
            }
        }
        fn bits_rev(&mut self, v: u32, n: u32) {
            for i in 0..n {
                self.bit((v >> i) & 1);
            }
        }
    }

    /// 只用直接字节把 `raw` 编成 BCFZ
    pub fn literal_bcfz(raw: &[u8]) -> Vec<u8> {
        let mut w = W { out: vec![], n: 0 };
        for chunk in raw.chunks(3) {
            w.bit(0);
            w.bits_rev(chunk.len() as u32, 2);
            for &b in chunk {
                w.bits(b as u32, 8);
            }
        }
        let mut z = b"BCFZ".to_vec();
        z.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        z.extend_from_slice(&w.out);
        z
    }

    /// 一个文件的 BCFS
    pub fn bcfs_with(name: &str, body: &[u8]) -> Vec<u8> {
        let mut d = vec![0u8; SECTOR * 3];
        let e = SECTOR;
        d[e..e + 4].copy_from_slice(&2u32.to_le_bytes());
        d[e + 4..e + 4 + name.len()].copy_from_slice(name.as_bytes());
        d[e + 0x8c..e + 0x90].copy_from_slice(&(body.len() as u32).to_le_bytes());
        d[e + 0x94..e + 0x98].copy_from_slice(&2u32.to_le_bytes());
        d[2 * SECTOR..2 * SECTOR + body.len()].copy_from_slice(body);
        let mut out = b"BCFS".to_vec();
        out.extend(d);
        out
    }

    #[test]
    fn back_reference() {
        // "ab" 直接写，再回指 2、拷 2 → "abab"
        let mut w = W { out: vec![], n: 0 };
        w.bit(0);
        w.bits_rev(2, 2);
        w.bits(b'a' as u32, 8);
        w.bits(b'b' as u32, 8);
        w.bit(1);
        w.bits(2, 4);
        w.bits_rev(2, 2);
        w.bits_rev(2, 2);
        let mut z = b"BCFZ".to_vec();
        z.extend_from_slice(&4u32.to_le_bytes());
        z.extend(w.out);
        assert_eq!(decompress(&z).unwrap(), b"abab");
    }

    #[test]
    fn gpx_roundtrip() {
        let fs = bcfs_with("score.gpif", b"<GPIF></GPIF>");
        assert_eq!(gpx_score(&fs).unwrap(), b"<GPIF></GPIF>");
        assert_eq!(gpx_score(&literal_bcfz(&fs)).unwrap(), b"<GPIF></GPIF>");
    }
}
