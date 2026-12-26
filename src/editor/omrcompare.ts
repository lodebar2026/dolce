// 对照原图：开关、并排还是叠加、叠加时垫不垫原图；并排栏的画、跟着选中滚动、缩放。
//
// 三个状态（`on` / `style` / `source`）只写在这里，界面读它们；进出叠加视图（`OmrController.switchProof`）与并排栏显隐都由 `apply` 照着摆，
// 别处不要直接切。
import { signal } from "@preact/signals-core";
import type { ElementId, ScoreDoc } from "../model/doc";
import { attachPinchZoom } from "./pinchzoom";
import type { Binary } from "../omr";
import { cropPage, OriginalCache, plainPages, sidePage, staffPageViews, wholePageView, type PageView } from "./omrside";
import type { OmrController } from "./omrctl";
import type { ReviewBox } from "./omrreview";

export type CompareStyle = "side" | "overlay";

const STACK_KEY = "dolce-compare-stack";

/** 并排是左右还是上下：记住用户选的；没选过的，手机上窄，缺省上下 */
function loadStack(): boolean {
  try {
    const v = localStorage.getItem(STACK_KEY);
    return v === null ? matchMedia("(max-width: 680px)").matches : v === "1";
  } catch {
    return false;
  }
}

export class OmrSide {
  constructor(private readonly omr: OmrController) {}

  /** 对照开关：识别来的谱默认开着；直接打开的谱没有识别会话，开着也不起作用。每次识别完回到开 */
  private readonly _on = signal(true);
  get on(): boolean { return this._on.value; }
  set on(v: boolean) { this._on.value = v; }
  /** 并排（左边整页原图，右边排版稿）还是叠加（识别结果叠在原图上）。持久化 */
  private readonly _style = signal<CompareStyle>("side");
  get style(): CompareStyle { return this._style.value; }
  /** 叠加时垫着原图；关掉只看识别结果 */
  readonly source = signal(true);
  /** 并排时原图在上、结果在下（缺省左右） */
  readonly stack = signal(loadStack());
  /** 在「版面」「导出」板块：原图先收起，回到「编辑」再摆出来（开关不动） */
  private held = false;
  /** 排版稿里选中的音（源模型的 id），原图上框的就是它 */
  readonly selected = signal<ElementId | null>(null);

  /** 读设置：旧版的六种里「原位叠加」「仅原图」归叠加，其余归并排 */
  loadStyle(v: unknown): void {
    this._style.value = v === "overlay" || v === "inplace" || v === "original" ? "overlay" : "side";
  }

  /** 有没有原图可对照（界面据此给不给「对照原图」） */
  get available(): boolean {
    return this.omr.sessionKind !== null || this.onlyOriginal;
  }

  /** 只有原图、没有结果可对照：正在识别，或没识别成。这时一律并排摆着原图，不看开关 */
  private get onlyOriginal(): boolean {
    return this.omr.run.pending !== null || this.omr.run.failed.value !== null;
  }

  /** 正对照着原图 */
  get showing(): boolean {
    return this.available && (this.on || this.onlyOriginal);
  }

  /** 有没有识别位图可叠（矢量 PDF 没有底图） */
  get canOverlay(): boolean {
    const k = this.omr.sessionKind;
    return this.omr.hasResult || k === "staff" || k === "vector";
  }

  setOn(on: boolean): Promise<void> {
    this.on = on;
    return this.apply();
  }

  /** `keep`：用户亲手选的，记成以后识别完用的方式 */
  async setStyle(style: CompareStyle, keep = true): Promise<void> {
    this._style.value = style;
    this.on = true;
    if (keep) this.omr.host.saveSettings();
    await this.apply();
    this.omr.review.reveal();
  }

  /** 并排 ↔ 叠加（叠不了的不动） */
  flipStyle(): void {
    if (this.canOverlay) void this.setStyle(this.style === "side" ? "overlay" : "side");
  }

  setStack(on: boolean): void {
    this.stack.value = on;
    try {
      localStorage.setItem(STACK_KEY, on ? "1" : "0");
    } catch { /* 记不住就算了 */ }
    this.syncSide(null);
    this.omr.review.reveal();
  }

  setSource(on: boolean): void {
    this.source.value = on;
    this.omr.host.scorePane.classList.toggle("omr-no-source", !on);
  }

  hold(on: boolean): Promise<void> {
    if (this.held === on) return Promise.resolve();
    this.held = on;
    return this.apply();
  }

  /** 临时进叠加、出来还原（`OmrController.toggle`）：不动用户选的方式 */
  private before: { on: boolean; style: CompareStyle } | null = null;
  enterProof(): Promise<void> {
    this.before = { on: this.on, style: this.style };
    return this.setStyle("overlay", false);
  }
  leaveProof(): Promise<void> {
    const b = this.before;
    this.before = null;
    // 不是临时进来的（用户选了叠加）：关掉对照
    if (!b || (b.on && b.style === "overlay")) return this.setOn(false);
    this._style.value = b.style;
    return this.setOn(b.on);
  }

  /** 识别开始、没识别成、又回到原来的谱：重新摆 */
  refresh(): Promise<void> {
    return this.apply();
  }

  /** 按开关与方式摆好：该叠加就进核对视图，不该就退出来，并排栏跟着显隐。叠不了的（矢量 PDF 没有底图）摆成并排。 */
  private async apply(): Promise<void> {
    const overlay = this.on && !this.held && !this.onlyOriginal && this.style === "overlay" && this.canOverlay;
    if (overlay !== (this.omr.host.mode === "recognize")) await this.omr.switchProof();
    this.syncSide(null);
  }

  /** 排版稿里选中了元素 `id`（null = 没有选中）：原图上跟着框。 */
  followSelection(id: ElementId | null): void {
    this.selected.value = id;
    this.syncSide(id);
  }

  /** 识别完（含重开识别项目）进视图：先切档（`tier`，null 不切），再按用户上次的方式对照。`on`：项目里存的开关 */
  async enterAfterRecognize(tier: "original" | "staff" | "mixed" | null, on = true): Promise<void> {
    if (this.before) this._style.value = this.before.style; // 临时进的叠加不带到下一份
    this.before = null;
    this.on = on;
    // 切档要在排版稿里切（核对视图里换档只会退出来）
    if (this.omr.host.mode === "recognize") await this.omr.switchProof();
    if (tier) await this.omr.host.setViewMode(tier);
    await this.apply();
  }

  // ---------------- 并排原图 ----------------
  /** 并排栏该不该摆着（回归脚本也读写它） */
  get side(): boolean { return this.on && this.style === "side"; }
  set side(v: boolean) {
    this.on = v;
    if (v) this._style.value = "side";
  }
  /** 左边铺整页原图：选中的音框出来并滚到眼前，点原图上的音反选到排版稿 */
  sideEl: HTMLElement | null = null;
  /** 并排面板现在画的是哪份（换了识别结果、改了谱才重画底图与命中框） */
  sideKey: unknown = null;

  /** 接上并排栏（`#omr-side`）：点选、缩放、拖动平移 */
  attach(box: HTMLElement): void {
    this.sideEl = box;
    // 鼠标拖动平移的状态（见下面 pointer* 三个监听）
    let drag: { id: number; x: number; y: number; left: number; top: number } | null = null;
    let dragged = false;
    box.addEventListener("click", (e) => {
      if (dragged) return void (dragged = false); // 刚拖过：这次不当点选
      const r = e.target instanceof Element ? e.target.closest<SVGRectElement>("rect.omr-side-hit") : null;
      const id = r ? Number(r.dataset.id) : NaN;
      if (Number.isFinite(id)) this.omr.host.selectNote(id);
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

  /** 并排面板：开关、底图、框出 `id`。排版稿选区一变就调。叠不了的（没有核对视图可进）也摆它。 */
  syncSide(id: ElementId | null): void {
    const box = this.sideEl;
    if (!box) return;
    const on = !this.held && this.omr.host.mode !== "recognize" && (this.onlyOriginal
      || this.on && (this.canOverlay || this.omr.staff.staffResult !== null));
    const stack = on && this.stack.value;
    box.hidden = !on;
    document.getElementById("score-pane-shell")?.classList.toggle("side-stack", stack);
    document.getElementById("score-pane")?.classList.toggle("with-omr-side", on);
    // 原图｜排版之间的分隔条（editor/splitters.ts）跟着原图栏显隐
    const split = document.getElementById("split-side");
    if (split) split.hidden = !on;
    if (!on) {
      box.replaceChildren();
      this.sideKey = null;
      return;
    }
    this.placeSide();
    const bar = document.getElementById("view-bar");
    if (bar && !this.barWatch) (this.barWatch = new ResizeObserver(() => this.placeSide())).observe(bar);
    void this.drawSide(id);
  }

  /** 上面那一行（版面切换器，手机上带检查按钮时两行）变高变矮，原图的上沿跟着动 */
  private barWatch: ResizeObserver | null = null;
  private placeSide(): void {
    const pane = document.getElementById("score-pane");
    if (!pane || !this.sideEl) return;
    this.sideEl.style.top = this.stack.value ? "" : `${pane.offsetTop}px`; // 上下摆时在正常的排列里，不用定位
    const split = document.getElementById("split-side");
    if (split) split.style.top = this.sideEl.style.top;
  }

  private async drawSide(id: ElementId | null): Promise<void> {
    const box = this.sideEl!;
    const failed = this.omr.run.failed.value;
    if (failed && !this.omr.run.pending) {
      if (this.sideKey === failed) return;
      this.sideKey = failed;
      this.setSideZoom(1);
      const pages = await plainPages(this.originals.of(failed.files));
      if (this.sideKey === failed) box.replaceChildren(...pages);
      return;
    }
    // 识别途中：先放这次的原图（不带框；上一次的结果还没清，别画回旧图），识别完 `enterAfterRecognize` 再摆一次
    if (this.omr.run.pending) {
      if (this.sideKey === "plain") return;
      this.sideKey = "plain";
      this.setSideZoom(1); // 新的一份识别：原图从铺满栏宽看起
      const pages = await plainPages(this.originals.of(this.omr.run.lastInputs));
      if (this.sideKey === "plain" && this.omr.run.pending) box.replaceChildren(...pages);
      return;
    }
    // 五线谱项目重开后还没有对照数据：先从原图补
    if (!this.omr.staff.staffResult && (this.omr.sessionKind === "staff" || this.omr.sessionKind === "vector") && !(this.omr.bin && this.omr.score)) {
      // 补的途中先放原图（不带框），别让面板黑着等几十秒
      if (this.omr.sessionKind === "staff" && this.sideKey !== "plain") {
        this.sideKey = "plain";
        const pages = await plainPages(this.originals.of(this.omr.run.lastInputs));
        if (this.sideKey === "plain" && !this.omr.staff.staffResult) box.replaceChildren(...pages);
        this.setSideZoom(1);
      }
      if (this.omr.staff.staffLoadFailed || !(await this.omr.staff.ensureStaffResult())) return;
    }
    const doc = this.omr.host.currentScoreDoc();
    const key = [this.omr.score, this.omr.staff.staffResult, doc];
    const fresh = !Array.isArray(this.sideKey) || (this.sideKey as unknown[]).some((x, i) => x !== key[i]);
    if (fresh) {
      // 换了一份识别结果才复位缩放；同一份里改谱重画不动
      const prev = this.sideKey;
      if (!Array.isArray(prev) || prev[0] !== key[0] || prev[1] !== key[1]) this.setSideZoom(1);
      this.sideKey = key;
      const pages = await this.sidePages(doc);
      if (this.sideKey !== key) return; // 等的时候又换了
      pages.forEach((svg, i) => { svg.dataset.page = String(i); });
      box.replaceChildren(...pages);
      this.omr.review.drawMarks();
    }
    for (const r of box.querySelectorAll("rect.omr-side-hit.on")) r.classList.remove("on");
    if (id === null) return;
    const hit = box.querySelector<SVGRectElement>(`rect.omr-side-hit[data-id="${id}"]`);
    hit?.classList.add("on");
    hit?.scrollIntoView({ block: "center", inline: "nearest" });
  }

  /** 并排面板的各页：原图 + 每个音一个框（`data-id` = 排版稿里的元素 id）。 */
  private async sidePages(doc: ScoreDoc | null): Promise<SVGSVGElement[]> {
    if (this.omr.staff.staffResult) {
      const res = this.omr.staff.staffResult;
      const ids = await this.omr.staff.staffIds(doc);
      const byOmr = new Map([...ids].map(([k, v]) => [v, k]));
      const views = this.views();
      return res.pages.map((p, i) => sidePage(p.result.raster!.bin, [...res.noteBoxes].filter(([oid, b]) => b.page === i && byOmr.has(oid))
        .map(([oid, b]) => ({ id: byOmr.get(oid)!, x: b.box.left, y: b.box.top, w: b.box.right - b.box.left, h: b.box.bottom - b.box.top })), views[i]));
    }
    if (!this.omr.bin || !this.omr.score) return [];
    const bin = this.omr.bin;
    const map = this.omr.hits.idMapOf(doc);
    const flat = this.omr.score.rows.flatMap((r) => r.nums);
    const boxes = map ? map.toId.flatMap((id, i) => {
      const b = flat[i]?.bbox;
      return id !== undefined && b?.w ? [{ id, x: b.x, y: b.y, w: b.w, h: b.h }] : [];
    }) : [];
    // 简谱的位图就是各张原图上下拼起、等比缩放来的、没纠斜：各张按拼的位置铺上就对得上
    return [sidePage(bin, boxes, this.views()[0])];
  }

  private viewCache: { key: unknown; views: Promise<PageView>[] } | null = null;

  /** 各页的整页底图（并排栏与右栏的局部放大共用） */
  private views(): Promise<PageView>[] {
    const res = this.omr.staff.staffResult;
    const key = res ?? this.omr.bin;
    if (!key) return [];
    if (this.viewCache?.key !== key) {
      const o = this.originals.of(this.omr.run.lastInputs);
      this.viewCache = { key, views: res ? staffPageViews(o, res, this.omr.rustPlace, this.omr.rustPages) : [wholePageView(o, this.omr.bin!)] };
    }
    return this.viewCache.views;
  }

  private binOf(page: number): Binary | null {
    const res = this.omr.staff.staffResult;
    return (res ? res.pages[page]?.result.raster?.bin : page === 0 ? this.omr.bin : null) ?? null;
  }

  /** 原图上 `box` 那一块的放大图；没有底图为 null */
  async crop(box: ReviewBox): Promise<SVGSVGElement | null> {
    const bin = this.binOf(box.page);
    return bin && cropPage(bin, await (this.views()[box.page] ?? null), box);
  }

  /** 原图与各页整页渲染图（按输入列表缓存，`omrside.ts`） */
  originals = new OriginalCache();
}
