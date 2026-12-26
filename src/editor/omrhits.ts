// 简谱识别结果叠在原图上时：元素与原文互相定位、点选、试听高亮、附近浮窗。
import { type RecognizedBeatIssue } from "../omr/beats";
import { locate } from "../model/edit";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { placed } from "../omr/types";
import { renderRowPopup, renderHeaderPopup } from "../omr";
import type { Binary, JpwMeta, RecognizedScore } from "../omr";
import type { ElementId, ScoreDoc } from "../model/doc";
import { harmonyPlacesOf } from "../omr/reproject";
import { pitchAt } from "./omrlinks";
import type { OmrController } from "./omrctl";

export const flatOrderCache = new WeakMap<RecognizedScore, number[]>();

/**
 * meta 序 → 框序。框（`omr/overlay.ts` 的 `data-i`）按 `flatten(rows[].nums)` 编号，即谱面**逐行**；
 * 模型（`omr/todoc.ts`）按声部建 part——声部 0 的各行、再声部 1 的各行……，`meta.ts` 按 part 序编号。
 * 单声部两者相同；四声部一个系统四行交错，不换算就整片对错框。
 */
export function flatOrder(score: RecognizedScore): number[] {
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

export class OmrHits {
  constructor(private readonly omr: OmrController) {}

  popupEl: HTMLDivElement | null = null;
  /** 小节时值自检报出的小节（识别完算一次，核对视图标红） */
  beatMarks: RecognizedBeatIssue[] = [];
  /** 元素 id ↔ 识别框序（按 doc 与 meta 身份缓存，见 idMapOf）。 */
  idMap: { doc: ScoreDoc; meta: JpwMeta; toI: Map<ElementId, number>; toId: ElementId[] } | null = null;
  /** 试听的竖直播放线（`rect.omr-playhead`，见 highlightPlaying）。 */
  playingEl: SVGRectElement | null = null;

  /** 这份结果有没有点选映射（123 / 文本谱 / Muse `.jcx` 产物有，`.jpwabc` / ABC 没有）。 */
  get hasMeta(): boolean {
    return this.omr.meta !== null;
  }

  /** 五线谱对照：和弦里每个音的命中框（`hitFor` 只给第一个音的）；不是五线谱会话返回 null */
  chordHits(id: ElementId): SVGGraphicsElement[] | null {
    if (!this.omr.staff.staffResult) return null;
    const pane = document.getElementById("score-pane");
    const ids = [...this.omr.staff.staffNoteOfOmr].filter(([, v]) => v.chord === id).map(([k]) => k);
    const els = ids.flatMap((o) => [...(pane?.querySelectorAll<SVGRectElement>(`.omr-hits rect[data-omr="${o}"]`) ?? [])]);
    const ins = pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="note"][data-id="${id}"]`);
    return ins ? [...els, ins] : els;
  }

  /** `verse`：歌词是第几段；和弦名是这个音的第几个和弦（`reproject.ts::harmonyPlacesOf` 的序），按它的落点对回源图的框。 */
  hitFor(kind: "note" | "lyric" | "chord", id: ElementId, verse = 0): SVGGraphicsElement | null {
    const pane = document.getElementById("score-pane");
    if (this.omr.staff.staffResult) {
      if (kind !== "note") return null;
      const omrId = this.omr.staff.staffIdOf.get(id);
      return omrId ? pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-omr="${omrId}"]`) ?? null
        : pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="note"][data-id="${id}"]`) ?? null;
    }
    const doc = this.omr.host.currentScoreDoc();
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
    if (this.omr.host.mode !== "recognize") return null;
    const svg = ev.target instanceof Element ? ev.target.closest<SVGSVGElement>("svg.omr-recognize") : null;
    const m = svg?.getScreenCTM();
    if (!svg || !m) return null;
    const p = new DOMPoint(ev.clientX, ev.clientY).matrixTransform(m.inverse());
    const res = this.omr.staff.staffResult;
    if (res) {
      const page = Number(svg.dataset.page ?? -1);
      const k = res.pages[page]?.scale ?? 1;
      const st = (res.pages[page]?.result.page.staves ?? []).find((s) => s.lineYs.length >= 5 &&
        p.y / k > s.lineYs[0]! - (s.lineYs[4]! - s.lineYs[0]!) / 2 && p.y / k < s.lineYs[4]! + (s.lineYs[4]! - s.lineYs[0]!) / 2);
      if (!st) return null;
      const half = ((st.lineYs[4]! - st.lineYs[0]!) / 8) * k;
      const top = (st.lineYs[0]! - half * 6 / k) * k;
      const bottom = (st.lineYs[4]! + half * 6 / k) * k;
      const doc = this.omr.host.currentScoreDoc();
      const cands = [...res.noteBoxes].filter(([id, b]) => b.page === page && this.omr.staff.staffNoteOfOmr.has(id) && (b.box.top + b.box.bottom) / 2 > top && (b.box.top + b.box.bottom) / 2 < bottom)
        .map(([id, b]) => ({ id, b, cx: (b.box.left + b.box.right) / 2, cy: (b.box.top + b.box.bottom) / 2, ...this.omr.staff.staffNoteOfOmr.get(id)! }));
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
    const score = this.omr.shown?.score ?? this.omr.score;
    const map = this.idMapOf(this.omr.host.currentScoreDoc());
    if (!score || !map) return null;
    let i0 = 0;
    for (const row of score.rows) {
      const n = row.nums.length;
      if (p.y >= row.topY && p.y <= row.bottomY) {
        const ids = row.nums.map((num, j) => ({ cx: num.bbox.x + num.bbox.w / 2, id: placed(num) ? map.toId[i0 + j] : undefined })).filter((x): x is { cx: number; id: ElementId } => x.id !== undefined);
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
    if (!this.omr.staff.staffResult) return null;
    return document.getElementById("score-pane")?.querySelector<SVGRectElement>(`.omr-hits rect[data-kind="barline"][data-measure="${mi}"]`) ?? null;
  }

  /** 页眉命中框（标题、著作者），按字对上索引里的页眉条目（同 `App._bindHeader`）。 */
  headerHits(): { el: SVGGraphicsElement; text: string; role: "text" }[] {
    const pane = document.getElementById("score-pane");
    const out: { el: SVGGraphicsElement; text: string; role: "text" }[] = [];
    for (const r of pane?.querySelectorAll<SVGRectElement>('.omr-hits rect[data-kind="title"], .omr-hits rect[data-kind="author"]') ?? []) {
      const text = r.getAttribute("data-kind") === "title" ? (this.omr.score?.title ?? "") : (r.getAttribute("data-text") ?? "");
      out.push({ el: r, text, role: "text" });
    }
    return out;
  }

  /** 元素所在谱行的竖向范围（源图像素 = 核对 SVG 的用户坐标）：插入光标照这一行的高度画。 */
  rowBand(id: ElementId): { svg: SVGSVGElement; y: number; h: number } | null {
    const score = this.omr.score;
    const el = this.hitFor("note", id);
    if (this.omr.staff.staffResult) return el ? this.omr.staff.staffBand(id, el) : null;
    const svg = el?.ownerSVGElement;
    if (!score || !el || !svg) return null;
    const i = this.idMapOf(this.omr.host.currentScoreDoc())?.toI.get(id);
    const row = i !== undefined ? score.rows[this.rowIndexOfFlat(i)] : this.omr.shown?.inserted.find((x) => x.id === id) && score.rows[this.omr.shown.inserted.find((x) => x.id === id)!.row];
    if (!row) return null;
    const pad = (row.bottomY - row.topY) * 0.15;
    return { svg, y: row.topY - pad, h: row.bottomY - row.topY + pad * 2 };
  }

  /** 识别 SVG 交互：点选命中对象→选中对应代码；悬停高亮；floating 视图弹行/页眉浮窗。 */
  wireInteraction(svg: SVGSVGElement, wrap: HTMLDivElement): void {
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
      if (this.omr.host.visualEnabled()) {
        const r0 = hitOf(e.target);
        const i0 = r0?.getAttribute("data-kind") === "note" ? r0.getAttribute("data-i") : null;
        if (i0 !== null && i0 !== undefined && this.omr.host.playbackActive()) {
          const id = this.idOfNote(Number(i0));
          if (id !== undefined) this.omr.host.seekPlayback({ id, pass: 1 });
          return;
        }
        this.omr.host.visualClick(e);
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
        if (id !== undefined) this.omr.host.seekPlayback({ id, pass: 1 });
      }
    });

    svg.addEventListener("dblclick", (e) => {
      if (this.omr.host.visualEnabled()) this.omr.host.visualDblClick(e);
    });
    svg.addEventListener("mousemove", (e) => {
      const r = hitOf(e.target);
      setHover(r);
      if (this.omr.view === "floating") this.updateFloatingPopup(r, wrap);
    });
    svg.addEventListener("mouseleave", () => {
      setHover(null);
      if (this.omr.view === "floating") this.hidePopup();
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
  idMapOf(doc: ScoreDoc | null): { toI: Map<ElementId, number>; toId: ElementId[] } | null {
    const meta = this.omr.meta;
    if (!doc || !meta || !this.omr.score) return null;
    if (this.idMap?.doc === doc && this.idMap.meta === meta) return this.idMap;
    const toFlat = flatOrder(this.omr.score);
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
    return this.idMapOf(this.omr.host.currentScoreDoc())?.toId[i];
  }

  /** 框序 → meta 序（点选定位查 `noteRanges` / `lyricRanges` 用）。 */
  metaIndex(i: number): number {
    if (!this.omr.score) return i;
    const k = flatOrder(this.omr.score).indexOf(i);
    return k < 0 ? i : k;
  }

  /**
   * 播到某个元素：同五线谱（`layout/playhead.ts`），放一条竖直播放线——横向取这个音的识别框，
   * 纵向贯穿它所在的系统（多声部是连谱号括起的几行，连同夹在中间的歌词带；单声部就是这一行）。null = 撤掉。
   * 这份谱里对不上框的音（没有 meta 的格式）不挪，留在上一处。
   */
  highlightPlaying(id: ElementId | null): void {
    if (this.omr.staff.staffResult) {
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
    const score = this.omr.score;
    const i = score ? this.idMapOf(this.omr.host.currentScoreDoc())?.toI.get(id) : undefined;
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
  rangeOfHit(r: SVGRectElement): { from: number; to: number } | null {
    const meta = this.omr.meta;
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
    const view = this.omr.host.view;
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
    if (!this.omr.bin || !this.omr.score) { this.hidePopup(); return; }
    // 停在音符/歌词间隙（无命中）时保持当前浮窗，不隐藏——否则同 system 内移动光标会反复隐现闪烁。
    // 真正离开谱面由 svg 的 mouseleave 负责隐藏。
    if (!r) return;
    const bin = this.omr.bin, score = this.omr.score;
    const kind = r.getAttribute("data-kind");
    let key: string;
    let r2: { svg: SVGSVGElement; srcTop: number; srcBottom: number };
    if (kind === "title" || kind === "author") {
      key = "header";
      r2 = renderHeaderPopup(bin, score);
    } else {
      const i = Number(r.getAttribute("data-i"));
      const id = r.getAttribute("data-id");
      const ri = id !== null ? (this.omr.shown?.inserted.find((x) => String(x.id) === id)?.row ?? 0) : this.rowIndexOfFlat(i);
      key = "row" + ri;
      r2 = renderRowPopup(bin, this.omr.shown?.score ?? score, ri, this.omr.shown ?? undefined);
    }
    // 同一行/页眉不重复重建（改过谱就换一份 key，重画）
    key += `@${this.omr.renderSeq}`;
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

  hidePopup(): void {
    if (this.popupEl) { this.popupEl.style.display = "none"; delete this.popupEl.dataset.key; }
  }

  /** flatten 音符下标 → 所属行下标。 */
  rowIndexOfFlat(i: number): number {
    if (!this.omr.score) return 0;
    let acc = 0;
    for (let ri = 0; ri < this.omr.score.rows.length; ri++) {
      const n = this.omr.score.rows[ri].nums.length;
      if (i < acc + n) return ri;
      acc += n;
    }
    return this.omr.score.rows.length - 1;
  }
}
