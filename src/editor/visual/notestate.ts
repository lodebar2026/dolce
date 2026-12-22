// 选中的音身上有哪些记号：右栏「属性」的按钮按它亮。只读模型。
import type { Chord, ElementId, ScoreDoc } from "../../model/doc";
import { decoKey } from "../../model/deconames";
import { locate } from "../../model/edit";

/** 奏法、装饰动作 → 模型里的记号名（改的那一头在 `modelops.ts::DECO_OF`）。MusicXML 名、ABC 名都列 */
const NOTATION: Record<string, readonly string[]> = {
  "deco.fermataInv": ["invertedfermata"], "deco.accent": ["accent"], "deco.staccato": ["staccato"], "deco.tenuto": ["tenuto"], "deco.marcato": ["strong-accent", "marcato"],
  "deco.staccatissimo": ["staccatissimo", "wedge"], "deco.trill": ["trill-mark"], "deco.mordent": ["mordent"], "deco.turn": ["turn"],
};
/** 其余写法（123 的 `!dy!`、`!cy!`、中文名）按短名归。`deconames.ts` 把强重音归进重音、短顿音归进顿音，所以上表认得的先认 */
const BY_KEY: Record<string, string> = {
  yc: "deco.fermata", zy: "deco.accent", dy: "deco.staccato", bc: "deco.tenuto", cy: "deco.trill", tr: "deco.trill", xby: "deco.mordent",
};
/** 记号名（哪种记法都行）→ 属性栏、符号库里的动作 */
export const decoAction = (name: string): string | undefined =>
  Object.keys(NOTATION).find((k) => NOTATION[k]!.includes(name)) ?? BY_KEY[decoKey(name) ?? ""];
const ACC: Record<string, string> = { "acc.sharp": "sharp", "acc.flat": "flat", "acc.natural": "natural" };

/** 属性栏里按「有 / 没有」亮灭的动作 */
export const STATE_ACTIONS = [
  "acc.sharp", "acc.flat", "acc.natural", "dur.dot", "slur.toggle", "tie.toggle",
  "deco.fermata", ...Object.keys(NOTATION), "grace.toggle",
] as const;

const names = (n: Chord["notations"]): string[] => [...(n?.articulations ?? []), ...(n?.ornaments ?? [])];

function has(id: string, c: Chord, doc: ScoreDoc, si: number): boolean {
  const n = c.notations;
  switch (id) {
    case "dur.dot": return !!c.duration.dots;
    case "grace.toggle": return !!c.grace;
    case "deco.fermata": return !!n?.fermata && !n.fermataInverted;
    case "deco.fermataInv": return !!n?.fermataInverted;
    case "slur.toggle": case "tie.toggle": {
      const type = id === "slur.toggle" ? "slur" : "tied";
      return doc.songs[si]!.marks.some((m) => m.type === type && (m.start === c.id || m.end === c.id));
    }
  }
  if (ACC[id]) return c.notes.some((x) => (x.accidental ?? x.degree?.accidental) === ACC[id]);
  return names(n).some((x) => decoAction(x) === id);
}

export interface NoteState {
  chords: Chord[];
  /** 选中的音个个都有的 */
  on: ReadonlySet<string>;
}

export function noteState(doc: ScoreDoc | null, ids: readonly ElementId[]): NoteState | null {
  if (!doc) return null;
  const at = ids.flatMap((id) => locate(doc, id) ?? []);
  if (!at.length) return null;
  return {
    chords: at.map((l) => l.chord),
    on: new Set(STATE_ACTIONS.filter((id) => at.every((l) => has(id, l.chord, doc, l.si)))),
  };
}
