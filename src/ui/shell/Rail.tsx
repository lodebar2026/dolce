// 左栏：一列图标，点开一项、再点收起；一次只开一项。
import { CodeXml, Images, Shapes, UsersRound, X, type LucideIcon } from "lucide-preact";
import type { App } from "../../editor/app";
import { Button } from "../kit/Button";
import { t } from "../lang";
import type { OpenFlow } from "../../editor/openflow";
import { PagesPanel } from "../panels/PagesPanel";
import { PartsPanel } from "../panels/PartsPanel";
import { SingPanel } from "../panels/SingPanel";
import { SymbolsPanel } from "../panels/SymbolsPanel";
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
      {item("btn-parts", UsersRound, t("ui.parts"), t("toolbar.parts.title"), panel === "parts", () => task.togglePanel("parts"))}
      {item("btn-code", CodeXml, t("ui.source"), t("pane.code"), app.codeVisible(), () => {
        if (app.codeVisible()) task.setPanel("none");
        else void showSource(app);
      })}
      {omr.sideView.available && omr.run.inputs.length > 0
        && item("btn-src-pages", Images, t("ui.pages"), t("toolbar.srcPages.title"), panel === "pages", () => task.togglePanel("pages"))}
    </>
  );
}

/** 左栏正文：开着哪一项就是哪一项 */
export function SidePanelHost({ app, flow }: { app: App; flow: OpenFlow }) {
  switch (app.task.panel.value) {
    case "symbols": return <SymbolsPanel app={app} />;
    case "parts": return <PartsPanel app={app} />;
    case "pages": return app.omr.sideView.available && app.omr.run.inputs.length ? <PagesPanel app={app} flow={flow} /> : null;
    case "sing": return <SingPanel app={app} />;
    default: return null;
  }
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
      <Button kind="quiet" size="small" icon={X} title={t("help.close")} onClick={() => app.task.setPanel("none")} class="sh-code-close" />
    </>
  );
}
