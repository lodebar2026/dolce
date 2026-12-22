// 盖在整个界面上的两样：弹窗与提示条。
import { effect } from "@preact/signals";
import { render } from "preact";
import { dialogs } from "../editor/ask";
import { DialogHost } from "./kit/DialogHost";
import { Toasts } from "./kit/Toasts";
import { syncLang } from "./lang";

export function mountOverlays(): void {
  syncLang();
  const layer = (id: string): HTMLElement => {
    const el = document.createElement("div");
    el.id = id;
    document.body.append(el);
    return el;
  };
  // 弹窗要**当场**画出来（从根上 render 是同步的，组件里读 signal 则要等下一轮）：
  // 快捷键开了弹窗，紧跟着敲的字要落进框里，不能落到谱面上
  const host = layer("dialogs");
  effect(() => {
    const list = dialogs.value;
    render(<DialogHost list={list} />, host);
  });
  render(<Toasts />, layer("toasts"));
}
