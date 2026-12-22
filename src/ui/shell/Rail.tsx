// 左栏：一列图标，点开一项、再点收起；一次只开一项。
import { useEffect, useRef } from "preact/hooks";
import { effect } from "@preact/signals";
import { CodeXml, Images, Shapes, UsersRound, type LucideIcon } from "lucide-preact";
import type { App } from "../../editor/app";
import { buildPalette } from "../../editor/visual/menu";
import { t, lang } from "../lang";
import { Panel } from "../kit/controls";
import { showSource } from "./source";

export function Rail({ app }: { app: App }) {
  const { task, omr } = app;
  const panel = task.panel.value;
  const item = (id: string, icon: LucideIcon, label: string, title: string, on: boolean, run: () => void) => {
    const Icon = icon;
    return (
      <button id={id} type="button" class={`sh-rail-item${on ? " active" : ""}`} aria-pressed={on} title={title} onClick={run}>
        <Icon size={20} aria-hidden="true" /><span>{label}</span>
      </button>
    );
  };
  return (
    <>
      {item("btn-palette", Shapes, t("ui.symbols"), t("ui.symbols.title"), panel === "symbols", () => task.togglePanel("symbols"))}
      {item("btn-parts", UsersRound, t("ui.parts"), t("toolbar.parts.title"), false, () => app.showParts())}
      {item("btn-code", CodeXml, t("ui.source"), t("pane.code"), app.codeVisible(), () => {
        if (app.codeVisible()) task.setPanel("none");
        else void showSource(app);
      })}
      {omr.sideView.available && omr.run.hasInputs
        && item("btn-src-pages", Images, t("ui.pages"), t("toolbar.srcPages.title"), false, () => void omr.run.showPages())}
    </>
  );
}

/** 符号库。按钮由 `buildPalette` 建（与右键菜单同一张动作表），这里只给壳与刷新时机 */
export function SymbolPanel({ app }: { app: App }) {
  const box = useRef<HTMLDivElement>(null);
  const l = lang.value;
  useEffect(() => {
    const refresh = buildPalette(box.current!, app.visual.runner);
    return effect(() => {
      void app.visual.tick.value;
      void app.revision.value;
      refresh();
    });
  }, [l]);
  return (
    <Panel title={t("ui.symbols.title")} onClose={() => app.task.setPanel("none")}>
      <div id="visual-palette" class="visual-palette" ref={box} />
    </Panel>
  );
}

/** 源码栏的标题：格式下拉（没有可切的只写格式名）、转换丢了什么 */
export function CodeHeading({ app }: { app: App }) {
  const view = app.formats.view();
  return (
    <>
      <h2>{t("pane.code")}</h2>
      {view ? (
        <select id="sel-doc-format" class="k-select" title={t("pane.docFormat.title")} aria-label={t("pane.docFormat")} value={view.current}
          onChange={(e) => {
            const v = e.currentTarget.value;
            e.currentTarget.value = view.current; // 没切成就还是原来的；切成了 view 会变
            app.formats.pick(v);
          }}>
          {view.options.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
        </select>
      ) : <span id="code-pane-meta">{app.formatLabel()}</span>}
      {view?.note && (
        <span id="doc-format-note" title={view.note.title}>
          {view.note.text}
          {view.note.action && <button type="button" class="k-link" onClick={view.note.action.run}>{view.note.action.label}</button>}
        </span>
      )}
    </>
  );
}
