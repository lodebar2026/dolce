// 文本谱（番茄简谱 / 诗歌本文本谱）的抽象语法树。
//
// 每个节点都带 `source` 源码区间——语法高亮、谱面点选定位、诊断报错全靠它。
//
// 时值用 `duration` 表示**分母**（4=四分音符，8=八分，16=十六分……），与番茄脚本里
// 「一条减时线 = 时值减半」直接对应；`dots` 是附点个数。转 MusicXML 时再换算成
// divisions（见 toxml.ts）。

import type { Dialect } from "../fanqie/dialect";
import type { ModelMsg } from "../model/msg";
import { Fraction } from "../common/fraction";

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
  /** 机器可读的短代码，如 "unknown-command" */
  code: string;
  /** 给人看的提示：键与参数，显示时按界面语言出字 */
  msg: ModelMsg;
  source: SourceSpan;
}

export interface Meter {
  numerator: number;
  denominator: number;
  /** 辅助拍号写在括号里：`P: 4/4 ( 2/4 )` */
  parenthesized: boolean;
}

/** 数字为每分钟拍数；字符串为文字速度术语（「欢快的」）。两者可并存。 */
export type Tempo = number | string;

export interface Metadata {
  /** 番茄 `V:` */
  version?: string;
  /** 番茄 `B:` / 有谱 `T:`；第一条为主标题，其余为副标题 */
  titles: string[];
  /** 番茄/有谱 `Z:` */
  authors: string[];
  /** 题下经文（及出处）。文本谱原文没有这个字段（不做语义猜测）；123/ABC/MusicXML 投影过来时由 `Song.meta` 给（`jianpu/slots.ts`） */
  scripture?: string[];
  /** 调号，如 `C` `bE` `#F` */
  mode?: string;
  /** 主音唱名：`1=D` 省略；`6=c` 记 "6"（小调写法） */
  tonic?: string;
  /** 无前缀的自由文字行（注记、勘误等） */
  remarks: string[];
  meters: Meter[];
  /** 有谱调号行上拍号后面跟着的说明文字（`1=C3/4 4/4 混合拍`）。 */
  timeNote?: string;
  tempos: Tempo[];
  /** 印在调号拍号下一行的速度记号（`♩=144`）：123 / MusicXML 来源的曲首速度；文本谱自己的 `J:` 数字不印 */
  tempoMark?: string;
  /** 有谱 `XL:` `XR:` 序号 */
  indexLeft?: string;
  indexRight?: string;
  /** 有谱 `TL:` `TR:`：与标题同高的左/右文字 */
  topLeft: string[];
  topRight: string[];
  /** 有谱 `BL:` `BC:` `BR:`：页脚左/中/右 */
  bottomLeft: string[];
  bottomCenter: string[];
  bottomRight: string[];
  /** 有谱 `FontSize:` / `Margin:` 原文，交给 metrics 解释 */
  fontSizes: string[];
  margins: string[];
  /** 其余版面指令原文，如 `Space: qu=10`、`Off: hx;` */
  options: Array<{ key: string; value: string }>;
}

export type Accidental = "sharp" | "flat" | "natural" | "double-sharp" | "double-flat";

/** `&xx` 记号。`level` 是紧跟的 `+` 个数（番茄用它抬高记号位置 / 区分波音颤音变体）。 */
export interface Ornament {
  name: string;
  level: number;
  source: SourceSpan;
  /** 同 `SourceOrnament.below` */
  below?: boolean;
}

export interface NoteElement {
  kind: "note";
  /** 0=休止，1–7=唱名，9=节奏音符（仅番茄；有谱的节奏音符是字母 X） */
  pitch: 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 9;
  sound: "note" | "rest" | "rhythm";
  /** 隐藏音符：占位不显形。番茄 `8`；有谱 `8`（跟词）/ `9`（不跟词） */
  hidden: boolean;
  /** 不占时值的占位（多声部里垫歌词格的隐藏休止，`doc.ts::Chord.placeholder`）：对拍位时不算它这一拍 */
  placeholder?: true;
  /** 隐藏音符是否仍参与歌词对位。有谱 `9` 为 false，其余隐藏音符为 true。 */
  lyricAnchor: boolean;
  /** 正数为高八度点个数，负数为低八度点 */
  octave: number;
  /** 时值分母：4=四分，8=八分…… */
  duration: number;
  dots: number;
  accidental?: Accidental;
  ornaments: Ornament[];
  graceBefore: NoteElement[];
  graceAfter: NoteElement[];
  /** 和音：叠在这个音上面同时发声的音，自下而上（本音是最低的那个，减时线、附点照本音画）。
   *  文本谱不产生，只有 123 `[13]` / MusicXML 和弦来源的视图有（`slots.ts::noteOf`） */
  stack?: StackedNote[];
  /** 多小节休止占几个小节（画成一道粗横杠、上面印小节数）。文本谱不产生，只有 123 / MusicXML 来源的视图有（`slots.ts::compressMultiRests`） */
  multiRest?: number;
  /** 音符上方的双引号注释；`hx:` 开头的和弦另存 `chord` */
  annotation?: string;
  /** 音符下方的注记（123 / ABC `"_…"`，模型 `Chord.sectionWordBelow`）；几条按换行隔开、先写的在上。文本谱不产生 */
  annotationBelow?: string;
  chord?: string;
  /** 双排和弦的上排（替代和弦）；`chord` 为空串 = 只有上排 */
  chordUpper?: string;
  /** 曲中转调后的首个音符上方印的标签（`"k:2;1=D"` 的标签，没写就是「转1=D」）。
   *  解析端不填：由行视图按模型的 `Measure.attrs.key` 补（`slots.ts::docView`） */
  keyLabel?: string;
  /** `annotation` / `chord` 在原文里的位置（整个 `"…"` 或不带引号的和弦名）。只给编辑用 */
  annotationSource?: SourceSpan;
  chordSource?: SourceSpan;
  code: string;
  source: SourceSpan;
}

/** 和音里叠在上面的一个音（`NoteElement.stack`）。 */
export interface StackedNote {
  /** 9 = 节奏音符（打击乐谱同时敲的几个，印 `X`） */
  pitch: 1 | 2 | 3 | 4 | 5 | 6 | 7 | 9;
  octave: number;
  accidental?: Accidental;
}

/** 增时线 `-`：延长前一个音符一拍。 */
export interface SustainElement {
  kind: "sustain";
  duration: 4;
  /** 增时线默认不跟歌词；写成 `-@` 时置 true（有谱的「特殊情况要跟歌词的，后面加 @」）。 */
  lyricAnchor: boolean;
  ornaments: Ornament[];
  annotation?: string;
  /** 增时线上方的和弦（`- "hx:C/G"`）：长音里逐拍换和弦时，后面几个就印在增时线上。 */
  chord?: string;
  /** 双排和弦的上排（替代和弦）；`chord` 为空串 = 只有上排 */
  chordUpper?: string;
  /** 见 `NoteElement.annotationSource` */
  annotationSource?: SourceSpan;
  chordSource?: SourceSpan;
  code: string;
  source: SourceSpan;
}

export type BarlineType =
  | "normal" // |
  | "end" // 番茄 || （左细右粗）/ 有谱 |||
  | "double" // 番茄 ||/ （两边细）/ 有谱 ||
  | "repeat-start" // |:
  | "repeat-end" // :|
  | "repeat-both" // :|:
  | "hidden" // |/ 不显形也不占宽
  | "invisible"; // |* 不显形但占宽

export interface BarlineElement {
  kind: "barline";
  type: BarlineType;
  /** 小节线上的 `&fine` `&dc` `&ds` `&ty` `&hs` `&sbf` */
  ornaments: Ornament[];
  /** 小节线注释里的 `p:x/x` 临时拍号 */
  temporaryMeter?: Meter;
  /** 小节线注释里的 `k:2` 曲中转调：新调主音在主调里的级数原写法（`2`、`#4`、`b7`），从本小节线之后生效，`k:1` 回主调 */
  temporaryKey?: string;
  annotation?: string;
  /** **只管画**：下一小节的左线上起反复（MusicXML / 123 的 `|:` 记在下一小节左线上，行视图不出左线），
   *  原样文档把这条线画成 `|:`（`:|` 画成 `:|:`）。演唱顺序不读它（反复已由模型的左线表达，`crates/model/src/view/phrasesong.rs`） */
  repeatForwardAfter?: boolean;
  code: string;
  source: SourceSpan;
}

/** `~` 强制把前后音符连在一拍内；`^` 强制切开。只影响减时线的连断。 */
export interface BeatBoundaryElement {
  kind: "beat-boundary";
  behavior: "join" | "split";
  code: "~" | "^";
  source: SourceSpan;
}

/** `{bz…}` 临时伴奏 / `{dsb…}` 临时多声部：画在主旋律上方的小字号行。 */
export interface InlineLayerElement {
  kind: "inline-layer";
  role: "accompaniment" | "voice";
  /** 并排块（`role: "voice"`）里这一层排下行、主旋律排上行：同一谱表的第二声部（123/ABC `&`、MusicXML `<voice>`）照五线谱上下位。
   *  文本谱的 `{dsb}` 括起的是上行，不带 */
  below?: boolean;
  elements: MusicElement[];
  /** 并排块（`role: "voice"`）：各元素在模型里的 id（与 `elements` 逐位对应），`docView` 据此登记，块里的音才点得中、对得上原文 */
  ids?: readonly (number | undefined)[];
  marks: Mark[];
  code: string;
  source: SourceSpan;
}

export type MusicElement =
  | NoteElement
  | SustainElement
  | BarlineElement
  | BeatBoundaryElement
  | InlineLayerElement;

export type MarkType = "slur" | "tuplet" | "crescendo" | "decrescendo" | "volta";

/**
 * 跨若干元素的记号。`start`/`end` 是行内元素下标（闭区间）。
 * `level` 为嵌套层数（弧线可嵌套）或 `+` 抬高级别（渐强渐弱、跳房子）。
 */
export interface Mark {
  type: MarkType;
  start: number;
  end: number;
  level: number;
  /** 跳房子的房号文字 */
  caption?: string;
  /** 跳房子 `]/`（有谱）/ `[…/`（番茄）：右侧不封口 */
  openEnd?: boolean;
  /** 弧线跨行：本行只有收尾 / 只有起头 */
  continuationFromPrevious?: boolean;
  continuationToNext?: boolean;
  /** 起点符号 `(` 的位置 */
  source: SourceSpan;
  /** 收尾符号 `)` 的位置（本行收尾的弧才有）。只给编辑用 */
  closeSource?: SourceSpan;
  /** 和音里只连一个音的延音线（123 `[1~5] [15]`）：两端各连叠印里第几层（0 = 本音即最低那个，k = `stack[k-1]`）。
   *  整和音的弧不填（画在叠印顶上一条） */
  digits?: [number, number];
}

export interface LyricSyllable {
  /** 空串表示「跳过一个音符」（`@` 或有谱的 `/`） */
  text: string;
  /** 跟在字后的标点，排版时不占音符位 */
  trailingPunctuation?: string;
  source: SourceSpan;
}

export interface LyricLine {
  /** 段号区间起点：`C1:` → 1；`C1-2:` → 1；裸 `C:` 依出现顺序编号 */
  verseFrom: number;
  /** 段号区间终点：`C1-2:` → 2；单段时与 verseFrom 相同 */
  verseTo: number;
  /** 歌词前的说明文字（番茄 `"…"`；有谱 `<狼:1.%40>`） */
  annotation?: string;
  /** 说明文字与歌词之间的间隙，单位为字宽百分比（有谱 `%50`），默认 20 */
  annotationGap: number;
  syllables: LyricSyllable[];
  /** 行末的 `}`：把相邻几段歌词括在一起的联合括号（尚未绘制） */
  joinBrace?: boolean;
  source: SourceSpan;
}

/** 一行曲（`Q:` / `Q1:`），连同挂在它下面的歌词行。 */
export interface ScoreLine {
  /** 声部号：裸 `Q:` 为 1 */
  voice: number;
  /** `Q!:` / `Q-:` 这类变体的后缀原文（语义未见于手册，保留以便日后处置） */
  variant?: "!" | "-" | "+";
  /** 声部名：番茄 `Q1"女高"` / 有谱 `Q1<女高>` */
  caption?: string;
  elements: MusicElement[];
  marks: Mark[];
  lyrics: LyricLine[];
  raw: string;
  source: SourceSpan;
}

/** 说明性文字行（有谱 `W:`），排在其后那组曲行的上方。 */
export interface TextLine {
  text: string;
  source: SourceSpan;
}

/** 一组同时发声的声部（`Q1`/`Q2`/`Q3` 相邻成组），排版时上下堆叠并横向对齐。 */
export interface VoiceGroup {
  index: number;
  /** 本组之前的 `W:` 文字行 */
  texts: TextLine[];
  voices: ScoreLine[];
}

export interface ScorePage {
  index: number;
  groups: VoiceGroup[];
  /** 本页之前那行 `[fenye]` 的位置。只给编辑用 */
  breakSource?: SourceSpan;
}

/** 一首曲子：自带头部与页面。有谱用整行 `-----` 分隔同一文件里的多个唱法。 */
export interface FanqieSong {
  index: number;
  metadata: Metadata;
  pages: ScorePage[];
}

export interface FanqieDoc {
  dialect: Dialect;
  source: string;
  songs: FanqieSong[];
  diagnostics: Diagnostic[];
}


export function emptyMetadata(): Metadata {
  return {
    titles: [],
    authors: [],
    meters: [],
    tempos: [],
    topLeft: [],
    topRight: [],
    bottomLeft: [],
    bottomCenter: [],
    bottomRight: [],
    fontSizes: [],
    margins: [],
    options: [],
    remarks: [],
  };
}

export function* eachNoteInElements(elements: readonly MusicElement[]): Generator<NoteElement> {
  for (const el of elements) {
    if (el.kind === "note") yield el;
    else if (el.kind === "inline-layer") yield* eachNoteInElements(el.elements);
  }
}

// ---------------- AST 查询（解析器与各消费者：排版行视图 / 简谱输入模型 / 断句与试听共用） ----------------
// 这些以前各写一份，判据必须一致——
// 「哪些符号跟词」「多连音占几拍」一旦两边不同，排版上看着对、导出的就错。

/** 一个声部的全部曲行（跨 system 接起来）。 */
export function linesOfVoice(song: FanqieSong, voice: number): ScoreLine[] {
  const out: ScoreLine[] = [];
  for (const page of song.pages) {
    for (const group of page.groups) {
      for (const v of group.voices) if (v.voice === voice) out.push(v);
    }
  }
  return out;
}

/** 一首曲子里出现过的声部号（按首次出现排序）。一个都没有时退回 [1]。 */
export function voiceNumbers(song: FanqieSong): number[] {
  const seen: number[] = [];
  for (const page of song.pages) {
    for (const group of page.groups) {
      for (const v of group.voices) if (!seen.includes(v.voice)) seen.push(v.voice);
    }
  }
  return seen.length > 0 ? seen : [1];
}

/** 该符号是否跟歌词。语义在解析期就定好了（休止 `0`、增时线 `-`、诗歌本的 `9`
 *  默认不跟，写 `@` 翻转），这里只是取用。 */
export function takesLyric(el: MusicElement): boolean {
  return (el.kind === "note" || el.kind === "sustain") && el.lyricAnchor;
}

/** 一行曲里，某个元素下标上开始/结束的某类记号（弧线 / 多连音）。 */
export function marksAt(marks: readonly Mark[], index: number, type: Mark["type"]): Mark[] {
  return marks.filter((m) => m.type === type && (m.start === index || m.end === index));
}

/** 每个元素下标的多连音比例：n 连音占 n−1 个基本时值。未落在多连音里的为 undefined。 */
export function tupletRatios(
  line: ScoreLine, count = line.elements.length,
): Array<{ num: number; den: number } | undefined> {
  const out = new Array<{ num: number; den: number } | undefined>(count);
  for (const mk of line.marks) {
    if (mk.type !== "tuplet") continue;
    const n = mk.end - mk.start + 1;
    if (n <= 1) continue;
    for (let i = mk.start; i <= mk.end && i < count; i++) out[i] = { num: n - 1, den: n };
  }
  return out;
}

/** 音符/增时线的时值，以四分音符为 1。附点 ×(2−2^−n)；多连音比例由调用方另乘。 */
export function elementQuarters(el: MusicElement): Fraction {
  if (el.kind === "sustain") return new Fraction(1);
  if (el.kind !== "note" || el.placeholder) return new Fraction(0);
  const base = new Fraction(4, el.duration);
  if (el.dots <= 0) return base;
  const denom = 1 << el.dots;
  return base.timesInt(2 * denom - 1).divInt(denom);
}

/** 按 cursors 顺序取该行各 verse 的下一个音节，展开成 {verse, text} 列表（含尾随标点）。
 *  cursors 就地推进——**无论有没有字都要推进**，否则后面的字会整体错位。 */
export function nextSyllables(
  lyrics: readonly LyricLine[], cursors: number[],
): Array<{ verse: number; text: string }> {
  const out: Array<{ verse: number; text: string }> = [];
  lyrics.forEach((line, li) => {
    const syl = line.syllables[cursors[li] ?? 0];
    cursors[li] = (cursors[li] ?? 0) + 1;
    if (!syl || syl.text.length === 0) return;
    const text = syl.text + (syl.trailingPunctuation ?? "");
    for (let v = line.verseFrom; v <= line.verseTo; v += 1) out.push({ verse: v, text });
  });
  return out;
}

// ───────────────────────── 小工具（引擎输入、投影档共用） ─────────────────────────

/**
 * 同一条曲行下**段号重复**的歌词行，依次顺延到下一个空闲段号（投影档用，见 `ToScoreOptions.forExpanded`）。
 * 《同一首歌》同一段曲下写了两行 `C1:`，内容其实是第 1、2 段：投影档一遍只挂一行词，
 * 两行同号就会画在同一位置相压，顺延之后各成一遍。段号不重复的行原样返回。
 */
export function distinctVerses(lyrics: readonly LyricLine[]): readonly LyricLine[] {
  let maxUsed = 0;
  const used = new Set<number>();
  return lyrics.map((l) => {
    let shift = 0;
    for (let v = l.verseFrom; v <= l.verseTo; v++) {
      if (used.has(v)) shift = Math.max(shift, maxUsed + 1 - l.verseFrom);
    }
    const from = l.verseFrom + shift;
    const to = l.verseTo + shift;
    for (let v = from; v <= to; v++) used.add(v);
    maxUsed = Math.max(maxUsed, to);
    return shift === 0 ? l : { ...l, verseFrom: from, verseTo: to };
  });
}

/** 临时记号 → `applyJpPitch` 的 `jpAlter`（`jianpuinput.ts` 用）。 */
export function jpAlterOf(el: NoteElement): string {
  switch (el.accidental) {
    case "sharp":
    case "double-sharp":
      return "#";
    case "flat":
    case "double-flat":
      return "b";
    case "natural":
      return "n";
    default:
      return " ";
  }
}
