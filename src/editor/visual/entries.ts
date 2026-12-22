// 索引条目与记号的小判断：是不是文字、和弦名、弱起小节，附点减时线点选的加宽，声线里的序数，读数用的名字。
import type { ElementId, Part, ScoreDoc, Song } from "../../model/doc";
import { GlyphCodes } from "../../smufl/smufl";
import type { SyncEntry } from "../sync";
import type { NoteDuration } from "./dialect";
import { measureCtx } from "../../model/edit";
import { type Box } from "./overlay";
import { t as tr } from "../../i18n";

/** 方向键能停的条目：音符、增时线、小节线、原文里有符号的换行 */
export const NAVIGABLE = new Set<SyncEntry["kind"]>(["note", "sustain", "barline", "break"]);
/** 选得中的条目：再加上倚音 */
export const SELECTABLE = new Set<SyncEntry["kind"]>([...NAVIGABLE, "grace"]);

/** 元素在它那条声线里的位置（第几首·声部·声线 + 第几个元素）：重切行前后靠它对回同一个元素。 */
export function voiceOrdinal(doc: ScoreDoc, id: ElementId): { key: string; k: number } | null {
  for (const [si, song] of doc.songs.entries()) {
    for (const [pi, part] of song.parts.entries()) {
      const seen = new Map<number, number>();
      for (const m of part.measures) {
        for (const el of m.elements) {
          const k = seen.get(el.voice) ?? 0;
          seen.set(el.voice, k + 1);
          if (el.id === id) return { key: `${si}:${pi}:${el.voice}`, k };
        }
      }
    }
  }
  return null;
}

/** `voiceOrdinal` 的反查。 */
export function elementAtOrdinal(doc: ScoreDoc, key: string, k: number): ElementId | null {
  for (const [si, song] of doc.songs.entries()) {
    for (const [pi, part] of song.parts.entries()) {
      const seen = new Map<number, number>();
      for (const m of part.measures) {
        for (const el of m.elements) {
          const n = seen.get(el.voice) ?? 0;
          seen.set(el.voice, n + 1);
          if (n === k && `${si}:${pi}:${el.voice}` === key) return el.id;
        }
      }
    }
  }
  return null;
}

export function isText(e: SyncEntry): boolean {
  return e.kind === "lyric" || e.kind === "header";
}

/** 和弦名：单击选中整个记号，双击同文字一样进改字（`handleDoubleClick`）。 */
export function isChordName(e: SyncEntry): boolean {
  return e.kind === "mark" && e.markKind === "harmony";
}

/** 细线条目：小节线（竖）、增时线（横）。它们有自己的 `<g>`，但某一个方向上薄得没有厚度 */
export function thin(e: SyncEntry): boolean {
  return e.kind === "barline" || e.kind === "sustain";
}

/** 细线的框：竖线的几何包围盒宽是 0、横线高是 0，照原样罩什么也看不见。
 *  按长边的比例撑到看得见（比例式，与纸张、字号、缩放无关）。 */
export function plump(box: Box): Box {
  const min = Math.max(box.w, box.h) * 0.12;
  let { x, y, w, h } = box;
  if (w < min) {
    x -= (min - w) / 2;
    w = min;
  }
  if (h < min) {
    y -= (min - h) / 2;
    h = min;
  }
  return { x, y, w, h };
}

/** 画出来的字 `disp` 与原文的值 `src` 怎么对位：原文下标 = 显示下标 + 返回值；对不上为 null。
 *  署名会补「作词：」（显示包含原文），`.jpwabc` 的 `{三四}` 画出来不带括号（原文包含显示）。 */
export function textShift(disp: string, src: string): number | null {
  const k = disp.indexOf(src);
  if (k >= 0) return -k;
  const k2 = src.indexOf(disp);
  if (k2 >= 0 && disp.length > 0) return k2;
  // 单独画出来的升降号字形（调号「1=♭B」的 csym ♭ 是自己一段，engrave/keysig.ts）：换回原文写法再找
  for (const spell of ACCIDENTAL_SPELLINGS.get(disp) ?? []) {
    const k3 = src.indexOf(spell);
    if (k3 >= 0) return k3;
  }
  return null;
}

/** 谱面上的升降号字形 → 原文里可能的写法（123 / `.jpwabc` 写 `b` `#` `n`，文本谱的降号写 `$`，也有人写 `♭♯♮`）。 */
export const ACCIDENTAL_SPELLINGS: ReadonlyMap<string, readonly string[]> = new Map<string, readonly string[]>([
  ...[GlyphCodes.csymAccidentalFlat, GlyphCodes.accidentalFlat, "♭"].map((g) => [g, ["b", "$", "♭"]] as [string, string[]]),
  ...[GlyphCodes.csymAccidentalSharp, GlyphCodes.accidentalSharp, "♯"].map((g) => [g, ["#", "♯"]] as [string, string[]]),
  ...[GlyphCodes.csymAccidentalNatural, GlyphCodes.accidentalNatural, "♮"].map((g) => [g, ["n", "♮"]] as [string, string[]]),
]);

/** 插入模式的当前时值怎么叫（模式标签上显示）。 */
export function durName(d: NoteDuration): string {
  if (d.halvings === -1) return tr("vis.durHalf");
  if (d.halvings === -2) return tr("vis.durWhole");
  return d.halvings >= 0 && d.halvings <= 4 ? tr(`vis.dur${d.halvings as 0 | 1 | 2 | 3 | 4}`) : tr("vis.durN", { n: d.halvings });
}

/** 记号条目的中文说法（状态栏、菜单用）。 */
export function markLabel(e: SyncEntry): string {
  switch (e.markKind) {
    case "harmony": return tr("mark.harmony", { name: e.name ?? "" });
    case "annotation": return tr("mark.annotation", { name: e.name ?? "" });
    case "dynamic": return tr("mark.dynamic", { name: e.name ?? "" });
    case "slur": return tr("mark.slur");
    default: return tr("mark.other", { name: e.name ?? "" });
  }
}

/** 第一小节是弱起（第一声线的时值不满拍号的一小节）。 */
export function isPickup(song: Song, part: Part): boolean {
  const m = part.measures[0];
  if (!m) return false;
  if (m.implicit) return true;
  const { time, dpq } = measureCtx(song, part, 0);
  if (!time) return false;
  const v1 = m.elements.filter((e) => e.kind === "chord" && e.voice === (m.elements.find((x) => x.kind === "chord")?.voice ?? 1) && !e.grace);
  const len = v1.reduce((a, e) => a + (e.kind === "chord" ? (e.duration?.divisions ?? 0) : 0), 0) / dpq;
  return len > 0 && len < (time.beats * 4) / time.beatType - 1e-6;
}
