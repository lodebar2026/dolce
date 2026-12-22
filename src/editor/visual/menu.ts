// 可视化编辑的**右键菜单**与**记号面板**：给不熟悉快捷键的人用。
//
// 两者都从动作表（`keys.ts::VISUAL_ACTIONS`）生成——动作名、快捷键提示、在哪种模式下可用都取自那一份，
// 点了调的是控制器同一个 `run`，不另写一套逻辑。

import { groupLabel, DUR_KEYS, type KeySet, keyTextFor, keyTextOf, VISUAL_ACTIONS, type VisualAction, type VisualMode } from "./keys";
import { t } from "../../i18n";
import { popMenu, type PopItem } from "../popmenu";
import { inMode, menuPlan, type MenuTarget } from "./menuplan";

/** 面板里不列的：移动、轮换这类纯键盘操作，和面板自己的开关 */
const KEYBOARD_ONLY = new Set(["nav.prev", "nav.next", "nav.extendPrev", "nav.extendNext", "nav.home", "nav.end", "mark.next", "mark.prev",
  "nav.measPrev", "nav.measNext", "nav.extendMeasPrev", "nav.extendMeasNext",
  // 输品位要先进六线谱输入、按数字键（面板上点不出要输的那个数）
  "tab.fret", "tab.noteUp", "tab.noteDown", "play.toggle"]);

/** 时值按钮画的音符：64 分到全音符 */
const DUR_FACE: Record<string, string> = {
  "1": "\u{1D163}", "2": "\u{1D162}", "3": "\u{1D161}", "4": "\u{1D160}", "5": "\u{1D15F}", "6": "\u{1D15E}", "7": "\u{1D15D}",
};
/** 唱名那个动作展开成一排：1–7、0；音名 C–B；加和弦音 1–7；声部 1–4 */
const DIGITS = ["1", "2", "3", "4", "5", "6", "7", "0"];
export const ROWS: Record<string, { keys: string[]; label: (d: string) => string; title: (d: string) => string }> = {
  "note.digit": { keys: DIGITS, label: (d) => d, title: (d) => (d === "0" ? t("vis.rest") : t("vis.degree", { d })) },
  "note.letter": { keys: ["c", "d", "e", "f", "g", "a", "b"], label: (d) => d.toUpperCase(), title: (d) => t("vis.letter", { d: d.toUpperCase() }) },
  "dur.set": { keys: [...DUR_KEYS].reverse(), label: (d) => DUR_FACE[d]!, title: (d) => t(`vis.durName.${d as "1"}`) },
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

/** 提示：名称（键）：说明；没有键就不写括号 */
const tip = (name: string, key: string, help: string): string => `${name}${key ? `（${key}）` : ""}：${help}`;
const listed = (): VisualAction[] => VISUAL_ACTIONS.filter((a) => !KEYBOARD_ONLY.has(a.id));
const usable = (a: VisualAction, mode: VisualMode): boolean => inMode(a.modes, mode);

function button(label: string, title: string, onPick: () => void, cls = ""): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = cls;
  b.textContent = label;
  b.title = title;
  // 按下时不抢谱面的焦点
  b.addEventListener("mousedown", (e) => e.preventDefault());
  b.addEventListener("click", onPick);
  return b;
}

// ───────────────────────── 记号面板 ─────────────────────────

/** 面板上每个按钮显示什么：尽量用谱面上看得到的那个符号（缺省用动作名）。完整名称与快捷键在按钮的提示里。
 *  八度点、减时线、附点用组合字符叠在「1」上，与谱面上的样子一致。 */
export const SHORT: Record<string, string> = {
  "mode.insert": "\u258F", // ▏ 竖线光标
  "mode.edit": "\u25AE", // ▮ 方块光标
  "step.up": "\u2191", "step.down": "\u2193", // ↑ ↓ 音级
  "semi.up": "+\u00BD", "semi.down": "\u2212\u00BD", // ±½ 半音
  "oct.up": "1\u0307", // 1̇
  "oct.down": "1\u0323", // 1̣
  "acc.sharp": "\u266F", "acc.flat": "\u266D", "acc.natural": "\u266E",
  "dur.halve": "1\u0332", // 1̲ 加减时线
  "dur.double": "\u00D72", // ×2
  "dur.dot": "1\u00B7", // 1·
  "sus.add": "1 \u2013", // 1 –
  "slur.toggle": "\u2322", // ⌢
  "tie.toggle": "\u2040", // ⁀
  "tuplet.toggle": "\u23B43\u23B5", // ⎴3⎵
  "deco.fermata": "\u{1D110}", // 𝄐
  "deco.accent": ">",
  "bar.insert": "|",
  "brk.line": "\u21B5", // ↵
  "brk.page": "\u2913", // ⤓
  "del.forward": "\u2326", // ⌦
  "del.back": "\u232B", // ⌫
  "meas.append": "+\u2502", "meas.insert": "\u2502+", "meas.delete": "\u2212\u2502",
  "meas.key": "1=", "meas.time": "\u00BE", "meas.tempo": "\u2669=",
  "bar.single": "\u2502", "bar.double": "\u2016", "bar.final": "\u2502\u258C", "bar.repeatStart": "\u2016:", "bar.repeatEnd": ":\u2016",
  "volta.1": "\u23B41.", "volta.2": "\u23B42.",
  "jump.segno": "\u{1D10B}", "jump.coda": "\u{1D10C}", "jump.dc": "D.C.", "jump.ds": "D.S.", "jump.fine": "Fine",
  "move.prev": "\u21E0", "move.next": "\u21E2", // ⇠ ⇢
  "move.measPrev": "\u21C7", "move.measNext": "\u21C9", // ⇇ ⇉
  "span.endPrev": "\u2322\u2190", "span.endNext": "\u2322\u2192", // ⌢← ⌢→
  "sel.beamGroup": "\u266B", // ♫
  "issue.prev": "\u2190!", "issue.next": "!\u2192",
  "deco.staccato": "\u2022", "deco.tenuto": "\u2012", "deco.marcato": "^", "deco.staccatissimo": "\u25BE",
  "deco.fermataInv": "\u{1D111}", "deco.trill": "tr", "deco.mordent": "\u223F", "deco.turn": "\u223D",
  "wedge.cresc": "\u{1D192}", "wedge.dim": "\u{1D193}", // 𝆒 𝆓
  "ottava.up": "8va", "ottava.down": "8vb",
  "grace.toggle": "\u266A\u0338", // ♪̸
  "meas.keyReread": "1=\u21BB", "meas.clef": "\u{1D11E}", "meas.clefReread": "\u{1D11E}\u21BB",
  "view.formatMarks": "\u00B6", // ¶
  "nav.gotoMeasure": "\u2192\u2116", // →№
  "edit.transpose": "\u21C5", // ⇅
  "edit.transcribe": "1=?",
  "edit.undo": "\u21B6", // ↶
  "edit.redo": "\u21B7", // ↷
  "tab.focus": "TAB",
  "tab.stringUp": "\u2191\u2550", "tab.stringDown": "\u2193\u2550", // ↑═ ↓═ 换弦
  "tech.legato": "H/P", "tech.hammer-on": "H", "tech.pull-off": "P", "tech.slide": "sl.", "tech.bend": "\u2934", // ⤴
  "tech.vibrato": "\u223F\u223F", "tech.palm-mute": "P.M.", "tech.let-ring": "l.r.", "tech.harmonic": "\u25C7", // ◇
  "tech.dead": "\u00D7", "tech.ghost": "( )", "tech.tap": "T",
};

/** 五线谱 / 混排档换成音符的那几个（简谱那套「1̲」「1·」在五线谱上对不上号）。 */
export const STAFF_SHORT: Record<string, string> = {
  "dur.halve": "\u266A", // ♪ 减半
  "dur.double": "\u{1D15E}", // 𝅗𝅥 加倍
  "dur.dot": "\u2669.", // ♩.
  "sus.add": "\u2669+", // ♩+ 多一拍
  "oct.up": "8\u2191", "oct.down": "8\u2193",
};

/** 把面板建进 `root`；返回刷新函数（模式一变，按钮可用与否跟着变）。 */
export function buildPalette(root: HTMLElement, r: MenuRunner): () => void {
  root.replaceChildren();
  const entries: { a: VisualAction; el: HTMLButtonElement }[] = [];
  const groups = new Map<string, HTMLElement>();
  for (const a of listed()) {
    let g = groups.get(a.group);
    if (!g) {
      g = document.createElement("div");
      g.className = "visual-palette-group";
      g.dataset.group = a.group;
      g.dataset.label = groupLabel(a.group);
      groups.set(a.group, g);
      root.appendChild(g);
    }
    const row = ROWS[a.id];
    if (row) {
      for (const d of row.keys) {
        const el = button(row.label(d), tip(row.title(d), keyTextFor(a, r.keySet, d), a.help), () => {
          r.run(a, d);
          r.refocus();
        }, "visual-palette-digit");
        g.appendChild(el);
        entries.push({ a, el });
      }
      continue;
    }
    const el = button(SHORT[a.id] ?? a.label, tip(a.label, keyTextOf(a, r.keySet), a.help), () => {
      r.run(a);
      r.refocus();
    });
    g.appendChild(el);
    entries.push({ a, el });
  }
  return () => {
    const staff = r.surface === "staff";
    for (const { a, el } of entries) {
      el.disabled = !usable(a, r.mode) || r.available?.(a) === false;
      const alt = STAFF_SHORT[a.id];
      if (alt && !ROWS[a.id]) el.textContent = staff ? alt : SHORT[a.id] ?? a.label;
    }
  };
}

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
