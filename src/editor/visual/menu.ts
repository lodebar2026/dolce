// 可视化编辑的**右键菜单**，以及工具行、符号库按钮上写什么（按钮本身见 `ui/shell/ActionButton.tsx`）。
//
// 都从动作表（`keys.ts::VISUAL_ACTIONS`）生成——动作名、快捷键提示、在哪种模式下可用都取自那一份，
// 点了调的是控制器同一个 `run`，不另写一套逻辑。

import { DUR_KEYS, type KeySet, keyTextOf, VISUAL_ACTIONS, type VisualAction, type VisualMode } from "./keys";
import { t } from "../../i18n";
import { popMenu, type PopItem } from "../popmenu";
import { inMode, menuPlan, type MenuTarget } from "./menuplan";

/** 唱名那个动作展开成一排：1–7、0；音名 C–B；加和弦音 1–7；声部 1–4 */
const DIGITS = ["1", "2", "3", "4", "5", "6", "7", "0"];
export const ROWS: Record<string, { keys: string[]; label: (d: string) => string; title: (d: string) => string }> = {
  "note.digit": { keys: DIGITS, label: (d) => d, title: (d) => (d === "0" ? t("vis.rest") : t("vis.degree", { d })) },
  "note.letter": { keys: ["c", "d", "e", "f", "g", "a", "b"], label: (d) => d.toUpperCase(), title: (d) => t("vis.letter", { d: d.toUpperCase() }) },
  "dur.set": { keys: [...DUR_KEYS].reverse(), label: (d) => t(`vis.durName.${d as "1"}`), title: (d) => t(`vis.durName.${d as "1"}`) },
  "dyn.set": { keys: ["pp", "p", "mp", "mf", "f", "ff", "sfz"], label: (d) => d, title: (d) => t("vis.dynTitle", { d }) },
  "chord.add": { keys: DIGITS.slice(0, 7), label: (d) => `+${d}`, title: (d) => t("vis.chordAdd", { d }) },
  "voice.set": { keys: ["1", "2", "3", "4"], label: (d) => t("vis.voiceShort", { d }), title: (d) => t("vis.voiceTitle", { d }) },
};
export interface MenuRunner {
  readonly mode: VisualMode;
  /** 现在在哪种谱面上：五线谱 / 混排档的时值按钮画音符（`STAFF_SHORT`） */
  readonly surface?: "jianpu" | "staff" | "recognize";
  /** 当前格式能不能做这个动作（和弦音、声部只对 MusicXML；小节操作要格式有写法表）。缺省都能 */
  available?(a: VisualAction): boolean;
  /** 现在按哪套键（提示里写的键跟着它） */
  readonly keySet: KeySet;
  run(a: VisualAction, key?: string): boolean;
  /** 跑完把焦点还给谱面（键盘接着能用） */
  refocus(): void;
}

const usable = (a: VisualAction, mode: VisualMode): boolean => inMode(a.modes, mode);

// ───────────────────────── 按钮上的短名 ─────────────────────────

/** 按钮上写的字（缺省用动作名）；乐谱符号不在这里，画成图标（`ui/shell/actionicons.tsx`，Bravura）。完整名称与快捷键在按钮的提示里。
 *  八度点、减时线、附点用组合字符叠在「1」上，与谱面上的样子一致。 */
export const SHORT: Record<string, string> = {
  "mode.insert": "\u258F", // ▏ 竖线光标
  "mode.edit": "\u25AE", // ▮ 方块光标
  "step.up": "\u2191", "step.down": "\u2193", // ↑ ↓ 音级
  "semi.up": "+\u00BD", "semi.down": "\u2212\u00BD", // ±½ 半音
  "oct.up": "1\u0307", // 1̇
  "oct.down": "1\u0323", // 1̣
  "dur.halve": "1\u0332", // 1̲ 加减时线
  "dur.double": "\u00D72", // ×2
  "dur.dot": "1\u00B7", // 1·
  "sus.add": "1 \u2013", // 1 –
  "brk.line": "\u21B5", // ↵
  "brk.page": "\u2913", // ⤓
  "del.forward": "\u2326", // ⌦
  "del.back": "\u232B", // ⌫
  "meas.key": "1=",
  "jump.dc": "D.C.", "jump.ds": "D.S.", "jump.fine": "Fine",
  "move.prev": "\u21E0", "move.next": "\u21E2", // ⇠ ⇢
  "move.measPrev": "\u21C7", "move.measNext": "\u21C9", // ⇇ ⇉
  "span.endPrev": "\u2322\u2190", "span.endNext": "\u2322\u2192", // ⌢← ⌢→
  "issue.prev": "\u2190!", "issue.next": "!\u2192",
  "meas.keyReread": "1=\u21BB",
  "view.formatMarks": "\u00B6", // ¶
  "nav.gotoMeasure": "\u2192\u2116", // →№
  "edit.transpose": "\u21C5", // ⇅
  "edit.transcribe": "1=?",
  "edit.undo": "\u21B6", // ↶
  "edit.redo": "\u21B7", // ↷
  "tab.focus": "TAB",
  "tab.stringUp": "\u2191\u2550", "tab.stringDown": "\u2193\u2550", // ↑═ ↓═ 换弦
  "tech.legato": "H/P", "tech.hammer-on": "H", "tech.pull-off": "P", "tech.slide": "sl.", "tech.bend": "\u2934", // ⤴
  "tech.palm-mute": "P.M.", "tech.let-ring": "l.r.",
  "tech.tap": "T",
};

/** 五线谱 / 混排档另写的字（简谱那套「1̲」「1̇」在五线谱上对不上号；附点、延长画成音符，见 `actionicons.tsx`）。 */
export const STAFF_SHORT: Record<string, string> = {
  "dur.halve": "\u00F72", // ÷2（加倍用上面那张的 ×2）
  "oct.up": "8\u2191", "oct.down": "8\u2193",
};

// ───────────────────────── 右键菜单 ─────────────────────────

/** 在屏幕坐标 `(x, y)` 弹出菜单（摆什么见 `menuplan.ts`）。 */
export function showMenu(x: number, y: number, target: MenuTarget, r: MenuRunner): void {
  const byId = new Map(VISUAL_ACTIONS.map((a) => [a.id, a]));
  const can = (id: string): boolean => {
    const a = byId.get(id);
    return !!a && usable(a, r.mode) && r.available?.(a) !== false;
  };
  const item = (id: string) => {
    const a = byId.get(id)!;
    return {
      kind: "item" as const, label: a.label, key: keyTextOf(a, r.keySet), title: a.help,
      run: () => { r.run(a); r.refocus(); },
    };
  };
  popMenu(x, y, menuPlan(target, can).map((row): PopItem =>
    row.kind === "sep" ? row
      : row.kind === "item" ? item(row.id)
      : row.kind === "bar" ? { kind: "bar", items: row.ids.map(item) }
      : { kind: "sub", label: t(row.title), items: row.ids.map(item) }));
}
