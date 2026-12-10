# 源格式：Guitar Pro

格式结构与映射口径见 [格式/gp](../格式/gp.md)。这一页讲代码怎么分工。

## 职责

读：GP3 / GP4 / GP5 / GPX（GP6）/ .gp（GP7/8）读成 **MusicXML 形状**的 `ScoreDoc`（绝对音高、每小节 divisions、吉他声部带 `Part.strings` 与逐音弦品），
再经唯一写出端 `toxml` 写成 MusicXML、按打开 MusicXML 的流程落地。与 MIDI 导入同一条路，不另写 MusicXML。
原文件不动、不记路径，保存走另存为。

写：`ScoreDoc` → 中间结构 → `.gp5`（GP5 二进制）或 `.gp`（GPIF + zip），编辑器「另存为」与命令行 `-f gp5|gp` 两处出口。

## 文件

| 文件 | 职责 |
|---|---|
| `crates/model/src/formats/gp/mod.rs` | 入口 `gp_to_score_doc(bytes, title)`：按文件头认种类（二进制 / `BCFZ`·`BCFS` / zip），分给下面几个读入器，再交 `import`；写出入口 `score_doc_to_gp(doc, GpOut)`；报错、提示只给 `Msg` 键 |
| `gp/io.rs` | 小端读写、GP 的三种长度前缀串、文字解码（UTF-8 → GBK → Windows-1252）与编码（反方向，取能原样读回的第一种） |
| `gp/gp345.rs` | 二进制 GP3/4/5 → 中间结构；版本差异都在这里按版本号分支 |
| `gp/bcfz.rs` | GPX：`BCFZ` 位流解压、`BCFS` 扇区文件系统，取出 `score.gpif` |
| `gp/zip.rs` | zip 读写（存储 / deflate，`miniz_oxide`，校验和 `crc32fast`）；命令行读 `.mxl`、PPTX 导出打包也用这一份 |
| `gp/gpif.rs` | `score.gpif`（GP6/7/8 共用）→ 中间结构，用自有 XML 树 `crates/model/src/xml` |
| `gp/song.rs` | 中间结构 `GpScore`：三种来源读到这里口径一致（弦号从高音弦 1 起、调弦从高音弦排、推弦以半音计） |
| `gp/import.rs` | `GpScore` → `ScoreDoc`：声部、谱号、移调、小节头、拍与音、技巧、和弦图、歌词、力度与速度；简谱度数与音名拼写复用 MIDI 导入那几样 |
| `gp/export.rs` | `ScoreDoc` → `GpScore`（`import` 的反方向）：投成 MusicXML 形状、每条谱表一条音轨、时值与连音、弦品（自动指法补）、小节头、技巧、和弦图、力度、速度、歌词 |
| `gp/gp5write.rs` | `GpScore` → GP5 二进制，与 `gp345` 的读法逐字段对称 |
| `gp/gpifwrite.rs` | `GpScore` → `score.gpif` → `.gp`，与 `gpif` 的读法对称 |
| `crates/model/src/formats/targets.rs`、`capability.rs` | 输出格式表里的 `gp5` / `gp`（二进制，`write` 出字节）；能力表 `GP_GONE` 列 GP 装不下的特性 |
| `crates/wasm/src/textformats.rs` | wasm `gpImport` / `gpExport`（dolce-wasm 的 `gp` 特性，缺省开；为什么不单出一份 wasm 见 `scripts/build-wasm.mjs` 注释） |
| `src/editor/gp-import.ts` | 编辑器门面与打开流程 `openGp`：`gpImport` → `toxml` → `importBytes`；写出门面 `scoreDocToGp` |
| `src/editor/filesession.ts` | `saveAsGp`：列丢失清单、确认、写文件，写时略去的报在状态栏；另存为对话框里的两项在 `export.ts::saveAsItems` |
| `src/common/filetypes.ts` | `GP_EXT`，与 MIDI 一起归 `isConvertedFile`；打开对话框、拖入走 `App.openConverted` |
| `crates/cli/src/convert.rs` | 命令行 `InFormat::Gp`（`.gp` `.gpx` `.gp5` `.gp4` `.gp3`，`--from=gp`）；输出 `-f gp5|gp` 或按 `-o` 扩展名，必须落盘 |

依赖：`dolce-model` 的 `gp` 特性（带上 `miniz_oxide`、`crc32fast`），命令行、dolce-wasm 与 `dolce-layout` 的 `export` 特性都开。

## 跨文件约定

- 中间结构是唯一的汇合点：二进制版与 GPIF 的口径差（弦号方向、幅度单位、速度挂在哪）都在各自读入器里翻成 `song.rs` 的口径，`import.rs` 不看来源。
- 速度：二进制版挂在拍的混音表上（`GpBeat.tempo`），GPIF 挂在小节头上（`GpMasterBar.tempo`）；导入只在数值变了时记速度记号。
- 击弦 / 滑音的「到哪个音」在 GP 里只记在起点，导入后按同声部同弦的下一个音配对，配不上的去掉。
  所以自动指法让连奏的下一个单音留在起音那根弦上（`fingering.rs` 模块头），写出后读回才配得上。
- 写出与读入互为反方向，往返测试以中间结构为界：读 → 写 → 读两边的 `GpScore` 逐项相等，模型按 123 写出比。

## 回归

单测在各文件的 `#[cfg(test)]`（`cd crates && cargo test -p dolce-model --features gp gp::`）：二进制读写的串与编码、BCFZ 回引、zip 读写、合成的 GPX 与 .gp 整条转成模型、
从 123 出发经 `.gp5` / `.gp` 各往返两轮（模型与中间结构都不变）。
