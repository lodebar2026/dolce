# 源格式：Guitar Pro

格式结构与映射口径见 [格式/gp](../格式/gp.md)。这一页讲代码怎么分工。

## 职责

只读：GP3 / GP4 / GP5 / GPX（GP6）/ .gp（GP7/8）读成 **MusicXML 形状**的 `ScoreDoc`（绝对音高、每小节 divisions、吉他声部带 `Part.strings` 与逐音弦品），
再经唯一写出端 `toxml` 写成 MusicXML、按打开 MusicXML 的流程落地。与 MIDI 导入同一条路，不另写 MusicXML。
原文件不动、不记路径，保存走另存为。

## 文件

| 文件 | 职责 |
|---|---|
| `crates/model/src/formats/gp/mod.rs` | 入口 `gp_to_score_doc(bytes, title)`：按文件头认种类（二进制 / `BCFZ`·`BCFS` / zip），分给下面几个读入器，再交 `import`；报错只给 `Msg` 键 |
| `gp/io.rs` | 小端读取、GP 的三种长度前缀串、文字解码（UTF-8 → GBK → Windows-1252） |
| `gp/gp345.rs` | 二进制 GP3/4/5 → 中间结构；版本差异都在这里按版本号分支 |
| `gp/bcfz.rs` | GPX：`BCFZ` 位流解压、`BCFS` 扇区文件系统，取出 `score.gpif` |
| `gp/zip.rs` | zip 读取（存储 / deflate，`miniz_oxide`）；命令行读 `.mxl` 也用这一份 |
| `gp/gpif.rs` | `score.gpif`（GP6/7/8 共用）→ 中间结构，用自有 XML 树 `crates/model/src/xml` |
| `gp/song.rs` | 中间结构 `GpScore`：三种来源读到这里口径一致（弦号从高音弦 1 起、调弦从高音弦排、推弦以半音计） |
| `gp/import.rs` | `GpScore` → `ScoreDoc`：声部、谱号、移调、小节头、拍与音、技巧、和弦图、歌词、力度与速度；简谱度数与音名拼写复用 MIDI 导入那几样 |
| `crates/wasm/src/textformats.rs` | wasm `gpImport`（dolce-wasm 的 `gp` 特性，缺省开；为什么不单出一份 wasm 见 `scripts/build-wasm.mjs` 注释） |
| `src/editor/gp-import.ts` | 编辑器门面与打开流程 `openGp`：`gpImport` → `toxml` → `importBytes` |
| `src/common/filetypes.ts` | `GP_EXT`，与 MIDI 一起归 `isConvertedFile`；打开对话框、拖入走 `App.openConverted` |
| `crates/cli/src/convert.rs` | 命令行 `InFormat::Gp`（`.gp` `.gpx` `.gp5` `.gp4` `.gp3`，`--from=gp`） |

依赖：`dolce-model` 的 `gp` 特性（带上 `miniz_oxide`），命令行与 dolce-wasm 都开。

## 跨文件约定

- 中间结构是唯一的汇合点：二进制版与 GPIF 的口径差（弦号方向、幅度单位、速度挂在哪）都在各自读入器里翻成 `song.rs` 的口径，`import.rs` 不看来源。
- 速度：二进制版挂在拍的混音表上（`GpBeat.tempo`），GPIF 挂在小节头上（`GpMasterBar.tempo`）；导入只在数值变了时记速度记号。
- 击弦 / 滑音的「到哪个音」在 GP 里只记在起点，导入后按同声部同弦的下一个音配对，配不上的去掉。

## 回归

单测在各文件的 `#[cfg(test)]`（`cd crates && cargo test -p dolce-model --features gp gp::`）：二进制读取的串与编码、BCFZ 回引、合成的 GPX 与 .gp 整条转成模型。
