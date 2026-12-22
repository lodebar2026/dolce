// 编辑板块的工具行：先是「选择 / 输入」，后面按谱种类摆常用的（`scorekind.ts::toolsFor`），别的在符号库与右键菜单里。
// 这份谱做不了的不列，只是现在的模式用不上的变灰。
import type { App } from "../../editor/app";
import { toolsFor } from "../../editor/scorekind";
import { t } from "../lang";
import { SlidersHorizontal } from "lucide-preact";
import { Button } from "../kit/Button";
import { Segmented } from "../kit/controls";
import { rightPane } from "./Inspector";
import { ACTIONS, ActionButton, canDo } from "./ActionButton";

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
    else if (canDo(app, x.split(":")[0]!)) groups[groups.length - 1]!.push(x);
  }
  const left = app.omr.review.items.value.length;
  const pane = rightPane(app);
  return (
    <>
      <Segmented label={t("ui.mode")} class="small" value={r.mode} items={[
        { value: "edit", label: t("ui.mode.select"), id: "tool-select", title: `${ACTIONS.get("mode.edit")!.help}（Esc）` },
        { value: "insert", label: t("ui.mode.insert"), id: "tool-insert", title: `${ACTIONS.get("mode.insert")!.help}（Insert / I）` },
      ]} onChange={(m) => { app.visual.runById(`mode.${m}`); r.refocus(); }} />
      <div class="sh-tools">
        {groups.filter((g) => g.length).map((g) => (
          <div class="sh-tool-group" key={g[0]}>
            {g.map((x) => {
              const [id, key] = x.split(":") as [string, string?];
              return <ActionButton key={x} app={app} id={id} k={key} class="sh-tool" />;
            })}
          </div>
        ))}
      </div>
      <Button id="btn-props" kind="quiet" size="small" icon={SlidersHorizontal} pressed={pane.open} title={t(left ? "review.toggle" : "ui.props.title")} onClick={pane.toggle} />
    </>
  );
}
