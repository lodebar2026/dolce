# 源格式：MusicXML

## 职责

MusicXML 是五线谱主格式，双向：

- **导入**：`.xml` / `.musicxml` 读成 `ScoreDoc`，简谱档、五线谱 / 混排、成书共用。简谱档与成书先经 `jianpuproject::project_for_jianpu` 投成简谱形状，再由 `view::slots::doc_view` 直出（不经 123 文本）。
- **导出**：只有一份写出端 `toxml`。工具栏「导出 → MusicXML」、`.musicxml` 改动后存回、识别核对文本存到 XML 路径都走它。目标是把简谱来源交给 MuseScore、Finale、Sibelius 这类软件时**尽可能不丢信息**。

`.abc` 原生解析，不经 MusicXML（见 [源格式-abc家族](源格式-abc家族.md)）。简谱识别直出 `ScoreDoc`、写成 `.123`，也不经 MusicXML。

## 入口

读写都在 `crates/model`，TS 只是门面（`src/model/fromxml.ts` / `toxml.ts` / `jianpuproject.ts` / `xmlproject.ts` / `xmlsurface.ts`）。

| 文件 | 作用 |
|---|---|
| `crates/model/src/xml` | 自有 XML 树：解析、序列化，不用浏览器 `DOMParser`；每个元素记原文区间（UTF-16） |
| `fromxml.rs` | MusicXML → `ScoreDoc`。只读语义，模型对象绑到原节点 |
| `xmlsurface.rs` | 表层：原树 + 绑定表；`EngravedLayout`（导出用的版面坐标） |
| `toxml.rs` | **唯一写出端**。语义从模型写，原节点上写出端不管的属性与子节点通用回填（`OWNS` 列出写出端管的） |
| `xmlproject.rs` | 简谱来源 → MusicXML 形状（写出前） |
| `jianpuproject.rs` | MusicXML 形状 → 简谱形状（简谱排版、123 写出前） |
| `directionmarks.rs` | `<direction>` 挂到音上、小节末的力度顺延 |
| `tabxml.rs` / `tabproject.rs` | 吉他谱：`<staff-details>` 调弦与变调夹、`<technical>` 弦品与技巧、`<slide>`、`<frame>` 的读入；五线谱 + TAB 两条谱表并回一份音 / 写出前展开 |
| `xmlsync.rs` | `.musicxml` 的源码同步索引 |
| `src/editor/xmllayout.ts::engraveScoreDoc` | 导出的版面坐标：五线谱引擎按设置里的纸排一遍，坐标装进 `EngravedLayout` 交给写出端，不写进模型 |
| `src/editor/export.ts::buildMusicXml` | 导出调度（见下） |

**读写判据都写在上面各文件头与函数注释里**，改之前先读：投影的每一条（小节中间换行、跨行小节、空小节、`|:`、临时记号延续、连音、符杠、房号反推）在 `xmlproject.rs`；
元素顺序、`<tie>`/`<tied>`、credit 坐标系等写出端硬规矩在 `toxml.rs`；反方向的时值 / 和弦 / 小节线 / 页眉在 `jianpuproject.rs`。

TS 拿到的模型是 JSON 镜像：可绑对象的身份 `_oid` 摘下记在 `src/model/rustdoc.ts` 的旁表里，表层留在 Rust 按句柄取；
`{ ...obj }`、`structuredClone` 出来的对象没有身份、挂不上表层。句柄的回收与上限见 `crates/wasm/src/model.rs`。

## 全量重写为什么不丢东西

`fromxml` 只读语义、模型对象绑到原节点，`toxml` 从模型写语义、原节点上的其余部分通用回填。坐标、字体、slur 贝塞尔、`<supports>`、`<score-instrument>` 这类因此不必逐项进模型，
也就不需要「有底本就增量 patch」：整份重写不是降采样。**新读一个语义字段时，要在 `toxml::OWNS` 里认领它。**

MusicXML 形状的文档（首小节带 `attrs.divisions`）不经投影，重写逐字节稳定。

五线谱识别在 Rust 写出 MusicXML 文本，编辑器按打开 `.musicxml` 的同一条路读进来（表层绑在原节点：符干端点、原图位置、识别 id），之后的改动由这里整份重写，
所以识别结果与「存成文件再打开」完全一样。

## 导出调度

| 场景 | 导出 |
|---|---|
| 混排预览 | 底本原文（五线谱原文） |
| `.musicxml` 文档 | 文档里的 XML（原文，或改过后整份重写的） |
| 其余（文本谱 / 123 / ABC / `.jpwabc`，含简谱识别出的 123） | 当前 `ScoreDoc` 经 `xmlproject` 投影再写出 |

文本格式导出时再经 `engraveScoreDoc` 补版面坐标，与屏幕上的五线谱同一套：同一张纸（`App.staffPage`）、同一套断行（简谱视图实际排出的行当优选断点；ABC 照源文换行换页）、
同一套自动铺排。源文带来的换行先清掉，一律按排出来的。读回来走「带版面」那条路，排出来与导出前一致。底本自带 `<defaults>` 或小节宽 / `default-x` 时一字不改。

## 在谱面上编辑

没有代码区，谱面上改的是模型（`src/model/edit.ts`），改完经 `toxml` 整份重写；索引取原节点记的原文区间、对到隐藏代码区里的原文（`src/editor/sync.ts::buildXml`）。
判据见 [实现/可视化编辑](../实现/可视化编辑.md)「MusicXML：改模型」。增删音、改时值、拆并小节后整曲的版面坐标作废，改由五线谱引擎自动铺排。

## 吉他谱

外部软件写吉他谱的惯例是一个 part 两条谱表（第 2 条 TAB 谱号、`<staff-details>` 记调弦，音写两遍）。读入后并成一份音（两条谱表逐拍音高对得上才并，
对不上的整个声部照原样留两条谱表）；写出时再展开成这个形状，TAB 谱表上的音带 `<technical><string><fret>`。MusicXML 没有元素的技巧（闷音、揉弦、let ring…）
写成 `<other-technical>名字</other-technical>`。口径与认领表见 `tabxml.rs` / `tabproject.rs` 模块头。

## 已知限制

- `.Repeat` 的 skip/limit（房内接入偏移、只唱到第 n 个音符）不表达，`<ending>` 只能整小节。
- 承接前音的增时线（文本谱 `5 - | - -`）按普通音符写、不补 tie；挂在增时线上的歌词（文本谱 `-@`）不写。
- 同一小节里连着三行都没有小节线时并成一个小节，中间那次换行留不住；跨小节线的多连音（`(y1g---|7)`）写出后导入端配不上对。
- 长音中间不在整拍上的和弦简谱写不出：提前挂到音符上，挂不下的进丢失清单。
- 多声部只保 `parts[0]` 的往返，但全部 part 照常输出。
- 简谱档里同一谱表的第二个 `<voice>` 排成并排下行（同 123 的 `&`）；第三个起、一个 part 的第二条谱表（`<staves>2`）简谱排不下。
- 跨行小节没合并时会出现 `48+16` 这类时值不满的成对小节。
- credit 与 creator 写法本身不一致的（繁简、拼写）认不出是同一位，各写各的。
- 带 TAB 谱表的 MusicXML 重写不保证逐字节稳定：TAB 谱表上那份音并回后按模型重新生成，原节点的坐标等表层不再带回。
- 调弦取第一个带 `<staff-tuning>` 的 `<staff-details>`，曲中换调弦不表达。
