// 版面状态（123 / ABC 的 `%%layout`）：选中的自定义版面、各档当前排的版面名、各档实际排的那份模型（在副本上落断行）。
// 只在内存，不进原文。切档、重排这些副作用在 App（`setCustomLayout` / `setViewMode`）；这里只管「现在排哪个版面、排的是哪份」。

import { signal } from "@preact/signals-core";
import type { LayoutSpec, ScoreDoc } from "../model/doc";
import { activeLayout, applyLayoutBreaks, customLayouts, staffLayoutHard, viewOfLayout, VIEW_LAYOUT, withLinebreak } from "../jianpu/layoutdoc";
import type { JianpuLayoutMode } from "../jianpu/profile";
import type { FitMeasure } from "../jianpu/phrase";
import type { JianpuSource } from "./paintreq";
import type { DocFormatId } from "./formats";
import type { LayoutKind } from "./stylestate";
import type { ViewMode } from "./app";

/** LayoutState 向 App 要的东西。 */
export interface LayoutStateHost {
  readonly docFormat: DocFormatId;
  readonly viewMode: ViewMode;
  readonly mixedShowJianpuLayer: boolean;
  /** 「按乐句重排」开着没有 */
  readonly phraseOn: boolean;
  currentScoreDoc(): ScoreDoc | null;
  /** 某一档的乐句重排尺子 */
  phraseMeasureFor(view: JianpuLayoutMode): FitMeasure | null;
}

export class LayoutState {
  constructor(private readonly host: LayoutStateHost) {}

  /** 选中的自定义版面名（123 `%%layout 名 base=…`，规范 §9.1）；null = 用各档内置版面。只在内存，不进原文 */
  private readonly customSig = signal<string | null>(null);
  private get _custom(): string | null { return this.customSig.value; }
  private set _custom(v: string | null) { this.customSig.value = v; }
  private _docCache: { doc: ScoreDoc; key: string; docFor: JianpuSource["docFor"] } | null = null;

  get custom(): string | null {
    return this._custom;
  }

  /** 换选中的自定义版面（null = 回内置），回它照的那一档（没有或回内置为 null） */
  select(name: string | null): ViewMode | null {
    this._custom = name;
    this._docCache = null;
    const spec = name !== null ? customLayouts(this.host.currentScoreDoc()?.songs[0]).find((l) => l.name === name) : undefined;
    return spec ? viewOfLayout(spec) : null;
  }

  /** 分行写在原文的 `%%layout` 里（123 / ABC），不改写 `$` */
  get inText(): boolean {
    return this.host.docFormat === "123" || this.host.docFormat === "abc";
  }

  /** 当前档的版面名：选了照这一档排的自定义版面就是它，否则内置四档 */
  get viewLayout(): string {
    return activeLayout(this.host.currentScoreDoc()?.songs[0], this.host.viewMode, this._custom).name;
  }

  /** 某一类档当前排的版面（名、选项、是不是自定义），样式按它分层 */
  layoutFor(kind: LayoutKind): { name: string; spec?: LayoutSpec; custom: boolean } {
    const view = kind === "staff" ? (this.host.mixedShowJianpuLayer ? "mixed" : "staff") : kind;
    return activeLayout(this.host.currentScoreDoc()?.songs[0], view, this._custom);
  }

  /** 五线谱 / 混排档当前排的版面名 */
  get staffName(): string {
    return this.layoutFor("staff").name;
  }

  /** 五线谱 / 混排档按版面当硬断点排（123 / ABC 写了照源、每行 N 小节、装满或段落断点，`layoutdoc.ts::staffLayoutDoc`） */
  get staffHard(): boolean {
    const doc = this.inText ? this.host.currentScoreDoc() : null;
    return !!doc && staffLayoutHard(doc, this.staffName);
  }

  /** 某档当前排的版面名 */
  nameOf(view: "expanded" | "original"): string {
    return activeLayout(this.host.currentScoreDoc()?.songs[0], view, this._custom).name;
  }

  /** 各档实际排的那份：123 / ABC 的简谱档按 `%%layout 简谱` 在副本上落断行；别的格式开着「按乐句重排」时投影档挂按乐句断行的投影版面 */
  docsFor(doc: ScoreDoc): JianpuSource["docFor"] {
    const hit = this._docCache;
    const key = this.inText ? `text:${this.nameOf("original")}` : this.host.phraseOn ? "phrase" : "";
    if (hit && hit.doc === doc && hit.key === key) return hit.docFor;
    let docFor: JianpuSource["docFor"];
    if (this.inText) {
      const original = applyLayoutBreaks(doc, this.nameOf("original"), this.host.phraseMeasureFor("original"));
      docFor = original ? { original } : undefined;
    } else if (this.host.phraseOn && doc.songs.some((s) => s.singOrder?.length)) {
      docFor = { expanded: withLinebreak(doc, VIEW_LAYOUT.expanded, "phrase") };
    }
    this._docCache = { doc, key, docFor };
    return docFor;
  }
}
