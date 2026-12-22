// 快捷键表：由动作表生成，三种谱的输入键不同，缺省看眼下用的那一套。
import { useSignal } from "@preact/signals";
import { groupLabel, KEY_SETS, VISUAL_ACTIONS, type ActionGroup, type KeySet, type VisualAction } from "../../editor/visual/keys";
import { t } from "../lang";
import { Segmented } from "../kit/controls";

/** 不在动作表里的键：缩放、翻页、帮助（`main.ts::wireKeys`） */
const GENERAL = [
  ["help.keys.zoom", "Ctrl/⌘ + · Ctrl/⌘ −"], ["help.keys.zoomReset", "Ctrl/⌘ 0"], ["help.keys.page", "PageUp · PageDown"],
  ["help.keys.ends", "Ctrl+Home · Ctrl+End"], ["help.keys.help", "F1"],
] as const;

export interface KeyLine { id: string; group: ActionGroup | "general"; label: string; keys: string; help: string }

/** 一个动作在这套键组里的一行；这套键组里没有它的键（五线谱的「时值」在简谱里）为 null */
function lineOf(a: VisualAction, set: KeySet): KeyLine | null {
  const own = set === "jianpu" ? undefined : a.sets?.[set];
  const keys = own ? own.keyText : a.web ? t("help.webKeys", { keys: a.keyText, web: a.web.keyText }) : a.keyText;
  if (!keys) return null;
  const mode = a.modes ? t("help.onlyMode", { mode: t(a.modes[0] === "edit" ? "help.modeEdit" : "help.modeInsert") }) : "";
  return { id: a.id, group: a.group, label: a.label, keys, help: a.help + mode };
}

export function keyLines(set: KeySet): KeyLine[] {
  const general = GENERAL.map(([k, keys]): KeyLine => ({ id: k, group: "general", label: t(k), keys, help: "" }));
  return [...VISUAL_ACTIONS.flatMap((a) => lineOf(a, set) ?? []), ...general];
}

export function KeyList({ lines }: { lines: readonly KeyLine[] }) {
  return (
    <ul class="hp-keys">
      {lines.map((l) => <li key={l.id}><span>{l.label}</span><kbd>{l.keys}</kbd>{l.help && <small>{l.help}</small>}</li>)}
    </ul>
  );
}

export function Shortcuts({ now }: { now: KeySet }) {
  const set = useSignal<KeySet>(now);
  const lines = keyLines(set.value);
  // 按分组归拢（动作表里同组的不一定挨着），组的先后按首次出现
  const groups = [...new Set(lines.map((l) => l.group))];
  return (
    <>
      <Segmented<KeySet> class="small" label={t("help.group.keys")} value={set.value} onChange={(v) => { set.value = v; }}
        items={KEY_SETS.map((v) => ({ value: v, label: t(`help.keySet.${v}`) }))} />
      {groups.map((g) => (
        <section key={g}>
          <h3 class="sh-group">{g === "general" ? t("help.keys.general") : groupLabel(g)}</h3>
          <KeyList lines={lines.filter((l) => l.group === g)} />
        </section>
      ))}
    </>
  );
}
