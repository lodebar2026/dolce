# 源格式：`.jpwabc`

**格式规范与语料实证** → [../格式/jpwabc.md](../格式/jpwabc.md)（段结构、字段、音乐体、`.Repeat`、11 项不支持）

## 职责

JP-Word `.jpwabc` 的分段、词法语法解析，`.jpwabc` → `ScoreDoc`（直出，带源偏移），`ScoreDoc` → `.jpwabc`。谱面和其他格式一样经排版行视图 `view::slots::doc_view` 进简谱引擎。

## 入口

| 函数 | 文件 | 作用 |
|---|---|---|
| `JpwFile.fromString(s)` | 门面 `src/jpword/jpwfile.ts` → `crates/model/src/formats/jpw/file.rs` | 文本 → 分段（失败返回 null）；编辑器按节取行（`.Layout` 断行描述、`.Voice` 挪 `$`、`.Words` 重算锚点） |
| `lexVoice(text)` | 门面 `src/jpword/lex.ts` → `jpw/lex.rs` | `.Voice` 正文 → token 序列（含空白/注释，带偏移与行列）；`.Voice` 节去掉空白/注释、落单 `[` `]` 判解析失败（`parse_voice_text`） |
| `jpwToScoreDoc(f)` | 门面 `src/model/fromjpw.ts` → `jpw/read.rs` | `JpwFile` → `ScoreDoc`（音符/小节线带 `SourceSpan`）。谱面、试听、转 123/ABC、导出、能力表、双向定位索引都走它 |
| `jianpuInputOfJpw(doc)` | `src/jianpu/jianpuinput.ts` | `ScoreDoc` → 简谱输入模型（按原文小节），只剩无头校验在用 |
| `emitJpwabc(doc)` | 门面 `src/convert/jpwabc.ts` → `jpw/input.rs::emit_jpwabc` → `jpw/write.rs` | `ScoreDoc` → `.jpwabc` 文本（只写第一声部）。写出端 `write_jpwabc` 只经输入形状（`JpwScoreIn`）读谱，形状由 `jpw/input.rs` 按 MusicXML / 简谱两种形状拼 |
| `TokenData` | `src/jpword/tokens.ts` | 整份文件的行级分词，**仅供语法高亮**（`.Voice` 段复用 `lexVoice`） |

`.Voice` 正文只是一串平铺的 token（音符、小节线、换行、字符串、拍号、前奏括号），没有嵌套结构，
所以只有词法、没有语法树；音符内部的拆解在 `jpw/read.rs::read_note` 按 token 文本再做。词法规则见
[../格式/jpwabc.md](../格式/jpwabc.md)「4. 音乐体」的词法表。

读写判据全在 Rust（`crates/model/src/formats/jpw/`），经 dolce-wasm（`crates/wasm/src/textformats.rs`）同步调；TS 只留门面与高亮分词。

## 吃什么吐什么

```mermaid
flowchart TB
  t[".jpwabc 文本（UTF-16LE+BOM 或 UTF-8）"] --> f["JpwFile<br/>Title / Voice / Words / Repeat / Layout 各段"]
  f --> tok[".Voice token 序列（jpw/lex.rs）"]
  tok --> doc["ScoreDoc（jpw/read.rs：先切源文小节、歌词按它落点，再落成模型小节）"]
  doc --> jp["view::slots::doc_view → 简谱引擎（简谱 / 投影）"]
  doc --> pl["view::playsong::play_source_of → 试听 / MIDI"]
  doc --> out["写出：123 / ABC / MusicXML / .jpwabc"]
```

## 判据

读入判据（曲首 `|:`、`|:|` 不数进歌词落点、`W2@m,n` 锚点口径、小节中间的 `$`、往返用的三种 token、推一房二房、演唱顺序、调号拼写）写在 `jpw/read.rs` 文件头；
写出见 `jpw/write.rs`；按乐句重排**只挪 `.Voice` 里的 `$`**（`jpw/relayout.rs`，门面 `jianpu/docrelayout.ts::relayoutJpwabcText`）。
`)` 二义、无点「1」的绝对音高、`[|]` 必须照写，这几条规则与反例见 [规范](../格式/jpwabc.md) §4。

## 已知限制

- 表达力边界见 [规范](../格式/jpwabc.md) §9；`{C:…}` 读入时剥掉、`::`/`:|:` 读成左右都反复的线（§8，夹具 `jpw-fixture-check.mjs`）
- 写出端不写房号（`.jpwabc` 没有写法；读回时按上面的判据重推，推不出的房号丢失）
- 不读 `SubTitle` 与文字型 `Expression`（「热烈欢快地」），多于音符数的歌词音节截掉：这些不进模型，谱面不画、简繁转换也不转
- **没有段落词**（Chorus / 副歌…，规范 §9）：别的格式转成 `.jpwabc` 时段落标记丢掉，读进来的 `ScoreDoc` 也没有
  `sectionMarkOf` 可读。于是按乐句重排不按段落分段、投影档不按标记在副歌前换页，只剩「这一小节起只剩一行词」
  那条多段歌词判据——单段词的曲子认不出副歌。
  见 [乐句排版](../实现/乐句排版.md)「段落分段」

## 词法器

`jpw/lex.rs` 复刻原 JP-Word 的词法定义：在当前位置把每条规则都试一遍，**取最长匹配，等长时按规则先后**。几处要靠这条规矩才切得对：
单独的 `(` 是前奏开始，`(1` 是带弧起的音符；`[|]` 是小节线，`[135]` 起头的是和弦音符，`|[1.` 是带房号的小节线；`3/4` 是拍号而不是音符 `3`。
哪条规则都认不出的字符跳过 1 个，静默丢弃。

`jpw/file.rs`、`jpw/read.rs`（读源文那一步）由原 Kotlin/JVM 桌面版（不在本仓库）近乎逐行翻译而来。
