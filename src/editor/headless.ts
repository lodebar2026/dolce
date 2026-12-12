// 无头排版会话：不起浏览器、不建编辑器，把一个文件按编辑器同一条路排成谱页（Node 回归与出图，`cli/engrave.ts`）。
// 认格式、简谱两档与五线谱/混排的排版请求都走 `paintreq.ts`（App 也走它），样式走同一个 `StyleState`，
// 所以排出来的就是编辑器里那份谱。编辑器才有的东西（识别会话、声部面板、按乐句重排、可视化编辑）这里没有，按缺省。
//
// 用法（与回归脚本以前在页面里调的 `__app` 一一对应）：
//   const s = new HeadlessSession(meta);
//   s.load(bytes, "x.musicxml");          // importBytes
//   s.applyRenderSettings({ jpPaper });   // applyRenderSettings
//   await s.setViewMode("original");      // setViewMode：排好
//   s.pages()                             // 各页 SVG（outerHTML）

import type { LayoutSpec, ScoreDoc } from "../model/doc";
import { activeLayout, applyLayoutBreaks, staffLayoutDoc, staffLayoutHard } from "../jianpu/layoutdoc";
import type { JianpuLayoutMode } from "../jianpu/profile";
import { MetaData } from "../smufl/smufl";
import { measureDocument, PaintResources, ScorePainter, type SyncPaintRequest } from "../layout/painter";
import type { FitMeasure } from "../jianpu/phrase";
import { resolvePaper } from "../style/paper";
import { LONG_IMAGE_WIDTH } from "../style/themes";
import { scoreDocToMusicXml } from "../model/toxml";
import { carryPlayOrder } from "../model/sections";
import { normalizeEol } from "../common/lines";
import { sniffDialect } from "../fanqie/dialect";
import { JpwFile, LayoutSection } from "../jpword/jpwfile";
import { jpwToScoreDoc } from "../model/fromjpw";
import { formatOf, musicXmlFormat, type DocFormatId, type FormatAdapter } from "./formats";
import { StyleState, type LayoutKind, type RenderSettings, type StyleStateHost } from "./stylestate";
import { msgText } from "../model/msg";
import {
  docFormatOfName, hasLines, isMultiPartXml, jianpuLineStarts, jianpuPaintRequest, lineStartsRequest, singleVoice, staffPaintRequest, visibleStaffDoc,
  type JianpuSource,
} from "./paintreq";

/** 编辑器的四档（`App.ViewMode`）。 */
export type HeadlessView = "expanded" | "original" | "staff" | "mixed";

export class HeadlessSession implements StyleStateHost {
  readonly painter: ScorePainter;
  readonly style: StyleState;
  docFormat: DocFormatId = "jpwabc";
  filePath: string | null = null;
  mode: "jp" | "mixed" = "jp";
  /** 简谱两档里当前那档（编辑器出厂是投影档） */
  layoutMode: JianpuLayoutMode = "expanded";
  /** 五线谱档叠不叠简谱层（混排 / 五线谱） */
  jianpuLayer = true;
  hideBarNumber = false;
  /** 当前排着的档（还没排过为 null）；改设置后按它重排，同 App */
  viewMode: HeadlessView | null = null;
  /** 最近一条状态栏提示（读入、排版失败时看它） */
  status = "";
  private text = "";
  private scoreDoc: { text: string; doc: ScoreDoc } | null = null;
  private jpw: { text: string; doc: ScoreDoc; breakDesc: string | null } | null = null;
  private mixedDoc: ScoreDoc | null = null;

  constructor(readonly meta: MetaData) {
    this.painter = new ScorePainter(PaintResources.fixed(meta));
    this.style = new StyleState(this);
  }

  /** 照哪个自定义版面排（123 `%%layout`；null = 各档的内置版面） */
  customLayout: string | null = null;

  // ---- StyleStateHost ----
  layoutFor(kind: LayoutKind): { name: string; spec?: LayoutSpec; custom: boolean } {
    const view = kind === "staff" ? (this.jianpuLayer ? "mixed" : "staff") : kind;
    return activeLayout(this.currentScoreDoc()?.songs[0], view, this.customLayout);
  }
  get adapter(): FormatAdapter {
    return formatOf(this.docFormat);
  }
  currentScoreDoc(): ScoreDoc | null {
    const toScoreDoc = this.adapter.toScoreDoc;
    if (!toScoreDoc) return null;
    if (this.scoreDoc?.text === this.text) return this.scoreDoc.doc;
    try {
      const doc = toScoreDoc(this.text);
      this.scoreDoc = { text: this.text, doc };
      return doc;
    } catch {
      return null;
    }
  }
  getText(): string {
    return this.text;
  }
  setText(text: string): void {
    this.text = text;
  }
  setStatus(text: string): void {
    this.status = text;
  }
  saveSettings(): void {}
  rerender(): void {}

  /** 打开一个文件（同 `App.importBytes` 认格式、解码；MusicXML 多声部默认进混排）。读不了抛错。 */
  load(bytes: Uint8Array, name: string): void {
    const fmt = docFormatOfName(name);
    const text = formatOf(fmt).decode(bytes);
    if (fmt === "fanqie") {
      const sniffed = sniffDialect(text);
      if (sniffed.dialect === null) throw new Error(`不是文本谱：${msgText(sniffed.reason)}`);
    }
    this.filePath = name;
    this.setSource(text, fmt);
    if (fmt === "musicxml" && isMultiPartXml(this.text)) this.mode = "mixed";
  }

  /** 换一份原文（已解码；`load` 与引擎的 `update` 共用）。MusicXML 读不了抛错。 */
  setSource(text: string, fmt: DocFormatId): void {
    this.docFormat = fmt;
    this.scoreDoc = null;
    this.jpw = null;
    this.mixedDoc = null;
    if (fmt === "musicxml") {
      const xml = normalizeEol(text);
      this.mixedDoc = musicXmlFormat.toScoreDoc(xml);
      this.text = xml;
    } else {
      this.text = text;
    }
  }

  /** 这份原文的模型（`.jpwabc` 是排版器那份，其余是适配器解析的）。读不出为 null。 */
  model(): ScoreDoc | null {
    if (this.docFormat === "jpwabc") {
      try {
        return this.jpwSource()?.doc ?? null;
      } catch {
        return null;
      }
    }
    return this.currentScoreDoc();
  }

  /** 简谱视图此刻会排出的各行首音（同 `App.jianpuLineStarts`）；这一路不用另给时为 null。 */
  lineStarts(mode: JianpuLayoutMode = this.layoutMode): ReadonlySet<number> | null {
    const src = this.jianpuSource();
    const req = src && lineStartsRequest(src, mode, (m) => this.style.styleOf(m));
    return req ? jianpuLineStarts(this.painter.resources, req) : null;
  }

  /** 同 `App.importBytes`：打开以后按当前档重排（还没切过档就不排）。 */
  async importBytes(bytes: Uint8Array, name: string): Promise<void> {
    this.load(bytes, name);
    if (this.viewMode) await this.setViewMode(this.viewMode);
  }

  /** 同 `App.applyRenderSettings`：设置落进样式层的用户层，按当前档重排。 */
  async applyRenderSettings(opts: RenderSettings): Promise<void> {
    this.style.apply(opts);
    if (this.viewMode) await this.setViewMode(this.viewMode);
  }

  /** 同 `App.setProfile`：简谱两档之间切（在五线谱档时只记下，回简谱档时用）。 */
  async setProfile(slide: boolean): Promise<void> {
    const view = slide ? "expanded" : "original";
    if (this.mode === "jp" && this.viewMode) await this.setViewMode(view);
    else this.layoutMode = view;
  }
  setJpProfile(profile: "normal" | "pptx"): Promise<void> {
    return this.setProfile(profile === "pptx");
  }

  /** 前景色与纸色（当前档），回归脚本出图取底色用。 */
  get color(): number {
    return this.style.color;
  }
  get bgColor(): number {
    return this.style.bgColor;
  }
  /** 五线谱/混排档的纸，同 `App.staffPage`。 */
  get staffPage(): StyleState["staffPage"] {
    return this.style.staffPage;
  }

  /** 同 `App.whenIdle`：这里排版都在 `setViewMode` 里等完了，留着给照搬过来的调用。 */
  async whenIdle(): Promise<void> {}

  /** `.jpwabc` 那份排版用的模型与分页描述（同 `App.reloadJpwabc`）。 */
  private jpwSource(): { doc: ScoreDoc; breakDesc: string | null } | null {
    if (this.jpw?.text === this.text) return this.jpw;
    const f = JpwFile.fromString(this.text);
    if (!f) return null;
    const doc = jpwToScoreDoc(f);
    this.jpw = { text: this.text, doc, breakDesc: f.getSection(LayoutSection)?.desc ?? null };
    return this.jpw;
  }

  private jianpuSource(): JianpuSource | null {
    if (this.docFormat === "jpwabc") {
      const j = this.jpwSource();
      return j ? { format: "jpwabc", doc: j.doc, breakDesc: j.breakDesc } : null;
    }
    const doc = this.currentScoreDoc();
    if (!doc) return null;
    const layoutName = { expanded: this.layoutFor("expanded").name, original: this.layoutFor("original").name };
    if (this.docFormat !== "123" && this.docFormat !== "abc") return { format: this.docFormat, doc, layoutName };
    // 123 / ABC 的简谱档按版面在副本上落断行（同 `LayoutState.docsFor`；行长尺子同 `App.phraseMeasureFor`）
    const sheet = this.style.styleOf("original");
    const width = resolvePaper(sheet.page)?.w ?? LONG_IMAGE_WIDTH;
    const measure: FitMeasure | null = singleVoice(doc) ? (d, song) => measureDocument(d, sheet, width, false, song) : null;
    const original = applyLayoutBreaks(doc, layoutName.original, measure);
    return { format: this.docFormat, doc, layoutName, ...(original ? { docFor: { original } } : {}) };
  }

  /** 投影档的排版请求（`pptxPainter` 另排用，同 `App.expandedRequest`）。 */
  expandedRequest(): SyncPaintRequest | null {
    const src = this.jianpuSource();
    return src && hasLines(src.doc) ? jianpuPaintRequest(src, "expanded", this.style.styleOf("expanded")) : null;
  }

  /** 简谱当前档的排版请求（导出、PPTX 另排用）。 */
  jianpuRequest(mode: JianpuLayoutMode = this.layoutMode): SyncPaintRequest | null {
    const src = this.jianpuSource();
    return src ? jianpuPaintRequest(src, mode, this.style.styleOf(mode)) : null;
  }

  /** 五线谱/混排的底本：`.musicxml` 是打开时读的那份；文本格式把源文经唯一写出端投成 MusicXML 再读回
   *  （同 `MixedSession._ensureMixedDoc` + `export.ts::sourceMusicXmlBare`，行首按简谱视图排出的行）。 */
  private ensureMixedDoc(): ScoreDoc {
    if (this.mixedDoc) return this.mixedDoc;
    const src = this.jianpuSource();
    if (!src) throw new Error("没有可排的文档");
    // 五线谱系版面写了断行 / 段落断点：落在副本上当硬断点（同 `export.ts::sourceMusicXmlBare`）
    const laid = this.docFormat === "123" || this.docFormat === "abc" ? staffLayoutDoc(src.doc, this.layoutFor("staff").name) : null;
    const req = this.docFormat === "abc" || laid ? null : lineStartsRequest(src, this.layoutMode, (m) => this.style.styleOf(m));
    const lineStarts = req ? jianpuLineStarts(this.painter.resources, req) : null;
    const doc = musicXmlFormat.toScoreDoc(scoreDocToMusicXml(laid ?? src.doc, { lineStarts, midLineStarts: false, sourceIds: true }));
    carryPlayOrder(src.doc, doc);
    this.mixedDoc = doc;
    return doc;
  }

  /** 切档并排好（同 `App.setViewMode`）。 */
  async setViewMode(view: HeadlessView): Promise<void> {
    this.viewMode = view;
    if (view === "staff" || view === "mixed") {
      this.mode = "mixed";
      this.jianpuLayer = view === "mixed";
      // 文本格式的底本随简谱档的纸、字号变：每次切档重新派生
      if (this.docFormat !== "musicxml") this.mixedDoc = null;
      const doc = this.ensureMixedDoc();
      const req = staffPaintRequest(visibleStaffDoc(doc, new Set()), {
        jianpuLayer: this.jianpuLayer,
        style: this.style.staffStyle(),
        page: this.style.staffPage,
        hideBarNumber: this.hideBarNumber,
        sourceBreaks: this.docFormat === "abc" || (this.docFormat === "123" && staffLayoutHard(this.currentScoreDoc()!, this.layoutFor("staff").name)),
      });
      await this.painter.load(req);
      return;
    }
    this.mode = "jp";
    this.layoutMode = view;
    const req = this.jianpuRequest(view);
    if (!req) throw new Error("没有可排的曲行");
    await this.painter.load(req);
  }

  get pageCount(): number {
    return this.painter.pageCount;
  }

  /** 各页 SVG（`outerHTML`，同浏览器里铺到页面上的那份 `<svg>`）。 */
  pages(): string[] {
    const out: string[] = [];
    for (let k = 0; k < this.painter.pageCount; k++) out.push(this.page(k));
    return out;
  }

  /** 第 `k` 页的 SVG。 */
  page(k: number): string {
    return this.painter.pageSvg(k);
  }
}
