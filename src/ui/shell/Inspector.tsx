// 右栏：编辑板块是「属性」，版面板块是版面设置。
import type { App } from "../../editor/app";
import { PropsPanel } from "../panels/PropsPanel";
import { LayoutPanel } from "./LayoutPanel";

/** 对照原图时右边让给原图与待检查的内容，不摆属性 */
export function inspectorOpen(app: App): boolean {
  const board = app.task.board.value;
  return board === "layout" || (board === "edit" && app.task.props.value && !app.omr.sideView.showing);
}

export function Inspector({ app }: { app: App }) {
  if (!inspectorOpen(app)) return null;
  return app.task.board.value === "layout" ? <LayoutPanel app={app} /> : <PropsPanel app={app} />;
}
