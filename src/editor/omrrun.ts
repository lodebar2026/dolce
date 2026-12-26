// 识别一批图片：排队、取消、边识别边铺原图、结果落成文档。没识别成的留着那几张原图（`failed`），由界面请用户调一调再试。
import { signal } from "@preact/signals-core";
import type { Binary, RecognizedScore } from "../omr";
import { getLang, t, type MsgKey } from "../i18n";
import { transcribedScore } from "../omr/transcribe";
import { isCancelled, type OmrDocHandle, type PageBinary, type RecognizeResult } from "../omrrust/engine";
import { reviewFromRust, type RustReviewResult } from "../omrrust/adapter";
import { askConfirm } from "./ask";
import { agentOf } from "./omrllm";
import type { OmrController } from "./omrctl";

/** 一份识别输入（拖进来、选进来的图片或 PDF）。 */
export interface RecogInput {
  bytes: Uint8Array;
  mime?: string;
  name?: string;
}

/** 按什么认：`hand` = 手写简谱，由 LLM 看整页图转写（桌面版，见 `OmrRun.transcribe`） */
export const RECOG_KINDS = ["auto", "jianpu", "staff", "hand"] as const;
export type RecogKind = (typeof RECOG_KINDS)[number];

/** 文件名 → 曲名（去掉目录与扩展名）。 */
export function baseTitle(name: string): string {
  return name.replace(/^.*[\\/]/, "").replace(/\.[^.]+$/, "");
}

/** 识别端（`dolce-omr` 的 `recognize`、`llm`，`dolce-omr-jianpu`）说的原因 → 界面文字，命名组是参数；别的错原样给 */
const REASONS: readonly (readonly [RegExp, MsgKey])[] = [
  [/没有找到谱表/, "failed.noStaff"], [/没有找到数字行/, "failed.noNumbers"], [/没有页面|没有可转写的页/, "failed.noPages"], [/只有六线谱/, "failed.onlyTab"],
  [/没有可读的谱/, "failed.aiNoScore"], [/一次最多 (?<max>\d+) 页，这份有 (?<n>\d+) 页/, "failed.aiPages"],
  [/超时（(?<sec>\d+)s）/, "failed.aiTimeout"], [/agent 退出了/, "failed.aiGone"], [/起 agent「(?<cmd>[^」]*)」：(?<error>.*)/s, "failed.aiStart"],
];

function reasonText(e: unknown): string {
  const raw = e instanceof Error ? e.message : String(e);
  for (const [re, key] of REASONS) {
    const m = re.exec(raw);
    if (m) return t(key, m.groups);
  }
  return raw;
}

export class OmrRun {
  constructor(private readonly omr: OmrController) {}

  /** 上一次识别的输入（改判时拿它重识别，不必再选一次文件） */
  private readonly _lastInputs = signal<RecogInput[]>([]);
  get lastInputs(): RecogInput[] { return this._lastInputs.value; }
  set lastInputs(v: RecogInput[]) { this._lastInputs.value = v; }
  /** 正在识别（取消只在这期间有效） */
  private readonly _busy = signal(false);
  get busy(): boolean { return this._busy.value; }
  set busy(v: boolean) { this._busy.value = v; }
  /** 识别进行到哪了（遮罩、结果区上的那句） */
  readonly progressText = signal("");
  private cancelRequested = false;
  /** 这份图本机认出来的简谱：改用 AI 转写时拿它配位置、互相对照，不重跑 */
  private local: { doc: OmrDocHandle; score: RecognizedScore } | null = null;
  /** 刚落地的是本机识别的简谱，看着像手写的 */
  looksHand = false;
  /** 上一次没成是因为用户叫停了 */
  get cancelled(): boolean { return this.cancelRequested; }
  /** 这批图没识别成：原因与那几张原图（原图留在屏幕上）。原来开着的谱不动 */
  readonly failed = signal<{ text: string; files: RecogInput[] } | null>(null);
  /** 上一次没成的原因；成了、取消了为 null */
  error: string | null = null;
  /** 界面上「这次的原图」：没识别成的那批，或结果对应的那批 */
  get inputs(): RecogInput[] { return this.failed.value?.files ?? this.lastInputs; }
  /**
   * 识别代号：每开始一次识别、每次 `clear()`（打开了别的文档）加一。识别 await 回来代号变了就是过时的——
   * 不落地、不报状态（晚完成的旧识别不能盖掉用户新打开的文档，两次识别只留后一次）。
   */
  gen = 0;

  /** 停掉正在跑的识别（Esc、「取消」钮）。 */
  cancel(): void {
    if (!this.busy) return;
    this.cancelRequested = true;
    this.omr.recDoc?.cancel();
  }

  /** 识别完之后谱面上改过没有（简谱、五线谱两路各记各的「刚识别出来」那份）。 */
  editedSinceRecognition(): boolean {
    const t = this.omr.host.getText();
    // 五线谱：只是换了格式看（没改过）不算
    return (this.omr.emitted !== null && t !== this.omr.emitted) || (this.omr.staff.staffEmitted !== null && t !== this.omr.staff.staffEmitted && !this.omr.host.formats.source?.pristineOf?.(this.omr.staff.staffEmitted));
  }

  progress(text: string): void {
    this.omr.host.setStatus(text);
    this.progressText.value = text;
  }

  /**
   * 识别一份或几份输入（拖进来、选进来的图片 / PDF；几份时按文件名排好、合成一首）。分流：
   * 文字层完整的五线谱 PDF → 矢量路；有五线谱表的位图（`kind` 为自动时按 `detect.ts` 判）→ 位图五线谱路；其余 → 简谱路。
   * 简谱一次识别一张（几张时只认第一张，状态栏说明）。
   * `stay`：没识别成（取消的不算）就停在这批原图上（`failed`），不退回原来的谱。
   */
  async recognizeFiles(files: readonly RecogInput[], { stay = false } = {}): Promise<boolean> {
    const g = ++this.gen;
    const prev = this.lastInputs;
    this.error = null;
    this.failed.value = null;
    const ok = await this.recognizeFilesInner(files, g);
    if (!ok && g === this.gen) {
      if (stay && this.error !== null) this.failed.value = { text: this.error, files: [...files] };
      this.endPending(false);
    }
    // 改过原图列表重识别没成：谱面还是上一次的结果，原图列表也退回去（存项目、重开补对照要的是那一份）。
    // 没有会话（起始页第一次识别失败）就留着新的，好给「调整原图后重试」
    if (!ok && g === this.gen && this.omr.sessionKind !== null) this.lastInputs = prev;
    if (g === this.gen || ok) this.omr.sideView.syncSide(null);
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
    this.looksHand = false;
    const { kind } = this.omr;
    const text0 = this.omr.host.getText();
    let doc: OmrDocHandle;
    let r: RecognizeResult | null = null;
    let hand: RecognizedScore | null = null;
    let handSaid = "";
    try {
      const orig = this.omr.sideView.originals.of(files);
      doc = await orig.doc;
      if (g !== this.gen) return false;
      // PDF 的原图也由同一个 Worker 画：先画好第一页再开始认，不然一直是白纸
      if (doc.pdf) await (await orig.pages)[0]?.rendered;
      if (g !== this.gen) return false;
      this.omr.recDoc = doc;
      const title = files.length === 1 && files[0]!.name ? baseTitle(files[0]!.name) : undefined;
      const known = kind === "hand" && this.local?.doc === doc ? this.local.score : null;
      if (known) r = { kind: "jianpu", score: known, hand: true };
      else try {
        r = await doc.recognize({ kind: kind === "hand" ? "jianpu" : kind, title }, (p) => {
          if (g !== this.gen) return;
          if (p.stage === "page") {
            this.progress(t("omr.staffProgress", { done: p.done, total: Math.max(1, p.total - 1) }) + t("omr.escCancel"));
            this.markPendingDone(p.done);
          } else this.progress(t("omr.running") + t("omr.escCancel"));
        });
      } catch (e) {
        // 手写谱本机认不出来是常事：照样转写，只是没有位置可对
        if (kind !== "hand" || isCancelled(e) || this.cancelRequested) throw e;
      }
      if (g !== this.gen) return false;
      if (r?.kind === "jianpu") this.local = { doc, score: r.score };
      const auto = kind === "auto" && r?.kind === "jianpu" && !!r.hand && this.omr.ai.ready && this.omr.ai.llm.handAuto;
      if (kind === "hand" || auto) {
        try {
          ({ score: hand, said: handSaid } = await this.transcribe(doc, r?.kind === "jianpu" ? r.score : null, g));
        } catch (e) {
          // 自动转写没成（或叫停了）：本机那份已经认好，照常给
          if (!auto || g !== this.gen) throw e;
          handSaid = this.cancelRequested ? t("omr.cancelled") : t("omr.hand.failed", { error: reasonText(e) });
        }
      }
    } catch (e) {
      if (g === this.gen) {
        if (isCancelled(e)) this.cancelRequested = true;
        if (this.cancelRequested) this.omr.host.setStatus(t("omr.cancelled"));
        else this.fail(e);
      }
      return false;
    } finally {
      if (g === this.gen) {
        this.busy = false;
        this.omr.recDoc = null;
      }
    }
    if (g !== this.gen) return false;
    try {
      // 转写要等上一阵子，这期间原来的谱又改过：先问，别悄悄盖掉（不要也不亏，再点一次直接用缓存里那份）
      if (hand && this.omr.host.getText() !== text0 && !(await askConfirm({ title: t("pages.lose.title"), message: t("pages.lose.body"), ok: t("pages.rerun"), danger: true }))) return false;
      if (g !== this.gen) return false;
      const jp = hand ?? (r?.kind === "jianpu" ? r.score : null);
      if (jp) {
        const { bin } = await doc.binary(0);
        if (g !== this.gen) return false;
        const looks = !hand && r?.kind === "jianpu" && !!r.hand;
        const ok = await this.landJianpu(jp, bin, t0);
        this.looksHand = ok && looks;
        if (ok && handSaid) this.omr.host.setStatus(handSaid);
        return ok;
      }
      if (r?.kind !== "staff") return false;
      return await this.landStaff(doc, r, files, t0, g);
    } catch (e) {
      if (g === this.gen) this.fail(e);
      return false;
    }
  }

  /** 手写简谱：整页图交 LLM 转写（Rust `llm/hand.rs`：查语法、拍数、歌词对位后回问），配上本机识别的位置。`local` 为 null = 本机没认出来。 */
  private async transcribe(doc: OmrDocHandle, local: RecognizedScore | null, g: number): Promise<{ score: RecognizedScore; said: string }> {
    if (!doc.hand || !this.omr.ai.ready) throw new Error(t("omr.hand.noAgent"));
    const say = (): void => {
      if (g === this.gen) this.progress(t("omr.hand.asking") + t("omr.escCancel"));
    };
    say();
    const tr = await doc.hand(agentOf(this.omr.ai.llm), local, getLang(), say);
    const n = tr.issues.length;
    return {
      score: transcribedScore(tr, local),
      said: t(n ? "omr.hand.doneIssues" : "omr.hand.done", { sec: tr.secs.toFixed(0), n }) + (tr.warning ? ` ${t("omr.hand.warning", { error: reasonText(tr.warning) })}` : ""),
    };
  }

  private fail(e: unknown): void {
    this.error = reasonText(e);
    this.omr.host.setStatus(t("omr.failed", { error: this.error }));
  }

  /** 不要没识别成的那批图了，回到原来的谱 */
  dropFailed(): void {
    if (!this.failed.peek()) return;
    this.failed.value = null;
    void this.omr.sideView.refresh();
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
    this.omr.host.openInEditFormat();
    this.omr.host.setKind("staff");
    // 谱表正上方认出了简谱行（简线混排谱）进混排档，否则五线谱档
    await this.omr.sideView.enterAfterRecognize(res.pages.some((p) => ((p.result as { jianpuStrips?: readonly unknown[] }).jianpuStrips?.length ?? 0) > 0) ? "mixed" : "staff");
    const s = res.stats;
    this.omr.host.setStatus(
      t("omr.staffDone", { sec: ((performance.now() - t0) / 1000).toFixed(1), pages: s.pages, parts: s.parts ?? 1, notes: s.notes }),
    );
    return true;
  }

  private async landJianpu(score: RecognizedScore, bin: Binary, t0: number): Promise<boolean> {
    this.endPending(true);
    this.omr.emit(score, bin);
    this.omr.host.setKind("jianpu");
    await this.omr.sideView.enterAfterRecognize("original"); // 简谱进简谱档，对照方式按用户上次的选择
    this.omr.host.setStatus(t("omr.done", { sec: ((performance.now() - t0) / 1000).toFixed(1) }));
    return true;
  }

  // ---------------- 识别途中先给看得到的 ----------------
  /** 识别一开始就能给界面了（离开开始页、撤掉整块遮罩）：打开文件那一层接上 */
  onEarlyView: (() => void) | null = null;
  /** 识别途中：并排面板先放原图（不带框），谱面区每页一张「识别中」占位，识别完换成结果 */
  private readonly _pending = signal<{ g: number; pages: SVGTextElement[] } | null>(null);
  get pending(): { g: number; pages: SVGTextElement[] } | null { return this._pending.value; }
  set pending(v: { g: number; pages: SVGTextElement[] } | null) { this._pending.value = v; }

  /** 开始识别（`recognizeFilesInner` 一进来就调，不等判路）：旧图当场清掉，能看的先给——原图（并排，按用户的核对方式）与逐页的识别进度占位。
   *  同一次识别只铺一次（各路里再调是空操作） */
  private async showPending(files: readonly RecogInput[], g: number): Promise<void> {
    if (this.pending?.g === g) return;
    this.pending = { g, pages: [] };
    this.onEarlyView?.();
    // 上一份文档留下的状态栏说明、试听、可疑项计数当场撤掉（各路判完再换成自己的进度）
    this.omr.host.stopPlayback();
    this.omr.host.setStatus(t("omr.running"));
    this.omr.ai.llmReset(); // 上一份的 AI 建议作废
    // 正叠在上一份的原图上：先退出来，识别途中一律并排摆新的原图
    if (this.omr.host.mode === "recognize") await this.omr.sideView.refresh();
    if (this.pending?.g !== g || g !== this.gen) return;
    // 旧谱面、旧原图当场清掉（占位与原图等量完页数再铺）
    this.omr.host.clearPages();
    this.omr.sideView.sideEl?.replaceChildren();
    this.omr.sideView.sideKey = null;
    // 代码区还是上一份文档（开始页进来是示例谱）：识别期间盖住，别让人以为那就是结果
    const code = document.getElementById("code-pane");
    code?.classList.add("omr-pending");
    code?.setAttribute("data-pending", t("omr.codePending"));
    this.omr.sideView.syncSide(null);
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

  /** 识别结束：成功的接着进结果（`enterAfterRecognize` 会重摆并排）；没成的（`recognizeFiles` 收尾）谱面按原文重排，原来在叠加对照的回到叠加 */
  private endPending(ok: boolean): void {
    const pend = this.pending;
    if (!pend) return;
    this.pending = null;
    document.getElementById("code-pane")?.classList.remove("omr-pending");
    if (ok) return;
    void this.omr.host.reload(this.omr.host.getText()).then(() => this.omr.sideView.refresh());
  }

  // ---------------- 识别 ----------------
  /** 已取得图片字节后的识别核心（供拖拽识别复用）。
   *  保留二值图+识别结果，完成后进简谱档，核对方式按用户上次选的（`enterAfterRecognize`）。 */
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
