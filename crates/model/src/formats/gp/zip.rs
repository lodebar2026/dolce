//! 轻量 zip 读写：读 .gp（GP7/8）与 .mxl（压缩 MusicXML）；写 .gp 与 PPTX（`dolce-layout` 的导出）。
//!
//! 读：只认「不压缩」（0）与 deflate（8）两种方式，按文件尾的中央目录找各条目（本地头里的长度可能是 0，不可信）。
//! 解 deflate 用纯 Rust 的 `miniz_oxide`（能编 wasm），每条解开后限 [`MAX_ENTRY`] 字节，防压缩炸弹。
//!
//! 写：见 [`write_zip`]。

/// 单个条目解开后的上限
pub const MAX_ENTRY: usize = 64 * 1024 * 1024;

fn u16le(data: &[u8], off: usize) -> Result<u16, String> {
    let b = data.get(off..off + 2).ok_or("ZIP 文件截断")?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

fn u32le(data: &[u8], off: usize) -> Result<u32, String> {
    let b = data.get(off..off + 4).ok_or("ZIP 文件截断")?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// 是不是 zip（看本地文件头签名）
pub fn is_zip(data: &[u8]) -> bool {
    data.starts_with(&[0x50, 0x4b, 0x03, 0x04])
}

/// 读出全部条目（名字、内容），目录条目跳过。报错是给人看的中文
pub fn read_zip_entries(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if data.len() < 22 {
        return Err("ZIP 文件过短".into());
    }
    let min_eocd = data.len().saturating_sub(22 + 65535);
    let eocd = (min_eocd..=data.len() - 22)
        .rev()
        .find(|&i| data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or("找不到 ZIP 目录尾")?;
    let total = u16le(data, eocd + 10)? as usize;
    let cd_off = u32le(data, eocd + 16)? as usize;

    let mut pos = cd_off;
    let mut out = Vec::with_capacity(total);
    for _ in 0..total {
        if data.get(pos..pos + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err("ZIP 中央目录损坏".into());
        }
        let method = u16le(data, pos + 10)?;
        let comp_size = u32le(data, pos + 20)? as usize;
        let name_len = u16le(data, pos + 28)? as usize;
        let extra_len = u16le(data, pos + 30)? as usize;
        let comment_len = u16le(data, pos + 32)? as usize;
        let local_off = u32le(data, pos + 42)? as usize;
        let name_bytes = data.get(pos + 46..pos + 46 + name_len).ok_or("ZIP 文件名越界")?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        pos += 46 + name_len + extra_len + comment_len;

        if name.ends_with('/') {
            continue;
        }
        if data.get(local_off..local_off + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
            return Err(format!("ZIP 本地文件头损坏（{name}）"));
        }
        let l_name_len = u16le(data, local_off + 26)? as usize;
        let l_extra_len = u16le(data, local_off + 28)? as usize;
        let start = local_off + 30 + l_name_len + l_extra_len;
        let comp = data.get(start..start + comp_size).ok_or("ZIP 数据段越界")?;
        let raw = match method {
            0 => comp.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(comp, MAX_ENTRY).map_err(|e| format!("解压 {name} 失败：{e:?}"))?,
            m => return Err(format!("{name} 使用了不支持的压缩方式 {m}")),
        };
        out.push((name, raw));
    }
    Ok(out)
}

/// 最简 zip：每项 deflate（压缩级别 6）、无 zip64（几份乐谱、一份片子远不到 4 GB）；
/// 时间戳固定 1980-01-01，同样的料出同样的字节
pub fn write_zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let comp = miniz_oxide::deflate::compress_to_vec(data, 6);
        let crc = crc32fast::hash(data);
        let off = out.len() as u32;
        let head = |sig: u32, central: bool| {
            let mut h = Vec::new();
            h.extend_from_slice(&sig.to_le_bytes());
            if central {
                h.extend_from_slice(&20u16.to_le_bytes()); // 写出版本
            }
            h.extend_from_slice(&20u16.to_le_bytes()); // 需要版本
            h.extend_from_slice(&0x0800u16.to_le_bytes()); // 名字是 UTF-8
            h.extend_from_slice(&8u16.to_le_bytes()); // deflate
            h.extend_from_slice(&0u16.to_le_bytes()); // 时间
            h.extend_from_slice(&0x21u16.to_le_bytes()); // 日期 1980-01-01
            h.extend_from_slice(&crc.to_le_bytes());
            h.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes()); // 扩展长
            if central {
                h.extend_from_slice(&[0; 6]); // 注释长、盘号、内部属性
                h.extend_from_slice(&0u32.to_le_bytes()); // 外部属性
                h.extend_from_slice(&off.to_le_bytes());
            }
            h.extend_from_slice(name.as_bytes());
            h
        };
        out.extend(head(0x04034b50, false));
        out.extend_from_slice(&comp);
        central.extend(head(0x02014b50, true));
    }
    let cd_off = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x06054b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]); // 盘号
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 手搭一个只含一个不压缩条目的 zip
    pub fn stored_zip(name: &str, body: &[u8]) -> Vec<u8> {
        let mut z = vec![];
        let n = name.len() as u16;
        z.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&(body.len() as u32).to_le_bytes());
        z.extend_from_slice(&(body.len() as u32).to_le_bytes());
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&[0, 0]);
        z.extend_from_slice(name.as_bytes());
        z.extend_from_slice(body);
        let cd = z.len() as u32;
        z.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&(body.len() as u32).to_le_bytes());
        z.extend_from_slice(&(body.len() as u32).to_le_bytes());
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&[0; 12]);
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(name.as_bytes());
        let cd_len = z.len() as u32 - cd;
        z.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 1, 0, 1, 0]);
        z.extend_from_slice(&cd_len.to_le_bytes());
        z.extend_from_slice(&cd.to_le_bytes());
        z.extend_from_slice(&[0, 0]);
        z
    }

    #[test]
    fn reads_stored_entry() {
        let z = stored_zip("Content/score.gpif", b"<GPIF/>");
        assert!(is_zip(&z));
        let e = read_zip_entries(&z).unwrap();
        assert_eq!(e, vec![("Content/score.gpif".to_string(), b"<GPIF/>".to_vec())]);
    }

    #[test]
    fn write_then_read() {
        let files = vec![("VERSION".to_string(), b"7.0".to_vec()), ("Content/score.gpif".to_string(), "<GPIF>谱</GPIF>".repeat(50).into_bytes())];
        assert_eq!(read_zip_entries(&write_zip(&files)).unwrap(), files);
    }
}
