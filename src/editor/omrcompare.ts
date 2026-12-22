// 原图摆在结果旁边对照：并排栏、跟着选中滚动、缩放，以及识别后进哪种对照方式。
import { renderRowSource } from "../omr";
import type { ElementId, ScoreDoc } from "../model/doc";
import { COMPARE_VALUES, type CompareValue } from "./comparemode";
import { attachPinchZoom } from "./pinchzoom";
import { OriginalCache, plainPages, sidePage, staffPageViews, wholePageView } from "./omrside";
import type { OmrController } from "./omrctl";

export class OmrSide {
  constructor(private readonly omr: OmrController) {}

  // ---------------- 原图片段跟随 ----------------
  /** 排版稿（简谱 / 五线谱 / 混排档）里选中音符时，右下角小窗显示原图上那一行并框出这个音。持久化 */
  follow = false;
  followBtn: HTMLButtonElement | null = null;
  private followEl: HTMLElement | null = null;

  setFollowBtn(btn: HTMLButtonElement, box: HTMLElement | null): void {
    this.followBtn = btn;
    this.followEl = box;
    this.omr.host.setContextControl(btn, false);
    btn.addEventListener("click", () => {
      this.follow = !this.follow;
      this.omr.host.saveSettings();
      this.syncFollowBtn();
      if (!this.follow) this.followSelection(null);
    });
    this.syncFollowBtn();
  }

  syncFollowBtn(): void {
    this.followBtn?.classList.toggle("active", this.follow);
    this.followBtn?.setAttribute("aria-pressed", String(this.follow));
  }

  /** 排版稿里选中了元素 `id`（源模型的 id）：小窗换到它那一行；null / 关着 / 没有识别结果 / 对不上框 → 收起。 */
  followSelection(id: ElementId | null): void {
    this.syncSide(id);
    const box = this.followEl;
    if (!box) return;
    const i = id !== null && this.follow && this.omr.bin && this.omr.score && this.omr.host.mode !== "recognize"
      ? this.omr.hits.idMapOf(this.omr.host.currentScoreDoc())?.toI.get(id)
      : undefined;
    if (i === undefined || !this.omr.bin || !this.omr.score) {
      box.hidden = true;
      box.replaceChildren();
      return;
    }
    const ri = this.omr.hits.rowIndexOfFlat(i);
    const svg = renderRowSource(this.omr.bin, this.omr.score, ri);
    // 框出这个音（坐标就是源图像素，与浮窗同一坐标系）
    const flat = this.omr.score.rows.flatMap((r) => r.nums);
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
      const w = Math.min(this.omr.bin.w, vb[3]! * 8);
      const x = Math.max(0, Math.min(this.omr.bin.w - w, b.x + b.w / 2 - w / 2));
      svg.setAttribute("viewBox", `${x} ${vb[1]} ${w} ${vb[3]}`);
    }
    box.replaceChildren(svg);
    box.hidden = false;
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
    this.omr.host.saveSettings();
  }

  /**
   * 识别完（含重开识别项目）进视图：先切档——简谱进**简谱**档、五线谱进**五线谱**、简线混排谱进**混排**；
   * 再按用户在「核对」下拉里选过的方式进核对（没选过就并排原图）。`tier` 为 null 不切档。
   */
  async enterAfterRecognize(tier: "original" | "staff" | "mixed" | null): Promise<void> {
    const pref = this.compare ?? "side";
    // 「并排原图」「原图页」按会话显出来（识别流程里它本在更晚处同步，「核对」下拉按它判这一项能不能选）
    this.omr.run.syncPagesBtn();
    // 切档要在排版稿里切（核对视图里档位按钮不管用）
    if (this.omr.host.mode === "recognize") await this.omr.toggle();
    if (tier) await this.omr.host.setViewMode(tier);
    if (this.applyCompare) this.applyCompare(pref);
    else {
      this.side = pref === "side";
      this.syncSide(null);
    }
  }

  // ---------------- 并排原图 ----------------
  /** 排版稿（简谱 / 五线谱 / 混排档）左边铺整页原图：选中的音框出来并滚到眼前，点原图上的音反选到排版稿。持久化 */
  side = false;
  sideBtn: HTMLButtonElement | null = null;
  sideEl: HTMLElement | null = null;
  /** 并排面板现在画的是哪份（换了识别结果、改了谱才重画底图与命中框） */
  sideKey: unknown = null;

  /** 收起代码区（`#body.hide-code`），任何模式下都生效；并排时原图与排版稿各占一半。持久化（设置键沿用 `sideHideCode`） */
  hideCode = false;
  private codeCheck: HTMLInputElement | null = null;

  /** 状态栏「源码」复选框：勾着显示代码区。 */
  setCodeCheckbox(chk: HTMLInputElement): void {
    this.codeCheck = chk;
    chk.addEventListener("change", () => {
      const on = chk.checked;
      this.hideCode = !on;
      this.omr.host.saveSettings();
      this.applyCodePane();
      // `.musicxml` 没有代码区：勾上就转成文本格式来改（取消了转换，复选框拨回没勾）
      if (on && !this.omr.host.hasCodePane()) void this.omr.host.openSourceView().then(() => this.applyCodePane());
    });
    this.applyCodePane();
  }

  /** 按 `hideCode` 收起 / 放出代码区，复选框跟着。 */
  applyCodePane(): void {
    document.getElementById("body")?.classList.toggle("hide-code", this.hideCode);
    if (this.codeCheck) this.codeCheck.checked = !this.hideCode && this.omr.host.hasCodePane();
  }

  setSideBtn(btn: HTMLButtonElement, box: HTMLElement | null): void {
    this.sideBtn = btn;
    this.sideEl = box;
    this.omr.host.setContextControl(btn, false);
    btn.addEventListener("click", () => {
      this.side = !this.side;
      this.omr.host.saveSettings();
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

  /** 并排面板：开关、底图、框出 `id`。排版稿选区一变就调（`followSelection` 顺带调）。 */
  syncSide(id: ElementId | null): void {
    this.sideBtn?.classList.toggle("active", this.side);
    this.sideBtn?.setAttribute("aria-pressed", String(this.side));
    const box = this.sideEl;
    if (!box) return;
    const on = this.side && this.omr.host.mode !== "recognize" && (this.omr.bin !== null && this.omr.score !== null || this.omr.staff.staffResult !== null || this.omr.sessionKind === "staff" || this.omr.sessionKind === "vector" || this.omr.run.pending !== null);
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
    if (this.omr.staff.staffResult) {
      const res = this.omr.staff.staffResult;
      const ids = await this.omr.staff.staffIds(doc);
      const byOmr = new Map([...ids].map(([k, v]) => [v, k]));
      const views = staffPageViews(this.originals.of(this.omr.run.lastInputs), res, this.omr.rustPlace, this.omr.rustPages);
      return res.pages.map((p, i) => sidePage(p.result.raster!.bin, [...res.noteBoxes].filter(([oid, b]) => b.page === i && byOmr.has(oid))
        .map(([oid, b]) => ({ id: byOmr.get(oid)!, x: b.box.left, y: b.box.top, w: b.box.right - b.box.left, h: b.box.bottom - b.box.top })), views[i]));
    }
    if (!this.omr.bin || !this.omr.score) return [];
    const bin = this.omr.bin;
    const map = this.omr.hits.idMapOf(doc);
    const flat = this.omr.score.rows.flatMap((r) => r.nums);
    const boxes = map ? map.toId.flatMap((id, i) => {
      const b = flat[i]?.bbox;
      return id !== undefined && b ? [{ id, x: b.x, y: b.y, w: b.w, h: b.h }] : [];
    }) : [];
    // 简谱的位图就是各张原图上下拼起、等比缩放来的、没纠斜：各张按拼的位置铺上就对得上
    return [sidePage(bin, boxes, wholePageView(this.originals.of(this.omr.run.lastInputs), bin))];
  }

  /** 原图与各页整页渲染图（按输入列表缓存，`omrside.ts`） */
  originals = new OriginalCache();
}
