// 界面语言接进 signal：组件里用这里的 `t`，切换语言后自动重画。
import { signal } from "@preact/signals";
import { getLang, onLangChange, t as translate, type MsgKey } from "../i18n";

const lang = signal(getLang());
onLangChange((l) => { lang.value = l; });

export function t(key: MsgKey, params?: Record<string, string | number>): string {
  void lang.value; // 订阅
  return translate(key, params);
}
/** `initLang` 不发通知：开机定完语言后同步一次 */
export function syncLang(): void { lang.value = getLang(); }
export { lang };
