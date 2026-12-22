import type { App } from "../../editor/app";

/** 打开源码栏。`.musicxml` 没有源码可看，先换成能编辑的文本格式；没换成就不开。 */
export async function showSource(app: App): Promise<void> {
  if (!app.hasCodePane()) await app.openSourceView();
  if (!app.hasCodePane()) return;
  app.task.board.value = "edit";
  app.task.setPanel("code");
}
