// 自定义版面（规范 123格式 §9.1）的增删：列出本曲的版面，新建、删除改原文的 `%%layout` 行（一次 `setText`、一步撤销）。
// 只有 123 / ABC 存得下，别的格式没有（`canHoldLayouts`）。

import type { ScoreDoc } from "../model/doc";
import { customLayouts, viewOfLayout, VIEW_LAYOUT, type LayoutView } from "../jianpu/layoutdoc";
import { dolce } from "../common/dolce";
import { t } from "../i18n";
import type { App } from "./app";
import { undoNotice } from "./undonotice";

/** 要的宿主能力（App 实现） */
export interface LayoutPickHost {
  readonly docFormat: string;
  readonly customLayout: string | null;
  setCustomLayout(name: string | null): Promise<void>;
  currentScoreDoc(): ScoreDoc | null;
  getText(): string;
  setText(text: string): void;
}

/** 版面名不能带空白与 `=`（`%%layout 名 键=值` 按空白切），也不能撞内置名 */
function badName(name: string, taken: ReadonlySet<string>): boolean {
  return !name || /[\s=,*]/.test(name) || taken.has(name) || (Object.values(VIEW_LAYOUT) as string[]).includes(name);
}

/** 这种格式存得下自定义版面 */
export function canHoldLayouts(h: Pick<LayoutPickHost, "docFormat">): boolean {
  return h.docFormat === "123" || h.docFormat === "abc";
}

/** 本曲的自定义版面与各自照哪一档排 */
export function listLayouts(h: LayoutPickHost): { name: string; view: LayoutView }[] {
  if (!canHoldLayouts(h)) return [];
  return customLayouts(h.currentScoreDoc()?.songs[0]).flatMap((l) => {
    const view = viewOfLayout(l);
    return view ? [{ name: l.name, view }] : []; // `base=` 写错的没有档可照，不列
  });
}

/** 删掉一个版面。直接删，提示条可撤销 */
export async function removeLayout(app: App, name: string): Promise<void> {
  const text = app.getText();
  const songs = Math.max(1, app.currentScoreDoc()?.songs.length ?? 1);
  let out = text;
  for (let i = 0; i < songs; i++) out = dolce().abcRemoveLayout(out, i, name);
  const was = app.customLayout === name;
  if (was) await app.setCustomLayout(null);
  if (out === text) return;
  app.setText(out);
  undoNotice(app, t("layout.deleted", { name }), () => { if (was) void app.setCustomLayout(name); });
}

/** 新建并切过去：名字、以哪个版面为底（纸张字号建好后在版面右栏调）。每一首都写。名字不能用回 false */
export function createLayout(h: LayoutPickHost, name: string, base: LayoutView): boolean {
  const doc = h.currentScoreDoc();
  const taken = new Set((doc?.songs ?? []).flatMap((s) => (s.layouts ?? []).map((l) => l.name)));
  if (badName(name, taken)) return false;
  const text = h.getText();
  const songs = Math.max(1, doc?.songs.length ?? 1);
  let out = text;
  for (let i = 0; i < songs; i++) out = dolce().abcSetLayoutOption(out, i, name, "base", VIEW_LAYOUT[base]);
  if (out === text) return false;
  h.setText(out);
  void h.setCustomLayout(name);
  return true;
}
