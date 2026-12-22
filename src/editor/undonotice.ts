// 「做完了，可以撤销」的提示条：只撤这一步。之后又改了谱，提示条自己收起，免得撤掉的是别的改动。
import { effect } from "@preact/signals-core";
import type { App } from "./app";
import { notify } from "./ask";
import { t } from "../i18n";

/** `restore`：撤销之后把不在原文里的会话设置（声部的静音、隐藏……）也还原。 */
export function undoNotice(app: App, message: string, restore?: () => void): void {
  const after = app.getText();
  let stop = (): void => {};
  let watch = (): void => {};
  stop = notify({
    message, timeout: 12_000,
    actions: [{
      label: t("ui.undo"),
      run: () => {
        watch();
        if (app.getText() !== after) return;
        void app.visual.runById("edit.undo");
        restore?.();
      },
    }],
  });
  watch = effect(() => {
    void app.revision.value;
    if (app.getText() === after) return;
    stop();
    queueMicrotask(() => watch());
  });
}
