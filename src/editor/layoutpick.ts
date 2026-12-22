// 自定义版面（规范 123格式 §9.1）的增删：列出本曲的版面，新建、删除改原文的 `%%layout` 行（一次 `setText`、一步撤销）。
// 只有 123 / ABC 存得下，别的格式没有（`canHoldLayouts`）。

import type { ScoreDoc } from "../model/doc";
import { customLayouts, viewOfLayout, VIEW_LAYOUT, type LayoutView } from "../jianpu/layoutdoc";
import { dolce } from "../common/dolce";
import { PAGE_RATIOS, PAPER_SIZES } from "../style/themes";
import { t, type MsgKey } from "../i18n";
import { labeled, showFormDialog } from "./dialogs";
import { askConfirm } from "./ask";

/** 要的宿主能力（App 实现） */
export interface LayoutPickHost {
  readonly docFormat: string;
  readonly viewMode: LayoutView;
  readonly customLayout: string | null;
  setCustomLayout(name: string | null): Promise<void>;
  currentScoreDoc(): ScoreDoc | null;
  getText(): string;
  setText(text: string): void;
  setStatus(msg: string): void;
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

/** 删掉一个版面（先问） */
export async function removeLayout(h: LayoutPickHost, name: string): Promise<void> {
  const title = t("layout.delete", { name });
  if (!(await askConfirm({ title, message: t("layout.deleteConfirm", { name }), ok: title, danger: true }))) return;
  const text = h.getText();
  const songs = Math.max(1, h.currentScoreDoc()?.songs.length ?? 1);
  let out = text;
  for (let i = 0; i < songs; i++) out = dolce().abcRemoveLayout(out, i, name);
  if (h.customLayout === name) await h.setCustomLayout(null);
  if (out !== text) h.setText(out);
}

/** 新建：名、照哪一档、纸、音符字号；写进第一首（多首时每首都写） */
export function newLayoutDialog(h: LayoutPickHost): void {
  const body = document.createElement("div");
  const name = document.createElement("input");
  name.type = "text";
  name.placeholder = t("layout.namePlaceholder");
  const base = document.createElement("select");
  for (const v of Object.keys(VIEW_LAYOUT) as LayoutView[]) {
    const o = document.createElement("option");
    o.value = VIEW_LAYOUT[v];
    o.textContent = t(`view.${v}` as MsgKey);
    base.append(o);
  }
  base.value = VIEW_LAYOUT[h.viewMode];
  const paper = document.createElement("select");
  const fillPapers = (): void => {
    const proj = base.value === VIEW_LAYOUT.expanded;
    const names = proj ? Object.keys(PAGE_RATIOS) : Object.keys(PAPER_SIZES);
    paper.replaceChildren(...["", ...names].map((p) => {
      const o = document.createElement("option");
      o.value = p;
      o.textContent = p || t("layout.paperInherit");
      return o;
    }));
  };
  fillPapers();
  base.addEventListener("change", fillPapers);
  const size = document.createElement("input");
  size.type = "number";
  size.min = "6";
  size.max = "96";
  size.placeholder = t("layout.paperInherit");
  body.append(
    labeled(t("layout.name"), name),
    labeled(t("layout.base"), base),
    labeled(t("layout.paper"), paper),
    labeled(t("layout.noteSize"), size),
  );
  showFormDialog(t("layout.newTitle"), body, () => {
    const n = name.value.trim();
    const doc = h.currentScoreDoc();
    const taken = new Set((doc?.songs ?? []).flatMap((s) => (s.layouts ?? []).map((l) => l.name)));
    if (badName(n, taken)) {
      h.setStatus(t("layout.badName", { name: n }));
      return;
    }
    const sz = Number(size.value);
    const text = h.getText();
    const songs = Math.max(1, doc?.songs.length ?? 1);
    let out = text;
    for (let i = 0; i < songs; i++) {
      out = dolce().abcSetLayoutOption(out, i, n, "base", base.value);
      if (paper.value) out = dolce().abcSetLayoutOption(out, i, n, "paper", paper.value);
      if (size.value && Number.isFinite(sz) && sz > 0) out = dolce().abcSetLayoutOption(out, i, n, "note-size", String(sz));
    }
    if (out === text) return;
    h.setText(out);
    void h.setCustomLayout(n);
  });
}
