// 编辑板块的工具行：先是「选择 / 输入」，后面按谱种类摆常用的（`scorekind.ts::toolsFor`），别的在符号库与右键菜单里。
// 这份谱做不了的不列，只是现在的模式用不上的变灰。
import type { App } from "../../editor/app";
import { toolsFor } from "../../editor/scorekind";
import type { CompareStyle } from "../../editor/omrcompare";
import { t } from "../lang";
import { Check, ChevronLeft, ChevronRight, Columns2, Rows2, SlidersHorizontal } from "lucide-preact";
import { Button } from "../kit/Button";
import { Segmented, Switch } from "../kit/controls";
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
  const side = app.omr.sideView;
  const { review } = app.omr;
  const left = review.items.value.length;
  const pane = rightPane(app);
  return (
    <>
      {left > 0 && (
        <div class="sh-tool-group sh-review">
          <Button id="btn-review-prev" kind="quiet" size="small" icon={ChevronLeft} keepFocus title={`${t("review.prev")}（Shift+F8）`} onClick={() => review.step(-1)} />
          <Button id="btn-review-next" kind="quiet" size="small" icon={ChevronRight} keepFocus title={`${t("review.next")}（F8）`} onClick={() => review.step(1)} />
          <Button id="btn-review-confirm" size="small" icon={Check} keepFocus title={`${t("va.review.confirm.help")}（Ctrl/⌘+Enter）`} onClick={() => review.confirm()}>{t("va.review.confirm.label")}</Button>
        </div>
      )}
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
      {side.showing && (
        <div class="sh-compare">
          <Segmented<CompareStyle> label={t("ui.compare")} class="small" value={side.style} onChange={(s) => void side.setStyle(s)} items={[
            { value: "side", label: t("ui.compare.side"), id: "compare-side", title: t("ui.compare.side.title") },
            { value: "overlay", label: t("ui.compare.overlay"), id: "compare-overlay", title: t("ui.compare.overlay.title"), disabled: !side.canOverlay },
          ]} />
          {side.style === "side" && <Button id="btn-stack" kind="quiet" size="small" icon={side.stack.value ? Columns2 : Rows2} title={t(side.stack.value ? "ui.compare.columns" : "ui.compare.rows")} onClick={() => side.setStack(!side.stack.value)} />}
          {side.style === "overlay" && <Switch id="chk-source" checked={side.source.value} title={t("ui.compare.source.title")} onChange={(v) => side.setSource(v)}>{t("ui.compare.source")}</Switch>}
        </div>
      )}
      <Button id="btn-props" kind="quiet" size="small" icon={SlidersHorizontal} pressed={pane.open} title={t(left ? "review.toggle" : "ui.props.title")} onClick={pane.toggle} />
    </>
  );
}
