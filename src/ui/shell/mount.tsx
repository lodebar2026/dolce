// 外壳：把各块组件挂进 index.html 里的骨架，并按当前在做什么决定哪几块露出来。
// 谱面、源码、原图栏的内部仍由各自的控制器画，这里不碰。
import { effect } from "@preact/signals";
import { render, type ComponentChild } from "preact";
import type { App } from "../../editor/app";
import type { OpenFlow } from "../../editor/openflow";
import { t } from "../lang";
import { HelpPanel } from "../help/HelpPanel";
import { mountMidiDialog } from "../panels/MidiDialog";
import { mountPitchDialog } from "../panels/PitchDialog";
import { ExportPage } from "./ExportPage";
import { Header } from "./Header";
import { Inspector, inspectorOpen } from "./Inspector";
import { CodeHeading, Rail, SidePanelHost } from "./Rail";
import { Progress, StartScreen } from "./StartScreen";
import { RecognizeFailed } from "./RecognizeFailed";
import { StatusBar } from "./StatusBar";
import { Toolbar } from "./Toolbar";
import { ViewBar } from "./ViewBar";

const byId = (id: string): HTMLElement => document.getElementById(id)!;

export function mountShell(app: App, flow: OpenFlow): void {
  const { task } = app;
  const put = (id: string, node: ComponentChild): void => {
    const el = byId(id);
    el.replaceChildren(); // 开始页的静态文字（见 index.html）由组件接管
    render(node, el);
  };
  put("app-header", <Header app={app} flow={flow} />);
  put("toolbar", <Toolbar app={app} />);
  put("rail", <Rail app={app} />);
  put("side-panel", <SidePanelHost app={app} flow={flow} />);
  put("code-heading", <CodeHeading app={app} />);
  put("view-bar", <ViewBar app={app} />);
  put("inspector", <Inspector app={app} />);
  put("export-page", <ExportPage app={app} />);
  put("recognize-failed", <RecognizeFailed app={app} flow={flow} />);
  put("start-screen", <StartScreen app={app} flow={flow} />);
  put("recognition-progress", <Progress app={app} />);
  put("help-panel", <HelpPanel app={app} flow={flow} />);
  put("statusbar", <StatusBar app={app} />);
  mountPitchDialog(app);
  mountMidiDialog();

  const root = byId("app"), body = byId("body");
  effect(() => {
    const start = task.atStart.value;
    const board = task.board.value;
    root.classList.toggle("is-starting", start);
    root.dataset.board = board;
    byId("start-screen").hidden = !start;
    byId("toolbar").hidden = start || board !== "edit";
    byId("statusbar").hidden = start || board === "export";
    byId("rail").hidden = board !== "edit";
    // 识别途中、没识别成时谱面还没有：左栏只给「原图页」
    const bare = app.omr.run.pending !== null || app.omr.run.failed.value !== null;
    byId("side-panel").hidden = board !== "edit" || task.panel.value === "none" || task.panel.value === "code" || (bare && task.panel.value !== "pages");
    byId("side-panel").dataset.panel = task.panel.value;
    byId("inspector").hidden = !inspectorOpen(app);
    byId("export-page").hidden = board !== "export";
  });
  // 识别途中只看原图与进度：工具照旧占着位置但不给用，出结果时画面不跳
  effect(() => {
    const failed = app.omr.run.failed.value !== null;
    const on = app.omr.run.pending !== null || failed;
    root.classList.toggle("is-recognizing", on);
    byId("recognize-failed").hidden = !failed;
    byId("score-pane").inert = failed; // 被失败说明盖着，别让键盘改到后面那份谱
    for (const id of ["toolbar", "rail", "view-bar"]) byId(id).inert = on;
  });
  effect(() => { byId("recognition-progress").hidden = !task.covering.value; });
  // 源码栏藏着的时候量不出行高，露出来要让编辑器重量一遍
  effect(() => {
    const code = app.codeVisible();
    if (body.classList.toggle("no-code", !code) === false) app.view.requestMeasure();
  });
  effect(() => {
    const open = task.help.value !== null;
    byId("help-panel").hidden = !open;
    body.classList.toggle("with-help", open);
  });
  // 侧栏、抽屉一开一收，谱面区跟着变：等排好了再看选中的音还在不在眼前
  effect(() => {
    void [task.panel.value, task.board.value, inspectorOpen(app), task.help.value];
    requestAnimationFrame(() => app.syncView.keepInView());
  });
  // 原图只在「编辑」板块摆着
  effect(() => { void app.omr.sideView.hold(task.board.value !== "edit"); });
  // 标签页上写曲名
  effect(() => {
    void app.revision.value;
    document.title = task.atStart.value ? t("app.windowTitle") : `${app.documentTitle() || t("file.untitled")} - ${t("app.windowTitle")}`;
  });
}
