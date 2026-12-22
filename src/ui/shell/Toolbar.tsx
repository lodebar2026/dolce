// 编辑板块的工具行：先是「选择 / 输入」，后面按谱种类摆常用的（`scorekind.ts::toolsFor`），别的在符号库与右键菜单里。
// 这份谱做不了的不列，只是现在的模式用不上的变灰。
import type { App } from "../../editor/app";
import { toolsFor } from "../../editor/scorekind";
import { halvingsOfKey, keyTextFor, keyTextOf, VISUAL_ACTIONS } from "../../editor/visual/keys";
import { ROWS, SHORT, STAFF_SHORT } from "../../editor/visual/menu";
import { inMode } from "../../editor/visual/menuplan";
import type { CompareStyle } from "../../editor/omrcompare";
import { t } from "../lang";
import { Segmented, Switch } from "../kit/controls";

/** 工具行里写短名（动作表的全名在提示里） */
const FACE: Record<string, "ui.tool.lyric" | "ui.tool.chord"> = { "lyric.entry": "ui.tool.lyric", "chord.entry": "ui.tool.chord" };
const BY_ID = new Map(VISUAL_ACTIONS.map((a) => [a.id, a]));

export function Toolbar({ app }: { app: App }) {
  void app.visual.tick.value;
  void app.revision.value;
  const r = app.visual.runner;
  const surface = app.surfaceKind();
  const tools = toolsFor(app.scoreKind.value, surface, app.visual.tab.selectionStringed());
  // 分组：一组里一个能用的都没有就整组不要，分隔线跟着少
  const groups: string[][] = [[]];
  for (const x of tools) {
    if (x === "|") groups.push([]);
    else {
      const a = BY_ID.get(x.split(":")[0]!);
      if (a && r.available?.(a) !== false) groups[groups.length - 1]!.push(x);
    }
  }
  const side = app.omr.sideView;
  return (
    <>
      <Segmented label={t("ui.mode")} class="small" value={r.mode} items={[
        { value: "edit", label: t("ui.mode.select"), id: "tool-select", title: `${BY_ID.get("mode.edit")!.help}（Esc）` },
        { value: "insert", label: t("ui.mode.insert"), id: "tool-insert", title: `${BY_ID.get("mode.insert")!.help}（Insert / I）` },
      ]} onChange={(m) => { app.visual.runById(`mode.${m}`); r.refocus(); }} />
      <div class="sh-tools">
        {groups.filter((g) => g.length).map((g) => (
          <div class="sh-tool-group" key={g[0]}>
            {g.map((x) => {
              const [id, key] = x.split(":") as [string, string?];
              const a = BY_ID.get(id)!;
              const row = key === undefined ? undefined : ROWS[id];
              const name = row ? row.title(key!) : a.label;
              const face = row ? row.label(key!) : (surface === "staff" ? STAFF_SHORT[id] : undefined) ?? SHORT[id] ?? (FACE[id] ? t(FACE[id]) : a.label);
              const keyText = row ? keyTextFor(a, r.keySet, key!) : keyTextOf(a, r.keySet);
              // 输入模式下当前时值是哪个，亮着
              const pressed = id === "dur.set" && r.mode === "insert" ? app.visual.curDur.halvings === halvingsOfKey(key!) : undefined;
              return (
                <button key={x} type="button" class="sh-tool" data-act={x} title={`${name}${keyText ? `（${keyText}）` : ""}`} aria-label={name} aria-pressed={pressed}
                  disabled={!inMode(a.modes, r.mode)} onMouseDown={(e) => e.preventDefault()} onClick={() => { r.run(a, key); r.refocus(); }}>{face}</button>
              );
            })}
          </div>
        ))}
      </div>
      {side.available && side.on && (
        <div class="sh-compare">
          <Segmented<CompareStyle> label={t("ui.compare")} class="small" value={side.style} onChange={(s) => void side.setStyle(s)} items={[
            { value: "side", label: t("ui.compare.side"), id: "compare-side", title: t("ui.compare.side.title") },
            { value: "overlay", label: t("ui.compare.overlay"), id: "compare-overlay", title: t("ui.compare.overlay.title"), disabled: !side.canOverlay },
          ]} />
          {side.style === "overlay" && <Switch id="chk-source" checked={side.source.value} title={t("ui.compare.source.title")} onChange={(v) => side.setSource(v)}>{t("ui.compare.source")}</Switch>}
        </div>
      )}
    </>
  );
}
