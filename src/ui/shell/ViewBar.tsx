// 谱面上方的版面切换器：四档内置版面（次序随谱种类）与本曲的自定义版面平级排开，「＋」新建。
import { Plus, X } from "lucide-preact";
import { useSignal } from "@preact/signals";
import type { App, ViewMode } from "../../editor/app";
import { notify } from "../../editor/ask";
import { canHoldLayouts, listLayouts, removeLayout } from "../../editor/layoutpick";
import { KIND_CONFIG, rememberView } from "../../editor/scorekind";
import { t } from "../lang";
import { Button } from "../kit/Button";
import { CompareBar } from "./CompareBar";
import { NewLayout } from "./NewLayout";
import { showSource } from "./source";

export function ViewBar({ app }: { app: App }) {
  void app.revision.value;
  const adding = useSignal<number | null>(null);
  const kind = app.scoreKind.value;
  const overlay = app.mode === "recognize";
  const custom = app.customLayout;
  const now = overlay || custom !== null ? null : app.viewMode;

  /** 叠加着原图时先退出来，再换版面 */
  const leaveOverlay = async (): Promise<void> => {
    if (app.mode === "recognize") await app.omr.sideView.setStyle("side", false);
  };
  const pick = async (v: ViewMode): Promise<void> => {
    await leaveOverlay();
    await app.setViewMode(v);
    if (app.viewMode === v) rememberView(kind, v);
  };
  const pickCustom = async (name: string): Promise<void> => {
    await leaveOverlay();
    await app.setCustomLayout(name);
  };
  const add = (button: HTMLElement): void => {
    if (canHoldLayouts(app)) {
      const bar = button.closest("#view-bar")!.getBoundingClientRect();
      // 窄屏上别伸出右边
      adding.value = Math.max(8, Math.min(button.getBoundingClientRect().left - bar.left, bar.width - 288));
      return;
    }
    notify({ id: "layout", message: t("ui.layout.cantHold", { format: app.formatLabel() }), actions: [{ label: t("ui.layout.openSource"), run: () => void showSource(app) }] });
  };
  return (
    <>
    <div class="sh-views" role="group" aria-label={t("ui.layouts")}>
      {KIND_CONFIG[kind].views.map((v) => (
        <button key={v} id={`btn-view-${v}`} type="button" class={v === now ? "active" : ""} aria-pressed={v === now} title={t(`view.${v}.title`)}
          disabled={app.views.viewDisabled(v)} onClick={() => void pick(v)}>{t(`view.${v}`)}</button>
      ))}
      {listLayouts(app).map((l) => {
        const on = !overlay && custom === l.name;
        return (
          <span key={`c:${l.name}`} class={`sh-custom${on ? " active" : ""}`}>
            <button type="button" class={on ? "active" : ""} aria-pressed={on} title={`${l.name} · ${t(`view.${l.view}`)}`} onClick={() => void pickCustom(l.name)}>{l.name}</button>
            {on && <Button kind="quiet" size="small" icon={X} title={t("layout.delete", { name: l.name })} onClick={() => void removeLayout(app, l.name)} />}
          </span>
        );
      })}
      <Button id="btn-layout-add" kind="quiet" size="small" icon={Plus} title={t("ui.layout.add")} onClick={(e) => add(e.currentTarget)} />
    </div>
    <CompareBar app={app} />
    {adding.value !== null && <NewLayout app={app} left={adding.value} onClose={() => { adding.value = null; }} />}
    </>
  );
}
