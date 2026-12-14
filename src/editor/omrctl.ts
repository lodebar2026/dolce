// 简谱 OMR 的编辑器侧控制器：识别 → 出文本 → 叠加核对视图 → 点选定位。
//
// 从 App 里整体切出来的一块。它自己拿着识别产物（二值图 / RecognizedScore / 代码区间映射 /
// 输出格式）与那几个工具条控件，只通过下面的 OmrHost 向 App 要能力——**故意把这个接口
// 列全**：它就是「识别这摊事到底依赖编辑器多少东西」的清单，越短越好，加东西前先想想。
//
// 识别产物的关键性质：`RecognizedScore` 与输出格式无关，留在内存里；换格式只重走
// omr/emit.ts 的 emitter，绝不重跑识别。输出格式的下拉与打开文件后切格式是同一个
// （`formatswitch.ts`），这里作为它的一种来源（`FormatSource`）。
import { recognizedBeatIssues, type RecognizedBeatIssue } from "../omr/beats";
import { beatTag } from "../model/beatcheck";
import { deleteChords, locate, measureCtx, respellMeasure } from "../model/edit";
import type { SystemOp } from "../omr/review";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import {
  renderRecognitionSvg, renderRowPopup, renderHeaderPopup, renderRowSource,
  OMR_EMITTERS, DEFAULT_OMR_FORMAT, isOmrFormat, omrEmitter,
  type OmrFormat, type RecogView,
} from "../omr";
import type { Binary, JpwMeta, RecognizedScore } from "../omr";
import type { Chord, ElementId, ScoreDoc } from "../model/doc";
import type { PlayPoint } from "./player";
import type { SyncEntry } from "./sync";
import type { DocFormatId } from "./formats";
import { confirmDiscardEdits, type FormatOption, type FormatSource, type FormatSwitch } from "./formatswitch";
import { harmonyPlacesOf, reprojectRecognized, type Reprojected } from "../omr/reproject";
import { doubtBox, doubtItems, doubtTitle } from "../omr/overlay";
import type { ProjectKind, ProjectSnapshot } from "./omrproject";
import { t } from "../i18n";
import { COMPARE_VALUES, type CompareValue } from "./comparemode";
import type { StaffReviewResult } from "../omr/review";
import { carryIds, COVERED, markEntryKey, pitchAt, stampXmlIds, StaffLinks, surfaceIds, textView, xmlShape, type StaffView } from "./omrlinks";
import { isCancelled, type LlmSuggestion, type OmrDocHandle, type PageBinary, type RecognizeResult } from "../omrrust/engine";
import { isTauriRuntime } from "./fileio";
import { reviewFromRust, type RustReviewResult, type RustSessionOp } from "../omrrust/adapter";
import { attachPinchZoom } from "./pinchzoom";
import { OriginalCache, plainPages, sidePage, staffPageViews, wholePageView } from "./omrside";
import { chordSig, pageNoteMarks, semanticSig, staffBaseFrom, staffDiff, type StaffBase } from "./staffdiff";

/** 一份识别输入（拖进来、选进来的图片或 PDF）。 */
export interface RecogInput {
  bytes: Uint8Array;
  mime?: string;
  name?: string;
}

/** 文件名 → 曲名（去掉目录与扩展名）。 */
function baseTitle(name: string): string {
  return name.replace(/^.*[\\/]/, "").replace(/\.[^.]+$/, "");
}

/** OmrController 向编辑器要的全部能力。 */
export interface OmrHost {
  /** 当前预览模式。识别模式期间为 "recognize"。 */
  readonly mode: "jp" | "mixed" | "recognize";
  /** 编辑器里的 CodeMirror 视图（点选定位要用）。 */
  readonly view: EditorView;

  getText(): string;
  setText(text: string): void;
  setStatus(text: string): void;
  /** 当前状态栏文本 */
  readonly status: string;
  /** 当前文档的源格式（识别项目存它） */
  readonly docFormat: DocFormatId;
  saveSettings(): void;
  stopPlayback(): void;
  /** 点中识别框：停止中记为起播点，播放中跳过去。 */
  seekPlayback(point: PlayPoint): void;
  /** 正在试听（播放或暂停中）：点音符让给跳播 */
  playbackActive(): boolean;
  /** 当前文本解析出的模型（试听播的就是它；播放高亮按它的元素 id 找识别框）。 */
  currentScoreDoc(): ScoreDoc | null;
  /** 重新解析并排版（退出识别模式时回到排版稿）。 */
  reload(text: string): Promise<boolean>;
  /**
   * 五线谱识别产物落地：与打开 `.musicxml` 同一个模式（无代码区），默认进**混排视图**。
   * 不走 `importOmrDoc`：五线谱的和弦、多声部、slur 在 `.jpwabc` 与旧简谱引擎里装不下。
   * 返回 false 表示简谱那一侧转不出来（不影响混排预览）。
   */
  adoptStaffXml(xml: string, rebuild?: boolean): boolean;
  /** 把一份模型过一遍当前源格式（写出再读回）：五线谱对照在文本格式下按同一口径比「改过」。读不出返回 null */
  viaCurrentFormat(doc: ScoreDoc): ScoreDoc | null;
  /** 现在有没有代码区（`.musicxml` 没有）：「源码」复选框按它显示勾没勾。 */
  hasCodePane(): boolean;
  /** 没有代码区时勾「源码」：转成默认编辑格式（`App.openSourceView`）。 */
  openSourceView(): Promise<void>;
  /** MusicXML 落地后转成设置里的默认编辑格式（缺省 ABC，装不下改用建议的；`App.openInEditFormat`）。返回状态栏的说明 */
  openInEditFormat(): string;
  /** 简谱识别产物落地：识别直出的模型与它写成的 123 核对文本。 */
  importOmrDoc(doc: ScoreDoc, text: string): void;
  /** 识别产物有无变了：同步排版档按钮（简谱识别期间不露「五线谱」「混排」两档）。 */
  syncViewModes(): void;
  /** 切排版档（投影 / 简谱 / 五线谱 / 混排），`App.setViewMode` */
  setViewMode(mode: "expanded" | "original" | "staff" | "mixed"): Promise<void>;

  /** 清空 #score-pane 与翻页状态（各预览铺页前都要做）。 */
  clearPages(): void;
  /** 铺页（见 App._renderPagesWith）。 */
  renderPagesWith(
    count: number,
    svgOf: (i: number) => SVGSVGElement,
    opts?: {
      aspectRatio?: (i: number) => string;
      position?: string;
      onPage?: (svg: SVGSVGElement, wrap: HTMLDivElement, i: number) => void;
      resetPageIndex?: boolean;
    },
  ): void;

  /** 进入/退出识别模式（改 mode、退混排布局、停播放）。 */
  setRecognizeMode(on: boolean): void;
  /** 123 以外的产物落地：丢掉混排底本、切 docFormat、设文件路径，再设文本。 */
  adoptText(format: DocFormatId, text: string, filePath: string | null): void;
  /** 代码区标题栏的格式下拉（识别结果是它的一种来源） */
  readonly formats: FormatSwitch;
  /** 上下文相关控件的显隐（工具条）。 */
  setContextControl(el: Element | null, on: boolean): void;
  syncContextGroup(el: Element | null | undefined): void;
  /** 核对视图里能不能可视化编辑（有代码区、有点选映射）。能就把点击交给它 */
  visualEnabled(): boolean;
  /** 核对视图上的单击 / 双击交给可视化编辑（选中、落光标、改字） */
  visualClick(ev: MouseEvent): void;
  visualDblClick(ev: MouseEvent): void;
  /** 核对视图重画完了：App 按新的命中框重绑索引条目、重画光标 */
  recognizeRendered(): void;
  /** 排版稿里选中这个音（并排原图上点了它） */
  selectNote(id: ElementId): void;
}

export class OmrController implements FormatSource {
  /** 识别模式：二值图 + 带源图坐标的识别结果，供叠加核对。 */
  private bin: Binary | null = null;
  private score: RecognizedScore | null = null;
  private btnEl: HTMLButtonElement | null = null;
  /** 叠加视图样式（原位叠加 / 附近浮窗 / 仅原图）。 */
  view: RecogView = "floating";
  private viewSelectEl: HTMLSelectElement | null = null;
  private popupEl: HTMLDivElement | null = null;
  /** 「音符/歌词/标题/著作者 → 编辑器代码区间」映射，点选定位用。 */
  private meta: JpwMeta | null = null;
  /** 识别结果的输出格式。产物本身与格式无关，切换只是重出文本，不重跑识别。 */
  format: OmrFormat = DEFAULT_OMR_FORMAT;
  /** 上次由识别产出的文本；与当前文本不同即说明用户手改过。 */
  private emitted: string | null = null;
  /** 小节时值自检报出的小节（识别完算一次，核对视图标红） */
  private beatMarks: RecognizedBeatIssue[] = [];
  /** 元素 id ↔ 识别框序（按 doc 与 meta 身份缓存，见 idMapOf）。 */
  private idMap: { doc: ScoreDoc; meta: JpwMeta; toI: Map<ElementId, number>; toId: ElementId[] } | null = null;
  /** 试听的竖直播放线（`rect.omr-playhead`，见 highlightPlaying）。 */
  private playingEl: SVGRectElement | null = null;
  /** 最近一次画的重投影（核对时改过的值，见 `omr/reproject.ts`）；浮窗用同一份 */
  private shown: Reprojected | null = null;
  /** 第几次重画（浮窗按它判断要不要重建） */
  private renderSeq = 0;

  constructor(private host: OmrHost) {}

  /** 是否有可核对的识别产物。 */
  get hasResult(): boolean {
    return (this.score !== null && this.bin !== null) || this.staffResult !== null;
  }

  // ---------------- 持久化 ----------------
  loadSettings(s: { omrFormat?: unknown; recogView?: unknown; omrFollow?: unknown; omrKind?: unknown; omrSide?: unknown; omrAdjust?: unknown; sideHideCode?: unknown; omrCompare?: unknown; omrLlm?: unknown }): void {
    this.llm = llmSettingsOf(s.omrLlm);
    if (isOmrFormat(s.omrFormat)) this.format = s.omrFormat;
    if ((COMPARE_VALUES as readonly unknown[]).includes(s.omrCompare)) this.compare = s.omrCompare as CompareValue;
    if (typeof s.omrFollow === "boolean") this.follow = s.omrFollow;
    if (typeof s.omrSide === "boolean") this.side = s.omrSide;
    if (typeof s.sideHideCode === "boolean") this.hideCode = s.sideHideCode;
    this.applyCodePane();
    if (typeof s.omrAdjust === "boolean") this.adjustFirst = s.omrAdjust;
    if (s.omrKind === "auto" || s.omrKind === "jianpu" || s.omrKind === "staff") this.kind = s.omrKind;
    this.syncFollowBtn();
    this.syncKindSelects();
  }

  // ---------------- 识别类型（分流） ----------------
  /** 识别为：自动判断（按有没有五线谱表，Rust 判路）/ 简谱 / 五线谱。持久化 */
  kind: "auto" | "jianpu" | "staff" = "auto";
  private kindSelects: HTMLSelectElement[] = [];
  /** 上一次识别的输入（改判时拿它重识别，不必再选一次文件） */
  private lastInputs: RecogInput[] = [];
  /** 正在识别（Esc 取消只在这期间有效） */
  private busy = false;
  /** 正在识别的那份文档（Esc 叫它停） */
  private recDoc: OmrDocHandle | null = null;
  /** Rust 五线谱结果各页：对应文档的第几页、底图在页上的位置（并排原图按它摆整页图） */
  private rustPages: number[] = [];
  private rustPlace: PageBinary["place"][] = [];
  private cancelRequested = false;
  /**
   * 识别代号：每开始一次识别、每次 `clear()`（打开了别的文档）加一。识别 await 回来代号变了就是过时的——
   * 不落地、不报状态（晚完成的旧识别不能盖掉用户新打开的文档，两次识别只留后一次）。
   */
  private gen = 0;
  /** 五线谱项目重开后补对照数据那一趟（连点两下只跑一遍） */
  private ensuring: Promise<boolean> | null = null;
  /** 补对照数据失败过：并排原图不再自己重试（点「原图对照」仍会再试） */
  private staffLoadFailed = false;

  /** 起始页与工具条各有一个「识别为」下拉，两个同步。工具条那个改了就用上次的图重新识别。 */
  setKindSelects(start: HTMLSelectElement | null, toolbar: HTMLSelectElement | null): void {
    for (const sel of [start, toolbar]) {
      if (!sel) continue;
      this.kindSelects.push(sel);
      sel.addEventListener("change", () => {
        this.kind = sel.value as typeof this.kind;
        this.host.saveSettings();
        this.syncKindSelects();
        if (sel === toolbar && this.lastInputs.length) void this.rerecognize();
      });
    }
    this.syncKindSelects();
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && this.busy) {
        this.cancelRequested = true;
        this.recDoc?.cancel();
      }
    });
  }

  private syncKindSelects(): void {
    for (const sel of this.kindSelects) sel.value = this.kind;
  }

  /** 用上次的输入按新的识别类型重识别（手改过先问）。 */
  private async rerecognize(): Promise<void> {
    if (this.editedSinceRecognition() && !(await confirmDiscardEdits())) return;
    await this.recognizeFiles(this.lastInputs);
  }

  /** 识别完之后谱面上改过没有（简谱、五线谱两路各记各的「刚识别出来」那份）。 */
  private editedSinceRecognition(): boolean {
    const t = this.host.getText();
    // 五线谱：只是换了格式看（没改过）不算
    return (this.emitted !== null && t !== this.emitted) || (this.staffEmitted !== null && t !== this.staffEmitted && !this.host.formats.source?.pristineOf?.(this.staffEmitted));
  }

  // ---------------- 原图页面板（`omrpages.ts`） ----------------
  private pagesBtn: HTMLButtonElement | null = null;

  setPagesBtn(btn: HTMLButtonElement): void {
    this.pagesBtn = btn;
    btn.addEventListener("click", () => void this.showPages());
  }

  /** 有原图就给「原图页」（识别失败了也给：横着拍的图要先转过来再识别）；有位图结果才给「并排原图」 */
  private syncPagesBtn(): void {
    this.host.setContextControl(this.pagesBtn, this.lastInputs.length > 0);
    this.host.setContextControl(this.sideBtn, this.sessionKind !== null);
    this.syncSide(null);
  }

  /** 这次识别有没有原图（识别失败也算：起始页据此给「调整原图后重试」）。 */
  get hasInputs(): boolean {
    return this.lastInputs.length > 0;
  }

  /** 识别前先调整原图（起始页的选项，持久化） */
  adjustFirst = false;

  /** LLM 复核（桌面版，设置「其他」页；持久化）：`off` 不用；`custom` 用 `command`（一条 ACP agent 命令）。缺省努力档 medium */
  llm: LlmSettings = { ...LLM_OFF };

  /** 新拿到的原图：勾了「识别前先调整原图」就先弹原图页面板，取消返回 null（不识别）；没勾原样返回。 */
  async prepareInputs(files: RecogInput[]): Promise<RecogInput[] | null> {
    if (!this.adjustFirst) return files;
    const { adjustBeforeRecognize } = await import("./omrpages");
    return adjustBeforeRecognize(files);
  }

  /** 打开原图页面板；按新列表重识别后回调 `after(成功没有)`。 */
  async showPages(after?: (ok: boolean) => void): Promise<void> {
    const { showPagesDialog } = await import("./omrpages");
    showPagesDialog(this.lastInputs, (files) => void this.rerunWith(files).then((ok) => after?.(ok)));
  }

  /** 按改过的原图列表重识别（手改过先问）。 */
  async rerunWith(files: RecogInput[]): Promise<boolean> {
    if (this.editedSinceRecognition() && !(await confirmDiscardEdits())) return false;
    const ok = await this.recognizeFiles(files);
    this.syncPagesBtn();
    return ok;
  }

  private progress(text: string): void {
    this.host.setStatus(text);
    const el = document.getElementById("recognition-progress-detail");
    if (el) el.textContent = text;
  }

  /**
   * 识别一份或几份输入（拖进来、选进来的图片 / PDF；几份时按文件名排好、合成一首）。分流：
   * 文字层完整的五线谱 PDF → 矢量路；有五线谱表的位图（`kind` 为自动时按 `detect.ts` 判）→ 位图五线谱路；其余 → 简谱路。
   * 简谱一次识别一张（几张时只认第一张，状态栏说明）。
   */
  async recognizeFiles(files: readonly RecogInput[]): Promise<boolean> {
    const g = ++this.gen;
    const prev = this.lastInputs;
    const ok = await this.recognizeFilesInner(files, g);
    if (!ok && g === this.gen) this.endPending(false);
    // 改过原图列表重识别没成：谱面还是上一次的结果，原图列表也退回去（存项目、重开补对照要的是那一份）。
    // 没有会话（起始页第一次识别失败）就留着新的，好给「调整原图后重试」
    if (!ok && g === this.gen && this.sessionKind !== null) this.lastInputs = prev;
    if (g === this.gen || ok) this.syncPagesBtn();
    return ok;
  }

  private async recognizeFilesInner(files: readonly RecogInput[], g: number): Promise<boolean> {
    if (!files.length) return false;
    this.lastInputs = [...files];
    void this.showPending(files, g); // 识别之前就清掉旧图、铺原图与占位
    return this.recognizeRust(files, g);
  }

  /** 识别（Rust，`omrrust/engine.ts`）：判路（五线谱 / 简谱）、识别都在 Rust。五线谱落地同打开 `.musicxml`，简谱落地同前（`emit`）。 */
  private async recognizeRust(files: readonly RecogInput[], g: number): Promise<boolean> {
    const t0 = performance.now();
    this.busy = true;
    this.cancelRequested = false;
    let doc: OmrDocHandle;
    let r: RecognizeResult;
    try {
      doc = await this.originals.of(files).doc;
      if (g !== this.gen) return false;
      this.recDoc = doc;
      const title = files.length === 1 && files[0]!.name ? baseTitle(files[0]!.name) : undefined;
      r = await doc.recognize({ kind: this.kind, title }, (p) => {
        if (g !== this.gen) return;
        if (p.stage === "page") {
          this.progress(t("omr.staffProgress", { done: p.done, total: Math.max(1, p.total - 1) }) + t("omr.escCancel"));
          this.markPendingDone(p.done);
        } else this.progress(t("omr.running") + t("omr.escCancel"));
      });
    } catch (e) {
      if (g === this.gen) this.host.setStatus(this.cancelRequested || isCancelled(e) ? t("omr.cancelled") : t("omr.failed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    } finally {
      if (g === this.gen) {
        this.busy = false;
        this.recDoc = null;
      }
    }
    if (g !== this.gen) return false;
    try {
      if (r.kind === "jianpu") return await this.landJianpu(r.score, (await doc.binary(0)).bin, t0);
      return await this.landStaff(doc, r, files, t0, g);
    } catch (e) {
      if (g === this.gen) this.host.setStatus(t("omr.failed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    }
  }

  /** Rust 五线谱结果 → 核对数据（各页底图从 Rust 取，会话操作转给这份文档）。 */
  private async rustReview(doc: OmrDocHandle, r: Extract<RecognizeResult, { kind: "staff" }>): Promise<{ res: RustReviewResult; place: PageBinary["place"][] }> {
    const bins = await Promise.all(r.pages.map((pn) => doc.binary(pn)));
    const res = reviewFromRust(r.review, r.xml, { rasters: bins.map((b) => b.bin), scales: bins.map((b) => b.scale), call: (op) => doc.session(op) });
    return { res, place: bins.map((b) => b.place) };
  }

  private async landStaff(doc: OmrDocHandle, r: Extract<RecognizeResult, { kind: "staff" }>, files: readonly RecogInput[], t0: number, g: number): Promise<boolean> {
    const { res, place } = await this.rustReview(doc, r);
    if (g !== this.gen) return false;
    this.endPending(true);
    this.clear();
    this.lastInputs = [...files];
    this.staffResult = res;
    this.rustPages = r.pages;
    this.rustPlace = place;
    this.sessionKind = "staff";
    this.host.adoptStaffXml(r.xml);
    this.staffEmitted = this.host.getText();
    // 用默认编辑格式（ABC）看源码；MusicXML 原文留在格式下拉里（识别 id 按拍点、音高带过去）
    const formatNote = this.host.openInEditFormat();
    this.host.setContextControl(this.kindField(), true);
    if (this.btnEl) this.btnEl.textContent = t("omr.compare");
    this.host.setContextControl(this.btnEl, true);
    // 谱表正上方认出了简谱行（简线混排谱）进混排档，否则五线谱档
    await this.enterAfterRecognize(res.pages.some((p) => ((p.result as { jianpuStrips?: readonly unknown[] }).jianpuStrips?.length ?? 0) > 0) ? "mixed" : "staff");
    const s = res.stats;
    this.host.setStatus(
      t("omr.staffDone", { sec: ((performance.now() - t0) / 1000).toFixed(1), pages: s.pages, parts: s.parts ?? 1, notes: s.notes }) +
        (s.bars ? t("omr.fullBars", { pct: Math.round((s.full / s.bars) * 100) }) : "") + t("omr.editOnScore") + (formatNote ? `　${formatNote}` : ""),
    );
    return true;
  }

  private async landJianpu(score: RecognizedScore, bin: Binary, t0: number): Promise<boolean> {
    this.endPending(true);
    this.emit(score, bin);
    this.host.setContextControl(this.kindField(), true);
    await this.enterAfterRecognize("original"); // 简谱进简谱档，对照方式按用户上次的选择（没选过就并排）
    const n = this.beatMarks.length;
    this.host.setStatus(t("omr.done", { sec: ((performance.now() - t0) / 1000).toFixed(1) }) + (n ? t("omr.beatIssues", { n }) : ""));
    return true;
  }

  /** 这次识别走的哪条路（识别项目按它存与还原）；没有识别会话为 null */
  sessionKind: ProjectKind | null = null;

  /** 识别会话的快照（存 `.dolce` 与自动保存用）；没有会话为 null。 */
  snapshot(): ProjectSnapshot | null {
    if (!this.sessionKind || !this.lastInputs.length) return null;
    const docFormat = this.host.docFormat;
    const base: ProjectSnapshot = {
      kind: this.sessionKind, docFormat, text: this.host.getText(),
      emitted: this.sessionKind === "jianpu" ? this.emitted : this.staffEmitted,
      omrFormat: this.format, recogKind: this.kind, recogView: this.view,
      sources: this.lastInputs.map((f, k) => ({ name: f.name ?? `source-${k + 1}`, ...(f.mime ? { mime: f.mime } : {}), bytes: f.bytes })),
    };
    if (this.sessionKind === "jianpu" && this.score && this.bin) base.jianpu = { score: this.score, bin: this.bin, meta: this.meta };
    const cur = this.host.formats.source?.current();
    if (this.staffSession && docFormat !== "musicxml" && cur) base.staffText = { format: cur, links: this.staffLinks?.entries() ?? [] };
    return base;
  }

  /**
   * 还原一个识别会话（打开 `.dolce`、恢复自动保存）：**不重跑识别**。简谱：识别结果、二值图、点选映射照存的还原，
   * 原文换成存的那份（手改过的）。五线谱：原文落地同打开 `.musicxml`，对照数据等第一次进原图对照时从原图补（`ensureStaffResult`）。
   */
  async restore(s: ProjectSnapshot): Promise<void> {
    this.clear();
    if (s.omrFormat && isOmrFormat(s.omrFormat)) this.format = s.omrFormat;
    if (s.recogKind === "auto" || s.recogKind === "jianpu" || s.recogKind === "staff") this.kind = s.recogKind;
    if (s.recogView === "inplace" || s.recogView === "floating" || s.recogView === "original") this.setRecogView(s.recogView);
    this.syncKindSelects();
    this.lastInputs = s.sources.map((x) => ({ bytes: x.bytes, ...(x.mime ? { mime: x.mime } : {}), name: x.name }));
    if (s.kind === "jianpu" && s.jianpu) {
      this.emit(s.jianpu.score, s.jianpu.bin);
      if (this.host.getText() !== s.text) this.host.setText(s.text);
      this.meta = s.jianpu.meta;
      this.idMap = null;
      this.emitted = s.emitted;
      this.sessionKind = "jianpu";
      this.host.setContextControl(this.kindField(), true);
      this.syncPagesBtn();
      await this.enterAfterRecognize("original"); // 同刚识别完
      return;
    }
    // 五线谱会话：识别原文（`emitted`，MusicXML）是格式下拉的原稿；存的时候换成了文本格式的，接着在那种格式里改、旁表照存的还原
    if (s.docFormat === "musicxml") this.host.adoptStaffXml(s.text);
    else if (s.emitted !== null && s.staffText && this.host.adoptStaffXml(s.emitted) && this.host.formats.source?.resume) {
      this.sessionKind = s.kind; // 换格式时按识别会话带识别 id
      this.host.formats.source.resume(s.staffText.format, s.text);
      this.staffLinks = new StaffLinks(new Map(s.staffText.links));
      this.host.formats.sync();
    } else this.host.adoptText(s.docFormat, s.text, null);
    this.staffEmitted = s.emitted;
    this.sessionKind = s.kind;
    this.fromProject = true;
    this.staleIds = !!s.staleIds;
    this.host.setContextControl(this.kindField(), true);
    this.syncPagesBtn();
    if ((s.kind === "staff" || s.kind === "vector") && this.lastInputs.length) {
      if (this.btnEl) this.btnEl.textContent = t("omr.compare");
      this.host.setContextControl(this.btnEl, true);
      if (s.kind === "staff") this.originals.of(this.lastInputs); // 并排原图的原样底图先画起来，不等补对照数据
      // 对照方式同刚识别完；档位不动（还没补回对照数据，不知道是不是简线混排谱）。对照数据由并排 / 叠加视图自己从原图补
      await this.enterAfterRecognize(null);
    }
  }

  /** 这个会话是重开的项目（`restore`），对照数据要从原图补；识别出来的会话为 false */
  private fromProject = false;
  /** 重开的是旧版（TS 识别）存的五线谱项目：原文的识别 id 与重跑识别编的对不上，不补对照数据（框会错位、手改会回放到别的音上） */
  private staleIds = false;

  /** 五线谱项目重开后第一次进对照：从原图重跑识别补回逐页位图与音符坐标（不动原文）。 */
  private ensureStaffResult(): Promise<boolean> {
    // 只补重开的项目：识别流程里结果还没落地（矢量路落谱面与渲对照底图之间）并排就开着，别当成缺数据再跑一遍识别
    if (this.staffResult || !this.lastInputs.length || !this.fromProject) return Promise.resolve(this.staffResult !== null);
    this.ensuring ??= this.loadStaffResult().then((ok) => {
      this.staffLoadFailed = !ok;
      return ok;
    }).finally(() => { this.ensuring = null; });
    return this.ensuring;
  }

  private async loadStaffResult(): Promise<boolean> {
    const g = this.gen;
    if (this.sessionKind !== "staff" && this.sessionKind !== "vector") return false;
    if (this.staleIds) {
      this.host.setStatus(t("omr.staleProject"));
      return false;
    }
    // 重跑一遍识别拿框与会话（不动原文）；补的途中打开了别的文档，补回来的不能挂到新文档上
    this.progress(t("omr.loadingImg"));
    try {
      const doc = await this.originals.of(this.lastInputs).doc;
      // 与第一次识别同口径（关联表重建出的 MusicXML 要有曲名）
      const title = this.lastInputs.length === 1 && this.lastInputs[0]!.name ? baseTitle(this.lastInputs[0]!.name) : undefined;
      const r = await doc.recognize({ kind: "staff", title }, (p) => {
        if (g === this.gen && p.stage === "page") this.progress(t("omr.loadingImgPages", { done: p.done, total: Math.max(1, p.total - 1) }));
      });
      if (g !== this.gen || r.kind !== "staff") return false;
      const { res, place } = await this.rustReview(doc, r);
      if (g !== this.gen) return false;
      this.staffResult = res;
      this.rustPages = r.pages;
      this.rustPlace = place;
      this.host.setStatus("");
      return true;
    } catch (e) {
      if (g === this.gen) this.host.setStatus(t("omr.loadFailed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    }
  }

  /** 位图五线谱的识别结果（各页位图与音符坐标），对照视图用；简谱识别或清掉后为 null */
  staffResult: StaffReviewResult | null = null;

  private kindField(): Element | null {
    return this.kindSelects[1]?.closest(".toolbar-select-field") ?? null;
  }

  // ---------------- 原图片段跟随 ----------------
  /** 排版稿（简谱 / 五线谱 / 混排档）里选中音符时，右下角小窗显示原图上那一行并框出这个音。持久化 */
  follow = false;
  private followBtn: HTMLButtonElement | null = null;
  private followEl: HTMLElement | null = null;

  setFollowBtn(btn: HTMLButtonElement, box: HTMLElement | null): void {
    this.followBtn = btn;
    this.followEl = box;
    this.host.setContextControl(btn, false);
    btn.addEventListener("click", () => {
      this.follow = !this.follow;
      this.host.saveSettings();
      this.syncFollowBtn();
      if (!this.follow) this.followSelection(null);
    });
    this.syncFollowBtn();
  }

  private syncFollowBtn(): void {
    this.followBtn?.classList.toggle("active", this.follow);
    this.followBtn?.setAttribute("aria-pressed", String(this.follow));
  }

  /** 排版稿里选中了元素 `id`（源模型的 id）：小窗换到它那一行；null / 关着 / 没有识别结果 / 对不上框 → 收起。 */
  followSelection(id: ElementId | null): void {
    this.syncSide(id);
    const box = this.followEl;
    if (!box) return;
    const i = id !== null && this.follow && this.bin && this.score && this.host.mode !== "recognize"
      ? this.idMapOf(this.host.currentScoreDoc())?.toI.get(id)
      : undefined;
    if (i === undefined || !this.bin || !this.score) {
      box.hidden = true;
      box.replaceChildren();
      return;
    }
    const ri = this.rowIndexOfFlat(i);
    const svg = renderRowSource(this.bin, this.score, ri);
    // 框出这个音（坐标就是源图像素，与浮窗同一坐标系）
    const flat = this.score.rows.flatMap((r) => r.nums);
    const b = flat[i]?.bbox;
    if (b) {
      const pad = Math.max(3, b.h * 0.25);
      const r = document.createElementNS("http://www.w3.org/2000/svg", "rect");
      r.setAttribute("class", "omr-follow-hit");
      r.setAttribute("x", String(b.x - pad));
      r.setAttribute("y", String(b.y - pad));
      r.setAttribute("width", String(b.w + pad * 2));
      r.setAttribute("height", String(b.h + pad * 2));
      r.setAttribute("rx", String(pad));
      svg.appendChild(r);
    }
    // 以这个音为中心横向裁一段（约 8 个行高宽），整行太宽缩下来字就看不清了
    const vb = svg.getAttribute("viewBox")?.split(/\s+/).map(Number);
    if (b && vb && vb.length === 4) {
      const w = Math.min(this.bin.w, vb[3]! * 8);
      const x = Math.max(0, Math.min(this.bin.w - w, b.x + b.w / 2 - w / 2));
      svg.setAttribute("viewBox", `${x} ${vb[1]} ${w} ${vb[3]}`);
    }
    box.replaceChildren(svg);
    box.hidden = false;
  }

  // ---------------- 识别途中先给看得到的 ----------------
  /** 识别一开始就能给界面了（离开开始页、撤掉整块遮罩）：`main.ts` 接上 */
  onEarlyView: (() => void) | null = null;
  /** 识别途中：并排面板先放原图（不带框），谱面区每页一张「识别中」占位，识别完换成结果 */
  private pending: { g: number; side: boolean; pages: SVGTextElement[] } | null = null;

  /** 开始识别（`recognizeFilesInner` 一进来就调，不等判路）：旧图当场清掉，能看的先给——原图（并排，按用户的核对方式）与逐页的识别进度占位。
   *  同一次识别只铺一次（各路里再调是空操作） */
  private async showPending(files: readonly RecogInput[], g: number): Promise<void> {
    if (this.pending?.g === g) return;
    this.pending = { g, side: this.side, pages: [] };
    this.onEarlyView?.();
    // 上一份文档留下的状态栏说明、试听、可疑项计数当场撤掉（各路判完再换成自己的进度）
    this.host.stopPlayback();
    this.host.setStatus(t("omr.running"));
    this.syncDoubtEl(0);
    this.llmReset(); // 上一份的 AI 建议作废
    // 旧谱面、旧原图当场清掉（占位与原图等量完页数再铺）
    this.host.clearPages();
    this.sideEl?.replaceChildren();
    this.sideKey = null;
    // 代码区还是上一份文档（开始页进来是示例谱）：识别期间盖住，别让人以为那就是结果
    const code = document.getElementById("code-pane");
    code?.classList.add("omr-pending");
    code?.setAttribute("data-pending", t("omr.codePending"));
    if ((this.compare ?? "side") === "side") {
      this.side = true;
      this.syncSide(null);
    }
    // 占位的页数与比例按原图（PDF 各页先量大小，图片读自然大小），不等识别
    const sizes = [...((await this.originals.of(files).doc.catch(() => null))?.sizes ?? [])];
    const pend = this.pending;
    if (!pend || pend.g !== g || g !== this.gen || !sizes.length) return;
    const NS = "http://www.w3.org/2000/svg";
    this.host.renderPagesWith(sizes.length, (i) => {
      const { w, h } = sizes[i]!;
      const svg = document.createElementNS(NS, "svg");
      svg.setAttribute("class", "omr-pending-page");
      svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
      const text = document.createElementNS(NS, "text");
      text.setAttribute("x", String(w / 2));
      text.setAttribute("y", String(h / 2));
      text.setAttribute("text-anchor", "middle");
      text.setAttribute("font-size", String(Math.round(w * 0.03)));
      text.textContent = t("omr.pagePending", { n: i + 1 });
      svg.appendChild(text);
      pend.pages.push(text);
      return svg;
    }, { aspectRatio: (i) => `${sizes[i]!.w} / ${sizes[i]!.h}`, resetPageIndex: true });
  }

  /** 识别进度：前 `done` 页的占位改成「已识别」 */
  private markPendingDone(done: number): void {
    const pend = this.pending;
    if (!pend) return;
    pend.pages.forEach((el, i) => {
      if (i < done && !el.classList.contains("done")) {
        el.classList.add("done");
        el.textContent = t("omr.pageDone", { n: i + 1 });
      }
    });
  }

  /** 识别结束：成功的接着进结果（`enterAfterRecognize` 会重摆并排）；没成的（`recognizeFiles` 收尾）把并排开关还原、谱面按原文重排 */
  private endPending(ok: boolean): void {
    const pend = this.pending;
    if (!pend) return;
    this.pending = null;
    document.getElementById("code-pane")?.classList.remove("omr-pending");
    if (ok) return;
    this.side = pend.side;
    this.syncSide(null);
    void this.host.reload(this.host.getText());
    const score = this.shown?.score ?? this.score;
    if (score) this.syncDoubtEl(doubtItems(score, this.shown?.lyricFixes ?? []).length);
  }

  // ---------------- 识别完进哪儿 ----------------
  /** 用户在状态栏「核对」下拉里亲手选过的那一项（持久化 `omrCompare`，`comparemode.ts` 的六个值）；
   *  null = 没选过，识别完按**并排原图**。程序自己切的（识别完自动进、重开项目）不算 */
  compare: CompareValue | null = null;
  /** 让「核对」下拉选中某一项并照它切（`main.ts` 接上 `comparemode.ts::apply`）；无头环境里没有，退到只开并排 */
  applyCompare: ((value: CompareValue) => void) | null = null;

  /** 「核对」下拉上的用户选择 → 记下来 */
  setComparePreference(value: string): void {
    if (!(COMPARE_VALUES as readonly string[]).includes(value)) return;
    this.compare = value as CompareValue;
    this.host.saveSettings();
  }

  /**
   * 识别完（含重开识别项目）进视图：先切档——简谱进**简谱**档、五线谱进**五线谱**、简线混排谱进**混排**；
   * 再按用户在「核对」下拉里选过的方式进核对（没选过就并排原图）。`tier` 为 null 不切档。
   */
  private async enterAfterRecognize(tier: "original" | "staff" | "mixed" | null): Promise<void> {
    const pref = this.compare ?? "side";
    // 「并排原图」「原图页」按会话显出来（识别流程里它本在更晚处同步，「核对」下拉按它判这一项能不能选）
    this.syncPagesBtn();
    // 切档要在排版稿里切（核对视图里档位按钮不管用）
    if (this.host.mode === "recognize") await this.toggle();
    if (tier) await this.host.setViewMode(tier);
    if (this.applyCompare) this.applyCompare(pref);
    else {
      this.side = pref === "side";
      this.syncSide(null);
    }
  }

  // ---------------- 并排原图 ----------------
  /** 排版稿（简谱 / 五线谱 / 混排档）左边铺整页原图：选中的音框出来并滚到眼前，点原图上的音反选到排版稿。持久化 */
  side = false;
  private sideBtn: HTMLButtonElement | null = null;
  private sideEl: HTMLElement | null = null;
  /** 并排面板现在画的是哪份（换了识别结果、改了谱才重画底图与命中框） */
  private sideKey: unknown = null;

  /** 收起代码区（`#body.hide-code`），任何模式下都生效；并排时原图与排版稿各占一半。持久化（设置键沿用 `sideHideCode`） */
  hideCode = false;
  private codeCheck: HTMLInputElement | null = null;

  /** 状态栏「源码」复选框：勾着显示代码区。 */
  setCodeCheckbox(chk: HTMLInputElement): void {
    this.codeCheck = chk;
    chk.addEventListener("change", () => {
      const on = chk.checked;
      this.hideCode = !on;
      this.host.saveSettings();
      this.applyCodePane();
      // `.musicxml` 没有代码区：勾上就转成文本格式来改（取消了转换，复选框拨回没勾）
      if (on && !this.host.hasCodePane()) void this.host.openSourceView().then(() => this.applyCodePane());
    });
    this.applyCodePane();
  }

  /** 按 `hideCode` 收起 / 放出代码区，复选框跟着。 */
  applyCodePane(): void {
    document.getElementById("body")?.classList.toggle("hide-code", this.hideCode);
    if (this.codeCheck) this.codeCheck.checked = !this.hideCode && this.host.hasCodePane();
  }

  setSideBtn(btn: HTMLButtonElement, box: HTMLElement | null): void {
    this.sideBtn = btn;
    this.sideEl = box;
    this.host.setContextControl(btn, false);
    btn.addEventListener("click", () => {
      this.side = !this.side;
      this.host.saveSettings();
      this.syncSide(null);
    });
    if (!box) return;
    // 鼠标拖动平移的状态（见下面 pointer* 三个监听）
    let drag: { id: number; x: number; y: number; left: number; top: number } | null = null;
    let dragged = false;
    box.addEventListener("click", (e) => {
      if (dragged) return void (dragged = false); // 刚拖过：这次不当点选
      const r = e.target instanceof Element ? e.target.closest<SVGRectElement>("rect.omr-side-hit") : null;
      const id = r ? Number(r.dataset.id) : NaN;
      if (Number.isFinite(id)) this.host.selectNote(id);
    });
    // 捏合 / Ctrl·⌘+滚轮缩放：1 = 铺满栏宽
    attachPinchZoom(box, {
      get: () => this.sideZoom,
      set: (z) => this.setSideZoom(z),
      pages: () => box.querySelectorAll(".omr-side-page"),
      touch: true,
    });
    // 双击空白处回到铺满栏宽
    box.addEventListener("dblclick", (e) => {
      if (e.target instanceof Element && e.target.closest("rect.omr-side-hit")) return;
      this.setSideZoom(1);
    });
    // 鼠标按住拖动 = 滚动（触屏单指本来就原生滚动）；动过 4px 才算拖，随后的 click 不选音
    box.addEventListener("pointerdown", (e) => {
      if (e.pointerType === "touch" || e.button !== 0) return;
      // 按在面板自己的滚动条上：交给浏览器
      const rc = box.getBoundingClientRect();
      if (e.clientX - rc.left >= box.clientLeft + box.clientWidth || e.clientY - rc.top >= box.clientTop + box.clientHeight) return;
      e.preventDefault(); // 不起 <img> 的原生拖图、不选文字
      drag = { id: e.pointerId, x: e.clientX, y: e.clientY, left: box.scrollLeft, top: box.scrollTop };
      dragged = false;
    });
    box.addEventListener("pointermove", (e) => {
      if (!drag || e.pointerId !== drag.id) return;
      const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
      if (!dragged && Math.hypot(dx, dy) < 4) return;
      if (!dragged) {
        dragged = true;
        box.setPointerCapture(e.pointerId);
        box.classList.add("dragging");
      }
      box.scrollLeft = drag.left - dx;
      box.scrollTop = drag.top - dy;
    });
    const endDrag = (e: PointerEvent) => {
      if (!drag || e.pointerId !== drag.id) return;
      drag = null;
      box.classList.remove("dragging");
    };
    box.addEventListener("pointerup", endDrag);
    box.addEventListener("pointercancel", (e) => {
      endDrag(e);
      dragged = false;
    });
  }

  /** 并排原图的缩放（1 = 铺满栏宽，至多 8 倍）：写进 `#omr-side` 的 `--side-zoom`。不持久化，换一份识别结果复位 */
  private sideZoom = 1;
  private setSideZoom(z: number): void {
    this.sideZoom = Math.min(8, Math.max(1, z));
    this.sideEl?.style.setProperty("--side-zoom", String(this.sideZoom));
  }

  /** 并排面板：开关、底图、框出 `id`。排版稿选区一变就调（`followSelection` 顺带调）。 */
  syncSide(id: ElementId | null): void {
    this.sideBtn?.classList.toggle("active", this.side);
    this.sideBtn?.setAttribute("aria-pressed", String(this.side));
    const box = this.sideEl;
    if (!box) return;
    const on = this.side && this.host.mode !== "recognize" && (this.bin !== null && this.score !== null || this.staffResult !== null || this.sessionKind === "staff" || this.sessionKind === "vector" || this.pending !== null);
    box.hidden = !on;
    document.getElementById("score-pane")?.classList.toggle("with-omr-side", on);
    // 原图｜排版之间的分隔条（editor/splitters.ts）跟着原图栏显隐
    const split = document.getElementById("split-side");
    if (split) split.hidden = !on;
    if (!on) {
      box.replaceChildren();
      this.sideKey = null;
      return;
    }
    const pane = document.getElementById("score-pane");
    if (pane) {
      box.style.top = `${pane.offsetTop}px`;
      if (split) split.style.top = box.style.top;
    }
    void this.drawSide(id);
  }

  private async drawSide(id: ElementId | null): Promise<void> {
    const box = this.sideEl!;
    // 识别途中：先放这次的原图（不带框；上一次的结果还没清，别画回旧图），识别完 `enterAfterRecognize` 再摆一次
    if (this.pending) {
      if (this.sideKey === "plain") return;
      this.sideKey = "plain";
      this.setSideZoom(1); // 新的一份识别：原图从铺满栏宽看起
      const pages = await plainPages(this.originals.of(this.lastInputs));
      if (this.sideKey === "plain" && this.pending) box.replaceChildren(...pages);
      return;
    }
    // 五线谱项目重开后还没有对照数据：先从原图补
    if (!this.staffResult && (this.sessionKind === "staff" || this.sessionKind === "vector") && !(this.bin && this.score)) {
      // 补的途中先放原图（不带框），别让面板黑着等几十秒
      if (this.sessionKind === "staff" && this.sideKey !== "plain") {
        this.sideKey = "plain";
        const pages = await plainPages(this.originals.of(this.lastInputs));
        if (this.sideKey === "plain" && !this.staffResult) box.replaceChildren(...pages);
        this.setSideZoom(1);
      }
      if (this.staffLoadFailed || !(await this.ensureStaffResult())) return;
    }
    const doc = this.host.currentScoreDoc();
    const key = [this.score, this.staffResult, doc];
    const fresh = !Array.isArray(this.sideKey) || (this.sideKey as unknown[]).some((x, i) => x !== key[i]);
    if (fresh) {
      // 换了一份识别结果才复位缩放；同一份里改谱重画不动
      const prev = this.sideKey;
      if (!Array.isArray(prev) || prev[0] !== key[0] || prev[1] !== key[1]) this.setSideZoom(1);
      this.sideKey = key;
      box.replaceChildren(...(await this.sidePages(doc)));
    }
    for (const r of box.querySelectorAll("rect.omr-side-hit.on")) r.classList.remove("on");
    if (id === null) return;
    const hit = box.querySelector<SVGRectElement>(`rect.omr-side-hit[data-id="${id}"]`);
    hit?.classList.add("on");
    hit?.scrollIntoView({ block: "center", inline: "nearest" });
  }

  /** 并排面板的各页：原图 + 每个音一个框（`data-id` = 排版稿里的元素 id）。 */
  private async sidePages(doc: ScoreDoc | null): Promise<SVGSVGElement[]> {
    if (this.staffResult) {
      const res = this.staffResult;
      const ids = await this.staffIds(doc);
      const byOmr = new Map([...ids].map(([k, v]) => [v, k]));
      const views = staffPageViews(this.originals.of(this.lastInputs), res, this.rustPlace, this.rustPages);
      return res.pages.map((p, i) => sidePage(p.result.raster!.bin, [...res.noteBoxes].filter(([oid, b]) => b.page === i && byOmr.has(oid))
        .map(([oid, b]) => ({ id: byOmr.get(oid)!, x: b.box.left, y: b.box.top, w: b.box.right - b.box.left, h: b.box.bottom - b.box.top })), views[i]));
    }
    if (!this.bin || !this.score) return [];
    const bin = this.bin;
    const map = this.idMapOf(doc);
    const flat = this.score.rows.flatMap((r) => r.nums);
    const boxes = map ? map.toId.flatMap((id, i) => {
      const b = flat[i]?.bbox;
      return id !== undefined && b ? [{ id, x: b.x, y: b.y, w: b.w, h: b.h }] : [];
    }) : [];
    // 简谱的位图就是各张原图上下拼起、等比缩放来的、没纠斜：各张按拼的位置铺上就对得上
    return [sidePage(bin, boxes, wholePageView(this.originals.of(this.lastInputs), bin))];
  }

  /** 原图与各页整页渲染图（按输入列表缓存，`omrside.ts`） */
  private originals = new OriginalCache();

  /** 五线谱：模型和弦 id → 识别时写进 `<note id>` 的编号（按当前原文读，改过的谱也认得回来）。 */
  private async staffIds(doc: ScoreDoc | null): Promise<Map<ElementId, string>> {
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
  private staffLinks: StaffLinks | null = null;

  /** 这份文档（当前格式）各和弦的识别 id：MusicXML 读 `<note id>`，文本格式查旁表。 */
  private staffViewOf(doc: ScoreDoc | null, format: DocFormatId = this.host.docFormat, links: StaffLinks | null = this.staffLinks): StaffView | null {
    if (!doc?.songs[0]) return null;
    if (format === "musicxml") return { song: doc.songs[0], idsOf: surfaceIds };
    return textView(doc, links ?? new StaffLinks(new Map()));
  }

  /** 是五线谱识别会话（原图对照按识别 id 认框）。 */
  get staffSession(): boolean {
    return this.sessionKind === "staff" || this.sessionKind === "vector";
  }

  /** App 换原文格式之前（`adoptText`）：记下现在各音的识别 id，换完照拍点、音高带过去（`afterAdoptText`）。 */
  beforeAdoptText(): StaffView | null {
    if (!this.staffSession) return null;
    const view = this.staffViewOf(this.host.currentScoreDoc());
    // 投影出来的是新对象，原文模型（MusicXML 那份）换掉之后也还在：直接留着用
    return view;
  }

  /** 要落地成 `.musicxml` 的原文（从文本格式转回来的没有识别 id）：按换之前的谱写回 `<note id>`。 */
  stampStaffXml(xml: string, from: StaffView | null, load: (xml: string) => ScoreDoc): string {
    if (!from || !this.staffSession) return xml;
    if (/<note [^>]*\bid="omr/.test(xml)) return xml;
    return stampXmlIds(xml, from, load);
  }

  /** App 换完原文格式：文本格式按换之前的谱建旁表。 */
  afterAdoptText(from: StaffView | null): void {
    this.staffLinks = null;
    if (!from || this.host.docFormat === "musicxml") return;
    const doc = this.host.currentScoreDoc();
    const song = doc ? xmlShape(doc) : null;
    if (!doc || !song) return;
    this.staffLinks = StaffLinks.of(doc, carryIds(from, song));
    this.staffBase = null;
  }

  /** 原文改了：旁表的起点跟着挪（`App` 的 updateListener）。 */
  remapStaffLinks(mapPos: (pos: number) => number | null): void {
    if (this.staffLinks) this.staffLinks = this.staffLinks.remap(mapPos);
  }

  /** 编辑器改动时同步代码区间映射（CodeMirror 的 changes 映射）。 */
  remapMeta(map: (m: JpwMeta) => JpwMeta): void {
    if (this.meta) this.meta = map(this.meta);
  }

  // ---------------- 工具条绑定 ----------------
  /** Register the #btn-recognize element so App can enable/disable it. */
  setRecognizeBtn(el: HTMLButtonElement): void {
    this.btnEl = el;
    this.host.setContextControl(el, false);
  }

  /** Register the #sel-recog-view dropdown (识别视图切换)。 */
  setRecogViewSelect(el: HTMLSelectElement): void {
    this.viewSelectEl = el;
    el.value = this.view;
  }

  // ---------------- 输出格式（代码区标题栏的格式下拉） ----------------
  options(): readonly FormatOption[] {
    return OMR_EMITTERS.map(({ id, label }) => ({ value: id, label }));
  }

  current(): string {
    return this.format;
  }

  switchTo(value: string): Promise<boolean> {
    return isOmrFormat(value) ? this.setFormat(value) : Promise.resolve(false);
  }

  /** 切换识别视图（原位叠加/附近浮窗/仅原图）。识别模式下即时重渲。 */
  setRecogView(v: RecogView): void {
    this.view = v;
    if (this.viewSelectEl) this.viewSelectEl.value = v;
    if (this.host.mode === "recognize") this.renderPages();
  }

  /** 切换识别输出格式：有识别结果就地重出文本（不重跑识别），并持久化选择。
   *  @returns 是否切了（用户取消手改确认时为 false） */
  async setFormat(format: OmrFormat): Promise<boolean> {
    if (this.format === format) return true;
    const rec = this.score;
    const bin = this.bin;
    if (rec && bin && this.emitted !== null && this.host.getText() !== this.emitted) {
      if (!(await confirmDiscardEdits())) return false;
    }
    this.format = format;
    this.host.saveSettings();
    if (rec && bin) {
      // 保持当前预览模式（对照 / 简谱），只换文本——切格式不该把用户踢出正在看的视图。
      const wasRecognize = this.host.mode === "recognize";
      this.emit(rec, bin);
      if (wasRecognize && this.host.mode !== "recognize") await this.toggle();
      this.host.setStatus(t("omr.formatSwitched", { format: omrEmitter(format).label }));
    }
    return true;
  }

  // ---------------- 识别 ----------------
  /** 已取得图片字节后的识别核心（供拖拽识别复用）。
   *  保留二值图+识别结果，完成后进简谱档，核对方式按用户在「核对」下拉里选过的（没选过就并排原图，`enterAfterRecognize`）。 */
  async recognizeBytes(picked: { bytes: Uint8Array; mime?: string }, jianpuOnly = false): Promise<boolean> {
    // 外部直接调（回归脚本、旧入口）走完整分流；只认简谱的临时按简谱识别
    if (!jianpuOnly) return this.recognizeFiles([picked]);
    const prev = this.kind;
    this.kind = "jianpu";
    try {
      return await this.recognizeFiles([picked]);
    } finally {
      this.kind = prev;
    }
  }

  /**
   * 把一份识别结果按当前输出格式出成编辑器文本。格式清单与各自的产出在 omr/emit.ts 的
   * 注册表里，这里只管把产物落到编辑器（123 按 123 文档落地，文本谱直接设文本）。
   * **不重跑识别。**
   *
   * 各 emitter 的 meta 都按同一套音符序（flatten(rows[].nums)）编号，
   * 所以「原图对照」的点选定位对所有格式通用（见 rangeOfHit）。
   */
  private emit(rec: RecognizedScore, bin: Binary): void {
    const out = omrEmitter(this.format).emit(rec);
    // importOmrDoc 开头会 clear()，故必须先落地、后回填本次产物。
    if (out.kind === "123") {
      this.host.importOmrDoc(out.doc, out.text);
    } else {
      this.clear();
      this.host.adoptText(out.kind, out.text, null);
    }
    this.beatMarks = recognizedBeatIssues(rec);
    this.sessionKind = "jianpu";
    this.meta = out.meta; // 点选映射按写出文本的源区间生成（`omr/meta.ts`）；.jpwabc / ABC 没有
    this.bin = bin;
    this.score = rec;
    this.emitted = this.host.getText();
    if (this.btnEl) this.btnEl.textContent = t("omr.compare");
    this.host.setContextControl(this.btnEl, true);
    this.host.setContextControl(this.followBtn, true);
    this.host.formats.use(this);
    this.host.syncViewModes();
  }

  /** 界面语言变了：对照按钮文字跟着换。 */
  relabel(): void {
    if (this.btnEl) this.btnEl.textContent = t(this.host.mode === "recognize" ? "omr.back" : "omr.compare");
  }

  // ---------------- 核对视图 ----------------
  /** 在「简谱模式」与「识别模式」（二值图+半透明识别叠加）之间切换。需先有 OMR 识别结果。 */
  async toggle(): Promise<void> {
    if (this.host.mode !== "recognize" && !this.staffResult && (this.sessionKind === "staff" || this.sessionKind === "vector")) {
      // 补数据期间连点：只进一次（前一下已经进了核对视图）
      if (!(await this.ensureStaffResult()) || (this.host.mode as string) === "recognize") return;
    }
    if (!this.hasResult) return;
    this.host.stopPlayback();
    if (this.host.mode === "recognize") {
      this.host.setRecognizeMode(false);
      this.setLayout(false);
      if (this.btnEl) this.btnEl.textContent = t("omr.compare");
      await this.host.reload(this.host.getText());
      this.syncSide(null); // 回到排版稿：并排原图（开着的话）铺回来（等谱面铺好再铺）
      this.syncDoubtEl(0);
    } else {
      this.followSelection(null); // 核对视图本身就是原图，小窗收起
      this.host.setRecognizeMode(true);
      this.setLayout(true);
      if (this.btnEl) this.btnEl.textContent = t("omr.back");
      this.renderPages();
      this.syncSide(null); // 核对视图本身就是原图：并排面板收起
    }
  }

  /** 识别模式布局钩子：打 body.recognize 类 + 显示/隐藏视图下拉。 */
  private setLayout(on: boolean): void {
    document.getElementById("body")?.classList.toggle("recognize", on);
    const field = this.viewSelectEl?.closest<HTMLElement>("label"); // 状态栏里那个（`status-select-field`）
    if (field) field.hidden = !on;
    else if (this.viewSelectEl) this.viewSelectEl.hidden = !on;
    this.host.syncContextGroup(this.btnEl ?? field ?? this.viewSelectEl);
    if (!on) this.hidePopup();
  }

  /** 退出识别模式时的布局收尾（App 从别的入口切走预览模式时调用）。 */
  leaveLayout(): void {
    this.setLayout(false);
  }

  /** 渲染识别视图：二值图 + 识别结果 → 一张 SVG，沿用 score-page-wrap + zoom 容器。 */
  renderPages(): void {
    // 核对时改一下就整张重画：保住滚动位置（清空谱面会把它归零）
    const pane = document.getElementById("score-pane");
    const scroll = pane ? { top: pane.scrollTop, left: pane.scrollLeft } : null;
    this.host.clearPages();
    if (this.staffResult) {
      void this.renderStaffPages().then(() => {
        if (pane && scroll) {
          pane.scrollTop = scroll.top;
          pane.scrollLeft = scroll.left;
        }
        this.host.recognizeRendered();
      });
      return;
    }
    this.popupEl = null;
    this.playingEl = null;
    if (!this.bin || !this.score) return;
    const bin = this.bin;
    // 代码区改过：把当前模型投回原识别框（改过的标蓝、删掉的划灰、新插的插值定位）
    const doc = this.host.currentScoreDoc();
    const map = this.idMapOf(doc);
    this.shown = doc && map ? reprojectRecognized(this.score, doc, map.toI) : null;
    this.renderSeq++;
    const score = this.shown?.score ?? this.score;
    // 可视化编辑开着时拍数红框由它按当前模型画（随改随变）；识别完那一份只在不能编辑时画
    const marks = this.host.visualEnabled() ? [] : this.beatMarks.map((m) => ({ ...m, tag: beatTag(m.issue) }));
    this.host.renderPagesWith(1, () => {
      const svg = renderRecognitionSvg(bin, score, this.view, marks, this.shown ?? undefined);
      this.drawLlmBoxes(svg, 0, 1);
      return svg;
    }, {
      aspectRatio: () => `${bin.w} / ${bin.h}`,
      position: "relative", // 浮窗绝对定位相对此容器
      onPage: (svg, wrap) => this.wireInteraction(svg, wrap),
      resetPageIndex: false,
    });
    if (pane && scroll) {
      pane.scrollTop = scroll.top;
      pane.scrollLeft = scroll.left;
    }
    this.syncDoubtEl(doubtItems(score, this.shown?.lyricFixes ?? []).length);
    this.host.recognizeRendered();
  }

  // ---------------- 可疑项（复核标黄，`JpNum.doubt` / `lyricDoubt`） ----------------
  private doubtEl: HTMLButtonElement | null = null;
  /** 「下一处」上次跳到第几个 */
  private doubtAt = -1;

  setDoubtEl(el: HTMLButtonElement): void {
    this.doubtEl = el;
    el.addEventListener("click", () => this.nextDoubt());
    this.syncDoubtEl(0);
  }

  private syncDoubtEl(n: number): void {
    const el = this.doubtEl;
    if (!el) return this.syncLlmEl();
    el.hidden = n === 0 || this.host.mode !== "recognize";
    el.textContent = t("omr.doubts", { n });
    this.syncLlmEl(); // AI 建议按钮与可疑按钮同显隐时机（进出核对视图、识别落地）
  }

  /** F8 导航用：各处可疑项在原文的位置（按点选映射）与跳过去的办法（同点命中框）。不在核对视图、没有映射时为空 */
  doubtStops(): { at: number; go(): void }[] {
    // 五线谱没有点选映射（F8 按原文位置排序），可疑只走「N 处可疑」按钮（`nextDoubt`）
    if (this.staffResult) return [];
    const score = this.shown?.score ?? this.score;
    if (!score || this.host.mode !== "recognize" || !this.meta) return [];
    const items = doubtItems(score, this.shown?.lyricFixes ?? []);
    const pane = document.getElementById("score-pane");
    const out: { at: number; go(): void }[] = [];
    items.forEach((it, k) => {
      const sel = it.verse === null
        ? `.omr-hits rect[data-kind="note"][data-i="${it.i}"]`
        : `.omr-hits rect[data-kind="lyric"][data-i="${it.i}"][data-verse="${it.verse}"]`;
      const hit = pane?.querySelector<SVGRectElement>(sel);
      const range = hit ? this.rangeOfHit(hit) : null;
      if (!hit || !range) return;
      out.push({ at: range.from, go: () => this.jumpDoubt(hit, k, items.length, it) });
    });
    return out;
  }

  private jumpDoubt(hit: SVGRectElement, k: number, n: number, it: { i: number; verse: number | null }): void {
    hit.scrollIntoView({ block: "center", inline: "nearest" });
    const r = hit.getBoundingClientRect();
    hit.dispatchEvent(new MouseEvent("click", { bubbles: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }));
    this.host.setStatus(t("omr.doubtAt", { i: k + 1, n }) + `${hit.closest("svg")?.querySelector(`.omr-doubt-box[data-i="${it.i}"]${it.verse === null ? ":not([data-verse])" : `[data-verse="${it.verse}"]`} title`)?.textContent ?? ""}` + this.llmHintAt(it.i, it.verse));
  }

  /** 五线谱的可疑清单（Rust 识别交来的；TS 各路没有） */
  private staffDoubts(): RustReviewResult["doubts"] {
    return (this.staffResult as RustReviewResult | null)?.doubts ?? [];
  }

  /** 五线谱：跳到第 `k` 处可疑——滚到它的黄框，有识别 id 的选中那个音（同点命中框）。 */
  private jumpStaffDoubt(k: number): void {
    const ds = this.staffDoubts();
    const d = ds[k];
    if (!d) return;
    this.doubtAt = k;
    const pane = document.getElementById("score-pane");
    const box = pane?.querySelector<SVGRectElement>(`.omr-doubt-box[data-doubt="${k}"]`);
    const hit = d.rid ? pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-omr="${d.rid}"]`) : null;
    (hit ?? box)?.scrollIntoView({ block: "center", inline: "nearest" });
    if (hit) {
      const r = hit.getBoundingClientRect();
      hit.dispatchEvent(new MouseEvent("click", { bubbles: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }));
    }
    const near = this.llmPending().find((x) => x.s.at && x.s.at.page === d.at.page && overlaps(x.s.at.rect, d.rect));
    this.host.setStatus(t("omr.doubtAt", { i: k + 1, n: ds.length }) + doubtTitle([d.code]) + (near ? t("omr.llm.atDoubt", { desc: llmDesc(near.s) }) : ""));
  }

  /** 跳到下一处标黄的音 / 字：选中它（同点命中框）并滚到眼前。 */
  nextDoubt(): void {
    if (this.staffResult) {
      const n = this.staffDoubts().length;
      if (n) this.jumpStaffDoubt((this.doubtAt + 1) % n);
      return;
    }
    const score = this.shown?.score ?? this.score;
    if (!score) return;
    const items = doubtItems(score, this.shown?.lyricFixes ?? []);
    if (!items.length) return;
    this.doubtAt = (this.doubtAt + 1) % items.length;
    const it = items[this.doubtAt]!;
    const sel = it.verse === null
      ? `.omr-hits rect[data-kind="note"][data-i="${it.i}"]`
      : `.omr-hits rect[data-kind="lyric"][data-i="${it.i}"][data-verse="${it.verse}"]`;
    const hit = document.querySelector<SVGRectElement>(`#score-pane ${sel}`);
    if (!hit) return;
    hit.scrollIntoView({ block: "center", inline: "nearest" });
    const r = hit.getBoundingClientRect();
    hit.dispatchEvent(new MouseEvent("click", { bubbles: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }));
    this.host.setStatus(t("omr.doubtAt", { i: this.doubtAt + 1, n: items.length }) + `${hit.closest("svg")?.querySelector(`.omr-doubt-box[data-i="${it.i}"]${it.verse === null ? ":not([data-verse])" : `[data-verse="${it.verse}"]`} title`)?.textContent ?? ""}` + this.llmHintAt(it.i, it.verse));
  }

  // ---------------- LLM 复核建议（桌面版；Rust `Handle::llm_suggest`） ----------------
  private llmEl: HTMLButtonElement | null = null;
  /** 这次识别问到的建议；null = 还没问。`state`：待定 / 接受了 / 不要（或发不出去） */
  private llmList: { s: LlmSuggestion; state: "pending" | "done" | "dropped" }[] | null = null;
  private llmBusy = false;
  /** 问的时候是第几次识别（问回来识别换了就丢掉） */
  private llmGen = -1;

  setLlmEl(el: HTMLButtonElement): void {
    this.llmEl = el;
    el.addEventListener("click", () => void this.llmClick());
    this.syncLlmEl();
  }

  /** 能不能问：桌面版、设置里选了 agent，有五线谱会话，或有简谱识别结果且源码有点选映射（换字按它改到源码；.jpwabc / ABC 没有） */
  private get llmUsable(): boolean {
    if (!isTauriRuntime() || this.llm.agent === "off") return false;
    if (this.staffResult) return !!(this.staffResult as RustReviewResult).apply;
    return this.sessionKind === "jianpu" && !!this.score && !!this.bin && !!this.meta;
  }

  private llmPending(): { s: LlmSuggestion; k: number }[] {
    return (this.llmList ?? []).map((x, k) => ({ s: x.s, k, state: x.state })).filter((x) => x.state === "pending");
  }

  private llmReset(): void {
    this.llmList = null;
    this.llmAt = -1;
    this.syncLlmEl();
  }

  syncLlmEl(): void {
    const el = this.llmEl;
    if (!el) return;
    el.hidden = !this.llmUsable || this.host.mode !== "recognize";
    el.disabled = this.llmBusy;
    el.textContent = this.llmBusy ? t("omr.llm.asking") : this.llmList === null ? t("omr.llm.ask") : t("omr.llm.count", { n: this.llmPending().length });
  }

  private async llmClick(): Promise<void> {
    if (this.llmBusy) return;
    if (this.llmList === null) await this.llmAsk();
    else this.llmNext();
  }

  /** 问一遍：整首交 Rust 在会话副本上复核，回做成了的那几问。 */
  private async llmAsk(): Promise<void> {
    if (!this.llmUsable || !this.lastInputs.length) return;
    const doc = await this.originals.of(this.lastInputs).doc.catch(() => null);
    if (!doc?.llmSuggest) return;
    const g = this.gen;
    const a = this.llm;
    this.llmBusy = true;
    this.syncLlmEl();
    this.host.setStatus(t("omr.llm.asking"));
    try {
      // 简谱：识别结果在这边，交回识别时的那份（手改在源码上，接受时再对）
      const jp = !this.staffResult && this.score && this.bin ? { score: this.score, size: [this.bin.w, this.bin.h] as [number, number] } : undefined;
      const r = await doc.llmSuggest({ agent: a.agent === "custom" ? a.command : a.agent, model: a.model, effort: a.effort }, jp);
      if (g !== this.gen) return;
      this.llmList = r.suggestions.map((s) => ({ s, state: "pending" }));
      this.llmGen = g;
      this.host.setStatus(t("omr.llm.got", { n: r.suggestions.length }));
      if (this.host.mode === "recognize") {
        if (this.staffResult) await this.renderStaffPages();
        else this.renderPages();
      }
      if (r.suggestions.length) this.llmNext();
    } catch (e) {
      if (g === this.gen) this.host.setStatus(t("omr.llm.failed", { error: e instanceof Error ? e.message : String(e) }));
    } finally {
      this.llmBusy = false;
      this.syncLlmEl();
    }
  }

  /** 「下一条」上次跳到第几条（`llmList` 下标） */
  private llmAt = -1;

  /** 跳到下一条待定的建议：滚到它的框，框旁弹「接受 / 不要 / 全部接受」。 */
  private llmNext(): void {
    const pend = this.llmPending();
    if (!pend.length) {
      this.host.setStatus(t("omr.llm.none"));
      return;
    }
    const next = pend.find((x) => x.k > this.llmAt) ?? pend[0]!;
    this.llmAt = next.k;
    const box = document.querySelector<SVGRectElement>(`#score-pane .omr-llm-box[data-llm="${next.k}"]`);
    box?.scrollIntoView({ block: "center", inline: "nearest" });
    const desc = llmDesc(next.s);
    this.host.setStatus(t("omr.llm.at", { i: pend.indexOf(next) + 1, n: pend.length, desc }));
    const r = (box ?? this.llmEl)?.getBoundingClientRect();
    if (!r) return;
    this.popMenu(r.left, r.bottom + 4, "omr-llm-menu", [
      { label: desc, enabled: false, run: () => undefined },
      { label: t("omr.llm.accept"), run: () => void this.llmAccept([next.k]) },
      { label: t("omr.llm.reject"), run: () => this.llmReject(next.k) },
      { label: t("omr.llm.acceptAll", { n: pend.length }), run: () => void this.llmAccept(pend.map((x) => x.k)) },
    ]);
  }

  /** 接受：几条建议的操作按次序发给会话，一次重拼落地（手改照常回放）。简谱见 `llmAcceptJianpu`。 */
  private async llmAccept(ks: readonly number[]): Promise<void> {
    if (!this.staffResult) return this.llmAcceptJianpu(ks);
    const res = this.staffResult as RustReviewResult | null;
    const list = this.llmList;
    if (!res?.apply || !list || this.llmGen !== this.gen) return;
    let sent = 0;
    let lost = 0;
    const ok = await this.rebuildStaffWith(async () => {
      let last: Awaited<ReturnType<NonNullable<RustReviewResult["apply"]>>> | null = null;
      for (const k of ks) {
        const it = list[k];
        if (!it || it.state !== "pending") continue;
        try {
          for (const op of it.s.ops) last = await res.apply!(op as RustSessionOp);
          it.state = "done";
          sent++;
        } catch (e) {
          // 前面的建议没收、这条对不上了（或会话不认）：丢掉，别的照发
          console.warn("LLM 建议发不出去", it.s, e);
          it.state = "dropped";
          lost++;
        }
      }
      if (!last) throw new Error(t("omr.llm.noneSent"));
      return last;
    });
    if (ok) this.host.setStatus(t("omr.llm.accepted", { n: sent }) + (lost ? t("omr.llm.lost", { n: lost }) : ""));
    this.syncLlmEl();
  }

  /**
   * 简谱接受换字：按点选映射（`meta.lyricRanges`，随编辑挪）找到那个音那一段歌词在源码里的区间，把第 idx 个汉字换掉，一次提交。
   * 源码里那个字已经不是识别时的字（手改过）就不动，算对不上丢掉。
   */
  private llmAcceptJianpu(ks: readonly number[]): void {
    const list = this.llmList;
    const score = this.score;
    const meta = this.meta;
    if (!list || !score || !meta || this.llmGen !== this.gen) return;
    const state = this.host.view.state;
    const starts: number[] = [];
    score.rows.reduce((n, r) => (starts.push(n), n + r.nums.length), 0);
    const changes = new Map<number, { from: number; to: number; insert: string }>();
    let sent = 0;
    let lost = 0;
    for (const k of ks) {
      const it = list[k];
      if (!it || it.state !== "pending") continue;
      const mine: { from: number; to: number; insert: string }[] = [];
      const fits = it.s.ops.every((o) => {
        const f = o as { row: number; num: number; verse: number; idx: number; ch: string };
        const was = nthHan(score.rows[f.row]?.nums[f.num]?.lyrics?.[f.verse] ?? "", f.idx);
        const range = meta.lyricRanges[this.metaIndex((starts[f.row] ?? 0) + f.num)]?.get(f.verse);
        if (!was || !range) return false;
        const src = state.sliceDoc(range.from, range.to);
        const at = nthHanAt(src, f.idx);
        if (at < 0 || src[at] !== was.ch) return false;
        mine.push({ from: range.from + at, to: range.from + at + 1, insert: f.ch });
        return true;
      });
      if (!fits) {
        it.state = "dropped";
        lost++;
        continue;
      }
      for (const c of mine) changes.set(c.from, c);
      it.state = "done";
      sent++;
    }
    // 改了源码：识别视图随之重画（`App._reload`），蓝框按剩下的待定建议重画
    if (changes.size) this.host.view.dispatch({ changes: [...changes.values()].sort((a, b) => a.from - b.from) });
    else this.renderPages();
    this.host.setStatus(sent ? t("omr.llm.accepted", { n: sent }) + (lost ? t("omr.llm.lost", { n: lost }) : "") : t("omr.llm.noneSent"));
    this.syncLlmEl();
  }

  /** 简谱第 `i` 个音（框序）第 `verse` 段有没有待定的换字建议（可疑导航顺带提示）。 */
  private llmHintAt(i: number, verse: number | null): string {
    if (verse === null || this.staffResult || !this.score) return "";
    const starts: number[] = [];
    this.score.rows.reduce((n, r) => (starts.push(n), n + r.nums.length), 0);
    const hit = this.llmPending().find((x) => x.s.ops.some((o) => {
      const f = o as { row: number; num: number; verse: number };
      return (starts[f.row] ?? -1) + f.num === i && f.verse === verse;
    }));
    return hit ? t("omr.llm.atDoubt", { desc: llmDesc(hit.s) }) : "";
  }

  private llmReject(k: number): void {
    const it = this.llmList?.[k];
    if (!it) return;
    it.state = "dropped";
    document.querySelectorAll(`#score-pane .omr-llm-box[data-llm="${k}"]`).forEach((b) => b.remove());
    this.syncLlmEl();
    this.host.setStatus(t("omr.llm.rejected"));
  }

  /** 第 `i` 页上待定建议的框（虚线蓝框，画在命中层下面，不挡点击）。 */
  private drawLlmBoxes(svg: SVGSVGElement, i: number, k: number): void {
    const mine = this.llmPending().filter((x) => x.s.at?.page === i + 1);
    if (!mine.length) return;
    const g = document.createElementNS("http://www.w3.org/2000/svg", "g");
    g.setAttribute("class", "omr-llm");
    for (const { s, k: n } of mine) {
      const r = s.at!.rect;
      const b = { x: r.x * k, y: r.y * k, w: r.w * k, h: r.h * k };
      const box = doubtBox(b, Math.max(3, Math.min(b.w, b.h) * 0.08), llmDesc(s));
      box.setAttribute("class", "omr-llm-box");
      box.dataset.llm = String(n);
      g.appendChild(box);
    }
    const hits = svg.querySelector(".omr-hits");
    if (hits) svg.insertBefore(g, hits);
    else svg.appendChild(g);
  }

  // ---------------- 五线谱识别的对照（`omr/staffoverlay.ts`） ----------------
  /** 当前模型的和弦 id → 它写在 `<note id>` 里的识别 id（对照框按它认） */
  private staffIdOf = new Map<ElementId, string>();
  /** 识别 id（和弦里每个音各一个）→ 现在是哪个和弦的第几个音（Alt+点补音按它取参照音高） */
  private staffNoteOfOmr = new Map<string, { chord: ElementId; k: number }>();

  /** 识别（或上次重建）刚落地时各音的样子（识别 id → 音高 + 时值的签名）：对照视图按它判「改过」。按原文缓存 */
  private staffBase: ({ text: string; format: DocFormatId } & StaffBase) | null = null;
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
  private staffBaseOf(loadDoc: (xml: string) => ScoreDoc): NonNullable<OmrController["staffBase"]> | null {
    const text = this.staffEmitted;
    if (text === null) return null;
    const format = this.host.docFormat;
    if (this.staffBase?.text !== text || this.staffBase.format !== format) {
      try {
        const base = staffBaseFrom(loadDoc(text), format !== "musicxml" ? (doc) => this.host.viaCurrentFormat(doc) : null);
        this.staffBase = { text, format, ...base };
      } catch {
        return null;
      }
    }
    return this.staffBase;
  }

  /** 逐页画：页面位图 + 每个识别出的音一个框，框上标它现在的音名（改过标青、删掉划掉、新插的插值画虚框）；小节线一条竖线。 */
  private async renderStaffPages(): Promise<void> {
    const res = this.staffResult;
    if (!res) return;
    const { renderStaffRecognitionPage } = await import("../omr/staffoverlay");
    const { loadScoreDoc } = await import("../model/fromxml");
    const sv = this.staffViewOf(this.host.currentScoreDoc());
    const restLabel = t("omr.restLabel");
    const diff = staffDiff(res, sv, this.staffBaseOf(loadScoreDoc), this.host.docFormat === "musicxml", restLabel);
    this.staffIdOf = diff.staffIdOf;
    this.staffNoteOfOmr = diff.staffNoteOfOmr;
    this.staffMarkOf = diff.staffMarkOf;
    const { now, insertedByPage, barsByPage, othersByPage } = diff;
    const pages = res.pages;
    const view = this.view;
    const doubts = this.staffDoubts();
    this.syncDoubtEl(doubts.length);
    this.host.renderPagesWith(pages.length, (i) => {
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
      this.drawLlmBoxes(svg, i, k);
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
      if (omrId && this.host.playbackActive()) {
        const id = [...this.staffIdOf].find(([, v]) => v === omrId)?.[0];
        if (id !== undefined) this.host.seekPlayback({ id, pass: 1 });
        return;
      }
      if (this.host.visualEnabled()) this.host.visualClick(e);
    });
    svg.addEventListener("dblclick", (e) => {
      if (this.host.visualEnabled()) this.host.visualDblClick(e);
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

  /** 在 (x, y)（视口坐标）弹一个小菜单；点外面或按 Esc 收起。 */
  private popMenu(x: number, y: number, cls: string, items: readonly { label: string; enabled?: boolean; run: () => void }[]): void {
    document.querySelector(".omr-row-menu")?.remove();
    const menu = document.createElement("div");
    menu.className = `visual-menu omr-row-menu ${cls}`;
    menu.setAttribute("role", "menu");
    const close = (): void => {
      menu.remove();
      document.removeEventListener("mousedown", away, true);
      document.removeEventListener("keydown", away, true);
    };
    const away = (e: Event): void => {
      if (e instanceof KeyboardEvent && e.key !== "Escape") return;
      if (e.target instanceof Node && menu.contains(e.target)) return;
      close();
    };
    for (const it of items) {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "visual-menu-item";
      b.textContent = it.label;
      b.disabled = it.enabled === false;
      b.setAttribute("role", "menuitem");
      b.addEventListener("mousedown", (e) => e.preventDefault());
      b.addEventListener("click", () => {
        close();
        it.run();
      });
      menu.appendChild(b);
    }
    document.body.appendChild(menu);
    const r = menu.getBoundingClientRect();
    menu.style.left = `${Math.max(8, Math.min(x, window.innerWidth - r.width - 8))}px`;
    menu.style.top = `${Math.max(8, Math.min(y, window.innerHeight - r.height - 8))}px`;
    document.addEventListener("mousedown", away, true);
    document.addEventListener("keydown", away, true);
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
      { label: t("omr.row.assign"), run: () => document.getElementById("btn-parts")?.click() },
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
    if (ok) this.host.setStatus(done(reply));
    return ok;
  }

  /** Alt+点原图（五线谱、有 Rust 会话）：在那儿开窗找头补一个音（找不到按位置补四分音符）。处理了回 true */
  staffInsertAt(ev: MouseEvent): boolean {
    const res = this.staffResult as RustReviewResult | null;
    if (this.host.mode !== "recognize" || !res?.apply) return false;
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
  private staffBand(id: ElementId, el: SVGGraphicsElement): { svg: SVGSVGElement; y: number; h: number } | null {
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

  private async rebuildStaffWith(make: () => import("../omr/review").Rebuilt | Promise<import("../omr/review").Rebuilt>): Promise<boolean> {
    const edits = await this.captureStaffEdits();
    if (edits && edits.lost > 0 && !(await confirmDiscardEdits())) return false;
    if (edits) await this.pinStaffEdits(edits);
    const inRecognize = this.host.mode === "recognize";
    let xml: string;
    try {
      const r = await make();
      xml = r.xml;
      // 系统、谱行的结构跟着换（关联表、右键谱行按它认系统）
      if (this.staffResult) this.staffResult.score = r.score;
    } catch (e) {
      this.host.setStatus(t("omr.rebuildFailed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    }
    const base = xml;
    const replay = edits && edits.chords.size + edits.deleted.size ? await this.replayStaffEdits(xml, edits) : null;
    if (replay) xml = replay.xml;
    const format = this.host.formats.source?.current();
    this.host.adoptStaffXml(xml, true);
    // 「改过」照重建出来的样子比（回放上去的手改照样标改过）
    this.staffEmitted = base;
    this.staffBase = null;
    // 原来在文本格式里改：重建完切回那种格式（识别 id 照拍点、音高带过去）
    if (format && format !== "musicxml") {
      await this.host.formats.source?.switchTo(format);
      this.host.formats.sync();
    }
    if (inRecognize && (this.host.mode as string) !== "recognize") await this.toggle();
    this.host.setStatus(replay ? t("omr.rebuiltReplayed", { n: replay.replayed, lost: replay.missed + (edits?.lost ?? 0) }) : t("omr.rebuilt"));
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
    if (this.staffEmitted === null || this.host.getText() === this.staffEmitted || this.host.formats.source?.pristineOf?.(this.staffEmitted)) return null;
    const { loadScoreDoc } = await import("../model/fromxml");
    const base = this.staffBaseSig(loadScoreDoc);
    const doc = this.host.currentScoreDoc();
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
    const replayedNow = this.host.docFormat === "musicxml" ? replayedBase.doc : this.host.viaCurrentFormat(replayedBase.doc);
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
  private staffEmitted: string | null = null;

  /** 这份结果有没有点选映射（123 / 文本谱 / Muse `.jcx` 产物有，`.jpwabc` / ABC 没有）。 */
  get hasMeta(): boolean {
    return this.meta !== null;
  }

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

  /** 五线谱对照：和弦里每个音的命中框（`hitFor` 只给第一个音的）；不是五线谱会话返回 null */
  chordHits(id: ElementId): SVGGraphicsElement[] | null {
    if (!this.staffResult) return null;
    const pane = document.getElementById("score-pane");
    const ids = [...this.staffNoteOfOmr].filter(([, v]) => v.chord === id).map(([k]) => k);
    const els = ids.flatMap((o) => [...(pane?.querySelectorAll<SVGRectElement>(`.omr-hits rect[data-omr="${o}"]`) ?? [])]);
    const ins = pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="note"][data-id="${id}"]`);
    return ins ? [...els, ins] : els;
  }

  /** `verse`：歌词是第几段；和弦名是这个音的第几个和弦（`reproject.ts::harmonyPlacesOf` 的序），按它的落点对回源图的框。 */
  hitFor(kind: "note" | "lyric" | "chord", id: ElementId, verse = 0): SVGGraphicsElement | null {
    const pane = document.getElementById("score-pane");
    if (this.staffResult) {
      if (kind !== "note") return null;
      const omrId = this.staffIdOf.get(id);
      return omrId ? pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-omr="${omrId}"]`) ?? null
        : pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="note"][data-id="${id}"]`) ?? null;
    }
    const doc = this.host.currentScoreDoc();
    const i = this.idMapOf(doc)?.toI.get(id);
    if (kind === "lyric") {
      return i === undefined ? null : pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="lyric"][data-i="${i}"][data-verse="${verse}"]`) ?? null;
    }
    if (kind === "chord") {
      const ch = doc ? locate(doc, id)?.chord : undefined;
      const place = ch ? harmonyPlacesOf(ch)[verse]?.place : undefined;
      if (place === undefined) return null;
      // 源图上有框的按框序认，核对时新加的（`chordAdds`）按元素 id 认
      return (i === undefined ? null : pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="chord"][data-i="${i}"][data-slot="${place}"]`)) ??
        pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="chord"][data-id="${id}"][data-slot="${place}"]`) ?? null;
    }
    if (i !== undefined) return pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="note"][data-i="${i}"]`) ?? null;
    return pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="note"][data-id="${id}"]`) ?? null;
  }

  /**
   * Alt+点原图（识别核对）：点的位置落在哪两个识别出的音之间（同一行谱表 / 同一行简谱），五线谱另按与最近那个音的纵向距离、
   * 本行谱线间距推出音高（参照音现在的音高，谱号调号就都算进去了）。不在核对视图、点在谱行外为 null。
   */
  sourcePoint(ev: MouseEvent): { after: ElementId | null; before: ElementId | null; pitch?: { step: "A" | "B" | "C" | "D" | "E" | "F" | "G"; octave: number } } | null {
    if (this.host.mode !== "recognize") return null;
    const svg = ev.target instanceof Element ? ev.target.closest<SVGSVGElement>("svg.omr-recognize") : null;
    const m = svg?.getScreenCTM();
    if (!svg || !m) return null;
    const p = new DOMPoint(ev.clientX, ev.clientY).matrixTransform(m.inverse());
    const res = this.staffResult;
    if (res) {
      const page = Number(svg.dataset.page ?? -1);
      const k = res.pages[page]?.scale ?? 1;
      const st = (res.pages[page]?.result.page.staves ?? []).find((s) => s.lineYs.length >= 5 &&
        p.y / k > s.lineYs[0]! - (s.lineYs[4]! - s.lineYs[0]!) / 2 && p.y / k < s.lineYs[4]! + (s.lineYs[4]! - s.lineYs[0]!) / 2);
      if (!st) return null;
      const half = ((st.lineYs[4]! - st.lineYs[0]!) / 8) * k;
      const top = (st.lineYs[0]! - half * 6 / k) * k;
      const bottom = (st.lineYs[4]! + half * 6 / k) * k;
      const doc = this.host.currentScoreDoc();
      const cands = [...res.noteBoxes].filter(([id, b]) => b.page === page && this.staffNoteOfOmr.has(id) && (b.box.top + b.box.bottom) / 2 > top && (b.box.top + b.box.bottom) / 2 < bottom)
        .map(([id, b]) => ({ id, b, cx: (b.box.left + b.box.right) / 2, cy: (b.box.top + b.box.bottom) / 2, ...this.staffNoteOfOmr.get(id)! }));
      const left = cands.filter((c) => c.cx < p.x).sort((a, b) => b.cx - a.cx)[0];
      const right = cands.filter((c) => c.cx >= p.x).sort((a, b) => a.cx - b.cx)[0];
      // 参照音高：横向最近、有音高的那个
      const DIAT = "CDEFGAB";
      let pitch: { step: "A" | "B" | "C" | "D" | "E" | "F" | "G"; octave: number } | undefined;
      for (const c of [...cands].sort((a, b) => Math.abs(a.cx - p.x) - Math.abs(b.cx - p.x))) {
        const ref = doc ? pitchAt(doc, c.chord, c.k) : undefined;
        if (!ref) continue;
        const d = ref.octave * 7 + DIAT.indexOf(ref.step) + Math.round((c.cy - p.y) / half);
        pitch = { step: DIAT[((d % 7) + 7) % 7] as "C", octave: Math.floor(d / 7) };
        break;
      }
      if (!left && !right) return null;
      return { after: left?.chord ?? null, before: right?.chord ?? null, ...(pitch ? { pitch } : {}) };
    }
    const score = this.shown?.score ?? this.score;
    const map = this.idMapOf(this.host.currentScoreDoc());
    if (!score || !map) return null;
    let i0 = 0;
    for (const row of score.rows) {
      const n = row.nums.length;
      if (p.y >= row.topY && p.y <= row.bottomY) {
        const ids = row.nums.map((num, j) => ({ cx: num.bbox.x + num.bbox.w / 2, id: map.toId[i0 + j] })).filter((x): x is { cx: number; id: ElementId } => x.id !== undefined);
        const left = ids.filter((x) => x.cx < p.x).sort((a, b) => b.cx - a.cx)[0];
        const right = ids.filter((x) => x.cx >= p.x).sort((a, b) => a.cx - b.cx)[0];
        return left || right ? { after: left?.id ?? null, before: right?.id ?? null } : null;
      }
      i0 += n;
    }
    return null;
  }

  /** 五线谱对照：第 `mi` 小节收尾那条小节线的命中框（几个谱表各一条，取第一条）。 */
  barlineHit(mi: number): SVGGraphicsElement | null {
    if (!this.staffResult) return null;
    return document.getElementById("score-pane")?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="barline"][data-measure="${mi}"]`) ?? null;
  }

  /** 页眉命中框（标题、著作者），按字对上索引里的页眉条目（同 `App._bindHeader`）。 */
  headerHits(): { el: SVGGraphicsElement; text: string; role: "text" }[] {
    const pane = document.getElementById("score-pane");
    const out: { el: SVGGraphicsElement; text: string; role: "text" }[] = [];
    for (const r of pane?.querySelectorAll<SVGRectElement>('.omr-hits rect[data-kind="title"], .omr-hits rect[data-kind="author"]') ?? []) {
      const text = r.getAttribute("data-kind") === "title" ? (this.score?.title ?? "") : (r.getAttribute("data-text") ?? "");
      out.push({ el: r, text, role: "text" });
    }
    return out;
  }

  /** 元素所在谱行的竖向范围（源图像素 = 核对 SVG 的用户坐标）：插入光标照这一行的高度画。 */
  rowBand(id: ElementId): { svg: SVGSVGElement; y: number; h: number } | null {
    const score = this.score;
    const el = this.hitFor("note", id);
    if (this.staffResult) return el ? this.staffBand(id, el) : null;
    const svg = el?.ownerSVGElement;
    if (!score || !el || !svg) return null;
    const i = this.idMapOf(this.host.currentScoreDoc())?.toI.get(id);
    const row = i !== undefined ? score.rows[this.rowIndexOfFlat(i)] : this.shown?.inserted.find((x) => x.id === id) && score.rows[this.shown.inserted.find((x) => x.id === id)!.row];
    if (!row) return null;
    const pad = (row.bottomY - row.topY) * 0.15;
    return { svg, y: row.topY - pad, h: row.bottomY - row.topY + pad * 2 };
  }

  /** 识别 SVG 交互：点选命中对象→选中对应代码；悬停高亮；floating 视图弹行/页眉浮窗。 */
  private wireInteraction(svg: SVGSVGElement, wrap: HTMLDivElement): void {
    const hitOf = (t: EventTarget | null): SVGRectElement | null =>
      (t instanceof Element ? t.closest(".omr-hits rect") : null) as SVGRectElement | null;

    let hovered: SVGRectElement | null = null;
    const setHover = (r: SVGRectElement | null): void => {
      if (hovered === r) return;
      hovered?.classList.remove("omr-hover");
      hovered = r;
      hovered?.classList.add("omr-hover");
    };

    svg.addEventListener("click", (e) => {
      // 能编辑：点选交给可视化编辑（选中、落光标、拍数红框透过）；播放中点音符仍让给跳播
      if (this.host.visualEnabled()) {
        const r0 = hitOf(e.target);
        const i0 = r0?.getAttribute("data-kind") === "note" ? r0.getAttribute("data-i") : null;
        if (i0 !== null && i0 !== undefined && this.host.playbackActive()) {
          const id = this.idOfNote(Number(i0));
          if (id !== undefined) this.host.seekPlayback({ id, pass: 1 });
          return;
        }
        this.host.visualClick(e);
        return;
      }
      const r = hitOf(e.target);
      if (!r) return;
      const range = this.rangeOfHit(r);
      if (range) this.selectCode(range);
      svg.querySelectorAll(".omr-hits rect.selected").forEach((x) => x.classList.remove("selected"));
      r.classList.add("selected");
      if (r.getAttribute("data-kind") === "note") {
        const id = this.idOfNote(Number(r.getAttribute("data-i")));
        if (id !== undefined) this.host.seekPlayback({ id, pass: 1 });
      }
    });

    svg.addEventListener("dblclick", (e) => {
      if (this.host.visualEnabled()) this.host.visualDblClick(e);
    });
    svg.addEventListener("mousemove", (e) => {
      const r = hitOf(e.target);
      setHover(r);
      if (this.view === "floating") this.updateFloatingPopup(r, wrap);
    });
    svg.addEventListener("mouseleave", () => {
      setHover(null);
      if (this.view === "floating") this.hidePopup();
    });
  }

  // ---------------- 试听高亮 ----------------
  /**
   * 元素 id ↔ 识别框序（`data-i`）。两层：
   * - **id ↔ meta 序**靠源区间：`meta.noteRanges[k].from`（随编辑经 CodeMirror 变更迁移）对元素的 `source.offset`，
   *   所以在识别模式下改了文本也对得上；对不上的按 `omr/meta.ts::elementMeta` 同样的遍历序号兜底（未编辑时两者一致）。
   * - **meta 序 → 框序**见 `flatOrder`：多声部时两者不同。
   * 没有 meta（`.jpwabc` / ABC 产物）返回 null：只播不高亮。
   */
  private idMapOf(doc: ScoreDoc | null): { toI: Map<ElementId, number>; toId: ElementId[] } | null {
    const meta = this.meta;
    if (!doc || !meta || !this.score) return null;
    if (this.idMap?.doc === doc && this.idMap.meta === meta) return this.idMap;
    const toFlat = flatOrder(this.score);
    const byFrom = new Map<number, number>();
    meta.noteRanges.forEach((r, k) => { if (r.to > r.from && !byFrom.has(r.from)) byFrom.set(r.from, k); });
    const toI = new Map<ElementId, number>();
    const toId: ElementId[] = [];
    let seq = 0;
    for (const part of doc.songs[0]?.parts ?? []) {
      for (const m of part.measures) {
        for (const el of m.elements) {
          if (el.kind === "chord" && el.grace) continue;
          if (el.kind === "space" && el.spacer === "y") continue;
          const k = el.source && el.source.length > 0 ? byFrom.get(el.source.offset) : undefined;
          const i = toFlat[k ?? seq];
          seq++;
          if (i === undefined || toId[i] !== undefined) continue;
          toI.set(el.id, i);
          toId[i] = el.id;
        }
      }
    }
    this.idMap = { doc, meta, toI, toId };
    return this.idMap;
  }

  private idOfNote(i: number): ElementId | undefined {
    return this.idMapOf(this.host.currentScoreDoc())?.toId[i];
  }

  /** 框序 → meta 序（点选定位查 `noteRanges` / `lyricRanges` 用）。 */
  private metaIndex(i: number): number {
    if (!this.score) return i;
    const k = flatOrder(this.score).indexOf(i);
    return k < 0 ? i : k;
  }

  /**
   * 播到某个元素：同五线谱（`layout/playhead.ts`），放一条竖直播放线——横向取这个音的识别框，
   * 纵向贯穿它所在的系统（多声部是连谱号括起的几行，连同夹在中间的歌词带；单声部就是这一行）。null = 撤掉。
   * 这份谱里对不上框的音（没有 meta 的格式）不挪，留在上一处。
   */
  highlightPlaying(id: ElementId | null): void {
    if (this.staffResult) {
      // 五线谱对照：发声的那个音的框加亮
      document.querySelectorAll("#score-pane .omr-hits rect.omr-playing").forEach((r) => r.classList.remove("omr-playing"));
      const el = id === null ? null : this.hitFor("note", id);
      el?.classList.add("omr-playing");
      el?.scrollIntoView({ block: "nearest", inline: "nearest" });
      return;
    }
    if (id === null) {
      this.playingEl?.remove();
      this.playingEl = null;
      return;
    }
    const score = this.score;
    const i = score ? this.idMapOf(this.host.currentScoreDoc())?.toI.get(id) : undefined;
    const box = i === undefined ? null : document.querySelector<SVGRectElement>(`#score-pane .omr-hits rect[data-kind="note"][data-i="${i}"]`);
    const svg = box?.ownerSVGElement;
    if (!score || i === undefined || !box || !svg) return;
    const row = score.rows[this.rowIndexOfFlat(i)]!;
    const sys = row.system === undefined ? [row] : score.rows.filter((r) => r.system === row.system);
    const pad = (row.bottomY - row.topY) * 0.25;
    const bx = Number(box.getAttribute("x"));
    const bw = Number(box.getAttribute("width"));
    const y0 = Math.min(...sys.map((r) => r.topY)) - pad;
    const y1 = Math.max(...sys.map((r) => r.bottomY)) + pad;
    let line = this.playingEl;
    if (!line) {
      line = document.createElementNS("http://www.w3.org/2000/svg", "rect");
      line.setAttribute("class", "omr-playhead");
      this.playingEl = line;
    }
    line.setAttribute("rx", String(Math.round(pad / 2)));
    line.setAttribute("x", String(bx - pad));
    line.setAttribute("width", String(bw + pad * 2));
    line.setAttribute("y", String(y0));
    line.setAttribute("height", String(y1 - y0));
    if (line.ownerSVGElement !== svg) svg.appendChild(line);
    line.scrollIntoView({ block: "nearest", inline: "nearest" });
  }

  /** 命中 rect → 编辑器代码区间（据 data-kind 查 meta）。 */
  private rangeOfHit(r: SVGRectElement): { from: number; to: number } | null {
    const meta = this.meta;
    if (!meta) return null;
    const kind = r.getAttribute("data-kind");
    if (kind === "note") {
      return meta.noteRanges[this.metaIndex(Number(r.getAttribute("data-i")))] ?? null;
    }
    if (kind === "lyric") {
      const v = Number(r.getAttribute("data-verse"));
      return meta.lyricRanges[this.metaIndex(Number(r.getAttribute("data-i")))]?.get(v) ?? null;
    }
    if (kind === "title") return meta.titleRange ?? null;
    if (kind === "author") {
      const text = (r.getAttribute("data-text") ?? "").trim();
      const a = meta.authorRanges.find((x) => x.text.trim() === text)
        ?? meta.authorRanges.find((x) => text.includes(x.text.trim()) || x.text.trim().includes(text));
      return a?.range ?? null;
    }
    return null;
  }

  /** 选中并滚动到编辑器里的代码区间。 */
  private selectCode(range: { from: number; to: number }): void {
    const view = this.host.view;
    const len = view.state.doc.length;
    const from = Math.max(0, Math.min(range.from, len));
    const to = Math.max(from, Math.min(range.to, len));
    view.dispatch({
      selection: EditorSelection.single(from, to),
      effects: EditorView.scrollIntoView(from, { y: "center" }),
    });
    view.focus();
  }

  /** floating 视图：悬停对象所在行→在该行相邻固定位置弹整行浮窗；页眉命中→弹整块页眉。 */
  private updateFloatingPopup(r: SVGRectElement | null, wrap: HTMLDivElement): void {
    if (!this.bin || !this.score) { this.hidePopup(); return; }
    // 停在音符/歌词间隙（无命中）时保持当前浮窗，不隐藏——否则同 system 内移动光标会反复隐现闪烁。
    // 真正离开谱面由 svg 的 mouseleave 负责隐藏。
    if (!r) return;
    const bin = this.bin, score = this.score;
    const kind = r.getAttribute("data-kind");
    let key: string;
    let r2: { svg: SVGSVGElement; srcTop: number; srcBottom: number };
    if (kind === "title" || kind === "author") {
      key = "header";
      r2 = renderHeaderPopup(bin, score);
    } else {
      const i = Number(r.getAttribute("data-i"));
      const id = r.getAttribute("data-id");
      const ri = id !== null ? (this.shown?.inserted.find((x) => String(x.id) === id)?.row ?? 0) : this.rowIndexOfFlat(i);
      key = "row" + ri;
      r2 = renderRowPopup(bin, this.shown?.score ?? score, ri, this.shown ?? undefined);
    }
    // 同一行/页眉不重复重建（改过谱就换一份 key，重画）
    key += `@${this.renderSeq}`;
    if (this.popupEl?.dataset.key !== key) {
      this.showPopup(r2.svg, key, wrap, bin, r2.srcTop, r2.srcBottom);
    }
  }

  private showPopup(content: SVGSVGElement, key: string, wrap: HTMLDivElement, bin: Binary, srcTop: number, srcBottom: number): void {
    let el = this.popupEl;
    if (!el) {
      el = document.createElement("div");
      el.className = "omr-popup";
      wrap.appendChild(el);
      this.popupEl = el;
    }
    el.dataset.key = key;
    el.replaceChildren(content);
    el.style.display = "block";
    // 定位到**当前 system 之下**（srcBottom 已含本行歌词带底，故浮窗不盖当前行歌词）；
    // 靠近底部则翻到当前行之上。浮窗整幅宽、列与源图对齐，便于逐音对比。
    const topPct = (srcBottom / bin.h) * 100;
    const botPct = (srcTop / bin.h) * 100;
    if (topPct < 82) {
      el.style.top = `${topPct}%`;
      el.style.bottom = "auto";
    } else {
      el.style.bottom = `${100 - botPct}%`;
      el.style.top = "auto";
    }
  }

  private hidePopup(): void {
    if (this.popupEl) { this.popupEl.style.display = "none"; delete this.popupEl.dataset.key; }
  }

  /** flatten 音符下标 → 所属行下标。 */
  private rowIndexOfFlat(i: number): number {
    if (!this.score) return 0;
    let acc = 0;
    for (let ri = 0; ri < this.score.rows.length; ri++) {
      const n = this.score.rows[ri].nums.length;
      if (i < acc + n) return ri;
      acc += n;
    }
    return this.score.rows.length - 1;
  }

  /** 清掉本次 OMR 的识别叠加产物并禁用识别按钮；若正处识别模式则退回简谱模式。 */
  clear(): void {
    this.gen++;
    this.fromProject = false;
    this.staleIds = false;
    this.bin = null;
    this.score = null;
    this.beatMarks = [];
    this.meta = null;
    this.idMap = null;
    this.playingEl = null;
    this.emitted = null;
    this.staffEmitted = null;
    this.staffLinks = null;
    this.staffLoadFailed = false;
    if (this.host.formats.source === this) this.host.formats.use(null);
    this.hidePopup();
    if (this.btnEl) this.btnEl.textContent = t("omr.compare");
    this.host.setContextControl(this.btnEl, false);
    this.host.setContextControl(this.followBtn, false);
    this.host.setContextControl(this.pagesBtn, false);
    this.host.setContextControl(this.sideBtn, false);
    this.sideKey = null;
    this.doubtAt = -1;
    this.syncDoubtEl(0);
    this.llmReset();
    this.host.setContextControl(this.kindField(), false);
    this.staffResult = null;
    this.sessionKind = null;
    this.followSelection(null);
    if (this.host.mode === "recognize") {
      this.host.setRecognizeMode(false);
      this.setLayout(false);
    }
    this.host.syncViewModes();
    this.syncSide(null);
  }
}

/** 重建前记下的手改（按识别 id）：`chords` 改过的和弦、`deleted` 删掉的、`lost` 回放不了的处数 */
interface StaffEdits {
  chords: Map<string, {
    rest: boolean; pitches: { step: "A" | "B" | "C" | "D" | "E" | "F" | "G"; alter: number; octave: number }[];
    type?: Chord["duration"]["type"]; dots: number; timeMod?: Chord["duration"]["timeMod"]; grace: boolean; lyrics: NonNullable<Chord["lyrics"]>;
  }>;
  deleted: Set<string>;
  lost: number;
}

const flatOrderCache = new WeakMap<RecognizedScore, number[]>();

/**
 * meta 序 → 框序。框（`omr/overlay.ts` 的 `data-i`）按 `flatten(rows[].nums)` 编号，即谱面**逐行**；
 * 模型（`omr/todoc.ts`）按声部建 part——声部 0 的各行、再声部 1 的各行……，`meta.ts` 按 part 序编号。
 * 单声部两者相同；四声部一个系统四行交错，不换算就整片对错框。
 */
function flatOrder(score: RecognizedScore): number[] {
  let out = flatOrderCache.get(score);
  if (out) return out;
  const starts: number[] = [];
  let acc = 0;
  for (const r of score.rows) { starts.push(acc); acc += r.nums.length; }
  const order: number[] = [];
  const voices = [...new Set(score.rows.map((r) => r.voice ?? 0))].sort((a, b) => a - b);
  for (const v of voices) {
    score.rows.forEach((r, ri) => {
      if ((r.voice ?? 0) === v) for (let k = 0; k < r.nums.length; k++) order.push(starts[ri]! + k);
    });
  }
  flatOrderCache.set(score, order);
  return order;
}


/** LLM 复核设置（`OmrController.llm`）。 */
export interface LlmSettings {
  agent: "off" | "claude" | "gemini" | "custom";
  /** `custom` 时的 ACP agent 命令 */
  command: string;
  /** 空 = agent 缺省 */
  model: string;
  /** low / medium / high（Claude 才认；空 = agent 缺省） */
  effort: string;
}

export const LLM_OFF: LlmSettings = { agent: "off", command: "", model: "", effort: "medium" };

/** 存量设置 → LLM 复核设置（坏的、缺的取缺省）。 */
export function llmSettingsOf(v: unknown): LlmSettings {
  if (!v || typeof v !== "object") return { ...LLM_OFF };
  const o = v as Record<string, unknown>;
  const str = (x: unknown, d: string): string => (typeof x === "string" ? x : d);
  const agent = (["off", "claude", "gemini", "custom"] as const).find((a) => a === o.agent) ?? "off";
  return { agent, command: str(o.command, ""), model: str(o.model, ""), effort: str(o.effort, "medium") };
}

function overlaps(a: { x: number; y: number; w: number; h: number }, b: { x: number; y: number; w: number; h: number }): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

/** 一条建议给人看的说法（各类问题的答案见 `crates/omr/src/llm` 各模块的日志）。 */
function llmDesc(s: LlmSuggestion): string {
  const list = (v: unknown): string => (Array.isArray(v) ? v.map(String).join(" ") : "");
  switch (s.kind) {
    case "s1":
      return t("omr.llm.s1", { sys: (s.system ?? 0) + 1, what: list(s.answer) });
    case "s2":
      return t("omr.llm.s2", { sys: (s.systems?.[0] ?? 0) + 1, what: Array.isArray(s.answer) ? s.answer.map((v) => Number(v) + 1).join(", ") : "" });
    case "s3":
      return t("omr.llm.s3", { sys: (s.system ?? 0) + 1, m: s.measure ?? 0, n: s.ops.length });
    case "s4":
      return t("omr.llm.s4", { sys: (s.system ?? 0) + 1, m: s.measure ?? 0, n: s.ops.length });
    case "s5":
      return t("omr.llm.s5", { line: s.text ?? "", to: s.ops.map((o) => (o as { text?: string; ch?: string }).text ?? (o as { ch?: string }).ch ?? "").join(t("omr.doubt.sep")) });
  }
}

/** 汉字（同 Rust `omr-core::text::chars::is_han`；换字约束的字号按它数）。 */
const HAN = /[\u3400-\u9fff]/;

/** 第 `idx` 个汉字在 `s` 里的下标；没有回 -1。 */
function nthHanAt(s: string, idx: number): number {
  let k = -1;
  for (let p = 0; p < s.length; p++) if (HAN.test(s[p]!) && ++k === idx) return p;
  return -1;
}

function nthHan(s: string, idx: number): { ch: string } | null {
  const p = nthHanAt(s, idx);
  return p < 0 ? null : { ch: s[p]! };
}
