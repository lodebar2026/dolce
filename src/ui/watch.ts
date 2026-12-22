import type { App } from "../editor/app";

/** 跟着选区、光标和文档重画。`visual.runner`、`syncDoc()`、`review.selectedId()` 这些不是 signal，读它们的组件**每个都要自己调一次**：
 *  `@preact/signals` 会跳过「属性没变、读过的 signal 也没变」的子组件，父组件重画带不动它（按钮选中了音还灰着，就是这么来的） */
export function watchScore(app: App): void {
  void app.visual.tick.value;
  void app.visual.digitKeys.value;
  void app.revision.value;
}
