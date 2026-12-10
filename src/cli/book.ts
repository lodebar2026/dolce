// 成书样式与标点挤压的 Node 门面（成书统计、出 PDF 的量字与落字脚本用）：实现都在 Rust
// （`crates/engrave/src/style/{bookstyle,bookss}.rs`、`crates/engrave/src/text/cjkpunct.rs`），经 dolce-wasm 调（`crates/wasm/src/book.rs`）。
// 编辑器不用这些（编辑器的断句参数在 Rust 里直接取成书出厂值）。
import { dolceWasm as w } from "./dolcewasm.node";
import type { BookStyle } from "../style/bookstyle";
import type { AlignMode, FontRef, StyleRole, StyleSheet } from "../style/sheet";

/** 拼默认字体路径用的用户目录。 */
const home = (): string => process.env.HOME ?? "";

/** 一份可用的默认样式（A4 之外的值都是占位，实际由统计覆盖）。 */
export function defaultBookStyle(): BookStyle {
  return JSON.parse(w.bookDefaultStyle(home())) as BookStyle;
}

/** 本机可用的一套默认字体。 */
export function defaultFonts(): Record<string, FontRef> {
  return JSON.parse(w.bookDefaultFonts(home())) as Record<string, FontRef>;
}

/** 各角色默认引用哪个字体与对齐口径。 */
export function roleFontDefaults(): Record<StyleRole, { font: string; align: AlignMode }> {
  return JSON.parse(w.bookRoleFontDefaults()) as Record<StyleRole, { font: string; align: AlignMode }>;
}

/** 补齐缺省值并校验：缺角色、缺字体引用、量值不合理都列出来（不抛异常）。 */
export function validateBookStyle(s: unknown): { style: BookStyle; errors: string[] } {
  return JSON.parse(w.bookValidateStyle(JSON.stringify(s ?? null), home())) as { style: BookStyle; errors: string[] };
}

/** 角色量墨迹高用的样本字（汉字档一律「国」）。 */
export function inkSampleOf(role: string): string {
  return w.bookInkSample(role);
}

/** computed 样式表 → 成书样式（样式表写错抛异常）。 */
export function bookStyleOf(sheet: StyleSheet, id: string): BookStyle {
  return JSON.parse(w.bookStyleOf(JSON.stringify(sheet), id)) as BookStyle;
}

/** 成书样式 → 歌本样式表的实测部分（`.ss` 文本）。 */
export function printBookSs(style: BookStyle): string {
  return w.bookPrintSs(JSON.stringify(style));
}

/** 挤压档：`clreq` 全身式 + 上下文挤压、`halfwidth` 半身式、`none` 不压。 */
export type CompressMode = "clreq" | "halfwidth" | "none";
/** 一个字两侧的实际留白（advance 减墨迹）。 */
export type Slack = (ch: string) => { left: number; right: number };

/** 全身式下相邻两字压掉几个 em。 */
export function pairTrim(prev: string, next: string): number {
  return w.punctPairTrim(prev, next);
}

/** 按挤压档相邻两字压掉几个 em。 */
export function pairTrimIn(mode: CompressMode, prev: string, next: string): number {
  return w.punctPairTrimIn(mode, prev, next);
}

/** 同上出像素、受墨迹封顶（`slack` 不给就不封顶）。 */
export function pairTrimPx(mode: CompressMode, prev: string, next: string, em: number, slack?: Slack): number {
  let s = new Float64Array(0);
  if (slack && prev && next) {
    const a = slack(prev);
    const b = slack(next);
    s = Float64Array.of(a.left, a.right, b.left, b.right);
  }
  return w.punctPairTrimPx(mode, prev, next, em, s);
}

/** 一串字挤压后的逐字落笔点（相对串首 0）与总宽。 */
export function compressRun(
  chars: string[],
  advanceOf: (ch: string) => number,
  em: number,
  mode: CompressMode = "clreq",
  slack?: Slack,
): { xs: number[]; width: number } {
  const adv = Float64Array.from(chars, advanceOf);
  const sk = new Float64Array(slack ? chars.length * 2 : 0);
  if (slack) {
    chars.forEach((ch, i) => {
      const v = slack(ch);
      sk[2 * i] = v.left;
      sk[2 * i + 1] = v.right;
    });
  }
  const r = Array.from(w.punctCompressRun(chars, adv, em, mode, sk));
  const width = r.pop() ?? 0;
  return { xs: r, width };
}
