# `.ss` 歌本样式表

> 一本歌本一份 `.ss`：**样式**（角色的字体/字号/对齐）+ **模板**（哪个字段排进哪个槽位、按什么格式印）
> + **装页**（新页/接排/半页起排、目录）。机制与级联见 [../样式机制.md](../样式机制.md)；
> 数据项（`SongMeta`）见 [../模块/模型.md](../模块/模型.md)。
>
> 状态：解析（`crates/engrave/src/style/ss.rs`，TS 门面与写出 `src/style/ss.ts`）、模板排版（`crates/engrave/src/style/template.rs`）、`hymn500` 与 `kl2020` 两份歌本已落地；
> 编辑器按 `I:style` / 手动选 / 自动查找装诗集样式表，
> 只取字体、页眉字号、纸与配色（见 [../模块/样式与设置.md](../模块/样式与设置.md)）。
> **认不出的名字一律解析期报 `行:列`**：规则、区域名、区域/行/格属性、各块的键、角色、过滤器、组件，不静默丢弃。

## 0. 为什么模板和样式放一个文件

- 同一套**级联**：内置主题 → 歌本 `.ss` → 曲内覆盖 → 用户层（[../样式机制.md](../样式机制.md) §3）。
- 同一套**上下文限定**：`@media (engine: …)`、`@media (paged: …)` 对角色样式和模板一样有效。
- 同一套**单位**（pt / em / sp）。

曲目清单（有哪些歌、顺序、逐曲 meta 覆盖）是**数据**，不进 `.ss`，放书清单 `book.json`（§8），清单用 `style:` 引用 `.ss`。

**样式表不改谱面内容，也不做逐曲规则**：小音符、段号改写、符干、文字换行、逐曲的和弦/文字位置微调、某段歌词换字体，
都先用脚本改好 MusicXML（写 `<cue/>`、`<stem>`、`relative-x/relative-y`、
`<text font-family>` 等标准写法），`.ss` 只管全书统一的版式。写了 `@song` 或 `角色[…]` 的样式表解析时直接报错。

内置一份 + 歌本样例三份（歌本样式照特定印刷本逐点量出，**不在本仓库**）：

| 文件 | 歌本 | 基准 |
|---|---|---|
| `hymn500-measured.ss` + `hymn500.ss`（不在本仓库） | 诗歌 500 首成书（`engine: book`）：前者是统计生成的实测部分（§10），后者是模板与手调常量，按序叠 | 成书重排输出逐字节不变 |
| `kl2020.ss`（不在本仓库） | 声合为一 KL2020（`engine: mixed`） | 单曲版 PDF |
| `kl2020-flow.ss`（不在本仓库） | 同上的**接排版叠加表**（只含与单曲版的差异，清单 `styleByFlow.continue` 指过来） | 1219 接排版 PDF |

## 1. 词法

- 编码 UTF-8；注释 `/* … */`。
- 标识符：字母、数字、`-`、`_`、`.`（字段路径）；中文写在字符串里。
- 字符串：`"…"` 或 `'…'`，`\"` 转义。字符串里的 `{…}` 是插值（§5），字面量花括号写成 `{{` `}}`。
- 长度：`12pt` `0.8em` `2sp` 或裸数字（缺省 pt——混排那本书的裸数字就是 tenths，由 `@page` 的尺寸定口径）。颜色 `#rrggbb` / `#aarrggbb`。
- 语句以 `;` 结尾，块用 `{ }`。解析错误与认不出的名字报 `行:列`。

## 2. 顶层语句

| 语句 | 作用 | 落到 |
|---|---|---|
| `@page { … }` | 纸与版心（§2.4） | `StyleSheet.page` |
| `@font-face 名 { family; file; face; mode: font\|path; bold; }` | 具名字体 | `FontRef` |
| `角色, 角色… { 声明 }` | 角色样式 | `StyleSheet.roles` |
| `@template 区域 { … }` | 模板区域（§4） | `StyleSheet.template` |
| `@flow { … }` | 装页（§6） | `StyleSheet.template.flow` |
| `@toc { … }` | 成书目录与索引页的几何（§10） | `StyleSheet.template.toc` |
| `@media (维度: 值) and (…) { … }` | 按 mode / engine / paged / page / verse / layout 限定（§2.2） | `StyleRule.when` |
| `@jianpu` `@staff { 键: 值; }` | 简谱 / 五线谱内容的几何与开关（§2.1） | `StyleSheet.jianpu/staff` |
| `@break { 键: 值; }` | 断句（§2.3），与谱式无关 | `StyleSheet.break` |

**级联没有 CSS 的特异性**：层序优先，同层按出现顺序，后写的覆盖先写的——与 `computeStyle` 一致。

### 2.1 `@jianpu` / `@staff`：按谱面内容分，不按排版器分

| 块 | 管什么 | 各模式落到 |
|---|---|---|
| `@jianpu` | **简谱内容**：减时线、八度点、附点、简谱调号拍号、歌词开关 | 投影 / 简谱 / 成书 → `JianpuStyle`；混排 → `MixedOptions` 的简谱层 |
| `@staff` | **五线谱内容**：谱表、符干符杠、小节线、和弦、SMuFL 记号 | 五线谱 / 混排 → `MixedOptions` |

混排里的那层简谱也归 `@jianpu`——写样式表不必知道内部是哪个排版器在跑。模式差异用 `@media (mode: …)` 限定。

```css
@jianpu { beam-width: 1.5; stack-gap: 0.2; }
@staff  { staff-height: 30; stem: 1; beam: 5; barline: 1.5; }
@media (mode: mixed) { @jianpu { legacy-time-sig: true; show-key-change: false; } }
```

- 键名是 **kebab-case 逻辑键**，全表（以及各键在两个排版器上落到哪个字段）见 `src/style/keys.ts`。
  线宽是一级键（`stem` `beam` `leger` `barline` `final-barline` `staff-line`），只给宽度，颜色随 `@page { ink }`。
- **块里没有字体**：字体写在角色上（§3）。
- 认不出的键解析期报 `行:列`；某个模式不支持的键（如纯简谱下的 `legacy-time-sig`，旧版拍号笔位只在混排有）排版时告警忽略。
- 长度可以写常量四则，常见分数照写：`barline: 1em / 14;`（解析时折成一个长度）。
- 长度：`@staff` 与混排下的 `@jianpu` 裸数字是 tenths，带单位只收 `em`（= `smufl` 字号，出厂 40 tenths）/ `sp`（= 10 tenths）；
  纯简谱下 `em` = 音符字号，`sp` = 名义谱高 / 4。纯简谱的角色字号（`lyric` `chord` `title` `credit` `tuplet` `sectionWord`…）也可以写 `em`，
  同样是音符字号的几倍，折成 pt 落到整数或 .5（简谱档的出厂值就这么写，见 `style/themes.ts` 的 print 主题）。
- 名字相近、意思不同的几对：`lyric-gap` 是相邻歌词字的**横向**最小间隙，`lyric-baseline` 是音符基线到第一行歌词基线的**竖向**距离；
  `system-spread` 是按纸均分谱行时行距的上限（简谱引擎、成书），`system-gap` 是末行歌词基线到下一组音符基线（原样文档）。
  弧高上下限 `slur-max-arc` / `slur-min-arc` 写**弧顶**高。
- 块上还可写 `preset`（`@jianpu { preset: pptx }`、`@staff { preset: musicpp }`）。
- **成书**也读 `@jianpu`（`keys.ts` 的 `book` 一列，落到 `BookStyle.metrics` / `layout`）：间距类写 `em`
  （基准是音符字号；`lyric-gap` `slur-thickness` `barline` `final-barline` 按歌词字号），线宽类（`bracket-width`、
  `repeat-dot-diameter`）写裸数 pt。例：`@jianpu { system-spread: 0.8575em; slur-gap: 0.154em; verse-numbers: auto; }`。
  `verse-numbers` 五线谱/混排也读（每段首字前印一次段号，见[排版-五线谱混排](../模块/排版-五线谱混排.md)「自动段号」）。
  数值原样存进字段、不在读样式表时乘字号，所以重排结果逐位不变。
- 简谱只有一个引擎，读 `@jianpu`（尺子 `JianpuStyle`）。多声部才有的 `voice-gap`、`double-barline-gap` 只在多声部谱上起作用。`barline-height`（小节线高，缺省 4/3 em）
  口径同一：上缘在数字基线上 3/4、下缘在下 1/4（缺省即 −1 em / +1/3 em），行内拍号竖向居中于它。
  各格式实际生效的值逐项相等（同一测试谱各格式、原样分页与长图）。以前的 `@pu` 块已删。
- `accidental-side`（`before` / `after`）：调号、转调、和弦根音与低音的升降号写在字母前还是后；**不写 = 照原文**（`Eb` 排 `Eb`、`bE` 排 `bE`），
  纯文本和弦（`chord-plain`）也一样。500 首成书照原书写 `before`。
- `chord-row-gap`：双排和弦（[123格式](123格式.md) §8.1）上下两排之间的空隙，长度口径同 `chord-gap`；不写 = 和弦字号的 0.3。只有印了上排的谱行才用得上，混排与成书不读。
- `chord-frame`：和弦名上方画指法图（`true` / `false`，缺省 `true`），只画带指法数据的和弦（MusicXML `<frame>`）。五线谱 / 混排与简谱档读，成书不读、投影档不画。
- `tab-gap`：简谱档吉他谱声部下方六线谱行的弦距，长度口径同 `chord-gap`；不写 = 音符字号的 0.55。和弦指法图跟它同一个比例缩放。五线谱里的六线谱跟谱表线距走，不读它。

### 2.2 `@media` 维度

| 维度 | 取值 | 说明 |
|---|---|---|
| `mode` | `expanded` `original` `staff` `mixed` | 排版档位 |
| `engine` | `jianpu` `book` `staff` | 哪个排版器在吃样式：简谱（编辑器里两个简谱引擎同取一份）、成书、五线谱/混排 |
| `paged` | `true` `false` | 分页（有实际纸张）还是长图。由算出来的 `@page` 纸反推（级联两趟，见 `themes.ts::computeStyleForPaper`） |
| `page` / `verse` | `left` `right` `first` / 段号 | 只实现了匹配，还没有消费者 |
| `layout` | 版面名（`投影` `简谱` `五线谱` `混排` 或 123 `%%layout` 自定义的名字，如 `@media (layout: 大字版)`） | 编辑器当前排的版面（[123格式](123格式.md) §9.1）。自定义版面的 `mode` 取它 `base` 那一档，所以写给 `mode` 的规则照样吃到 |

认不出的维度、`paged` 写了 `true`/`false` 以外的值，都报 `行:列`。

### 2.3 `@break`：断句

行怎么断**与谱式无关**，所以单独一块，不放 `@jianpu`（五线谱以后也用）。现在只有成书（`dolce-dev book-rebuild`）读：

```css
@break { enable: true; target-measures: 0; length-weight: 0.25; break-weight: 3; mid-break: true; parallel-weight: 6; }
```

键：`enable` `lines-per-page` `target-measures` `length-weight` `break-weight` `mid-break` `merge-short` `even-weight`
`tail-weight` `content-only` `parallel-weight` `tail-long-weight` `more-rows-slack` `fit-slack`，
各自的含义见 `style/bookstyle.ts::BookLayoutOpts`。

### 2.4 `@page`：纸

一套键，各排版器各取所需；认不出的键、形状不对的值（`size` 不是两个数、`margin` 不是一个或四个数…）报 `行:列`。

| 键 | 值 | 谁读 |
|---|---|---|
| `paper` | 纸名（`themes.ts::PAPER_SIZES` 的键，「长图」「自定义」也在内） | 编辑器三档（简谱、五线谱/混排） |
| `orientation` | `portrait` \| `landscape` | 同上，横放 = 宽高对调 |
| `size` | `宽 高` | 投影档的投影片、`paper: 自定义` 的尺寸（pt）；歌本的纸（混排歌本 tenths、成书 pt） |
| `margin` | 一个数 \| `上 外 下 内` | 编辑器按 `上 右 下 左`；成书按 `上 外 下 内` 配 `mirror` |
| `mirror` | `true` \| `false` | 成书：对开页镜像，奇数页内侧（装订边）在左 |
| `ink` / `background` | 颜色 | 前景（谱面笔画与文字）/ 纸色 |

## 3. 角色样式

```css
title        { font: hei; size: 22pt; color: #ff000000; }
credit, rights { font: hei-light; size: 8pt; features: hwid; }
```

声明（`RoleDecl`）：`font`（@font-face 名）、`family`（直接给字体族）、`size`、`weight`、`color`、
`features`（OpenType 特性，如 `hwid`）。认不出的属性报错。**对齐由槽位决定**（`left`/`center`/`inner`…），不写在角色上。

成书另有两项：`align-mode`（逐字定位的口径：`pen` `ink-center` `left` `center` `right` `outer`，见 `sheet.ts::AlignMode`）
与 `baseline-adjust`（基线修正，× 字号）。成书的角色 `size` 也是**字号**（裸数 pt）；原书量到的墨迹高由生成脚本按样本字的墨迹占比换算后才写进来，样式值里不出现墨迹高。

角色表见 `src/style/sheet.ts::STYLE_ROLES`（20 个）与 `TEMPLATE_ROLES`（模板专用：`titleAlt` `scripture` `scriptureRef`
`rights` `relatedScriptures` `tags`）；认不出的角色名报 `行:列`。

**排版器自带的那几支字也由角色换**（对照表 `src/style/keys.ts::ROLE_FONTS`）。`font` / `family` / `weight` 在各模式都生效；
字号在纯简谱下仍走 `note { size }` 那一路（由它派生间距），混排里 `note { size }` 改简谱层字号、谱表上缩小的那支随谱高派生：

| 角色 | 纯简谱（投影 / 简谱） | 五线谱 / 混排 |
|---|---|---|
| `note` | 音符数字 | 简谱层数字（谱表上那层按 `staff-height / 40` 缩小，自动跟随） |
| `lyric` | 歌词 | —（混排歌词字体由 MusicXML `<defaults>` 给） |
| `smufl` | 记号 | 五线谱字体（其字号是 `@staff` 里 `em` 的基准） |
| `chord` | — | 和弦与文字记号（只取族名） |

```css
@font-face hei { family: "Source Han Sans SC"; bold: true; }
note  { font: hei; }
chord { font: hei; }
```

`@font-face` 解析期就归一化成 `FontRef`，只认 `family`（必填）`file` `face` `mode` `bold`，认不出的属性报错。

## 4. 模板区域

区域名是固定的一组，由排版器在固定时机调用：

| 区域 | 何时 | 500 首 | KL2020 | 文本谱 |
|---|---|---|---|---|
| `song-head` | 本曲首帧之前 | fixed：曲号/标题/调号/署名 | block：标题/英文/经文 | 标题、Z、TL/TR、XL/XR、调号、J 文字 |
| `song-foot` | 本曲末帧之后 | — | block：词曲版权/经文标签 | block：BL/BC/BR |
| `page-header` | 每页 | 分类名放装订侧 | — | — |
| `page-footer` | 每页 | `·{n}·` | 不印 | — |
| `toc` | 目录页 | —（`crates/layout/src/book/parts.rs::toc_pages` 排，几何在 `@toc`） | 诗歌目录（`crates/layout/src/book/songbook.rs::toc_pages`） | — |

认不出的区域名报 `行:列`。区域里只能写区域属性（§4.1）与 `row`，**槽位要写在 `row { }` 里**，直接写在区域里报错。

### 4.1 区域属性

| 属性 | 值 | 说明 |
|---|---|---|
| `flow` | `fixed` \| `block` | fixed：按页内绝对基线定位，不占谱面高度；block：占高度，把谱面往下推 |
| `align-x` | `page` \| `content` | 居中和左右对齐的参照：整页还是版心 |
| `inset` | 长度 | 左右各缩进 |
| `extent` | 长度表达式，可含 `content` | 区域高。`content + 100`、`content * 1.5 + 40` |
| `gap-after` | 长度 | 区域与其后谱面的间距（混排歌本 `song-head`） |
| `line-height` | 长度 | 格内换行的行距，**fixed / block 同一个词**；可写在格上（格上的优先）。`1.444em` = 1.444 个字号（原排版程序那套），`12pt` 或裸数是绝对值。缺省 `1.2em`。block 的块高与它无关，按逐行字高相加 |
| `display` | `false` \| 表达式 | 关闭整个区域 |

### 4.2 行与格

```css
row(baseline: 78.63) { center: "{work.title}" as title; }
row { left: "{creators.lyricist}", "{creators.composer}" as credit; right: "…" as tags; }
```

- `row(baseline: 长度表达式)`：fixed 区域里是页内绝对基线（加区域 `dy`），block 区域里是相对区域顶的基线（首行不加 ascent）。
- `row(top: 长度表达式)`：仅 block 区域，行顶相对区域顶固定（首行基线 = 行顶 + ascent），不接上一行块底；块高照常计入。
- block 区域不写 baseline 的行接在上一行块底，`row(gap-before: 29)` 再空一段（不计入块高）；首行基线 = 行顶 + 字体 ascent。
- `row(baseline: 100; step: 1.5em; repeat: toc)`：**按条目重复的行**，只在目录区域用。每条目换一次字段（§5.2 的 `toc.*`）排一遍，
  首条在 `baseline`，每条下移 `step`（`em` 按该行首个文字行的角色），满页另起一页回到 `baseline`。区域里其余的行只排在首页（页题）。
- 行属性只有 `baseline` `top` `gap-before` `step` `repeat`，写别的报 `行:列`。
- 格有五个槽位：`left | center | right | inner | outer`。`inner`/`outer` 按页码奇偶换边（装订侧/切口侧）。
  同一行里同一个槽位可以写多格（目录条目：左对齐在 100 的标题、点线、左对齐在 505 的页码）。
- 槽位的值是逗号分隔的一串**行**，每行是 `内容 [as 角色] [at 位置]`。**没写 `as` 的行取本槽位其后最近的 `as`**
  （`left: "a", "b" as credit;` 两行都是 `credit`），块写法的 `role:` 相当于写在最后一行之后；都没有就是 `note`。
  `at` 不继承，块写法的 `at:` 给没写 `at` 的行兜底。写出时全格一致的 role / at 写成 `role:` / `at:`，逐行不同的写在各行上。
- 简写：`center: "{work.title}" as title;` 块形式带几何：

```css
left { content: key-meter(); role: keyMeter; dx: 2.3; dy: -5; avoid: chord note gap 1.5 scan 60; }
right { content: "{creators.* | lines-trim | label-by-type}"; role: credit; dx: -8.7; line-height: 13.1; }
```

格属性：`content`、`role`、`at`（绝对 x）、`dx`、`dy`、`line-height`、`avoid`，写别的报 `行:列`。

`avoid: 角色… [gap 数] [scan 数]`（避让）：往上抬，直到让开这些角色的墨迹，再留 `gap` 净距；只看基线下方 `scan` 高的一带
（缺省不限）。形状在解析期查（`crates/engrave/src/style/ss.rs::parse_avoid`，成书 `crates/layout/src/book/template.rs` 排版时也用它取值），角色名认不出、`gap`/`scan` 后面不是数都报错。

**行距只有 `line-height` 这一个词**：值是长度，倍数写成 `em`（= 该行角色的字号）。原先 fixed 用 `line-gap`（绝对长度）、
block 用 `line-height`（倍数）那两套已经合并——同一件事分两个词，写在哪一档要先想一下，得不偿失。

## 5. 内容表达式

### 5.1 插值与空值折叠

`"前缀{字段路径 | 过滤器 | …}后缀"`。

**空值折叠**（`crates/engrave/src/style/template.rs::expand_text`）：

- 一行里所有插值字段（过完过滤器后）都为空时，整行（连同前后缀文字）不输出；一个 row 所有槽位都空时，这个 row 不占高。
  （原 C++ 工程的「非空才加一行」和 rebuild `put()` 的 `if (!text) return` 是同一个意思。）
- 多值字段（`string[]`）每项一行，**行数取各字段项数的最大值**；只有一项的字段**每行都印**，多项的字段逐行取、取完了印空。
  `"{one}-{many}"`（`one` = 甲，`many` = 1 2 3）得 `甲-1` `甲-2` `甲-3`。
- 空字段不占行：`"{none}{many}"` 得三行，`"{one}{none}"` 得一行 `甲`。拼出来是空串的行丢掉。

过滤器**不带参数**，认不出的过滤器名报 `行:列`。

### 5.2 字段路径

| 路径 | 取自 |
|---|---|
| `work.title` `work.number` `work.subtitles` | `Song.work` |
| `creators.lyricist` `creators.composer` `creators.arranger` `creators.translator` `creators.transcriber` `creators.*` | `identification.creators` 按类型 |
| `identification.rights` | 版权 |
| `pageText.indexLeft` … `pageText.bottomRight` | 文本谱七项 |
| `meta.<键>` | `Song.meta`，注册键或未知键都可以 |
| `page.no` `page.label` | 当前页（物理页码 / 印刷页码标签） |
| `toc.seq` `toc.page` `toc.pad` | 目录条目上下文 |

### 5.3 过滤器

| 过滤器 | 作用 |
|---|---|
| `strip-zero` | 曲号去前导 0 |
| `label-by-type` | 没带冒号标签的署名，按 creator 类型补「作词：」「作曲：」「编曲：」 |
| `drop-parens` | 去掉括号及括号里的内容（中英文括号都算），可以有多对 |
| `cn-semicolon` | `;` → `；` |
| `paren-to-line` | `甲（乙）` 拆成 `甲`、`乙` 两行 |
| `unescape-newline` | 字面 `\n` → 换行 |
| `dash-empty` | 值为 `-` 视为空 |
| `lines-trim` | 每项按换行拆成多行，每行去首尾空白，去空白行 |
| `lines-indent` | 同 `lines-trim`，但保留显式行首缩进（只去行尾空白与空行） |

### 5.4 组件

非纯文字、会产出多个图元的内容，由 TS 实现：

| 组件 | 产出 |
|---|---|
| `key-meter()` | 成书调号 + 叠排拍号（`crates/layout/src/book/parts.rs::key_meter_items`） |
| `leader(dots, 到)` | 目录点线（`crates/layout/src/book/songbook.rs::toc_pages`）：从同行左边文字的右缘塞「.」到 `到`，右端贴齐，比基线高 0.3 个字号 |

组件格总排在同行文字格之后，组件拿得到同行已排的字（`ComponentCall.row`）。认不出的组件名报 `行:列`。

## 6. 装页 `@flow`

| 属性 | 值 | 谁读 |
|---|---|---|
| `song-start` | `new-page` \| `continue` | 混排歌本（`crates/layout/src/book/songbook.rs`）：每首另起一页 / 接排，放不下才换页；接排时逐曲按清单 `meta["layout.new-page"]` |
| `number-baseline` | 数（pt） | 成书：曲号基线，半页起排时标题块整体下移的参照 |
| `first-system-top` / `cont-system-top` | 数（pt） | 成书：首页 / 续页第一条谱行的音符墨迹上缘 |
| `mid-start-gap` | 数（pt） | 成书：半页起排时上一首墨迹底到本首曲号基线的净距 |
| `footer-baseline` | 数（pt） | 成书：页码基线，谱面下界按它算 |

认不出的键报 `行:列`（键表 `keys.ts::FLOW_KEYS`）。500 首的半页起排与正反面装箱本身在 `crates/layout/src/book/rebuild.rs`（`pack_mid` / `pack_alone`），line-check 把关，样式表里只给上面这几个位置；
帧间距在 `crates/layout/src/book/songbook.rs::FRAME_MARGIN`。**不在样式表里留没人读的键**——写了看着像生效，其实不是。

## 7. 长度表达式

- 四则运算直接写（`8.92 * 1.56`、`content * 1.5 + 40`），**没有 `calc()`，也没有 `ref()`**：写了会报「认不出函数」。
- 实测值直接写数：文本 ↔ double 按最短往返（`String(number)` / `Number(raw)`），逐位不丢精度。
  模板里用到的实测基线在统计报告里给出（`bookstyle-report.md` 的「模板基线实测」），重跑统计后要手动核对。
- `extent` 里可用 `content`（区域内容高）。

## 8. 书清单 `book.json`

```json
{
  "id": "kl2020",
  "title": "声合为一",
  "style": "kl2020.ss",
  "songs": [
    { "file": "十架大能/十架大能（最终）.fixed.xml",
      "meta": { "title-alt": ["The Power of the Cross"], "layout.new-page": ["true"], "layout.chinese-hyphen": ["true"] } }
  ]
}
```

- `title` / `number` / `creators` / `rights` 覆盖谱文件里的对应字段（`creators` 整组替换）；`root` 是谱文件与字体文件的根目录。
- `meta` 按键**浅覆盖**谱文件自带的 `Song.meta`，以清单为准。
- `file` 指向改谱脚本另存的 `.fixed.xml`（没有改谱的曲目指原文件）。XML 表达不了的排版开关（`layout.chinese-hyphen`、`layout.melody-only`、`layout.new-page`）写在 `meta`。
- `styleByFlow: { "new-page": "…", "continue": "…" }`：**按装页口径叠加**的样式表，解析后接在 `style` 之后
  （后者覆盖前者）。同一本书两种口径只差几项时写这个，不要复制整份样式表——KL2020 接排版（对照 1219 版）
  印简谱调号「1=X」、单曲版不印，差异就这一条，落在 `kl2020-flow.ss`（不在本仓库）。
- 清单由导入脚本从曲目库生成，再由改谱脚本改谱并回写 `file` 与开关。

## 9. 示例

简谱档的出厂数值与页脚区域都写在 `style/themes.ts` 的 print 主题里。三份歌本样式不在本仓库（都能解析、写出、再解析往返）：

- `hymn500-measured.ss`：统计生成的实测部分（纸、字体、角色、`@jianpu` / `@break` / `@flow`、`@toc` 目录几何）。
- `hymn500.ss`：fixed 区域（基线写实测数）+ `key-meter()` 组件（避让首行和弦）。
- `kl2020.ss`：block 区域（标题块、页脚块按原排版程序与成品实测）、`@font-face` 字体文件、目录区域（`repeat: toc` 行 + `leader()`）。

## 10. 成书：样式表就是全部，没有 json

成书的 `BookStyle` 只是内存里的中间对象，由样式表算出（`crates/engrave/src/style/bookss.rs::book_style_of`）；
反方向 `print_book_ss` 给统计脚本用（Node 门面 `src/cli/book.ts` 的 `bookStyleOf` / `printBookSs`）。两个方向读同一张对照表，逐字段往返：

| `BookStyle` | 写在 |
|---|---|
| `page` | `@page { size; margin: 上 外 下 内; mirror }` |
| `fonts` | `@font-face` |
| `roles` | 角色声明（`font` `size` `align-mode` `baseline-adjust` `color`） |
| `metrics`、`layout.verseNumbers` / `maxHorizontalScale` | `@jianpu`（§2.1） |
| `layout` 的断句参数 | `@break`（§2.3） |
| `titleBlock` | `@flow`（§6） |
| `toc` | `@toc { title-baseline; heading-gap-above; heading-gap-below; leader; entry-line-height; entry-first-baseline; left-edge; right-edge; index-columns; index-line-height; index-first-baseline }`（键表 `keys.ts::TOC_KEYS`）。这是成书目录那套固定排法的几何参数，不是模板区域 |

- **一本书两份样式表**：`<id>-measured.ss` 由统计脚本从原书生成（不要手改，重跑覆盖；
  断句等调好的开关的默认值在 `crates/engrave/src/style/bookstyle.rs::default_book_style`，生成时带进去），`<id>.ss` 写模板与手调常量。
  按这个顺序叠，书的 id 取后一份的文件名。
- **不补默认值**：样式表没写的字段在 `BookStyle` 里就不出现，由消费端原来的 `??` 兜底。
- 原书量到但排版不读的量（描边宽、到谱行的各段距离…）只进统计报告作比对，不进样式表。

