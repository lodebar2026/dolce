// 帮助条目的「带我去」：打开那一条讲的面板。眼下去不了的（没有原图、还在开始页）不给按钮。
import type { App } from "../../editor/app";
import type { OpenFlow } from "../../editor/openflow";
import type { HelpTarget } from "../../help";
import { openSettings } from "../panels/SettingsDialog";
import { showSource } from "../shell/source";

export function canGo(app: App, to: HelpTarget): boolean {
  if (to === "settings") return true;
  if (to === "home") return !app.task.atStart.value;
  if (app.task.atStart.value) return false;
  if (to === "pages") return app.omr.sideView.available && app.omr.run.inputs.length > 0;
  if (to === "review") return app.omr.review.items.value.length > 0;
  return true;
}

export function goTo(app: App, flow: OpenFlow, to: HelpTarget): void {
  const { task } = app;
  const side = (panel: "symbols" | "parts" | "sing" | "pages"): void => {
    task.board.value = "edit";
    task.setPanel(panel);
  };
  switch (to) {
    case "symbols": case "parts": case "sing": case "pages": side(to); break;
    case "code": void showSource(app); break;
    case "review":
      task.board.value = "edit";
      task.review.value = true;
      task.reviewTab.value = "review";
      break;
    case "props":
      task.board.value = "edit";
      if (app.omr.sideView.available) {
        task.review.value = true;
        task.reviewTab.value = "props";
      }
      task.setProps(true);
      break;
    case "layout": case "export": task.board.value = to; break;
    case "settings": openSettings(app); break;
    case "pitch": app.visual.runById("edit.transpose"); break;
    case "home": flow.home(); break;
  }
}
