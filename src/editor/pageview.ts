// 把排好的页铺进谱面区，翻页、点选、播放高亮。
import { signal } from "@preact/signals-core";
import type { ElementId } from "../model/doc";
import { hitThroughOverlay } from "./visual/overlay";
import type { App } from "./app";

export class PageView {
  constructor(private readonly app: App) {}

  private readonly _pageEls = signal<HTMLElement[]>([]);
  get pageEls(): HTMLElement[] { return this._pageEls.value; }
  set pageEls(v: HTMLElement[]) { this._pageEls.value = v; }
  private readonly _pageIndex = signal(0);
  get pageIndex(): number { return this._pageIndex.value; }
  set pageIndex(v: number) { this._pageIndex.value = v; }
  /** 翻页的平滑滚动走完之前，滚动不改页码：不然连按几下「下一页」会被途中的位置拉回去 */
  private jumpUntil = 0;

  /** 滚到哪一页，页码跟到哪一页（视口上沿往下三分之一处落在哪页） */
  attachScroll(): void {
    let queued = false;
    this.app.scorePane.addEventListener("scroll", () => {
      if (queued || performance.now() < this.jumpUntil) return;
      queued = true;
      requestAnimationFrame(() => {
        queued = false;
        const rc = this.app.scorePane.getBoundingClientRect();
        const y = rc.top + rc.height / 3;
        const at = this.pageEls.findIndex((el) => el.getBoundingClientRect().bottom > y);
        if (at >= 0) this.pageIndex = at;
      });
    }, { passive: true });
  }

  // Selected note (for "play from here"): its chord + which verse/pass row.
  _selectedId: ElementId | null = null;
  _selectedVerse = 0;
  /** 五线谱 / 混排上选中的和弦组（五线谱层与简谱叠层各一个）。 */
  private _staffSelected: SVGGElement[] = [];

  /** 把若干页铺进 #score-pane。四种预览（简谱 / 文本谱 / 识别核对 / 混排）共用这一条骨架，
   *  差异全走 opts：各自的容器样式、每页要挂的事件、页码是清零还是夹取。 */
  _renderPagesWith(
    count: number,
    svgOf: (i: number) => SVGSVGElement,
    opts: {
      /** 容器宽高比（连续长图/混排纸张随谱而变，不能用 CSS 里写死的 960/540）。 */
      aspectRatio?: (i: number) => string;
      /** 容器 position（识别浮窗要相对它绝对定位）。 */
      position?: string;
      /** 每页渲染完的额外处理（挂事件、改样式）。 */
      onPage?: (svg: SVGSVGElement, wrap: HTMLDivElement, i: number) => void;
      /** true = 页码清零（单页视图/换文档），false = 夹到新页数内（重排后保持当前页）。 */
      resetPageIndex?: boolean;
    } = {},
  ): void {
    this.app.scorePane.replaceChildren();
    const els: HTMLElement[] = [];
    for (let i = 0; i < count; i++) {
      const svg = svgOf(i);
      const wrap = document.createElement("div");
      wrap.className = "score-page-wrap";
      if (opts.aspectRatio) wrap.style.aspectRatio = opts.aspectRatio(i);
      if (opts.position) wrap.style.position = opts.position;
      wrap.appendChild(svg);
      opts.onPage?.(svg, wrap, i);
      this.app.scorePane.appendChild(wrap);
      els.push(wrap);
    }
    this.pageEls = els;
    this.pageIndex = opts.resetPageIndex
      ? 0
      : Math.min(this.pageIndex, Math.max(0, this.pageEls.length - 1));
  }

  renderPages(): void {
    this.app.playback.stop(); // relayout invalidates chord objects / highlight
    this._renderPagesWith(this.app.painter.pageCount, (i) => this.app.painter.renderPage(i), {
      // 连续长纸的宽高比逐页不同（CSS 里写死的 960/540 只对 PPT 那张纸成立）
      aspectRatio: (i) => {
        const { w, h } = this.app.painter.pageSize(i);
        return `${w} / ${h}`;
      },
      // 原样文档没有几何拾取，双向定位靠事件冒泡找 `<g>`
      onPage: this.app.painter.renderer === "jianpu"
        ? (svg) => {
          svg.addEventListener("click", (ev) => this._onSyncClick(ev));
          svg.addEventListener("dblclick", (ev) => this._onSyncDblClick(ev));
        }
        : (svg) => {
          svg.addEventListener("click", (e) => this.onPageClick(e));
          svg.addEventListener("dblclick", (e) => this._onSyncDblClick(e));
        },
    });
  }

  // ---------------- picking / selection ----------------
  /** 五线谱档的谱面点击：双向定位按 `<g>` 认（事件冒泡）；可视化编辑没接走就清掉旧的选中。 */
  private onPageClick(ev: MouseEvent): void {
    this._onSyncClick(ev);
    this.deselect();
    this.app.setStatus("");
  }

  /** 谱面被点击 → 代码区光标跳到对应原文。找不到对应条目就什么都不做
   *  （点在标题、小节线上都算找不到）。 */
  private _onSyncClick(ev: MouseEvent): boolean {
    if (this.app.mode !== "jp") return false;
    // 投影档记下点中的是哪一处（同一个源音每遍各画一次），谱面上增删版面断点按它认
    this.app._projHit = this.app.layoutMode === "expanded" ? this.app.painter.slotAt(hitThroughOverlay(ev) as Element | null) : null;
    const entry = this.app.syncView.entryAt(hitThroughOverlay(ev));
    const onNote = entry !== null && (entry.kind === "note" || entry.kind === "lyric" || entry.kind === "sustain");
    // 原样文档没有几何拾取：播放 / 暂停中点音符按同步条目跳过去，不进可视化编辑的选中
    if (onNote && this.app.painter.renderer === "jianpu" && this.app.playback.active) {
      this.app.playback.seekTo({ id: entry.id, pass: entry.verse !== null ? entry.verse + 1 : 1 });
      return true;
    }
    if (this.app.syncView.clicking(() => this.app.visual.pointer.handleClick(ev, entry))) return true;
    if (entry) this.app.syncView.scoreToCursor(entry);
    // 原样文档没有几何拾取（`onPageClick` 不走），起播点按命中的同步条目记：点歌词按段（第 n 段 = 第 n 遍）
    if (entry && this.app.painter.renderer === "jianpu" && (entry.kind === "note" || entry.kind === "lyric" || entry.kind === "sustain")) {
      this._selectedId = entry.id;
      this._selectedVerse = entry.verse !== null ? entry.verse + 1 : 1;
      this.app.playback.seekTo({ id: entry.id, pass: this._selectedVerse });
    }
    return false;
  }

  /** 五线谱 / 混排被点击：点中和弦就选中它（两层一起描蓝）、记为起播点，播放中直接跳过去。 */
  _onStaffClick(ev: MouseEvent): void {
    const target = hitThroughOverlay(ev);
    const id = this.app.painter.noteAt(target as Element | null);
    this.deselectStaff();
    this.deselect();
    // 文本格式：与简谱档同口径走可视化编辑（选中 / 光标 / 文字）；播放、暂停中点音符让给跳播
    if (this.app.visualEnabled() && !(id !== null && this.app.playback.active)) {
      if (id !== null) {
        this._selectedId = id;
        this._selectedVerse = 1;
        this.app.playback.seekTo({ id, pass: 1 });
      }
      const entry = this.app.syncView.entryAt(target);
      if (this.app.syncView.clicking(() => this.app.visual.pointer.handleClick(ev, entry))) return;
      if (entry) this.app.syncView.scoreToCursor(entry);
      return;
    }
    if (id === null) return;
    const els = this.app.painter.noteEls(id);
    for (const el of els) el.classList.add("selected");
    this._staffSelected = els;
    this._selectedId = id;
    this._selectedVerse = 1;
    this.app.playback.seekTo({ id, pass: 1 });
    // 文本格式：代码区光标跳到这个音的原文
    const span = this.app.syncView.index.spanOfNote(this.app.mixed._mixedToSrc.get(id) ?? -1);
    if (span && this.app.adapter.caps.textEditor) this.app.syncView.selectSpan(span);
  }

  deselectStaff(): void {
    for (const el of this._staffSelected) el.classList.remove("selected");
    this._staffSelected = [];
  }

  /** 谱面被双击 → 文字对象进插入模式（单击只选中，见 `VisualEditController.handleDoubleClick`）。
   *  浏览器先发两次 `click` 再发这一下，所以选中在前、进编辑在后。 */
  _onSyncDblClick(ev: MouseEvent): void {
    if (this.app.mode !== "jp" && this.app.mode !== "mixed") return;
    this.app.visual.pointer.handleDoubleClick(ev, this.app.syncView.entryAt(hitThroughOverlay(ev)));
  }

  deselect(): void {
    this._selectedId = null;
    this._selectedVerse = 0;
  }

  // ---------------- paging ----------------
  goToPage(i: number): void {
    const np = Math.max(0, Math.min(i, this.pageEls.length - 1));
    this.pageIndex = np;
    this.jumpUntil = performance.now() + 600;
    this.pageEls[np]?.scrollIntoView({ behavior: "smooth", block: "start" });
  }

  /** OmrHost：并排原图上点了某个音 → 排版稿里选中它（可视化编辑的选区；没有就只记起播点并点亮） */
  selectNote(id: ElementId): void {
    const span = this.app.syncView.index.spanOfNote(id);
    if (span && this.app.visualEnabled()) {
      this.app.visual.select(span.from, span.to);
      this.app.scorePane.focus({ preventScroll: true });
    }
    this._selectedId = this.app._playIdOf(id);
    this._selectedVerse = 1;
  }

  /** PlaybackHost：播到某个元素 → 谱面高亮 + 保证可见。
   *  高亮留在 App 而不进控制器：各排版器按 id 找音的办法不同，那属于「谁在画谱面」。 */
  highlightPlaying(id: ElementId | null, pass: number, occ = 0): void {
    if (this.app.mode === "recognize") {
      this.app.omr.hits.highlightPlaying(id);
      return;
    }
    const page = this.app.painter.highlight(id, pass, occ);
    if (id !== null && page !== null) {
      if (page !== this.pageIndex) this.pageIndex = page;
      // keep the sounding note visible (no-op when already in view)
      this.app.painter.entryEl(id, pass, occ)?.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }

  nextPage(): void {
    this.goToPage(this.pageIndex + 1);
  }
  prevPage(): void {
    this.goToPage(this.pageIndex - 1);
  }

  /** 清空谱面区与翻页/选中状态。 */
  clearPages(): void {
    this.app.scorePane.replaceChildren();
    this.pageEls = [];
  }

  /** 铺页（供识别核对视图复用同一条骨架）。 */
  renderPagesWith(
    count: number,
    svgOf: (i: number) => SVGSVGElement,
    opts: Parameters<PageView["_renderPagesWith"]>[2] = {},
  ): void {
    this._renderPagesWith(count, svgOf, opts);
  }
}
