/** 歌词文件字节 → 文本：带 BOM 的 UTF-16 / UTF-8，否则先按 UTF-8 严格解、解不了退 GBK（老 .txt / .lrc 多是 GBK；同 Rust `decode_lyrics_bytes`）。 */
export function decodeLyricsFile(b: Uint8Array): string {
  if (b[0] === 0xff && b[1] === 0xfe) return new TextDecoder("utf-16le").decode(b.subarray(2));
  if (b[0] === 0xfe && b[1] === 0xff) return new TextDecoder("utf-16be").decode(b.subarray(2));
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(b);
  } catch {
    return new TextDecoder("gbk").decode(b);
  }
}
