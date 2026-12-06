# 源格式：jianpu-ly（`.jly`）

上游语法见 [格式/jianpu-ly](../格式/jianpu-ly.md)（判据、词法表、三个坑）。这一页讲**代码怎么分工**、模型怎么对。

## 文件与职责

| 文件 | 职责 |
|---|---|
| `crates/model/src/formats/jly/fromjly.rs`（门面 `src/jly/fromjly.ts`） | **读入**：`scan_word` / `scan_music_line` / `is_jly_music_line`（词法）、`syllables_of`（歌词音节，含占位与连写）、`parse_jly`（装配成 `ScoreDoc`）、`rewrap_jly_text`（曲行重断）；损失清单只出 `Msg` 键，门面按界面语言出字 |
| `crates/model/src/formats/jly/emit.rs`（门面 `src/jly/tojly.ts`） | **写出**：`plan_jly`（歌词位置 + 圆滑线分组）、`ornaments_before` / `ornaments_after` / `chord_body` / `sustain_of`、`lyric_lines`、`emit_jly_of_score`、`emit_jly(doc)`；装不下的提示以 `%` 注释写进文本、另回 `warnings` |
| `crates/model/src/formats/jly/input.rs` | 写出端吃的**简谱输入模型** `JScore`：`jly_input_of_doc`（简谱形状走投影档小节、`.jpwabc` 按原文小节） |
| `crates/model/src/formats/jly/chords.rs`（门面 `src/jly/jlychords.ts`，只给写出端与可视化编辑要的三样） | **和弦符号**两个方向的转换：LilyPond 和弦语法 ↔ 谱上印的文字（`c2.:m7/bes` ↔ `Cm7/Bb`），以及整音符分数 ↔ LilyPond 时值串 |
| `src/editor/visual/dialects/jly.ts` | **可视化编辑方言**（`DIALECT_JLY`）：顺序无关的 `scan`、规范 `printNote`、`deco`/`annotationText`/`dynamicText`、`tuplet`、`slurNesting`、`lineBreak`；`chordEdit` —— 和弦在 `chords=` 行上，按**时间线**改那一行（点一个音算出它落在第几拍，插进去，并把相邻格的时值切成两段） |
| `src/editor/formats.ts` | 适配器 `JLY`：`defaultExt ".jly"`、`caps`、`toScoreDoc → parseJly`、`reloadSpec`（读不出音符就拦、先报诊断）、`relayoutText → rewrapJlyText`、`editDialect` |
| `src/common/filetypes.ts` | `.jly` 进 `DOC_EXT` 白名单（`JLY_EXT`、`isJlyFile`） |
| `src/editor/app.ts` | `_reloadScoreDoc`（解析 → 排版 → 报诊断，各格式共用）、`_importBytes` 的 `.jly` 分支 |
| `src/editor/formatswitch.ts` | `OriginFormat` 里加 `"jly"`、`originName` 取中文名 |
| `src/model/doc.ts` | `ScoreDoc.sourceFormat` 允许 `"jly"` |

## 模型映射

| jianpu-ly | `ScoreDoc` |
|---|---|
| `1`–`7` + `'` `,` + `#` `b` `n` | `Note.degree = { number, octaveShift, accidental }` |
| 时值字母 / 反斜杠 / 附点 | `Chord.duration = { divisions, dots }`（`SIMPLE_DIVISIONS = 48` = 四分），减时线条数 = `Chord.beams` |
| `-` | 加到 `duration` 上，并按条数挂 `Chord.sustains` |
| `0` | `Chord.rest` |
| `\|` | `Measure.barlines`（小节里已有音 = `right` 收尾线；行首 = `left` 左线） |
| `~` | `Note.tie = { start, stop }`（前一个音 `start`、这个音 `stop`），并在 `Song.marks` 记一条 `tied`（简谱引擎、123 写出端都按 marks 画弧、写弧，只记 `Note.tie` 会丢） |
| `( … )` / `\( … \)` | `Song.marks` 里的 `slur`（起点按判据 3 定；两种都画弧，只有 `(` 吞音节）；配不上对的报 loss |
| `n[ … ]` | `Chord.duration.timeMod = { actual: n, normal }` |
| `L:` / `H:` | `Chord.lyrics = [{ number, text, syllabic? }]`；`""` 与 `_`/`\skip` 是**空位**（不产生 `Lyric`）；`一_三` 合成一个字 "一三" |
| `\mf`（力度） | `Chord.notations.articulations` 里的一项 —— 与 123 的 `!mf!` **同一个落点** |
| `^"文字"` | `Chord.sectionWord` —— 与 123 的 `"^渐慢"` 同一个落点 |
| `\fermata` | `Chord.notations.fermata` |
| `Fine` `DC` `DS` `Segno` `ToCoda` | `Barline.ornaments` 上的短名（`fine`/`dc`/`ds`/`hs`/`ty`）—— 与 123 的 `!fine!` 同一个落点 |
| `R4{ … }` | 小节反复：读进来按 `\repeat percent N` 的语义**展开成 N 遍真实小节**（歌词一起复制、副本换新 id）；写出一律按真实小节写 |
| `R*8` | 读：展开成 8 个整小节休止（模型里没有「N 小节休止」字段，但小节数是真实的）；写：一律写成 N 个休止小节 |
| `R{ … } A{ … }` | 反复开始/收尾 → `Barline.repeat`（`forward`/`backward`）、第二房 → `Barline.ending`（`numbers: [2]`，与 123 的 `|2 … :|` 同一个落点） |
| `\break` / `\pageBreak` | 换行/换页 → 小节末的记在**下一小节**的 `Measure.print`（`newSystem`/`newPage`）、小节中间的记在前一个和弦的 `lineBreakAfter`（与 123 的 `$`/`%%newpage` 同一套口径） |
| `\bar ".|:"` / `\bar ":|."` | `Barline.repeat`（`forward`/`backward`）+ 小节线样式（123 的 `\|:` `:\|` 同落点） |
| `chords=c2. g:7 c` | `Chord.harmony`（`{ root, kind: "", text }`）—— 与 123 的 `"Am7"` 同一个落点；读的时候 token 的**时值**是一条时间线，落到"起点 ≤ 该时刻"的最后一个音上 |
| 页头 / `1=X` / `4/4` / `4=85` | `Song.work` / `Song.key` / `Song.time` / `Song.tempos` |
| `NextScore` / `NextPart` | 新的 `Song` / 新的 `Part` |

反向（写出）由 `jly/input.rs::jly_input_of_doc` 投影出简谱输入模型（`JScore`），和 `.jpwabc` 写出端同一套口径：**写出端不直接读 `ScoreDoc`，只看投影出的输入**。

## 判据

歌词位置、缺格占位、两种圆滑线、拉丁音节加引号、小节线必须进模型这几条，都是拿真工具（真 `jianpu-ly` + 真 LilyPond）跑出来、再从产出的 SVG 坐标读回来定的，
写在 `jly/emit.rs` 与 `jly/fromjly.rs` 的文件头，改之前先读，不要凭直觉改。

## 已知缺口

- 词法**认得出但不当记号读**的写法见格式页「本版不收」；写不出的（和弦符号、多声部、
  多乐章、拉丁连字符）以 `%` 注释写进导出文件。
- 跳转裸词按**小节线**收（`Barline.ornaments`），写在小节中间的裸词位置会挪到小节线。
- `\pageBreak` 能读进模型、导到 123 是 `%%newpage`，但**读进来再导出到 `.jly` 时会降级成 `\break`**（123 的 `%%newpage` 导出是 `\pageBreak`，写出端 `jly/emit.rs` 认 `Break { new_page }`）：读入那条路记下的分页没被简谱输入模型（`jly/input.rs`）认成换页，根因未查。
- 可视化编辑方言没给 `measure`：谱面上不能插删小节（和弦名能改，见 `chordEdit`）。
- 「按乐句重排」用的是**出厂值**（每 4 小节一行），还没接排版尺子（`FitMeasure`）。
- `(` 与 `\(` **交叠**（`1 ( 2 \( 3 ) 4 \)`）读得进，写出时配对会乱（引擎输入里一个音只有一个弧终点）。
- 多音和弦（`,135`）读得进模型，但简谱引擎只排首音，导出也只写首音：暂不支持。
- `Lyric.syllabic` 只在读入方向有（写出端拿不到引擎输入里的 `syllabic`），所以拉丁连字符只报不写。

## 验证

判据变更时要拿真工具换证据：真 `jianpu-ly`（pipx 装的命令行）+ 真 LilyPond，再从 SVG 读坐标。
需要覆盖的情形：歌词对位往返（源模型 ↔ 导出再读回逐音比）、随机谱面过真工具逐音节比坐标（含休止、两种圆滑线、缺格、两段词）、读入端各种上游写法、真语料往返，
以及应用内同一段谱的 `.jly` 与等价 `.123` 在编辑器自己的排版下逐音节一致。
