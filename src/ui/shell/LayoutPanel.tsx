// 版面板块的右栏：第一组是分行，其后是排版设置。
import { AlignJustify, WrapText, type LucideIcon } from "lucide-preact";
import type { App } from "../../editor/app";
import { showOptionsDialog } from "../../editor/dialogs";
import { BARS_CHOICES, type LineMode } from "../../editor/linemode";
import { t } from "../lang";
import { Button } from "../kit/Button";
import { Fold, Panel } from "../kit/controls";

export function LayoutPanel({ app }: { app: App }) {
  void app.revision.value;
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
    <Panel title={t("ui.board.layout")}>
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
      <h3 class="sh-group">{t("ui.layoutSettings")}</h3>
      <Button id="btn-options" onClick={() => showOptionsDialog(app)}>{t("ui.layoutSettings.open")}</Button>
    </Panel>
  );
}
