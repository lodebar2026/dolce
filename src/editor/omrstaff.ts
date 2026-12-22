// 五线谱识别结果的核对：叠在原图上画、点选、框选补漏、拆并系统，重建后把手改过的地方放回去。
import { signal } from "@preact/signals-core";
import { popMenu } from "./popmenu";
import { deleteChords, measureCtx, respellMeasure } from "../model/edit";
import type { SystemOp } from "../omr/review";
import type { Chord, ElementId, ScoreDoc } from "../model/doc";
import type { SyncEntry } from "./sync";
import type { DocFormatId } from "./formats";
import { confirmDiscardEdits } from "./formatswitch";
import { doubtBox, doubtTitle } from "../omr/overlay";
import { t } from "../i18n";
import type { StaffReviewResult } from "../omr/review";
import { COVERED, markEntryKey, stampXmlIds, StaffLinks, surfaceIds, textView, type StaffView } from "./omrlinks";
import { type RustReviewResult, type RustSessionOp } from "../omrrust/adapter";
import { chordSig, pageNoteMarks, semanticSig, staffBaseFrom, staffDiff, type StaffBase } from "./staffdiff";
import type { OmrController } from "./omrctl";
import { baseTitle } from "./omrrun";

/** 重建前记下的手改（按识别 id）：`chords` 改过的和弦、`deleted` 删掉的、`lost` 回放不了的处数 */
export interface StaffEdits {
  chords: Map<string, {
    rest: boolean; pitches: { step: "A" | "B" | "C" | "D" | "E" | "F" | "G"; alter: number; octave: number }[];
    type?: Chord["duration"]["type"]; dots: number; timeMod?: Chord["duration"]["timeMod"]; grace: boolean; lyrics: NonNullable<Chord["lyrics"]>;
  }>;
  deleted: Set<string>;
  lost: number;
}

export class OmrStaff {
  constructor(private readonly omr: OmrController) {}

  /** 五线谱项目重开后补对照数据那一趟（连点两下只跑一遍） */
  private ensuring: Promise<boolean> | null = null;
  /** 补对照数据失败过：并排原图不再自己重试（点「原图对照」仍会再试） */
  staffLoadFailed = false;
  /** 重开的是旧版（TS 识别）存的五线谱项目：原文的识别 id 与重跑识别编的对不上，不补对照数据（框会错位、手改会回放到别的音上） */
  staleIds = false;

  /** 五线谱项目重开后第一次进对照：从原图重跑识别补回逐页位图与音符坐标（不动原文）。 */
  ensureStaffResult(): Promise<boolean> {
    // 只补重开的项目：识别流程里结果还没落地（矢量路落谱面与渲对照底图之间）并排就开着，别当成缺数据再跑一遍识别
    if (this.staffResult || !this.omr.run.lastInputs.length || !this.omr.fromProject) return Promise.resolve(this.staffResult !== null);
    this.ensuring ??= this.loadStaffResult().then((ok) => {
      this.staffLoadFailed = !ok;
      return ok;
    }).finally(() => { this.ensuring = null; });
    return this.ensuring;
  }

  private async loadStaffResult(): Promise<boolean> {
    const g = this.omr.run.gen;
    if (this.omr.sessionKind !== "staff" && this.omr.sessionKind !== "vector") return false;
    if (this.staleIds) {
      this.omr.host.setStatus(t("omr.staleProject"));
      return false;
    }
    // 重跑一遍识别拿框与会话（不动原文）；补的途中打开了别的文档，补回来的不能挂到新文档上
    this.omr.run.progress(t("omr.loadingImg"));
    try {
      const doc = await this.omr.sideView.originals.of(this.omr.run.lastInputs).doc;
      // 与第一次识别同口径（关联表重建出的 MusicXML 要有曲名）
      const title = this.omr.run.lastInputs.length === 1 && this.omr.run.lastInputs[0]!.name ? baseTitle(this.omr.run.lastInputs[0]!.name) : undefined;
      const r = await doc.recognize({ kind: "staff", title }, (p) => {
        if (g === this.omr.run.gen && p.stage === "page") this.omr.run.progress(t("omr.loadingImgPages", { done: p.done, total: Math.max(1, p.total - 1) }));
      });
      if (g !== this.omr.run.gen || r.kind !== "staff") return false;
      const { res, place } = await this.omr.run.rustReview(doc, r);
      if (g !== this.omr.run.gen) return false;
      this.staffResult = res;
      this.omr.rustPages = r.pages;
      this.omr.rustPlace = place;
      this.omr.host.setStatus("");
      return true;
    } catch (e) {
      if (g === this.omr.run.gen) this.omr.host.setStatus(t("omr.loadFailed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    }
  }

  /** 位图五线谱的识别结果（各页位图与音符坐标），对照视图用；简谱识别或清掉后为 null */
  private readonly _staffResult = signal<StaffReviewResult | null>(null);
  get staffResult(): StaffReviewResult | null { return this._staffResult.value; }
  set staffResult(v: StaffReviewResult | null) { this._staffResult.value = v; }

  /** 五线谱：模型和弦 id → 识别时写进 `<note id>` 的编号（按当前原文读，改过的谱也认得回来）。 */
  async staffIds(doc: ScoreDoc | null): Promise<Map<ElementId, string>> {
    const out = new Map<ElementId, string>();
    const view = this.staffViewOf(doc);
    for (const part of view?.song.parts ?? []) {
      for (const m of part.measures) {
        for (const el of m.elements) {
          if (el.kind !== "chord") continue;
          const oid = view!.idsOf(el).find((x) => x);
          if (oid && this.staffResult?.noteBoxes.has(oid)) out.set(el.id, oid);
        }
      }
    }
    return out;
  }

  // ---------------- 识别 id ↔ 文档里的音（任何源格式，`omrlinks.ts`） ----------------
  /** 文本格式的旁表（原文起点 → 识别 id）；`.musicxml` 不用（id 在 `<note>` 上） */
  staffLinks: StaffLinks | null = null;

  /** 这份文档（当前格式）各和弦的识别 id：MusicXML 读 `<note id>`，文本格式查旁表。 */
  staffViewOf(doc: ScoreDoc | null, format: DocFormatId = this.omr.host.docFormat, links: StaffLinks | null = this.staffLinks): StaffView | null {
    if (!doc?.songs[0]) return null;
    if (format === "musicxml") return { song: doc.songs[0], idsOf: surfaceIds };
    return textView(doc, links ?? new StaffLinks(new Map()));
  }

  /** 是五线谱识别会话（原图对照按识别 id 认框）。 */
  get staffSession(): boolean {
    return this.omr.sessionKind === "staff" || this.omr.sessionKind === "vector";
  }

  /** 要落地成 `.musicxml` 的原文（从文本格式转回来的没有识别 id）：按换之前的谱写回 `<note id>`。 */
  stampStaffXml(xml: string, from: StaffView | null, load: (xml: string) => ScoreDoc): string {
    if (!from || !this.staffSession) return xml;
    if (/<note [^>]*\bid="omr/.test(xml)) return xml;
    return stampXmlIds(xml, from, load);
  }

  /** 原文改了：旁表的起点跟着挪（`App` 的 updateListener）。 */
  remapStaffLinks(mapPos: (pos: number) => number | null): void {
    if (this.staffLinks) this.staffLinks = this.staffLinks.remap(mapPos);
  }

  // ---------------- 五线谱识别的对照（`omr/staffoverlay.ts`） ----------------
  /** 当前模型的和弦 id → 它写在 `<note id>` 里的识别 id（对照框按它认） */
  staffIdOf = new Map<ElementId, string>();
  /** 识别 id（和弦里每个音各一个）→ 现在是哪个和弦的第几个音（Alt+点补音按它取参照音高） */
  staffNoteOfOmr = new Map<string, { chord: ElementId; k: number }>();

  /** 识别（或上次重建）刚落地时各音的样子（识别 id → 音高 + 时值的签名）：对照视图按它判「改过」。按原文缓存 */
  staffBase: ({ text: string; format: DocFormatId } & StaffBase) | null = null;
  /** 索引条目（`omrlinks.ts::markEntryKey`）→ 它现在对的那个歌词 / 弧 / 力度 / 文字的识别 id */
  private staffMarkOf = new Map<string, { id: string; stopId?: string }>();

  /**
   * 识别落地时那份（`staffEmitted`，MusicXML）各音的签名。当前是文本格式时，基准也先过一遍同一种格式（写出再读回、投影），
   * 两边在同一个口径上比：简谱把二分休止拆成几拍、时值类型换算，不该都算成「改过」。
   */
  private staffBaseSig(loadDoc: (xml: string) => ScoreDoc): Map<string, string> | null {
    return this.staffBaseOf(loadDoc)?.sig ?? null;
  }

  /** 同 `staffBaseSig`，连歌词字、弧、力度、文字的落地样子（`staffdiff.ts::StaffMarkBase`）一起 */
  private staffBaseOf(loadDoc: (xml: string) => ScoreDoc): NonNullable<OmrStaff["staffBase"]> | null {
    const text = this.staffEmitted;
    if (text === null) return null;
    const format = this.omr.host.docFormat;
    if (this.staffBase?.text !== text || this.staffBase.format !== format) {
      try {
        const base = staffBaseFrom(loadDoc(text), format !== "musicxml" ? (doc) => this.omr.host.viaCurrentFormat(doc) : null);
        this.staffBase = { text, format, ...base };
      } catch {
        return null;
      }
    }
    return this.staffBase;
  }

  /** 逐页画：页面位图 + 每个识别出的音一个框，框上标它现在的音名（改过标青、删掉划掉、新插的插值画虚框）；小节线一条竖线。 */
  async renderStaffPages(): Promise<void> {
    const res = this.staffResult;
    if (!res) return;
    const { renderStaffRecognitionPage } = await import("../omr/staffoverlay");
    const { loadScoreDoc } = await import("../model/fromxml");
    const sv = this.staffViewOf(this.omr.host.currentScoreDoc());
    const restLabel = t("omr.restLabel");
    const diff = staffDiff(res, sv, this.staffBaseOf(loadScoreDoc), this.omr.host.docFormat === "musicxml", restLabel);
    this.staffIdOf = diff.staffIdOf;
    this.staffNoteOfOmr = diff.staffNoteOfOmr;
    this.staffMarkOf = diff.staffMarkOf;
    const { now, insertedByPage, barsByPage, othersByPage } = diff;
    const pages = res.pages;
    const view = this.omr.view;
    const doubts = this.omr.doubts.staffDoubts();
    this.omr.doubts.setCount(doubts.length);
    this.omr.host.renderPagesWith(pages.length, (i) => {
      const bin = pages[i]!.result.raster!.bin;
      const marks = pageNoteMarks(res, now, i, restLabel);
      const svg = renderStaffRecognitionPage(bin, [...marks, ...(insertedByPage.get(i) ?? [])], view, barsByPage.get(i) ?? [], othersByPage.get(i) ?? []);
      svg.dataset.page = String(i);
      // 可疑黄框（Rust 识别的可疑清单；画在命中层下面，不挡点击）
      const k = pages[i]!.scale ?? 1;
      const mine = doubts.map((d, n) => ({ d, n })).filter((x) => x.d.at.page === i + 1);
      if (mine.length) {
        const g = document.createElementNS("http://www.w3.org/2000/svg", "g");
        g.setAttribute("class", "omr-doubt");
        for (const { d, n } of mine) {
          const b = { x: d.rect.x * k, y: d.rect.y * k, w: d.rect.w * k, h: d.rect.h * k };
          const r = doubtBox(b, Math.max(3, Math.min(b.w, b.h) * 0.15), doubtTitle([d.code]) + (d.note ? `（${d.note}）` : ""));
          r.dataset.doubt = String(n);
          g.appendChild(r);
        }
        const hits = svg.querySelector(".omr-hits");
        if (hits) svg.insertBefore(g, hits);
        else svg.appendChild(g);
      }
      this.omr.ai.drawLlmBoxes(svg, i, k);
      return svg;
    }, {
      aspectRatio: (i) => `${pages[i]!.result.raster!.bin.w} / ${pages[i]!.result.raster!.bin.h}`,
      onPage: (svg) => this.wireStaffInteraction(svg),
      resetPageIndex: false,
    });
  }

  private wireStaffInteraction(svg: SVGSVGElement): void {
    // 悬停：指针下的命中框描橙（同简谱核对）
    let hovered: Element | null = null;
    svg.addEventListener("mousemove", (e) => {
      const r = e.target instanceof Element ? e.target.closest(".omr-hits rect") : null;
      if (r === hovered) return;
      hovered?.classList.remove("omr-hover");
      hovered = r;
      hovered?.classList.add("omr-hover");
    });
    svg.addEventListener("mouseleave", () => {
      hovered?.classList.remove("omr-hover");
      hovered = null;
    });
    svg.addEventListener("click", (e) => {
      const r = e.target instanceof Element ? e.target.closest<SVGRectElement>(".omr-hits rect") : null;
      const omrId = r?.getAttribute("data-omr");
      if (omrId && this.omr.host.playbackActive()) {
        const id = [...this.staffIdOf].find(([, v]) => v === omrId)?.[0];
        if (id !== undefined) this.omr.host.seekPlayback({ id, pass: 1 });
        return;
      }
      if (this.omr.host.visualEnabled()) this.omr.host.visualClick(e);
    });
    svg.addEventListener("dblclick", (e) => {
      if (this.omr.host.visualEnabled()) this.omr.host.visualDblClick(e);
    });
    // 右键谱行的空白处：改系统切分 / 忽略这一行 / 改归属（识谱软件在谱表上右键改结构的那一套）；点在命中框上照常弹编辑菜单
    this.wireRegionDrag(svg);
    svg.addEventListener("contextmenu", (e) => {
      const hitRect = e.target instanceof Element ? e.target.closest(".omr-hits rect") : null;
      // Alt+右键有落选候选的音：换候选
      const rid = hitRect?.getAttribute("data-omr");
      if (e.altKey && rid && this.showAltsMenu(e.clientX, e.clientY, rid)) {
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      if (hitRect) return;
      const at = this.staffRowAt(svg, e.clientX, e.clientY);
      if (!at) return;
      e.preventDefault();
      e.stopPropagation();
      this.showRowMenu(e.clientX, e.clientY, at);
    });
  }

  /** 点的位置落在哪个系统（全曲序）的第几行谱；系统总数一并给（菜单判能不能并下一个）。 */
  private staffRowAt(svg: SVGSVGElement, cx: number, cy: number): { si: number; ri: number; rows: number; nextSamePage: boolean } | null {
    const res = this.staffResult;
    const m = svg.getScreenCTM();
    if (!res?.score || !m) return null;
    const page = Number(svg.dataset.page ?? -1);
    const pg = res.pages[page];
    if (!pg) return null;
    const k = pg.scale ?? 1;
    const y = new DOMPoint(cx, cy).matrixTransform(m.inverse()).y / k;
    const st = pg.result.page.staves.find((s) => s.lineYs.length >= 5 && y > s.lineYs[0]! - (s.lineYs[4]! - s.lineYs[0]!) / 2 && y < s.lineYs[4]! + (s.lineYs[4]! - s.lineYs[0]!) / 2);
    if (!st) return null;
    const systems = res.score.systems;
    const si = systems.findIndex((e) => e.page === pg.result.page && e.sys.staves.includes(st));
    if (si < 0) return null;
    return { si, ri: systems[si]!.sys.staves.indexOf(st), rows: systems[si]!.sys.staves.length, nextSamePage: systems[si + 1]?.page === pg.result.page };
  }

  popMenu(x: number, y: number, cls: string, items: readonly { label: string; enabled?: boolean; run: () => void }[]): void {
    popMenu(x, y, items.map((it) => ({ kind: "item" as const, ...it })), `omr-row-menu ${cls}`);
  }

  private showRowMenu(x: number, y: number, at: { si: number; ri: number; rows: number; nextSamePage: boolean }): void {
    this.popMenu(x, y, "", [
      { label: t("omr.row.merge"), enabled: at.nextSamePage, run: () => void this.restructureStaff({ merge: at.si }) },
      { label: t("omr.row.split"), enabled: at.ri > 0, run: () => void this.restructureStaff({ split: { system: at.si, row: at.ri } }) },
      {
        label: t("omr.row.ignore"),
        run: () => {
          const res = this.staffResult;
          if (!res) return;
          const slots = res.assignment().map((r) => [...r]);
          if (slots[at.si]) slots[at.si]![at.ri] = -1;
          void this.rebuildStaff(slots);
        },
      },
      { label: t("omr.row.assign"), run: () => this.omr.host.showParts() },
    ]);
  }

  /** 会话操作（Rust 识别才有）：照重建的流程落地（手改回放、钉住）。没有会话回 false */
  private async staffSessionOp(op: RustSessionOp, done: (r: { rid?: string; count?: number }) => string): Promise<boolean> {
    const res = this.staffResult as RustReviewResult | null;
    if (!res?.apply) return false;
    let reply: { rid?: string; count?: number } = {};
    const ok = await this.rebuildStaffWith(async () => {
      const r = await res.apply!(op);
      reply = r;
      return r;
    });
    if (ok) this.omr.host.setStatus(done(reply));
    return ok;
  }

  /** Alt+点原图（五线谱、有 Rust 会话）：在那儿开窗找头补一个音（找不到按位置补四分音符）。处理了回 true */
  staffInsertAt(ev: MouseEvent): boolean {
    const res = this.staffResult as RustReviewResult | null;
    if (this.omr.host.mode !== "recognize" || !res?.apply) return false;
    const svg = ev.target instanceof Element ? ev.target.closest<SVGSVGElement>("svg.omr-recognize") : null;
    const m = svg?.getScreenCTM();
    const page = Number(svg?.dataset.page ?? -1);
    if (!svg || !m || page < 0) return false;
    const p = new DOMPoint(ev.clientX, ev.clientY).matrixTransform(m.inverse());
    const k = res.pages[page]?.scale ?? 1;
    void this.staffSessionOp({ op: "insert", page, x: p.x / k, y: p.y / k }, () => t("omr.inserted"));
    return true;
  }

  /** Alt+右键有落选候选的音：列出候选，选了换上（会话 `choose`）。 */
  private showAltsMenu(x: number, y: number, rid: string): boolean {
    const res = this.staffResult as RustReviewResult | null;
    const alts = res?.alts.get(rid);
    if (!res?.apply || !alts?.length) return false;
    const label = (a: (typeof alts)[number]): string =>
      a.kind === "drop" ? t("omr.alt.drop") : t("omr.alt.duration", { type: t(`omr.alt.type.${a.type}` as never), dots: "·".repeat(a.dots) });
    this.popMenu(x, y, "omr-alts-menu", alts.map((a, i) => ({ label: label(a), run: () => void this.staffSessionOp({ op: "choose", rid, alt: i }, () => t("omr.altChosen")) })));
    return true;
  }

  /** Alt+Shift 拖框（五线谱、有 Rust 会话）：框里的字重读，菜单选当歌词还是文字。 */
  private wireRegionDrag(svg: SVGSVGElement): void {
    svg.addEventListener("mousedown", (e) => {
      const res = this.staffResult as RustReviewResult | null;
      if (!e.altKey || !e.shiftKey || e.button !== 0 || !res?.apply) return;
      const m = svg.getScreenCTM();
      const page = Number(svg.dataset.page ?? -1);
      if (!m || page < 0) return;
      e.preventDefault();
      e.stopPropagation();
      const inv = m.inverse();
      const at = (ev: MouseEvent): DOMPoint => new DOMPoint(ev.clientX, ev.clientY).matrixTransform(inv);
      const p0 = at(e);
      const box = document.createElementNS("http://www.w3.org/2000/svg", "rect");
      box.setAttribute("class", "omr-region-box");
      svg.appendChild(box);
      let p1 = p0;
      const draw = (): void => {
        box.setAttribute("x", String(Math.min(p0.x, p1.x)));
        box.setAttribute("y", String(Math.min(p0.y, p1.y)));
        box.setAttribute("width", String(Math.abs(p1.x - p0.x)));
        box.setAttribute("height", String(Math.abs(p1.y - p0.y)));
      };
      draw();
      const move = (ev: MouseEvent): void => {
        p1 = at(ev);
        draw();
      };
      const up = (ev: MouseEvent): void => {
        window.removeEventListener("mousemove", move, true);
        window.removeEventListener("mouseup", up, true);
        box.remove();
        const k = res.pages[page]?.scale ?? 1;
        const rect = { x: Math.min(p0.x, p1.x) / k, y: Math.min(p0.y, p1.y) / k, w: Math.abs(p1.x - p0.x) / k, h: Math.abs(p1.y - p0.y) / k };
        if (rect.w < 4 || rect.h < 4) return;
        const run = (cls: "lyric" | "text") => void this.staffSessionOp({ op: "region", page, rect, class: cls }, (r) => t("omr.regionDone", { n: r.count ?? 0 }));
        this.popMenu(ev.clientX, ev.clientY, "omr-region-menu", [
          { label: t("omr.region.lyric"), run: () => run("lyric") },
          { label: t("omr.region.text"), run: () => run("text") },
        ]);
      };
      window.addEventListener("mousemove", move, true);
      window.addEventListener("mouseup", up, true);
    }, true);
  }

  /** 五线谱对照：和弦所在那行谱表的竖向范围（插入光标照它画）。 */
  staffBand(id: ElementId, el: SVGGraphicsElement): { svg: SVGSVGElement; y: number; h: number } | null {
    const res = this.staffResult;
    const omrId = this.staffIdOf.get(id);
    const nb = omrId ? res?.noteBoxes.get(omrId) : undefined;
    const svg = el.ownerSVGElement;
    if (!res || !nb || !svg) return null;
    // 矢量 PDF 的谱线坐标是点、底图放大过（`scale`），先换回点再比
    const k = res.pages[nb.page]?.scale ?? 1;
    const cy = (nb.box.top + nb.box.bottom) / 2 / k;
    const staves = res.pages[nb.page]?.result.page.staves ?? [];
    const st = staves.find((s) => s.lineYs.length >= 5 && cy > s.lineYs[0]! - (s.lineYs[4]! - s.lineYs[0]!) && cy < s.lineYs[4]! + (s.lineYs[4]! - s.lineYs[0]!));
    if (!st) return null;
    const sp = (st.lineYs[4]! - st.lineYs[0]!) / 4;
    return { svg, y: (st.lineYs[0]! - sp * 2) * k, h: sp * 8 * k };
  }

  get hasStaffResult(): boolean {
    return this.staffResult !== null;
  }

  /** 关联表要显示的：各系统（第几页）各谱行现在指派到第几个声部行。没有位图五线谱结果为 null */
  staffAssignment(): { systems: { page: number }[]; slots: number[][] } | null {
    const res = this.staffResult;
    if (!res?.score) return null;
    const pageOf = new Map(res.pages.map((p, i) => [p.result.page, i]));
    return { systems: res.score.systems.map((e) => ({ page: pageOf.get(e.page) ?? 0 })), slots: res.assignment() };
  }

  /**
   * 按新的「谱表 ↔ 声部」指派重建 MusicXML，不重跑识别。手改过的按识别 id 回放到重建后的谱上（`captureStaffEdits`）；
   * 有回放不了的（新插的音、小节结构改动）先问一声。
   */
  async rebuildStaff(slots: number[][]): Promise<boolean> {
    const res = this.staffResult;
    if (!res) return false;
    return this.rebuildStaffWith(() => res.rebuild(slots));
  }

  /** 改系统切分（识谱软件「与下一系统合并 / 从这一行拆开」）后重建，不重跑识别；手改照上回放。 */
  async restructureStaff(op: SystemOp): Promise<boolean> {
    const res = this.staffResult;
    if (!res?.restructure) return false;
    return this.rebuildStaffWith(async () => {
      const r = await res.restructure!(op);
      if (!r) throw new Error(t("omr.restructureNo"));
      return r;
    });
  }

  async rebuildStaffWith(make: () => import("../omr/review").Rebuilt | Promise<import("../omr/review").Rebuilt>): Promise<boolean> {
    const edits = await this.captureStaffEdits();
    if (edits && edits.lost > 0 && !(await confirmDiscardEdits())) return false;
    if (edits) await this.pinStaffEdits(edits);
    const inRecognize = this.omr.host.mode === "recognize";
    let xml: string;
    try {
      const r = await make();
      xml = r.xml;
      // 系统、谱行的结构跟着换（关联表、右键谱行按它认系统）
      if (this.staffResult) this.staffResult.score = r.score;
    } catch (e) {
      this.omr.host.setStatus(t("omr.rebuildFailed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    }
    const base = xml;
    const replay = edits && edits.chords.size + edits.deleted.size ? await this.replayStaffEdits(xml, edits) : null;
    if (replay) xml = replay.xml;
    const format = this.omr.host.formats.source?.current();
    this.omr.host.adoptStaffXml(xml, true);
    // 「改过」照重建出来的样子比（回放上去的手改照样标改过）
    this.staffEmitted = base;
    this.staffBase = null;
    // 原来在文本格式里改：重建完切回那种格式（识别 id 照拍点、音高带过去）
    if (format && format !== "musicxml") {
      await this.omr.host.formats.source?.switchTo(format);
      this.omr.host.formats.sync();
    }
    if (inRecognize && (this.omr.host.mode as string) !== "recognize") await this.omr.toggle();
    this.omr.host.setStatus(replay ? t("omr.rebuiltReplayed", { n: replay.replayed, lost: replay.missed + (edits?.lost ?? 0) }) : t("omr.rebuilt"));
    return true;
  }

  /**
   * Rust 会话：手改里的删音、改时值、改音高记成会话的钉住事实（之后重拼、满拍裁决都照它，不再回原样）。
   * 删掉的从 TS 回放里拿掉（Rust 已经删了，回放会找不到）；改的照旧回放（音高时值与钉的一致，歌词等别的改动靠它）。
   */
  private async pinStaffEdits(edits: StaffEdits): Promise<void> {
    const res = this.staffResult as RustReviewResult | null;
    if (!res?.apply) return;
    const NTYPE: Record<string, string> = { whole: "Whole", half: "Half", quarter: "Quarter", eighth: "Eighth", "16th": "N16th", "32nd": "N32nd" };
    const ops: RustSessionOp[] = [];
    for (const id of edits.deleted) ops.push({ op: "pin", rid: id, fact: { fact: "drop" } });
    for (const [id, c] of edits.chords) {
      if (c.rest || c.grace || c.timeMod || c.pitches.length !== 1) continue;
      const p = c.pitches[0]!;
      ops.push({ op: "pin", rid: id, fact: { fact: "pitch", pitch: { step: "CDEFGAB".indexOf(p.step), octave: p.octave, alter: p.alter } } });
      const ntype = c.type ? NTYPE[c.type] : undefined;
      if (ntype) ops.push({ op: "pin", rid: id, fact: { fact: "duration", ntype, dots: c.dots } });
    }
    for (const op of ops) {
      try {
        await res.apply(op);
        if (op.op === "pin" && op.fact.fact === "drop") edits.deleted.delete(op.rid);
      } catch (e) {
        console.warn("钉住手改失败", op, e);
      }
    }
  }

  /** 识别（或上次重建）落地之后的手改：按识别 id 记下改过的和弦（音高、休止、时值、连音、倚音、歌词）与删掉的；`lost` 是回放不了的处数（新插的音、记下的回放不出现在的谱）。 */
  private async captureStaffEdits(): Promise<StaffEdits | null> {
    if (this.staffEmitted === null || this.omr.host.getText() === this.staffEmitted || this.omr.host.formats.source?.pristineOf?.(this.staffEmitted)) return null;
    const { loadScoreDoc } = await import("../model/fromxml");
    const base = this.staffBaseSig(loadScoreDoc);
    const doc = this.omr.host.currentScoreDoc();
    const sv = this.staffViewOf(doc);
    if (!base || !doc || !sv) return { chords: new Map(), deleted: new Set(), lost: 1 };
    const out: StaffEdits = { chords: new Map(), deleted: new Set(), lost: 0 };
    const seen = new Set<string>();
    // 没有识别 id 的音：重建自己补的占位休止也没有，比识别落地时多出来的才是手插的
    let noId = 0;
    for (const part of sv.song.parts) {
      for (const m of part.measures) for (const el of m.elements) {
        if (el.kind !== "chord") continue;
        const ids = sv.idsOf(el);
        const id = ids.find((x) => x);
        if (!id || !base.has(id)) {
          if (!el.grace && !ids.includes(COVERED)) noId++;
          continue;
        }
        seen.add(id);
        if (base.get(id) === chordSig(el)) continue;
        out.chords.set(id, {
          rest: !!el.rest, pitches: el.notes.map((n) => n.pitch).filter((p): p is NonNullable<typeof p> => !!p),
          type: el.duration.type, dots: el.duration.dots, ...(el.duration.timeMod ? { timeMod: { ...el.duration.timeMod } } : {}),
          grace: !!el.grace, lyrics: el.lyrics?.map((l) => ({ ...l })) ?? [],
        });
      }
    }
    for (const id of base.keys()) if (!seen.has(id)) out.deleted.add(id);
    out.lost += Math.max(0, noId - (this.staffBase?.noId ?? 0));
    // 记下的只有各音自己的改动；连线、力度文字、和弦名、奏法、调号谱号、小节线、小节增删都不在里面。
    // 把记下的回放到识别落地时那份上，与现在的谱按语义比：对不上就是有回放不了的改动，重建前要问
    const replayedBase = await this.replayStaffEdits(this.staffEmitted, out);
    // 文本格式：回放出来的那份也过一遍同一种格式再比（两边同一口径）
    const replayedNow = this.omr.host.docFormat === "musicxml" ? replayedBase.doc : this.omr.host.viaCurrentFormat(replayedBase.doc);
    if (!replayedNow || semanticSig(replayedNow) !== semanticSig(doc)) out.lost++;
    return out;
  }

  /** 把记下的手改按识别 id 放回重建出来的谱上；对不上的（那一行谱忽略掉了）算没回放上。 */
  private async replayStaffEdits(xml: string, edits: StaffEdits): Promise<{ xml: string; doc: ScoreDoc; replayed: number; missed: number }> {
    const { dropEmbeddedLayout } = await import("../model/xmlsurface");
    const { loadScoreDoc } = await import("../model/fromxml");
    const { scoreDocToMusicXml } = await import("../model/toxml");
    const doc = loadScoreDoc(xml);
    const song = doc.songs[0];
    if (!song) return { xml, doc, replayed: 0, missed: edits.chords.size + edits.deleted.size };
    const QUARTERS: Record<string, number> = { whole: 4, half: 2, quarter: 1, eighth: 0.5, "16th": 0.25, "32nd": 0.125, "64th": 0.0625 };
    let replayed = 0;
    const found = new Set<string>();
    const gone: ElementId[] = [];
    for (const part of song.parts) {
      for (const [mi, m] of part.measures.entries()) {
        for (const el of m.elements) {
          if (el.kind !== "chord") continue;
          // 记下的按和弦里哪个音的 id 都认（文本格式里和音的音序与 MusicXML 的不同，记的未必是第一个音的）
          const all = surfaceIds(el).filter((x): x is string => !!x);
          const id = all.find((x) => edits.deleted.has(x) || edits.chords.has(x));
          if (!id) continue;
          if (edits.deleted.has(id)) {
            gone.push(el.id);
            found.add(id);
            continue;
          }
          const snap = edits.chords.get(id);
          if (!snap) continue;
          found.add(id);
          if (snap.rest) {
            el.notes = [];
            el.rest = {};
          } else if (snap.pitches.length) {
            el.notes = snap.pitches.map((p, k) => ({ ...(el.notes[k] ?? {}), pitch: { ...p } }));
            delete el.rest;
          }
          const tm = snap.timeMod;
          const tmSame = (tm?.actual ?? 1) === (el.duration.timeMod?.actual ?? 1) && (tm?.normal ?? 1) === (el.duration.timeMod?.normal ?? 1);
          if (snap.type && (snap.type !== el.duration.type || snap.dots !== el.duration.dots || !tmSame) && QUARTERS[snap.type]) {
            const { dpq } = measureCtx(song, part, mi);
            const div = (QUARTERS[snap.type]! * dpq * (2 - Math.pow(0.5, snap.dots)) * (tm?.normal ?? 1)) / (tm?.actual ?? 1);
            if (Number.isInteger(div)) {
              el.duration = { ...el.duration, divisions: div, type: snap.type, dots: snap.dots };
              if (tm) el.duration.timeMod = { ...tm };
              else delete el.duration.timeMod;
            }
          }
          if (snap.grace && !el.grace) el.grace = snap.type === "eighth" ? { slash: true } : {};
          if (!snap.grace) delete el.grace;
          // 歌词照记下的整份放回（空 = 删掉了）
          if (snap.lyrics.length) el.lyrics = snap.lyrics.map((l) => ({ ...l }));
          else delete el.lyrics;
          respellMeasure(m, measureCtx(song, part, mi).key);
          replayed++;
        }
      }
    }
    if (gone.length) deleteChords(doc, gone);
    replayed += gone.length;
    dropEmbeddedLayout(song);
    const missed = [...edits.chords.keys(), ...edits.deleted].filter((id) => !found.has(id)).length;
    return { xml: scoreDocToMusicXml(doc), doc, replayed, missed };
  }

  /** 位图五线谱识别（或上次重建）刚落地时的原文：与当前原文不同即手改过 */
  staffEmitted: string | null = null;

  /** 索引条目 → 核对视图上的命中框：音符按框序（新插的按元素 id）、歌词按框序与段、页眉另认（`headerHits`）。 */
  /** 五线谱对照：歌词字、弧、力度、文字的索引条目 → 源图上它的命中框（没有识别框的、不是五线谱会话的为 null） */
  staffMarkHit(entry: SyncEntry): SVGGraphicsElement | null {
    if (!this.staffResult) return null;
    const key = markEntryKey(entry);
    const hit = key ? this.staffMarkOf.get(key) : undefined;
    if (!hit) return null;
    // 弧的 `)` 那一端（成对条目里靠后的那条）对止端那半截的框
    const id = hit.stopId && entry.pair && entry.pair.from < entry.from ? hit.stopId : hit.id;
    return document.getElementById("score-pane")?.querySelector<SVGRectElement>(`.omr-hits rect[data-omr="${id}"]`) ?? null;
  }
}
