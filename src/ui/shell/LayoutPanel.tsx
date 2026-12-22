// 版面板块的右栏：第一组是分行（含在选中的音后面手动断开），其后是纸张、大小、页眉、颜色。
import { AlignJustify, WrapText, type LucideIcon } from "lucide-preact";
import type { App } from "../../editor/app";
import { BARS_CHOICES, type LineMode } from "../../editor/linemode";
import { t } from "../lang";
import { canDo } from "./ActionButton";
import { Button } from "../kit/Button";
import { Fold, Panel, Segmented } from "../kit/controls";
import { LayoutSettings } from "../panels/LayoutSettings";

export function LayoutPanel({ app }: { app: App }) {
  void app.revision.value;
  void app.visual.tick.value;
  const { lines } = app;
  const mode = lines.mode.value;
  const n = lines.bars.value;
  const inText = app.layouts.inText;
  const card = (id: string, value: LineMode, Icon: LucideIcon, name: string, sub: string) => (
    <button id={id} type="button" class={`sh-card${mode === value ? " active" : ""}`} aria-pressed={mode === value} onClick={() => lines.setLineMode(value)}>
      <Icon size={22} aria-hidden="true" />
      <span><strong>{name}</strong><small>{sub}</small></span>
    </button>
  );
  return (
    <Panel title={t("ui.board.layout")} onHelp={() => app.task.openHelp("phrase")}>
      <h3 class="sh-group">{t("ui.lines")}</h3>
      {lines.available.value ? (
        <>
          <div class="sh-cards">
            {card("btn-phrase", "phrase", WrapText, t("ui.lines.phrase"), t("ui.lines.phrase.sub"))}
            {card("btn-layout-original", "original", AlignJustify, t("ui.lines.original"), t("ui.lines.original.sub"))}
          </div>
          <p class="k-hint">{t(inText ? "ui.lines.perView" : "ui.lines.rewrites")}</p>
          <Fold title={t("ui.lines.more")} open={mode === "bars"}>
            <div class="sh-bars">
              <Button id="btn-bars" size="small" pressed={mode === "bars"} title={t("toolbar.bars.title")} onClick={() => lines.setLineMode("bars")}>{t("ui.lines.bars")}</Button>
              <select id="sel-bars-per-line" class="k-select" aria-label={t("toolbar.barsCount")} value={String(n)} onChange={(e) => lines.setLineMode("bars", Number(e.currentTarget.value))}>
                {BARS_CHOICES.map((b) => <option key={b} value={String(b)}>{t("ui.lines.barsN", { n: b })}</option>)}
              </select>
            </div>
            {lines.canBake && (
              <>
                <Button id="btn-bake-lines" size="small" onClick={() => lines.bakeLineBreaks()}>{t("ui.lines.bake")}</Button>
                <p class="k-hint">{t("ui.lines.bake.hint")}</p>
              </>
            )}
          </Fold>
        </>
      ) : <p class="k-hint">{t("ui.lines.unavailable")}</p>}
      <ManualBreak app={app} />
      <LayoutSettings app={app} />
    </Panel>
  );
}

/** 选中的音后面：自动 / 换行 / 换页 */
function ManualBreak({ app }: { app: App }) {
  void app.revision.value; // 父组件重画带不动属性没变的子组件，得自己订阅
  void app.visual.tick.value;
  if (!canDo(app, "brk.line")) return null;
  const picked = !app.view.state.selection.main.empty && app.visual.selectedEntries().some((e) => e.kind === "note");
  if (!picked) return <p class="k-hint">{t("ui.break.pick")}</p>;
  const now = app.visual.breaks.breakAfterSelection();
  type Kind = "auto" | "line" | "page";
  const value: Kind = now ? (now.page ? "page" : "line") : "auto";
  return (
    <div class="lay-break">
      <span class="k-row-label">{t("ui.break")}</span>
      <Segmented<Kind> id="lay-break" class="small" label={t("ui.break")} value={value} onChange={(k) => app.visual.breaks.setAfterSelection(k)} items={[
        { value: "auto", label: t("ui.break.auto"), id: "lay-break-auto" },
        { value: "line", label: t("ui.break.line"), id: "lay-break-line", title: t("ui.break.hint") },
        ...(canDo(app, "brk.page") ? [{ value: "page" as const, label: t("ui.break.page"), id: "lay-break-page", title: t("ui.break.hint") }] : []),
      ]} />
    </div>
  );
}
