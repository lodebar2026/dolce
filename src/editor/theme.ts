// 深浅主题：跟随系统 / 浅色 / 深色。算好的结果写在 `<html data-theme>` 上，颜色见 ui/tokens.css。
import { signal } from "@preact/signals-core";

export type ThemePref = "auto" | "light" | "dark";
const STORE_KEY = "dolce-theme";

export const themePref = signal<ThemePref>("auto");

const media = typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: dark)") : null;

function apply(): void {
  const p = themePref.peek();
  document.documentElement.dataset.theme = p === "auto" ? (media?.matches ? "dark" : "light") : p;
}

export function initTheme(): void {
  try {
    const v = localStorage.getItem(STORE_KEY);
    if (v === "light" || v === "dark") themePref.value = v;
  } catch { /* 存储不可用：跟随系统 */ }
  apply();
  media?.addEventListener("change", apply);
}

export function setTheme(p: ThemePref): void {
  themePref.value = p;
  try {
    if (p === "auto") localStorage.removeItem(STORE_KEY);
    else localStorage.setItem(STORE_KEY, p);
  } catch { /* 记不住就算了 */ }
  apply();
}
