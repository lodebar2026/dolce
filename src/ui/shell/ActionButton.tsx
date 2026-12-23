// 动作表（editor/visual/keys.ts）里一个动作的按钮：工具行与符号库共用。
import type { App } from "../../editor/app";
import { halvingsOfKey, keyTextFor, keyTextOf, VISUAL_ACTIONS } from "../../editor/visual/keys";
import { ROWS, SHORT, STAFF_SHORT } from "../../editor/visual/menu";
import { inMode } from "../../editor/visual/menuplan";
import { t } from "../lang";
import { watchScore } from "../watch";
import { ACTION_ICONS, STAFF_ICONS } from "./actionicons";

export const ACTIONS = new Map(VISUAL_ACTIONS.map((a) => [a.id, a]));
/** 有的动作名太长，按钮上写短的（全名在提示里） */
const FACE: Record<string, "ui.tool.lyric" | "ui.tool.chord"> = { "lyric.entry": "ui.tool.lyric", "chord.entry": "ui.tool.chord" };

/** 这份谱做得了 */
export function canDo(app: App, id: string): boolean {
  const a = ACTIONS.get(id);
  return !!a && app.visual.runner.available?.(a) !== false;
}

/** 眼前是五线谱（混排、五线谱的叠加核对同此） */
const onStaff = (app: App): boolean => app.surfaceKind() === "staff" || (app.surfaceKind() === "recognize" && app.scoreKind.value !== "jianpu");

/** 按钮上写什么、叫什么、是什么键。`key`：唱名 5、音名 C 这类成排的动作里是哪一个 */
export function actionText(app: App, id: string, key?: string): { face: string; name: string; keyText: string; help: string } {
  const a = ACTIONS.get(id)!, r = app.visual.runner;
  const row = key === undefined ? undefined : ROWS[id];
  const staff = onStaff(app);
  if (row) {
    const letter = staff && id === "note.letter"; // 五线谱上不提唱名
    return { face: row.label(key!), name: letter ? t("vis.letterStaff", { d: key!.toUpperCase() }) : row.title(key!),
      keyText: keyTextFor(a, r.keySet, key!), help: letter ? t("vis.letterStaffHelp") : a.help };
  }
  const beat = staff && id === "sus.add"; // 五线谱上没有增时线
  return { face: (staff ? STAFF_SHORT[id] : undefined) ?? SHORT[id] ?? (FACE[id] ? t(FACE[id]) : a.label), name: beat ? t("vis.addBeat") : a.label,
    keyText: keyTextOf(a, r.keySet), help: beat ? t("vis.addBeatHelp") : a.help };
}

/** 现在的模式用不上的变灰；做不了的由调用方先滤掉（`canDo`）。`wide`：字后面写全名（搜索结果）；`on`：选中的音已经有它（属性栏） */
export function ActionButton({ app, id, k, class: cls, wide, on }: { app: App; id: string; k?: string; class: string; wide?: boolean; on?: boolean }) {
  watchScore(app);
  const a = ACTIONS.get(id)!, r = app.visual.runner;
  const { face: words, name, keyText, help } = actionText(app, id, k);
  const slot = k === undefined ? id : `${id}:${k}`;
  const face = (onStaff(app) ? STAFF_ICONS[slot] ?? STAFF_SHORT[id] : undefined) ?? ACTION_ICONS[slot] ?? words;
  // 输入模式下当前时值是哪个，亮着
  const pressed = id === "dur.set" && r.mode === "insert" ? app.visual.curDur.halvings === halvingsOfKey(k!) : on;
  return (
    <button type="button" class={cls} data-act={k === undefined ? id : `${id}:${k}`} title={`${name}${keyText ? `（${keyText}）` : ""}：${help}`} aria-label={name}
      aria-pressed={pressed} disabled={!inMode(a.modes, r.mode)} onMouseDown={(e) => e.preventDefault()}
      onClick={() => { r.run(a, k); r.refocus(); }}>
      {wide ? <><b>{face}</b><span>{name}</span>{keyText && <kbd>{keyText}</kbd>}</> : face}
    </button>
  );
}
