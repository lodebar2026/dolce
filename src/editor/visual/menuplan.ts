// 右键菜单摆哪些动作：只有数据与挑选，不碰 DOM（怎么弹出见 `../popmenu.ts`）。
//
// 从前照动作表平铺，点一个音弹出五十来项，比屏幕还高。现在**一眼看完**：
// 顶层最多 `MAX_ROWS` 行，常用的直接列，其余按用途收进子菜单；键盘上本来就按得快的
// （唱名、音名、撤销重做）不列，工具行与符号库里都有。加动作时放进对应子菜单，别加到顶层。

import type { VisualMode } from "./keys";
import type { MsgKey } from "../../i18n";

/** 右键点中的是什么 */
export type MenuTarget = "note" | "mark" | "break" | "caret" | "other";

export type PlanRow =
  | { kind: "bar"; ids: string[] }
  | { kind: "item"; id: string }
  | { kind: "sub"; title: MsgKey; ids: string[] }
  | { kind: "sep" };

export const MAX_ROWS = 12;
export const MAX_SUB = 14;

const PITCH: PlanRow = { kind: "sub", title: "menu.pitch", ids: ["oct.up", "oct.down", "step.up", "step.down", "semi.up", "semi.down",
  "acc.sharp", "acc.flat", "acc.natural", "grace.toggle"] };
const DURATION: PlanRow = { kind: "sub", title: "va.group.dur", ids: ["dur.halve", "dur.double", "dur.dot", "sus.add", "tuplet.toggle"] };
const MARKS: PlanRow = { kind: "sub", title: "menu.marks", ids: ["slur.toggle", "tie.toggle", "deco.fermata", "deco.accent", "deco.staccato",
  "deco.tenuto", "deco.marcato", "deco.staccatissimo", "deco.fermataInv", "deco.trill", "deco.mordent", "deco.turn"] };
const TEXT: PlanRow = { kind: "sub", title: "menu.text", ids: ["text.entry", "dyn.entry", "wedge.cresc", "wedge.dim", "ottava.up", "ottava.down"] };
const MEASURE: PlanRow = { kind: "sub", title: "va.group.meas", ids: ["meas.insert", "meas.append", "meas.delete", "meas.key", "meas.time",
  "meas.tempo", "meas.clef", "meas.keyReread", "meas.clefReread"] };
const BARS: PlanRow = { kind: "sub", title: "menu.bars", ids: ["bar.single", "bar.double", "bar.final", "bar.repeatStart", "bar.repeatEnd",
  "volta.1", "volta.2", "jump.segno", "jump.coda", "jump.dc", "jump.ds", "jump.fine"] };
const BREAKS: PlanRow = { kind: "sub", title: "menu.breaks", ids: ["brk.line", "brk.page", "brk.lineAll", "brk.pageAll"] };
const TAB: PlanRow = { kind: "sub", title: "va.group.tab", ids: ["tab.focus", "tab.stringUp", "tab.stringDown", "tech.hammer-on", "tech.pull-off",
  "tech.slide", "tech.bend", "tech.vibrato", "tech.palm-mute", "tech.let-ring", "tech.harmonic", "tech.dead", "tech.ghost", "tech.tap"] };
const SEP: PlanRow = { kind: "sep" };
const more = (...ids: string[]): PlanRow => ({ kind: "sub", title: "menu.more", ids });

export const MENU_PLAN: Record<MenuTarget, readonly PlanRow[]> = {
  note: [
    { kind: "bar", ids: ["edit.copy", "edit.cut", "edit.paste", "del.forward"] },
    { kind: "item", id: "lyric.entry" }, { kind: "item", id: "chord.entry" },
    SEP, PITCH, DURATION, MARKS, TEXT, TAB,
    SEP, MEASURE, BARS, BREAKS,
    more("edit.repeat", "edit.transpose", "edit.transcribe", "sel.beamGroup", "sel.all", "nav.gotoMeasure", "mode.insert"),
  ],
  // 记号、歌词字：删、挪（识谱软件「拖到别的音上」的键盘版）
  mark: [
    { kind: "item", id: "del.forward" },
    SEP,
    { kind: "item", id: "move.prev" }, { kind: "item", id: "move.next" },
    { kind: "item", id: "move.measPrev" }, { kind: "item", id: "move.measNext" },
    { kind: "item", id: "span.endPrev" }, { kind: "item", id: "span.endNext" },
  ],
  break: [{ kind: "item", id: "del.forward" }],
  caret: [
    { kind: "item", id: "edit.paste" }, { kind: "item", id: "bar.insert" }, { kind: "item", id: "del.back" }, { kind: "item", id: "del.forward" },
    SEP, MEASURE, BARS, BREAKS, more("mode.edit", "sel.all", "nav.gotoMeasure"),
  ],
  other: [
    { kind: "item", id: "edit.paste" }, { kind: "item", id: "sel.all" }, { kind: "item", id: "nav.gotoMeasure" },
    SEP, MEASURE, BARS, more("edit.transpose", "edit.transcribe", "view.formatMarks"),
  ],
};

/** 挑出现在能做的：做不了的不列，空的子菜单不列，只剩一项的子菜单直接摆出来，多余的分隔线去掉。 */
export function menuPlan(target: MenuTarget, can: (id: string) => boolean): PlanRow[] {
  const out: PlanRow[] = [];
  for (const row of MENU_PLAN[target]) {
    if (row.kind === "sep") {
      if (out.length && out[out.length - 1]!.kind !== "sep") out.push(row);
    } else if (row.kind === "item") {
      if (can(row.id)) out.push(row);
    } else {
      const ids = row.ids.filter(can);
      if (row.kind === "sub" && ids.length === 1) out.push({ kind: "item", id: ids[0]! });
      else if (ids.length) out.push({ ...row, ids });
    }
  }
  if (out[out.length - 1]?.kind === "sep") out.pop();
  return out;
}

/** 这个动作在 `mode` 下可用 */
export const inMode = (modes: readonly VisualMode[] | undefined, mode: VisualMode): boolean => !modes || modes.includes(mode);
