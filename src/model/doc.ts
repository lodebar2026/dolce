// `ScoreDoc`——歌谱的**唯一语义模型**，123 格式（简谱主格式）与 MusicXML（五线谱主格式）共用。
// 本体在 Rust（`crates/model/src/doc.rs`），这里是同形状的 TS 类型；ts-rs 生成的 `engine/gen/doc.gen.ts` 由 `engine/gen/check.ts`
// 让 tsc 与本文件互相核对，改结构两边一起改。模型的总说明见 `docs/模块/模型.md`。
//
// - 层级照 MusicXML：声部 → 小节 → 元素。
// - **绝对音高与简谱度数并存、可互推**（`pitch` + `degree`），换算只走简谱语义层（`model/jianpu.ts` / Rust `jianpu.rs`）
//   与 `score/jppitch.ts::jpTonicOctaveShift`（「无点 1 的绝对音高」那条国标规则），不另写一份。
// - **元素一律带稳定 `id`**，`Mark` / 歌词锚点 / `playOrder` 全部引用 id（不用数组下标：插一个元素就全错）。
// - MusicXML 独有的表层（版面坐标、小节宽、符干、对齐、字体、`<system-layout>`、`<staff-details>`、读不懂的节点…）
//   **不进本模型**：读入时绑到原节点（`xmlsurface.ts` 旁表），五线谱引擎经那里的查询函数现读，写出端通用回填。
// - 枚举一律用**字符串字面量联合**、取值与 MusicXML token 同名（Rust 侧认不得的值原样进 `Other`）。
// - 标 `[五线谱]` 的字段只有 MusicXML 来源会填；注释写明「文本谱」的字段是排版信息，不是给导出用的。
//
// **无 DOM 依赖**（Node CLI 要 import 它）。

import type { ModelMsg } from "./msg";

// ───────────────────────── 基础 ─────────────────────────

/** 源码区间。语法高亮、谱面点选定位、诊断报错全靠它。
 *  结构与 `jianpu/ast.ts::SourceSpan` 相同，TS 结构化类型下可直接互转。 */
export interface SourceSpan {
  /** 0 基行号 */
  line: number;
  /** 行内 0 基列 */
  column: number;
  /** 全文 0 基字符偏移 */
  offset: number;
  length: number;
}

export type DiagnosticSeverity = "warning" | "error";

export interface Diagnostic {
  severity: DiagnosticSeverity;
  /** 机器可读短代码，如 "unknown-field" */
  code: string;
  /** 给人看的提示：只有键与参数，显示时按界面语言出字（`msgText`；没有原文回退） */
  msg: ModelMsg;
  source: SourceSpan;
}

/** 元素 id。解析期分配、全文档唯一、**不随数组增删变化**。 */
export type ElementId = number;

/** 水平/竖直对齐（`justify` / `halign` / `valign`）。 */
export type HAlign = "left" | "center" | "right";

// ───────────────────────── 头部与元信息 ─────────────────────────

/** 曲目标识。← 123 的 `X:` / `T:`（第一条主标题，其后为副标题） */
export interface Work {
  /** 曲号原文（可能是 "J07" 这种带字母的） */
  number?: string;
  title?: string;
  /** MusicXML 的 `<movement-title>` */
  movementTitle?: string;
  subtitles: string[];
  /** 文本谱 `V:` 版本号原文 */
  version?: string;
}

/** ← 123 的 `C:` / 文本谱 `Z:` / MusicXML `<identification><creator>` */
export interface Creator {
  /** MusicXML 的 `type`：composer / lyricist / arranger / translator / transcriber / words-and-music…
   *  无 type 的源格式（123 `C:`、文本谱 `Z:`、`.jpwabc`）按原文标签定（`metakeys.ts::creatorTypeOf`），
   *  没有标签的记 composer。 */
  type: string;
  text: string;
}

export interface Identification {
  creators: Creator[];
  rights?: string;
  /** `<encoding><software>`，按出现顺序全留（Sibelius 导出写两条，混排按任一条认编码软件） */
  software?: string[];
}

/** `<credit>`：带版式与坐标的标题块文字。导出 MusicXML 时要照原样写回
 *  （MuseScore 只要有任何 `<credit>` 就不再用 `<work-title>` 生成标题，见 `crates/model/src/toxml.rs` 文件头）。 */
export interface Credit {
  /** `credit-type`：title / subtitle / composer / lyricist / rights… */
  type?: string;
  /** 全部文字（多个 `<credit-words>` 用换行接起来） */
  text: string;
  /** 各个 `<credit-words>` 的原文。**`text` 里的换行不等于元素边界时才写**（原文一个元素里自带换行，016 的作曲者行）；
   *  不写时 `text` 按换行切就是各个元素 */
  words?: string[];
  /** 左下原点坐标系，与 MusicXML 一致 */
  x?: number;
  y?: number;
  fontSize?: number;
  /** `<credit-words font-family / font-weight>`（首个元素的）。编辑器「跟随文件」的页眉字体读这里（`style/header.ts`） */
  fontFamily?: string;
  fontWeight?: string;
  /** `<credit-words justify>`。与 `halign` 分开存：混排只认 `justify`（语料 5 份只写了 `halign`） */
  justify?: HAlign;
  halign?: HAlign;
  /** `<credit-words valign>`：`default-y` 是字顶（top）、中线（middle）、底（bottom）还是基线（缺省） */
  valign?: "top" | "middle" | "bottom" | "baseline";
  page?: number;
}

/** 字体属性（`font-family` / `font-size`（pt）/ `font-weight`）。 */
export interface FontSpec {
  family?: string;
  size?: number;
  weight?: string;
  /** `font-style`：italic / normal */
  style?: string;
}

/** [五线谱] `<defaults>` 里跨格式有人读写的几项：纸、scaling、歌词字号（`pagemeta.ts` 转 123/ABC 的纸与字号）。
 *  `<system-layout>`、`<staff-layout>`、`<music-font>`、`<word-font>` 等是表层（`xmlsurface.ts::defaultsFonts`）。 */
export interface Defaults {
  /** `<scaling>`：millimeters / tenths */
  scaling?: { millimeters: number; tenths: number };
  pageLayout?: {
    pageWidth?: number;
    pageHeight?: number;
    /** `<page-margins>`，按出现顺序全留（奇偶页分开写时有两份） */
    margins?: { left: number; right: number; top: number; bottom: number; oddEven?: "odd" | "even" | "both" }[];
  };
  /** `<lyric-font>`：歌词的缺省字体（语料 100% 都有） */
  lyricFont?: FontSpec;
}

/** [五线谱] `<part-group>`：SATB 的括号分组。← 123 的 `%%score {(S A) (T B)}` */
export interface PartGroup {
  number: string;
  /** `<group-symbol>`：brace / bracket / line / square / none */
  symbol?: "brace" | "bracket" | "line" | "square" | "none";
  name?: string;
  abbrev?: string;
  /** 组内是否连小节线 */
  groupBarline?: boolean;
  /** 组覆盖的 part id */
  parts: string[];
}

// ───────────────────────── 调号 / 拍号 / 谱号 ─────────────────────────

/** 调号。**简谱要首调、五线谱要记谱调，两者并存**：
 *  `fifths` 是 MusicXML 的升降号数（-7..7），`tonicDegree` 是简谱的主音唱名
 *  （`1=G` 记 "1"，小调写法 `6=E` 记 "6"，语料里占 0.01% 但真实存在）。 */
export interface Key {
  fifths: number;
  /** major / minor / dorian…；`K:Em` 这类带 mode 的写法靠它表达 */
  mode?: string;
  /** 调号**拼写**，如 "bB" / "#F"。不能只存 fifths——
   *  `1=#C`/`1=bD`/`1=#F`/`1=bG` 四个调整首排不出来（见 `MusicCommon.jpToStep` 那条判据）。 */
  spelling?: string;
  /** 简谱主音唱名，缺省 "1" */
  tonicDegree?: string;
  /** 调号在谱面上的**原文**（文本谱写 `♭A`，`spelling` 归一成 `bA`）。排版照原文印 */
  display?: string;
  /** `<key>` 的显式临时记号（`K:D exp _b _e ^f`） */
  explicitAccidentals?: { step: string; alter: number }[];
  /** [五线谱] `<cancel>`：转调时先印的还原号个数（带号，同 `fifths` 口径） */
  cancel?: number;
}

export interface Time {
  beats: number;
  beatType: number;
  /** `<time symbol>`：common / cut / single-number / normal */
  symbol?: string;
  /** 辅助拍号写在括号里（文本谱 `P: 4/4 ( 2/4 )`） */
  parenthesized?: boolean;
}

/** [五线谱] `<clef>` */
export interface Clef {
  sign: "G" | "F" | "C" | "percussion" | "TAB" | "none";
  line?: number;
  /** `<clef-octave-change>`：treble-8 那种 */
  octaveChange?: number;
  /** 多谱表时这个谱号属于第几谱表 */
  staff?: number;
}

/** [五线谱] `<transpose>`：移调乐器 */
export interface Transpose {
  diatonic?: number;
  chromatic: number;
  octaveChange?: number;
}

// ───────────────────────── 音高与时值 ─────────────────────────

/** 绝对音高（MusicXML 侧） */
export interface Pitch {
  step: "A" | "B" | "C" | "D" | "E" | "F" | "G";
  /** 半音升降，-2..2 */
  alter: number;
  /** MusicXML 八度，中央 C 所在八度为 4 */
  octave: number;
}

export type Accidental =
  | "sharp"
  | "flat"
  | "natural"
  | "double-sharp"
  | "double-flat";

/** 简谱度数（123 侧）。与 `Pitch` 并存、可互推（见 `helpers.ts`）。 */
export interface Degree {
  /** 唱名 0..7，`0` 是休止 */
  number: number;
  /** 八度点：正为高音点个数、负为低音点个数 */
  octaveShift: number;
  accidental?: Accidental;
}

/** MusicXML `<type>` */
export type NoteType =
  | "maxima" | "long" | "breve" | "whole" | "half" | "quarter"
  | "eighth" | "16th" | "32nd" | "64th" | "128th" | "256th";

/** 简谱来源（123/ABC/文本谱/`.jpwabc`/识别）的时值单位：一个四分音符 = 48 个 divisions。
 *  48 = 2⁴×3，到 32 分音符与三连音都是整数；只有 MusicXML 读进来的歌按各小节 `MeasureAttrs.divisions` 算。 */
export const SIMPLE_DIVISIONS = 48;

/** 时值。`divisions` 相对所在小节 `MeasureAttrs.divisions`（MusicXML 的算法）；简谱来源没有该字段，分母是 `SIMPLE_DIVISIONS`。 */
export interface Duration {
  divisions: number;
  /** 符号时值。倚音与无时值占位可缺省 */
  type?: NoteType;
  dots: number;
  /** `<time-modification>`：三连音等 */
  timeMod?: { actual: number; normal: number; normalType?: NoteType };
}

/** 符杠逐层状态。取值同 MusicXML `<beam>`。 */
export type BeamVal = "begin" | "continue" | "end" | "forward hook" | "backward hook";

// ───────────────────────── 和弦符号 / 歌词 / 记号 ─────────────────────────

/** 和弦符号 `<harmony>`。**500 首 MusicXML 100% 都有，共 12646 个**——
 *  旧的简谱输入树装不下，这是新模型存在的首要理由。 */
export interface Harmony {
  /** `alterLeft`：升降号印在字母**前面**（`<root-alter location="left">`，中文简谱的 `#Fm`、`bB`） */
  root: { step: string; alter: number; alterLeft?: boolean };
  /** `<kind>`：major / minor / dominant / major-seventh… */
  kind: string;
  /** 面上要印的原文（`<kind text=>`），如 "m7"、"Δ" */
  kindText?: string;
  bass?: { step: string; alter: number; alterLeft?: boolean };
  degrees?: { value: number; alter: number; type: "add" | "alter" | "subtract" }[];
  /** 整段和弦只有文字、解析不出结构时的原文兜底（识别结果常是这种） */
  text?: string;
  /** [五线谱] 字号（pt，`<root-step font-size>`；识别结果照原谱量的） */
  fontSize?: number;
  /** `<offset>`：相对所修饰音符起点的 divisions（增时线上的和弦由 `xmlproject.ts` 填） */
  offset?: number;
  /** [五线谱] `<kind use-symbols>` / `<kind parentheses-degrees>` */
  useSymbols?: boolean;
  parenthesesDegrees?: boolean;
  /** [五线谱] `<harmony staff>`（多谱表时挂在哪个谱表） */
  staff?: number;
  /** [五线谱] 见 `Chord.onset`。缺省 = 所挂元素的起点 */
  onset?: number;
  /** 替代和弦：双排和弦印在上排的那个，或 ABC `"G(Em)"` 括号里那个（`altInline`）。只印不奏；本和弦 `text` 为空串时只有上排 */
  alt?: Harmony;
  /** 替代和弦印在同一排、加括号（`G(Em)`）；缺省印成上下两排 */
  altInline?: boolean;
  /** 和弦指法图（MusicXML `<frame>`） */
  frame?: ChordFrame;
}

/** 和弦指法图，口径照 MusicXML `<frame>`：弦号从高音弦数起，`fret` 0 是空弦；没有 `FrameNote` 的弦不弹（画 ×） */
export interface ChordFrame {
  strings: number;
  /** 图上画几格 */
  frets: number;
  /** 图顶是第几品（缺省 1：顶上画琴枕粗线） */
  firstFret?: number;
  notes: FrameNote[];
}

export interface FrameNote {
  string: number;
  fret: number;
  fingering?: string;
  /** 横按：起点那根弦记 start、终点那根记 stop */
  barre?: "start" | "stop" | "continue";
}

export interface Lyric {
  /** 段号。MusicXML 的 `number`；123 里由 `w:` 的出现顺序定（第 1 条 `w:` 是第 1 段） */
  number: number;
  /** 段号区间的上界：`.jpwabc` 的 `W1-6:`、文本谱 `C1-2:` 用；单段时缺省。
   *  **123 不表达区间**（写出时逐段各抄一遍），所以这一项不会从 `.123` 读出来 */
  numberTo?: number;
  text: string;
  /** `<syllabic>`：single / begin / middle / end */
  syllabic?: "single" | "begin" | "middle" | "end";
  /** `<extend>`：续记号（一字多音），123 的 `_` */
  extend?: boolean;
  /** [五线谱] `<extend type>`。有 stop 的谱按起止两两配对，裸 `<extend/>` 不写（混排两种画法不同） */
  extendType?: "start" | "stop" | "continue";
  /** [五线谱] `<lyric number>` 不是纯数字时的原文（Sibelius 写 `part1verse1` / `chorus`）。
   *  `number` 是解析出的段号；混排按原文分段 */
  numberText?: string;
  /** [五线谱] `<lyric name>` */
  name?: string;
  /** [五线谱] `<lyric placement>`：`above` = 这一行词印在谱表上方（合唱谱两声部共用一行谱，上声部的词印在谱表上方） */
  placement?: "above" | "below";
  /** `<elision>`：一音多字的连接（123 的 `{多字}` / ABC 的 `~`） */
  elision?: string;
  /** 副歌：这一行词被多遍共用（`Lyric.refrain` 的对应物） */
  refrain?: boolean;
  /** 收尾标点。**并入前一字、不占音符格**（规则在 `crates/model/src/formats/abc/lyricpunct.rs`） */
  trailingPunctuation?: string;
  /** 印刷段号（`<1.>`）：印在该段歌词首字之前、**不占音符格**。语料 55.6% 这么写 */
  verseLabel?: string;
  /** 字前的标点（行首的 `《`、`（` 这类没有前字可并的）。
   *  **不能并进 `text`**——并进去会改变音节的字数，让 emit 的「多字并一格要包 `{}`」
   *  判断在往返中翻来覆去。 */
  leadingPunctuation?: string;
  /** 文本谱同一行曲下**同一段号出现多行歌词**（收尾改写）时，这个字属于 `Print.lyricLines` 的第几行。
   *  只在有歧义时写 */
  lineIndex?: number;
  source?: SourceSpan;
}

/** 音符上的各类记号 `<notations>` */
export interface Notations {
  /** accent / staccato / tenuto / marcato… */
  articulations?: string[];
  /** [五线谱] 奏法记号写明的上下（`<accent placement="below"/>`），键是 `articulations` 里的名字。没写的照通则（单声部印在符头一侧） */
  articPlacement?: Record<string, "above" | "below">;
  /** trill-mark / mordent / turn…（单音震音不在这里，见 `tremolo`） */
  ornaments?: string[];
  /** 单音震音的斜线道数 1–4（`<tremolo type="single">3</tremolo>`，123 的 `!///!`） */
  tremolo?: number;
  /** 全音符（没有符干）震音斜线的位置：`<tremolo default-x default-y>`，tenths；本仓按斜线那一摞的**墨迹中心**记，
   *  x 相对符头左缘、y 相对谱表顶线（向上为正）。原谱逐处手调过的（八段锦 Sibelius 分谱）照它画，没有就按通则 */
  tremoloPos?: { x: number; y: number };
  /** 双音震音（两音或两和弦之间的几道杠，`<tremolo type="start">`，123 / ABC 的 `!trem3!`）的起头那个，值是道数 1–4。
   *  MusicXML 形状按印的符号时值记（两个全音符）、`Duration.timeMod` 记 2:1；简谱形状与 ABC 直接记实际时值、不带这个比例 */
  tremoloStart?: number;
  /** 双音震音的收尾那个（`<tremolo type="stop">`），道数同起头 */
  tremoloStop?: number;
  /** [五线谱] `<technical>`。本轮留空 */
  technical?: string[];
  fermata?: boolean;
  /** [五线谱] `<fermata type="inverted">`：倒置延长记号（画在下方） */
  fermataInverted?: boolean;
  arpeggiate?: boolean;
  glissando?: boolean;
}

/** 简谱记号**原名**（文本谱的 `&xx`，`level` = 紧跟的 `+` 个数，抬高位置/区分变体）。
 *
 *  为什么不只存 `Notations`：简谱记号有六十来种，排版要照原名画、按 level 抬高，
 *  而 MusicXML 那一侧只认得其中一部分（fermata / 力度 / 跳转…）。所以两份并存：
 *  `ornaments` 是排版依据，`notations` / `Measure.directions` 是它的语义投影（导出、123 用）。 */
export interface SourceOrnament {
  name: string;
  level: number;
  /** 跳转字（Fine / D.C. / D.S.）写在小节线**下方**（诗歌本 `"ff:Fine"`）；缺省在上方（`"ffs:Fine"`、番茄 `&fine`）。
   *  此时 `level` 是往下再偏几层 */
  below?: boolean;
}

/** 文本谱里**夹在符号之间**、自己不占时值的东西，挂在紧随其后的那个符号上（行末的挂 `Measure.trailing`）。
 *
 *  - `boundary`：`~` 强制连进一拍 / `^` 强制切开，只影响减时线连断
 *  - `layer`：`{bz…}` 临时伴奏（上方小字一行）/ `{dsb…}` 临时多声部（并排块），
 *    内容是一段自带小节与记号的独立元素流，排在宿主符号处 */
export type InlineItem =
  | { kind: "boundary"; behavior: "join" | "split"; source?: SourceSpan }
  | { kind: "layer"; role: "accompaniment" | "voice"; measures: Measure[]; marks: Mark[]; source?: SourceSpan };

/** 挂在元素上的记号**在原文里的位置**。只给编辑用（可视化编辑选中、删除挂在音符上的记号），
 *  语义仍在 `harmony` / `notations` / `ornaments` / `sectionWord` 上，排版与写出端都不读它。
 *  一个记号一条；同名记号写了两次就是两条。 */
export interface AttachedSource {
  /** `harmony` 和弦名 · `deco` 装饰/记号（`!fermata!`、`&xx`）· `annotation` 段落词/注记 · `dynamic` 力度 */
  kind: "harmony" | "harmonyUpper" | "deco" | "annotation" | "dynamic";
  /** 记号名（装饰名、力度名；和弦名与注记为原文） */
  name: string;
  source: SourceSpan;
}

/** 换行/换页符号在原文里的位置（123/ABC 的 `$`、123 没写 `$` 的 `%%newpage`、`.jpwabc` 的 `$(…)`、文本谱的 `[fenye]`）。
 *  只给编辑用（可视化编辑显示、选中、删除换行符）；换行的语义仍在 `Print` / `lineBreakAfter` / `Part.endBreak`。 */
export interface BreakSource {
  page: boolean;
  /** 符号前面的最后一个元素（谱面上换行符画在它右边）；声部开头就换行时为 null */
  after: ElementId | null;
  source: SourceSpan;
}

// ───────────────────────── 元素 ─────────────────────────

/** 增时线（简谱的 `-`）。
 *
 *  **为什么它是独立可挂载的东西，而时值仍记在 `Chord.duration` 上**：
 *  语义上 `5 - -` 就是一个三拍音符（与 MusicXML 一致，所以时值归 `duration`），
 *  但简谱排版要逐条画，而且**和弦可以挂在增时线上**（语料实测 190 次，规范 §8.1）——
 *  所以每条增时线要有自己的 id 与挂载位。 */
export interface Sustain {
  id: ElementId;
  harmony?: Harmony;
  notations?: Notations;
  /** 见 `SourceOrnament` */
  ornaments?: SourceOrnament[];
  /** 增时线上方的注记（文本谱 `- "…"`） */
  sectionWord?: string;
  /** 是否跟歌词。缺省不跟；文本谱 `-@` 为 true */
  lyricAnchor?: boolean;
  /** `-@` 跟的那个字 */
  lyrics?: Lyric[];
  /** 见 `InlineItem` */
  before?: InlineItem[];
  /** **小节中间换行**：原文在这个和弦之后换行（`.jpwabc` 的 `$` 写在小节中间，弱起谱的乐句尾常这样）。
   *  只是印刷位置的提示：小节级的换行（下一小节的 `Measure.print`）照「这一小节之后」另记了一份，
   *  只认小节级换行的消费者（123/MusicXML 写出、排版行视图）不用管它；简谱排版引擎据此在原位换行。 */
  lineBreakAfter?: "system" | "page";
  /** 见 `AttachedSource` */
  attachedSources?: AttachedSource[];
  source?: SourceSpan;
}

/** 倚音信息 `<grace>` */
export interface GraceInfo {
  /** `<grace slash=>`：倚音符杠上的斜线 */
  slash?: boolean;
  stealTimePrevious?: number;
  stealTimeFollowing?: number;
  /** 后倚音（文本谱 `"hyy:…"` / `[h…]`）：排在主音**之后** */
  after?: boolean;
}

/** 休止信息。`<rest measure="yes">` 是整小节休止。 */
export interface RestInfo {
  measure?: boolean;
  /** 休止也可以定在某个音高上（`<rest><display-step>`） */
  displayPitch?: Pitch;
  /** 文本谱里休止符上带的八度点（`0'`，语料里真有），排版照画 */
  octaveShift?: number;
}

/** 一个时间位置上的内容：一个音、一组同时发声的音（和弦音）、或一个休止。
 *  容器式（与 `Score.Chord` / `MixedScore.MChord` 一致），便于把 MusicXML 的
 *  `<chord>` 标记聚合回同一时间点。 */
export interface Chord {
  kind: "chord";
  id: ElementId;
  /** 派生来的模型里，这个和弦在**源模型**里的 id：文本格式写成 MusicXML 再读回（五线谱 / 混排档的 `mixedDoc`）时由
   *  `<note id="jp…">` 带回来（`toxml.ts::ToXmlOptions.sourceIds`），五线谱与代码区靠它互相定位。其余来源没有 */
  srcId?: ElementId;
  /** 同时发声的音。休止时为空数组 */
  notes: Note[];
  /** 非空即休止 */
  rest?: RestInfo;
  /** 非空即倚音（倚音不占 `duration`） */
  grace?: GraceInfo;
  duration: Duration;
  /** 增时线，按出现顺序 */
  sustains?: Sustain[];
  voice: number;
  staff: number;
  /** 逐层符杠状态（减时线层数 = 数组长度） */
  beams?: BeamVal[];
  /** ABC 的**空白分组**落点：同号者在一条符杠下。由解析器按 ABC §4.7 的空白规则算出（123 不设，符杠按拍自动算） */
  beamGroup?: number;
  /** 和弦符号可挂在任意元素上（音符 / 休止 / 增时线 / 占位符）——规范 §8.1 的四种锚定 */
  harmony?: Harmony;
  /** 同一个音前面连着的**后续**和弦（MusicXML 一个 `<note>` 前多个 `<harmony>`，后面的带 `offset` 落在长音中间）。
   *  简谱侧没有这个位置：进简谱形状时挂到对应的增时线上（`jianpuproject.ts`） */
  laterHarmonies?: Harmony[];
  lyrics?: Lyric[];
  notations?: Notations;
  /** 段落词（「（副歌）」这类印在谱上的提示）。同一个音上几条分行印的按换行隔开、先写的在上
   *  （ABC §4.19 连写的注记，MusicXML 同一拍上的几条 `<words>`） */
  sectionWord?: string;
  /** 印在音下方的注记（123 / ABC `"_…"`、MusicXML `<words placement="below">`）。段落词那一路不看它；几条按换行隔开、先写的在上 */
  sectionWordBelow?: string;
  /** 节奏音符：**有声但无音高**（文本谱的 `X` / 番茄的 `9`）。
   *  与休止不同（休止无声），也与不可见休止 `x` 不同（那个无声）。123 写成 `X`。 */
  rhythm?: boolean;
  /** `print-object="no"`：不可见 */
  printObject?: boolean;
  /** 多声部文本谱里**不占时值的占位**（隐藏休止 `8`/`9`：别的声部字比这一声部的音多时垫一格，见 `fromfanqie.ts::markPlaceholders`）。
   *  `duration` 照旧按占一拍记（123 写出、五线谱投影不认这一位）；排版对拍位与试听不算它自己那一拍，
   *  它身上的增时线延的是前一个音。 */
  placeholder?: boolean;
  /** 是否参与歌词对位。**缺省 = 非休止**；只在与缺省不同时写（文本谱的 `0@`、隐藏休止 `8`/`9`） */
  lyricAnchor?: boolean;
  /** 见 `SourceOrnament` */
  ornaments?: SourceOrnament[];
  /** **承接前音的延长**：小节线/换行之后开头的增时线（文本谱 `5 - | - -`）。
   *  这个和弦本身印成一条增时线、不印符头，音高照抄前音——只为文本谱排版无损而留。
   *  **不需要支持**别的表达：123 写出端跳过它，导出 MusicXML 按普通音符写（不补 tie） */
  continued?: boolean;
  /** 见 `InlineItem` */
  before?: InlineItem[];
  /** **小节中间换行**：原文在这个和弦之后换行（`.jpwabc` 的 `$` 写在小节中间，弱起谱的乐句尾常这样）。
   *  只是印刷位置的提示：小节级的换行（下一小节的 `Measure.print`）照「这一小节之后」另记了一份，
   *  只认小节级换行的消费者（123/MusicXML 写出、排版行视图）不用管它；简谱排版引擎据此在原位换行。 */
  lineBreakAfter?: "system" | "page";
  /** [五线谱] `<cue/>`：提示音（不发声的小音符） */
  cue?: boolean;
  /** [五线谱] `<type size>`：cue / grace-cue / large… */
  typeSize?: string;
  /** [五线谱] 小节内起点（divisions）：MusicXML 靠 `<backup>`/`<forward>` 挪游标，多声部同一小节里各声部从头排。
   *  **缺省 = 前一个元素的终点**（首个元素为 0）；只在与缺省不同时写。`toxml.ts` 按它补回 `<backup>`/`<forward>` */
  onset?: number;
  /** 见 `AttachedSource` */
  attachedSources?: AttachedSource[];
  source?: SourceSpan;
}

/** 单个音。音高两侧并存：`pitch` 给五线谱、`degree` 给简谱，由 `helpers.ts` 互推。 */
export interface Note {
  pitch?: Pitch;
  degree?: Degree;
  /** 面上要印的临时记号（与 `pitch.alter` 不同：alter 是音高，这个是**是否画出来**） */
  accidental?: Accidental;
  /** [五线谱] `<accidental parentheses="yes">` */
  accidentalParentheses?: boolean;
  /** 延音线。跨小节、跨行都靠它 */
  tie?: { start?: boolean; stop?: boolean };
  /** [五线谱] `<notehead>` */
  notehead?: string;
  /** [五线谱] 节奏音符（`Chord.rhythm`）的这个音画在谱表哪个位置（`<unpitched><display-step/octave>`）。
   *  打击乐谱上一个和弦里可以叠几个（小钗 m91：钹与鼓同时），每个各是一个音；简谱来源的节奏音符 `notes` 为空 */
  unpitched?: { step?: Pitch["step"]; octave?: number };
  /** [五线谱] 这个音自己的 `<type size>`（和弦里单个音画小，如「上方音画小」）。首音的另记在 `Chord.typeSize` */
  typeSize?: string;
  /** 弦乐器上这个音的弦、品与技巧（声部带 `Part.strings` 时才有意义；口径见 Rust `doc.rs::TabNote`） */
  tab?: TabNote;
}

/** 一个音在弦乐器上的按法。弦号从高音弦数起（1 = 最细那根），品相对变调夹数 */
export interface TabNote {
  string: number;
  fret: number;
  /** 弦品是读入时照写的，不是自动指法算的 */
  explicit?: boolean;
  techniques?: Technique[];
}

/** 弦乐器演奏技巧（名字对齐 MusicXML `<technical>`） */
export type TechKind =
  | "hammer-on" | "pull-off" | "slide" | "bend" | "tap" | "harmonic" | "artificial-harmonic" | "palm-mute" | "let-ring"
  | "vibrato" | "wide-vibrato" | "ghost" | "dead" | "slap" | "pop" | "tremolo-picking" | "whammy" | "stroke-up" | "stroke-down"
  | "fingering" | "pluck";

export interface Technique {
  kind: TechKind;
  span?: "start" | "stop" | "continue";
  /** 推弦最高处的半音数 */
  value?: number;
  pre?: boolean;
  release?: boolean;
  /** 推弦曲线：`pos` 在音长里的位置（0–1），`value` 半音数 */
  points?: { pos: number; value: number }[];
  slide?: "shift" | "legato" | "in-below" | "in-above" | "out-down" | "out-up";
  text?: string;
}

/** 无时值占位 `y` 与不可见休止 `x`。
 *
 *  - `y`：**不占时间**，专供挂和弦与记号——这是规范 §8.1「和弦完全没有对位音符」
 *    （小节起始、跨行延音、只有和弦的前奏/间奏，语料实测 72 次）的承载处。沿用 ABC 的 spacer。
 *  - `x`：**占**时值的不可见休止，对应文本谱的隐藏休止 `8`（跟词）/ `9`（诗歌本，不跟词）。 */
export interface Space {
  kind: "space";
  id: ElementId;
  spacer: "y" | "x";
  /** `y` 无时值；`x` 有 */
  duration?: Duration;
  /** 逐层符杠（`x` 也能带减时线：`x_`） */
  beams?: BeamVal[];
  voice: number;
  staff: number;
  harmony?: Harmony;
  lyrics?: Lyric[];
  notations?: Notations;
  /** [五线谱] 见 `Chord.onset`（`y` 不占时值，只标位置） */
  onset?: number;
  /** 见 `AttachedSource` */
  attachedSources?: AttachedSource[];
  source?: SourceSpan;
}

export type Element = Chord | Space;

// ───────────────────────── 小节 ─────────────────────────

/** 小节线样式。取值同 MusicXML `<bar-style>`，与 `score/enums.ts::BarStyle` 可直接互转。 */
export type BarStyle =
  | "regular" | "dotted" | "dashed" | "heavy"
  | "light-light" | "light-heavy" | "heavy-light" | "heavy-heavy"
  | "tick" | "short" | "none";

/** 房号 `<ending>`。
 *  **`text` 存原文**：排版要照原文画（语料里有 "1, 2" 带逗号、"1.-3." 带区间这些写法，
 *  `line-check` 的 V5 判据就卡在这儿）。 */
export interface Ending {
  numbers: number[];
  text?: string;
  type: "start" | "stop" | "discontinue";
  /** 抬高级别（文本谱 `[+1`），挂在 start 上 */
  level?: number;
  /** 跨行时后续各行那一段的抬高级别（文本谱续行会重新编 level），挂在 start 上 */
  continuationLevels?: number[];
  /** 文本谱把 `[` 写在**上一行行尾**（最后一根小节线之后）：上一行留一段空的起头。挂在 start 上 */
  leadInPreviousLine?: boolean;
  /** 文本谱房号起点相对「该小节第一个符号」的偏移（写在前一根小节线上为 -1）。挂在 start 上 */
  startOffset?: number;
  /** 文本谱房号终点相对「该小节最后一个符号（含右小节线）」的偏移。挂在 stop 上 */
  endOffset?: number;
  /** start 与 stop 的配对号。文本谱解析器会留下跨行永不收口的房号、与后面的房号**重叠**，按先后配不对 */
  pair?: number;
  /** 行尾起头、但后面**再没有续行**接上的房号（解析器留下的）：挂在本行末小节一条无样式的右线上，只画那段空起头 */
  danglingLead?: boolean;
  /** 原文没写房号文字（`numbers` 是缺省补的 1），排版不印数字。挂在 start 上 */
  captionless?: boolean;
  /** 起止倒置的空房号（原文 `[1` 紧跟着就收了）：只有 start，不画线段。挂在 start 上 */
  collapsed?: boolean;
  /** [五线谱] `<ending print-object="no">`：只记遍次、不画 */
  printObject?: boolean;
}

export interface Barline {
  location: "left" | "right" | "middle";
  style?: BarStyle;
  /** `|:` / `:|` */
  repeat?: "forward" | "backward";
  /** 反复次数（`|::` 唱三遍） */
  repeatTimes?: number;
  ending?: Ending;
  /** 小节线上的跳转记号：segno / coda / fine / D.C. / D.S.（123 的 `!xx!`） */
  jump?: string;
  /** 文本谱 `:|:`（左右都反复）：`repeat` 记 backward，这一位补上 forward */
  alsoForward?: boolean;
  /** 不显形**也不占宽**（文本谱 `|/`）。`style: "none"` 单独出现是不显形但占宽（`|*`） */
  noWidth?: boolean;
  /** 小节线上的记号原名（`&fine` `&dc` `&ds` `&sbf`…），见 `SourceOrnament` */
  ornaments?: SourceOrnament[];
  /** 小节线上标注的临时拍号（文本谱 `"p:3/4"`），自下一小节起生效 */
  time?: Time;
  /** 小节线上的注记文字 */
  annotation?: string;
  /** 见 `InlineItem` */
  before?: InlineItem[];
  /** **小节中间换行**：原文在这个和弦之后换行（`.jpwabc` 的 `$` 写在小节中间，弱起谱的乐句尾常这样）。
   *  只是印刷位置的提示：小节级的换行（下一小节的 `Measure.print`）照「这一小节之后」另记了一份，
   *  只认小节级换行的消费者（123/MusicXML 写出、排版行视图）不用管它；简谱排版引擎据此在原位换行。 */
  lineBreakAfter?: "system" | "page";
  /** `location === "middle"` 时：它排在本小节第几个元素之后。
   *  不可见小节线 `[|]` 常落在小节中间，丢了位置就会把两个小节并成一个 */
  afterElements?: number;
  source?: SourceSpan;
}

export interface MeasureAttrs {
  divisions?: number;
  key?: Key;
  time?: Time;
  /** [五线谱] */
  clefs?: Clef[];
  /** [五线谱] 本小节起的谱表数 */
  staves?: number;
  /** [五线谱] */
  transpose?: Transpose;
  /** 多小节休止：从本小节起 n 个整小节休止合成一个印（`<measure-style><multiple-rest>`，123 的 `Zn`）。
   *  后面那 n−1 个小节照样在 `measures` 里（各一个整小节休止），只是谱面上并进这一个 */
  multiRest?: number;
}

/** `<direction>`：挂在小节某个时间点上的指示。 */
export interface Direction {
  /** 相对小节起点的 divisions 偏移 */
  offset?: number;
  /** 它排在本小节第几个元素之后（MusicXML 源里 `<direction>` 前面有几个音符，同 `Barline.afterElements`）。
   *  缺省 = 小节开头。`<direction>` 的拍位就是游标当时的位置：`Fine` / `D.S.` / segno 常写在小节末尾，
   *  丢了它，演唱顺序的跳转落点（segno/coda 的小节内位置）和写回的位置都不对 */
  afterElements?: number;
  /** dynamics / wedge / words / metronome / segno / coda / pedal / octave-shift / rehearsal；
   *  `sound` 是小节级的 `<sound>`（不在 `<direction>` 里，只有 `sound`；`<swing>` 等子元素在表层） */
  type: string;
  /** 力度名（`f` / `mf`…）或文字内容 */
  text?: string;
  /** `<metronome>`：♩=76。`perMinuteText` 是 `<per-minute>` 不是纯数字时的原文（「132 温馨、期盼的」）；
   *  `parentheses` 是 `<metronome parentheses="yes">`，谱面印成「(♩ = 82)」 */
  tempo?: { beatUnit?: NoteType; beatUnitDot?: boolean; perMinute?: number; perMinuteText?: string; parentheses?: boolean };
  /** wedge / pedal / octave-shift 的起止，与 `Mark` 配对用 */
  spanType?: "start" | "stop" | "continue";
  /** `<wedge type>`：crescendo / diminuendo */
  wedgeType?: "crescendo" | "diminuendo";
  /** `<octave-shift>` 起点的 `type` 与 `size`：down = 记谱比实际低（8va，印在谱上方）、up = 8vb；size 8 / 15 */
  shift?: { dir: "up" | "down"; size: number };
  /** 上方还是下方 */
  placement?: "above" | "below";
  /** `<sound>` 的播放语义：dacapo / dalsegno / fine / segno / coda / tempo */
  sound?: { dacapo?: boolean; dalsegno?: string; fine?: boolean; segno?: string; coda?: string; tocoda?: string; tempo?: number };
  voice?: number;
  staff?: number;
  /** [五线谱] `<pedal line>` */
  line?: boolean;
  /** [五线谱] 同一 `<direction>` 里其余的子元素（多行诗文写成几个 `<words>`），字段口径同上 */
  more?: DirectionPart[];
  /** [五线谱] 见 `Chord.onset`。缺省 = 它前面那个元素的终点（`afterElements` 为 0 时是 0） */
  onset?: number;
  source?: SourceSpan;
}

/** `Direction.more` 的一项：`<direction-type>` 下的一个子元素。 */
export type DirectionPart = Pick<
  Direction,
  "type" | "text" | "tempo" | "spanType" | "wedgeType" | "line" | "shift"
>;

/** `<print>`：版面指示。123 的 `$`（换行）/ `%%newpage`（换页）落在这里。
 *
 *  **口径与 MusicXML 一致：`newSystem`/`newPage` 表示「本小节起新系统/新页」**。
 *  源码里的 `$` 写在小节**之后**，解析器按「之后」收集、收尾时经
 *  `helpers.ts::breaksAfterToStart` 统一翻成这个口径；写出端反向翻回去。
 *  以前 123/文本谱/`.jpwabc` 那几路记「之后」、MusicXML 那一路记「起」，两套混用会把行结构错开一小节。
 *  声部最后一小节之后的换行没有「下一小节」可挂，记在 `Part.endBreak`。 */
export interface Print {
  newSystem?: boolean;
  newPage?: boolean;
  /** 本系统是全曲第几个系统（0 基）。文本谱**一组不一定含全部声部**，多声部时靠它把各声部的行对回同一组（各声部共用的时间轴，`dolce-model::timeaxis`） */
  system?: number;
  /** 印在本系统上方的说明文字行（文本谱 `W:`）。挂在该系统第一个声部的首小节 */
  texts?: string[];
  /** 本行的声部名（文本谱每行都可以写 `Q1<女高>`）；`Part.name` 只是第一行的 */
  caption?: string;
  /** 文本谱 `Q!:` / `Q-:` / `Q+:` 的后缀原文（语义未明，保留） */
  variant?: "!" | "-" | "+";
  /** 本行挂的歌词行版式：段号区间、印刷段号、段号与字的间隙、联合括号、音节个数。
   *  字本身挂在各元素的 `lyrics` 上；这里只记「行」这一级才有的东西，排版要原样还原 */
  lyricLines?: LyricLineInfo[];
  /** 文本谱 `Q` 行本身在原文的区间。**只给改写原文的**（乐句重排 `fanqie/relayout.ts`）：它按行号取原文、按列号切 */
  source?: SourceSpan;
  /** 与 `texts` 平行：各条 `W:` 行的原文区间（用途同 `source`） */
  textSources?: SourceSpan[];
}

/** 见 `Print.lyricLines` */
export interface LyricLineInfo {
  verseFrom: number;
  verseTo: number;
  annotation?: string;
  /** 段号与歌词之间的间隙（字宽百分比，文本谱 `%50`） */
  annotationGap: number;
  joinBrace?: boolean;
  /** 原文里这一行有几个音节（含空音节）。多于对位格时多出的排版不用 */
  count: number;
  /** 歌词行本身在原文的区间（用途同 `Print.source`） */
  source?: SourceSpan;
  /** 与原文音节平行（`count` 个）：各音节的原文区间。**跳词符 `@` 与超出对位格的音节**不挂在元素上，
   *  区间只有这里有——乐句重排按音节切原文要它们 */
  sources?: SourceSpan[];
}

export interface Measure {
  /** 小节号**原文**——可能是 "12a" 这种，不能当数字存 */
  number: string;
  /** [五线谱] `<measure implicit="yes">`：弱起等不计小节号的小节 */
  implicit?: boolean;
  /** [五线谱] 小节时长（divisions）。**只在比元素的最远终点更长时写**：`<forward>` 撑出来的空拍（赞美之泉 016 末尾的 `<forward>`） */
  duration?: number;
  /** 本小节**第一个元素之前**的属性（多个 `<attributes>` 合并） */
  attrs?: MeasureAttrs;
  /** [五线谱] 小节中间的 `<attributes>`（合唱谱在小节中间换谱号），位置口径同 `Direction.afterElements` / `onset`。
   *  **简谱侧只看 `attrs`**：小节中间转调/转拍号（语料 0 例）那一侧不认 */
  laterAttrs?: { afterElements: number; onset?: number; attrs: MeasureAttrs }[];
  /** 按时间序。MusicXML 的 `<backup>`/`<forward>` 解析成各 `voice` 分轨后消失 */
  elements: Element[];
  /** 左右小节线都在这里，按 `location` 区分 */
  barlines?: Barline[];
  directions?: Direction[];
  print?: Print;
  /** 行末（最后一个符号之后）的 `InlineItem` */
  trailing?: InlineItem[];
  source?: SourceSpan;
}

export interface Part {
  /** `<score-part id>` */
  id: string;
  name?: string;
  abbrev?: string;
  /** 声部名的字号（pt，`<part-name font-size>`；识别结果照原谱量的） */
  nameSize?: number;
  /** [五线谱] 多谱表（钢琴谱） */
  staffCount?: number;
  /** 123 / ABC 的 `V:n part=m`：这个声部其实是声部 `m` 的下一条谱表（钢琴大谱表的左手）。值是那个声部的 id。
   *  写 MusicXML 时并回去成 `<staves>`（`dolce-model::staves::merge_staff_parts`），写 ABC 家族时反过来拆（`split_staves`） */
  staffOf?: string;
  measures: Measure[];
  /** 最后一小节**之后**的换行/换页（123 行末的 `$`）。见 `Print` 的口径说明 */
  endBreak?: "system" | "page";
  /** 见 `BreakSource`，按原文顺序 */
  breakSources?: BreakSource[];
  /** Muse `.jcx` 的 `V:` 声明里 style 与名字以外的参数原文（`ins=1 vol=100 brk=3`，播放乐器、音量、括号…）：
   *  模型不用它，只为写回 `.jcx` 时照写，不然打开再存一遍 Muse 那边的设置就没了 */
  museAttrs?: string;
  /** 弦乐器（吉他、贝斯、尤克里里…）：调弦、变调夹、六线谱怎么显示。有它才排六线谱 */
  strings?: StringedInstrument;
}

/** 弦乐器声部的乐器信息。`tuning` 从高音弦排起、记实际发音的音高 */
export interface StringedInstrument {
  tuning: Pitch[];
  /** 变调夹夹在第几品（六线谱上的品位相对变调夹记） */
  capo?: number;
  /** 指板品数（缺省 24） */
  frets?: number;
  /** 只五线谱 / 只六线谱 / 五线谱下挂六线谱 */
  display: "standard" | "tab" | "both";
  /** 乐器名（`guitar` / `bass` / `ukulele`…） */
  instrument?: string;
  /** 六线谱下方的说明文字（`%T` 换成调弦） */
  label?: string;
  /** 纯六线谱画节奏符干、符杠 */
  tabRhythm?: boolean;
  /** 不画六线谱开头的「TAB」谱号 */
  hideTabClef?: boolean;
}

// ───────────────────────── 跨元素的东西 ─────────────────────────

export type MarkType =
  | "slur"
  | "tied"
  | "tuplet"
  | "wedge"
  | "pedal"
  | "octaveShift"
  | "lyricExtend";

/** 跨元素的记号。**用元素 id 配对**，不用数组下标区间——
 *  `FanqieDoc` 那种下标区间插一个元素就全错。 */
export interface Mark {
  type: MarkType;
  /** MusicXML 的 `number` 属性：同类记号重叠时靠它配对 */
  number?: number;
  start: ElementId;
  end: ElementId;
  /** [五线谱] 起止写在和弦的第几个音上（`Chord.notes` 下标；缺省 0）。混排的弧按这个音定端点 */
  startNote?: number;
  endNote?: number;
  /** 嵌套层级（简谱的双弧 / 房号抬高） */
  level?: number;
  placement?: "above" | "below";
  /** [五线谱] `<slur orientation>`：Sibelius 导出只写它不写 `placement`；`<tied orientation>`（识别稿给连音线写方向用它）同此 */
  orientation?: "over" | "under";
  /** [五线谱] `<tuplet bracket>` */
  bracket?: boolean;
  /** 虚线弧（ABC 的 `.(cde)`，规范自称多段歌词时有用） */
  dashed?: boolean;
  /** 渐强/渐弱（`type === "wedge"` 时） */
  wedgeType?: "crescendo" | "diminuendo";
  /** 跨行时后续各行那一段的 level（文本谱续行会重新编号，见过 3 → 1） */
  continuationLevels?: number[];
  /** 文本谱记号起点写在小节线/`~`/夹层上（`[|](5`）：原起点在 `start` 那个符号之前第几个位置。
   *  **不能归并到最近的音符**——旧简谱引擎只在音符上认端点，落在小节线上的端点等于没收口，弧会接到下一行 */
  startLead?: number;
  /** 同上，终点写在 `end` 那个符号之后第几个位置（`(5_ [|]`） */
  endTrail?: number;
  /** 起止倒置的空记号（文本谱 `(` 写在行末最后一个符号之后、本行就收了）：`start`=`end`=那个符号，排版不画 */
  collapsed?: boolean;
  /** 起点写在**上一行行尾**（最后一个符号之后）：上一行留一段空的起头，`start` 是续行的首个符号 */
  leadInPreviousLine?: boolean;
  /** `leadInPreviousLine` 时，上一行那段起头离行尾差几个位置（写在最后一根小节线上为 1） */
  leadBack?: number;
  /** 三连音等的显示数字 */
  tupletActual?: number;
  tupletNormal?: number;
  /** 跨行时的续接标记：排版要在行末/行首画半条 */
  continuesToNext?: boolean;
  continuesFromPrevious?: boolean;
  source?: SourceSpan;
  /** 起止符号各自在原文里的位置（`(` 与 `)`）。只给编辑用：去掉一条弧要成对删掉两个符号。
   *  （ABC 的 tie 不是 `Mark`、记在 `Note.tie` 上，它的 `-` 紧跟音符 token，编辑侧就地找） */
  openSource?: SourceSpan;
  closeSource?: SourceSpan;
}

/** 演唱顺序的一遍。← `.jpwabc` 的 `.Repeat` 段（只读的旧扩展）。
 *
 *  别的格式都装不下：MusicXML 的 `<ending>` 只能整小节，123 / ABC 只有段落顺序 `P:`，转过去走保存前丢失提示。 */
export interface PlayPass {
  /** 起止小节（1 基，与 `.Repeat` 原文一致） */
  fromMeasure: number;
  toMeasure: number;
  /** skip：从该小节第 n 个音符接入（`.Repeat` 的 `11.2-`）。引用元素 id，解析期解析 */
  fromElement?: ElementId;
  /** limit：只唱到该小节第 n 个音符（`.Repeat` 的 `-20.1`） */
  toElement?: ElementId;
  /** 这一遍配第几段歌词。**可以不等于遍序**——语料里 6 首是非顺序映射 */
  verse?: number;
  /** 这一遍唱完换页（`.Repeat` 的 `P` 后缀）。投影档逐遍成页时用 */
  pageBreakAfter?: boolean;
  /** 这一项第一个、最后一个和弦。投影与读回 MusicXML 后小节会拆会并，小节号对不上，那条路靠它们定位（`dolce-model::sections::anchor_play_order`） */
  fromAnchor?: ElementId;
  toAnchor?: ElementId;
}

/** 逐遍演唱顺序的一遍（123 `%%sing`，一行一遍）：按次序唱哪几段、配第几段词。只管顺序，断行换页写在版面里（`Song.layouts`）。
 *  段是曲内段落标记 `[P:x]` 切出来的（`sectionMarks`，同名多处拼成一段），演唱顺序用到时才按标记位置展开（crates/model/src/play `playorder::sing_play_order`），
 *  所以改了谱面也不失效。 */
export interface SingPass {
  items: { section: string; /** 配第几条 `w:`（段内计，同 `P:`），缺省 1 */ verse?: number }[];
}

/** 版面（123 `%%layout`，规范 §9.1）：内置四档（投影 / 简谱 / 五线谱 / 混排）或带 `base` 的自定义版面。同 Rust `LayoutSpec` */
export interface LayoutSpec {
  /** 规范名：内置版面用中文名 */
  name: string;
  base?: string;
  /** `source` / `phrase` / `bars:N` / `fill` / `auto` */
  linebreak?: string;
  rows?: number;
  pairPages?: boolean;
  noIntro?: boolean;
  paper?: string;
  pageOrientation?: string;
  noteSize?: number;
  style?: string;
  /** 写明的断点：段 `section` 第 `nth` 次出现之后换行 / 换页，`pass` 限定第几遍 */
  breaks?: { pass?: number; section: string; nth?: number; page?: boolean }[];
  passes?: { pass: number; rows?: number }[];
}

/** 样式引用。← 123 的 `I:style` 与 inline `[I:style …]`。
 *  样式**本体**在独立样式表里，见 `docs/样式机制.md`；这里只存引用与局部覆盖。 */
export interface StyleRef {
  /** 样式表文件名 */
  sheetRef?: string;
  /** 曲内局部覆盖：`role=lyric size=0.92em` 这类键值 */
  inline?: { role?: string; props: Record<string, string>; scope?: ElementId }[];
  /** 文档内的版面指令原文（文本谱的 `FontSize:` / `Margin:` / `Space:` / `Off:`），交样式层解释 */
  raw?: { key: string; value: string }[];
}

/** 扩展 meta：键 → 值列表（单值一项，多行/多标签多项）。**扩数据项只加注册表**（`model/metakeys.ts`），
 *  不改这里的类型；不在表里的键照样保存、往返（MusicXML `<miscellaneous-field>` / 123 `I:meta`）。
 *  排版器要算的字段（标题、词曲、调号拍号）仍强类型，不进这里。见 `docs/样式机制.md` §9。 */
export type SongMeta = Record<string, string[]>;

/** 页眉页脚文字（文本谱的 `XL/XR/TL/TR/BL/BC/BR`）。
 *  MusicXML 侧没有对应物，导出时只能落进 `<credit>`。 */
export interface PageText {
  indexLeft?: string;
  indexRight?: string;
  topLeft: string[];
  topRight: string[];
  bottomLeft: string[];
  bottomCenter: string[];
  bottomRight: string[];
}

// ───────────────────────── 顶层 ─────────────────────────

/** 一首歌。多曲文件（123 的 tunebook、文本谱的 `-----` 分曲）是 `ScoreDoc.songs` 多项。 */
export interface Song {
  work: Work;
  identification?: Identification;
  credits?: Credit[];
  /** 首调号与拍号的初值（曲中变更走 `Measure.attrs`） */
  key?: Key;
  time?: Time;
  /** 头部的其余拍号（文本谱 `P: 4/4 3/4`，第一个在 `time`） */
  extraTimes?: Time[];
  /** 拍号后面印着的说明文字（「混合拍」）。文本谱有谱方言的调号行、123 的 `M:` 都写得下；
   *  当前只在源格式之间往返，简谱排版还不画它。 */
  timeNote?: string;
  /** 速度：数字为 BPM，字符串为文字术语（「欢快地」）。两者可并存 */
  tempos?: (number | string)[];
  /** `tempos` 里数字速度的拍单位（附点四分 `♩.=60` 为 3/8，同 ABC `Q:3/8=60`）。缺省即四分 1/4。
   *  `.jpwabc` 与文本谱写不下拍单位，写出时换成四分等值（`model/jianpu.ts::quarterTempos`）。 */
  tempoBeat?: { num: number; den: number };
  /** [五线谱] */
  defaults?: Defaults;
  /** [五线谱] */
  partGroups?: PartGroup[];
  parts: Part[];
  marks: Mark[];
  playOrder?: PlayPass[];
  /** 逐遍演唱顺序（123 `%%sing`）：写了就投影档、试听都照它逐遍逐行走，不再按反复与遍次推断（优先于 `playOrder`、`sectionOrder`） */
  singOrder?: SingPass[];
  /** 各版面的断行、分页与纸（123 `%%layout`） */
  layouts?: LayoutSpec[];
  /** 头部 `P:` 的段落顺序（ABC §3.1.9）：`text` 原文照写回，`seq` 展开后的段落名（写错了为空，退回按谱面推） */
  sectionOrder?: { text: string; seq: string[] };
  /** 曲内 `P:A` / `[P:A]` 的段落标记：`before` 是标记后第一个非倚音和弦 */
  sectionMarks?: { name: string; before: ElementId }[];
  style?: StyleRef;
  pageText?: PageText;
  /** 无前缀的自由文字行（注记、勘误、版权说明） */
  remarks?: string[];
  /** Muse `.jcx` 自己的排版参数行（`%%vocalfont "黑体" 17.1`，`%%` 之后的原文）。
   *  与本项目的版面指令（`style.raw`）不是一套，**不交样式层解释**、也不往别的格式写，只为写回 `.jcx` 时照写 */
  museDirectives?: string[];
  /** 扩展 meta（英文标题、经文、标签、分类…）。键见 `model/metakeys.ts`，读写走那里的 `getMeta`/`setMeta`。 */
  meta?: SongMeta;
  source?: SourceSpan;
}

export interface ScoreDoc {
  /** 产出它的源格式，用于诊断与导出默认 */
  sourceFormat: "123" | "abc" | "musicxml" | "jpwabc" | "fanqie" | "omr" | "jly" | "jcx";
  /** 文本谱方言（`fanqie/dialect.ts::Dialect`）。排版取度量用 */
  fanqieDialect?: string;
  /** 源文本（有的话）。点选定位要回指原文 */
  source?: string;
  songs: Song[];
  diagnostics: Diagnostic[];
}
