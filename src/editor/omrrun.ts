// 识别一批图片：排队、取消、边识别边铺原图、结果落成文档；原图页的增删改与重新识别。
import type { Binary, RecognizedScore } from "../omr";
import { confirmDiscardEdits } from "./formatswitch";
import { doubtItems } from "../omr/overlay";
import { t } from "../i18n";
import { isCancelled, type OmrDocHandle, type PageBinary, type RecognizeResult } from "../omrrust/engine";
import { reviewFromRust, type RustReviewResult } from "../omrrust/adapter";
import type { OmrController } from "./omrctl";

/** 一份识别输入（拖进来、选进来的图片或 PDF）。 */
export interface RecogInput {
  bytes: Uint8Array;
  mime?: string;
  name?: string;
}

/** 文件名 → 曲名（去掉目录与扩展名）。 */
export function baseTitle(name: string): string {
  return name.replace(/^.*[\\/]/, "").replace(/\.[^.]+$/, "");
}

export class OmrRun {
  constructor(private readonly omr: OmrController) {}

  kindSelects: HTMLSelectElement[] = [];
  /** 上一次识别的输入（改判时拿它重识别，不必再选一次文件） */
  lastInputs: RecogInput[] = [];
  /** 正在识别（Esc 取消只在这期间有效） */
  busy = false;
  private cancelRequested = false;
  /**
   * 识别代号：每开始一次识别、每次 `clear()`（打开了别的文档）加一。识别 await 回来代号变了就是过时的——
   * 不落地、不报状态（晚完成的旧识别不能盖掉用户新打开的文档，两次识别只留后一次）。
   */
  gen = 0;

  /** 起始页与工具条各有一个「识别为」下拉，两个同步。工具条那个改了就用上次的图重新识别。 */
  setKindSelects(start: HTMLSelectElement | null, toolbar: HTMLSelectElement | null): void {
    for (const sel of [start, toolbar]) {
      if (!sel) continue;
      this.kindSelects.push(sel);
      sel.addEventListener("change", () => {
        this.omr.kind = sel.value as typeof this.omr.kind;
        this.omr.host.saveSettings();
        this.syncKindSelects();
        if (sel === toolbar && this.lastInputs.length) void this.rerecognize();
      });
    }
    this.syncKindSelects();
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && this.busy) {
        this.cancelRequested = true;
        this.omr.recDoc?.cancel();
      }
    });
  }

  syncKindSelects(): void {
    for (const sel of this.kindSelects) sel.value = this.omr.kind;
  }

  /** 用上次的输入按新的识别类型重识别（手改过先问）。 */
  private async rerecognize(): Promise<void> {
    if (this.editedSinceRecognition() && !(await confirmDiscardEdits())) return;
    await this.recognizeFiles(this.lastInputs);
  }

  /** 识别完之后谱面上改过没有（简谱、五线谱两路各记各的「刚识别出来」那份）。 */
  private editedSinceRecognition(): boolean {
    const t = this.omr.host.getText();
    // 五线谱：只是换了格式看（没改过）不算
    return (this.omr.emitted !== null && t !== this.omr.emitted) || (this.omr.staff.staffEmitted !== null && t !== this.omr.staff.staffEmitted && !this.omr.host.formats.source?.pristineOf?.(this.omr.staff.staffEmitted));
  }

  // ---------------- 原图页面板（`omrpages.ts`） ----------------
  pagesBtn: HTMLButtonElement | null = null;

  setPagesBtn(btn: HTMLButtonElement): void {
    this.pagesBtn = btn;
    btn.addEventListener("click", () => void this.showPages());
  }

  /** 有原图就给「原图页」（识别失败了也给：横着拍的图要先转过来再识别）；有位图结果才给「并排原图」 */
  syncPagesBtn(): void {
    this.omr.host.setContextControl(this.pagesBtn, this.lastInputs.length > 0);
    this.omr.host.setContextControl(this.omr.sideView.sideBtn, this.omr.sessionKind !== null);
    this.omr.sideView.syncSide(null);
  }

  /** 这次识别有没有原图（识别失败也算：起始页据此给「调整原图后重试」）。 */
  get hasInputs(): boolean {
    return this.lastInputs.length > 0;
  }

  /** 识别前先调整原图（起始页的选项，持久化） */
  adjustFirst = false;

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

  progress(text: string): void {
    this.omr.host.setStatus(text);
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
    if (!ok && g === this.gen && this.omr.sessionKind !== null) this.lastInputs = prev;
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
      doc = await this.omr.sideView.originals.of(files).doc;
      if (g !== this.gen) return false;
      this.omr.recDoc = doc;
      const title = files.length === 1 && files[0]!.name ? baseTitle(files[0]!.name) : undefined;
      r = await doc.recognize({ kind: this.omr.kind, title }, (p) => {
        if (g !== this.gen) return;
        if (p.stage === "page") {
          this.progress(t("omr.staffProgress", { done: p.done, total: Math.max(1, p.total - 1) }) + t("omr.escCancel"));
          this.markPendingDone(p.done);
        } else this.progress(t("omr.running") + t("omr.escCancel"));
      });
    } catch (e) {
      if (g === this.gen) this.omr.host.setStatus(this.cancelRequested || isCancelled(e) ? t("omr.cancelled") : t("omr.failed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    } finally {
      if (g === this.gen) {
        this.busy = false;
        this.omr.recDoc = null;
      }
    }
    if (g !== this.gen) return false;
    try {
      if (r.kind === "jianpu") return await this.landJianpu(r.score, (await doc.binary(0)).bin, t0);
      return await this.landStaff(doc, r, files, t0, g);
    } catch (e) {
      if (g === this.gen) this.omr.host.setStatus(t("omr.failed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    }
  }

  /** Rust 五线谱结果 → 核对数据（各页底图从 Rust 取，会话操作转给这份文档）。 */
  async rustReview(doc: OmrDocHandle, r: Extract<RecognizeResult, { kind: "staff" }>): Promise<{ res: RustReviewResult; place: PageBinary["place"][] }> {
    const bins = await Promise.all(r.pages.map((pn) => doc.binary(pn)));
    const res = reviewFromRust(r.review, r.xml, { rasters: bins.map((b) => b.bin), scales: bins.map((b) => b.scale), call: (op) => doc.session(op) });
    return { res, place: bins.map((b) => b.place) };
  }

  private async landStaff(doc: OmrDocHandle, r: Extract<RecognizeResult, { kind: "staff" }>, files: readonly RecogInput[], t0: number, g: number): Promise<boolean> {
    const { res, place } = await this.rustReview(doc, r);
    if (g !== this.gen) return false;
    this.endPending(true);
    this.omr.clear();
    this.lastInputs = [...files];
    this.omr.staff.staffResult = res;
    this.omr.rustPages = r.pages;
    this.omr.rustPlace = place;
    this.omr.sessionKind = "staff";
    this.omr.host.adoptStaffXml(r.xml);
    this.omr.staff.staffEmitted = this.omr.host.getText();
    // 用默认编辑格式（ABC）看源码；MusicXML 原文留在格式下拉里（识别 id 按拍点、音高带过去）
    const formatNote = this.omr.host.openInEditFormat();
    this.omr.host.setContextControl(this.omr.kindField(), true);
    if (this.omr.btnEl) this.omr.btnEl.textContent = t("omr.compare");
    this.omr.host.setContextControl(this.omr.btnEl, true);
    // 谱表正上方认出了简谱行（简线混排谱）进混排档，否则五线谱档
    await this.omr.sideView.enterAfterRecognize(res.pages.some((p) => ((p.result as { jianpuStrips?: readonly unknown[] }).jianpuStrips?.length ?? 0) > 0) ? "mixed" : "staff");
    const s = res.stats;
    this.omr.host.setStatus(
      t("omr.staffDone", { sec: ((performance.now() - t0) / 1000).toFixed(1), pages: s.pages, parts: s.parts ?? 1, notes: s.notes }) +
        (s.bars ? t("omr.fullBars", { pct: Math.round((s.full / s.bars) * 100) }) : "") + t("omr.editOnScore") + (formatNote ? `　${formatNote}` : ""),
    );
    return true;
  }

  private async landJianpu(score: RecognizedScore, bin: Binary, t0: number): Promise<boolean> {
    this.endPending(true);
    this.omr.emit(score, bin);
    this.omr.host.setContextControl(this.omr.kindField(), true);
    await this.omr.sideView.enterAfterRecognize("original"); // 简谱进简谱档，对照方式按用户上次的选择（没选过就并排）
    const n = this.omr.hits.beatMarks.length;
    this.omr.host.setStatus(t("omr.done", { sec: ((performance.now() - t0) / 1000).toFixed(1) }) + (n ? t("omr.beatIssues", { n }) : ""));
    return true;
  }

  // ---------------- 识别途中先给看得到的 ----------------
  /** 识别一开始就能给界面了（离开开始页、撤掉整块遮罩）：`main.ts` 接上 */
  onEarlyView: (() => void) | null = null;
  /** 识别途中：并排面板先放原图（不带框），谱面区每页一张「识别中」占位，识别完换成结果 */
  pending: { g: number; side: boolean; pages: SVGTextElement[] } | null = null;

  /** 开始识别（`recognizeFilesInner` 一进来就调，不等判路）：旧图当场清掉，能看的先给——原图（并排，按用户的核对方式）与逐页的识别进度占位。
   *  同一次识别只铺一次（各路里再调是空操作） */
  private async showPending(files: readonly RecogInput[], g: number): Promise<void> {
    if (this.pending?.g === g) return;
    this.pending = { g, side: this.omr.sideView.side, pages: [] };
    this.onEarlyView?.();
    // 上一份文档留下的状态栏说明、试听、可疑项计数当场撤掉（各路判完再换成自己的进度）
    this.omr.host.stopPlayback();
    this.omr.host.setStatus(t("omr.running"));
    this.omr.doubts.syncDoubtEl(0);
    this.omr.ai.llmReset(); // 上一份的 AI 建议作废
    // 旧谱面、旧原图当场清掉（占位与原图等量完页数再铺）
    this.omr.host.clearPages();
    this.omr.sideView.sideEl?.replaceChildren();
    this.omr.sideView.sideKey = null;
    // 代码区还是上一份文档（开始页进来是示例谱）：识别期间盖住，别让人以为那就是结果
    const code = document.getElementById("code-pane");
    code?.classList.add("omr-pending");
    code?.setAttribute("data-pending", t("omr.codePending"));
    if ((this.omr.sideView.compare ?? "side") === "side") {
      this.omr.sideView.side = true;
      this.omr.sideView.syncSide(null);
    }
    // 占位的页数与比例按原图（PDF 各页先量大小，图片读自然大小），不等识别
    const sizes = [...((await this.omr.sideView.originals.of(files).doc.catch(() => null))?.sizes ?? [])];
    const pend = this.pending;
    if (!pend || pend.g !== g || g !== this.gen || !sizes.length) return;
    const NS = "http://www.w3.org/2000/svg";
    this.omr.host.renderPagesWith(sizes.length, (i) => {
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
    this.omr.sideView.side = pend.side;
    this.omr.sideView.syncSide(null);
    void this.omr.host.reload(this.omr.host.getText());
    const score = this.omr.shown?.score ?? this.omr.score;
    if (score) this.omr.doubts.syncDoubtEl(doubtItems(score, this.omr.shown?.lyricFixes ?? []).length);
  }

  // ---------------- 识别 ----------------
  /** 已取得图片字节后的识别核心（供拖拽识别复用）。
   *  保留二值图+识别结果，完成后进简谱档，核对方式按用户在「核对」下拉里选过的（没选过就并排原图，`enterAfterRecognize`）。 */
  async recognizeBytes(picked: { bytes: Uint8Array; mime?: string }, jianpuOnly = false): Promise<boolean> {
    // 外部直接调（回归脚本、旧入口）走完整分流；只认简谱的临时按简谱识别
    if (!jianpuOnly) return this.recognizeFiles([picked]);
    const prev = this.omr.kind;
    this.omr.kind = "jianpu";
    try {
      return await this.recognizeFiles([picked]);
    } finally {
      this.omr.kind = prev;
    }
  }
}
