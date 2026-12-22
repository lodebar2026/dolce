// 谱面上的鼠标与触摸：点中的是哪个元素（音头、附点、减时线、小节线……）、框选、拖动挂件。
import type { ElementId } from "../../model/doc";
import type { SyncEntry } from "../sync";
import { insertToken, isError, retargetToken, noteSpans } from "./ops";
import { pitchAt } from "../omrlinks";
import { insertAtSourceModel, moveSelected } from "./modelops";
import { type Box, charIndexAt, clientBoxOf, clearDragHints, drawDragHint, hitThroughOverlay } from "./overlay";
import { t as tr } from "../../i18n";
import { textsOf } from "./xmltext";
import type { VisualEditController } from "./controller";
import { isText, isChordName, textShift, thin } from "./entries";

export class PointerInput {
  constructor(private readonly ctl: VisualEditController) {}

  /** 刚框选完：浏览器随后补发的那一下 `click` 不能再当单击（会把框出来的选区换成插入光标） */
  private swallowClick = false;
  /** Alt+点击单独选中的和弦音（从低到高第几个）；`sel` 是选中时的选区，选区一动就作废 */
  private pickedNote: { id: ElementId; index: number; from: number; to: number } | null = null;

  // ---------------- 点击 ----------------

  /** 谱面上的点击。处理了返回 true（App 就不再走音符点选那条路）。 */
  handleClick(ev: MouseEvent, entry: SyncEntry | null): boolean {
    if (!this.ctl.host.visualEnabled()) return false;
    if (this.swallowClick) {
      this.swallowClick = false;
      return true;
    }
    // 五线谱引擎：点六线谱上的品位进六线谱输入，点五线谱上的音退出（简谱档的六线谱行不挂点选，用 Shift+T）
    if (entry?.kind === "note" && this.ctl.host.surfaceKind() === "staff") {
      const onTab = ev.target instanceof Element && !!ev.target.closest(".tab-chord");
      if (onTab !== this.ctl.tab.tabFocus && (!onTab || this.ctl.tab.stringedId(entry.id))) {
        this.ctl.tab.tabFocus = onTab;
        this.ctl.host.setStatus(tr(onTab ? "ve.tabFocusOn" : "ve.tabFocusOff"));
      }
    }
    // Alt+点击和弦里的某个符头（五线谱）：单独选中这一个音（Delete 只删它）
    if (ev.altKey && entry?.kind === "note" && this.ctl.host.surfaceKind() === "staff" && this.pickChordNote(entry, ev.clientY)) return true;
    // Alt+点原图上没有东西的地方（识别核对）：在那儿补一个漏识的音 / 小节线（PhotoScore 的 Alt+点复制选中的那一样）
    if (ev.altKey && !entry) {
      const sp = this.ctl.host.sourcePoint?.(ev);
      // 五线谱有 Rust 会话：回原图开窗找头补音（会话 `insert`）；已有的改动放不回重建的谱上时照普通插音走，什么都不丢
      if (this.ctl.host.staffInsertAt?.(ev, () => { if (sp) this.insertAtSource(sp); })) return true;
      if (sp) return this.insertAtSource(sp);
    }
    // 点在换行符号上：选中它
    const t = ev.target instanceof Element ? ev.target.closest(".vis-break") : null;
    const brk = t ? this.ctl.overlay.breakEls.get(t) : undefined;
    if (brk) {
      if (brk.span) {
        this.ctl.select(brk.span.from, brk.span.to);
        return true;
      }
      const nl = this.ctl.breaks.newlineOf(brk);
      if (nl !== null && this.ctl.host.editDialect()?.lyricBlockByCodeLine) {
        // ABC：换行就是代码行末那个换行符，选中它
        this.ctl.select(nl, nl + 1);
        return true;
      }
      // 文本谱：另起一行 `Q:`，原文里没有符号。光标落在行末，另记「点中了这处换行」
      const at = nl ?? this.ctl.host.view.state.selection.main.head;
      this.ctl.select(at, at);
      this.ctl.breaks.pickedBreak = { after: brk.after, sel: at };
      this.ctl.host.setStatus(tr("vis.fanqieBreakSelected"));
      this.ctl.refresh();
      return true;
    }
    // 点在音符下方的减时线上：选中 token 里那串减时线。**要赶在文字分支之前**——
    // 减时线与歌词行挨得极近（歌词第一个字的顶就在音头外框下缘），落在减时线带里的点算减时线
    const jianpu = this.ctl.host.surfaceKind() === "jianpu";
    if (!ev.shiftKey && jianpu) {
      const beams = this.beamAtPoint(ev.clientX, ev.clientY);
      if (beams) {
        this.ctl.select(beams.from, beams.to);
        return true;
      }
    }
    // 点在文字上（歌词、页眉）：**单击只选中**这个文字对象（整段罩上方块，焦点留在谱面），
    // 双击才进插入模式改字（`handleDoubleClick`）——与 Sibelius 一路的手感一致
    if (entry && isText(entry)) {
      this.ctl.select(entry.from, entry.to);
      return true;
    }
    // 点在附点上（附点很小，四周放宽几像素）：只选中附点
    if (!ev.shiftKey && jianpu) {
      const dot = this.dotAtPoint(ev.clientX, ev.clientY, entry);
      if (dot) {
        this.ctl.select(dot.from, dot.to);
        return true;
      }
    }
    if (entry) {
      // Shift+点击：从原来的选区扩到这个元素
      if (ev.shiftKey) {
        const sel = this.ctl.host.view.state.selection.main;
        const span = this.ctl.spanOfEntry(entry);
        this.ctl.select(Math.min(sel.from, span.from), Math.max(sel.to, span.to));
        return true;
      }
      // 点中的是写在 token 里的增时线（`.jpwabc` 的 `5---`）画出来的那一格：选 token 里对应的那个 `-`
      const inline = this.inlineSustainAt(entry, ev.target);
      if (inline) {
        this.ctl.select(inline.from, inline.to);
        return true;
      }
      // 点音符：只选中音头（升降号、唱名、八度点），不带减时线、附点
      if (entry.kind === "note") {
        const span = this.ctl.noteSel(entry);
        this.ctl.select(span.from, span.to);
        return true;
      }
      // 点小节线、增时线、弧：选中它自己（都有自己的 `<g>`，框罩的就是它本身）
      if (entry.kind === "barline" || entry.kind === "sustain" || (entry.kind === "mark" && entry.markKind === "slur")) {
        this.ctl.select(entry.from, entry.to);
        return true;
      }
      return false; // 其余（歌词、记号）：App 的双向定位照旧
    }
    // 点空了：先看是不是差一点点没点中细线（小节线、增时线画出来只有一两像素厚）
    const near = this.thinAtPoint(ev.clientX, ev.clientY);
    if (near) {
      this.ctl.select(near.from, near.to);
      return true;
    }
    // 点在空白处：找同一行里离得最近的元素，光标落到它前面或后面（插入模式）
    const caret = this.caretAtPoint(ev.clientX, ev.clientY);
    if (caret !== null) {
      this.ctl.select(caret, caret);
      return true;
    }
    return false;
  }

  /** 点在空白处（`caretAtPoint` 那一行的最近元素）所在的那一小节：从上一条小节线（或换行）之后的第一个元素到下一条小节线之前的最后一个。 */
  private selectMeasureAt(cx: number, cy: number): boolean {
    const caret = this.caretAtPoint(cx, cy);
    if (caret === null) return false;
    const nav = this.ctl.nav.navigable();
    const i = nav.findIndex((e) => e.from >= caret);
    const at = i < 0 ? nav.length - 1 : i;
    // 光标落在小节线前面：那是前一小节的尾巴，往回认
    const pivot = nav[at]?.kind === "barline" || nav[at]?.kind === "break" || i < 0 ? at - 1 : at;
    const isEdge = (e: SyncEntry | undefined): boolean => !e || e.kind === "barline" || e.kind === "break";
    if (isEdge(nav[pivot])) return false;
    let a = pivot;
    while (!isEdge(nav[a - 1])) a--;
    let b = pivot;
    while (!isEdge(nav[b + 1])) b++;
    this.ctl.select(nav[a]!.from, this.ctl.groupEnd(nav[b]!));
    return true;
  }

  /** Alt+点击单独选中的和弦音；选区挪开了就作废。 */
  pickedChordNote(): { id: ElementId; index: number } | null {
    const p = this.pickedNote;
    const sel = this.ctl.host.view.state.selection.main;
    if (!p || sel.from !== p.from || sel.to !== p.to) return null;
    return { id: p.id, index: p.index };
  }

  /** 和弦组里的各个符头（SMuFL 符头区 U+E0A0–E0FF 的字），按纵坐标从下到上（= 音从低到高）。
   *  纵坐标取字的**基线**在屏幕上的位置：SMuFL 符头的墨心就在基线上，而 `getBoundingClientRect` 给的是整行字体盒（CLAUDE.md 那条）。 */
  noteheadsOf(entry: SyncEntry): { el: SVGTextElement; y: number }[] {
    const el = this.ctl.host.entryEl(entry);
    if (!el) return [];
    return [...el.querySelectorAll("text")]
      .filter((t) => {
        const c = t.textContent?.codePointAt(0) ?? 0;
        return c >= 0xe0a0 && c <= 0xe0ff;
      })
      .map((t) => ({ el: t, y: t.getScreenCTM() ? new DOMPoint(0, 0).matrixTransform(t.getScreenCTM()!).y : 0 }))
      .sort((a, b) => b.y - a.y);
  }

  /** 单独选中和弦 `id` 里从低到高第 `index` 个音 */
  pickNote(id: ElementId, index: number): void {
    const span = this.ctl.host.sync.spanOfNote(id);
    if (!span) return;
    this.pickedNote = { id, index, from: span.from, to: span.to };
    this.ctl.select(span.from, span.to);
  }

  private pickChordNote(entry: SyncEntry, cy: number): boolean {
    const heads = this.noteheadsOf(entry);
    if (heads.length < 2) return false;
    let k = 0;
    let best = Infinity;
    heads.forEach((h, i) => {
      const d = Math.abs(h.y - cy);
      if (d < best) (best = d), (k = i);
    });
    this.pickNote(entry.id, k);
    this.ctl.host.setStatus(tr("ve.chordNotePicked", { n: k + 1 }));
    return true;
  }

  /**
   * 框选：鼠标**从空白处**按下拖动超过 4px 才开框（4px 内仍是单击，照旧落插入光标）；从音符、文字上起拖不开框。
   * 松开时框里（元素框中心落在框内）的第一个到最后一个元素按原文顺序整段选中——选区只有一段，与代码区同一份。
   * 触屏不开（拖动是平移）。
   */
  attachMarquee(pane: HTMLElement): void {
    let start: { x: number; y: number; id: number } | null = null;
    let box: HTMLDivElement | null = null;
    const rectOf = (x: number, y: number): { l: number; t: number; r: number; b: number } =>
      ({ l: Math.min(start!.x, x), t: Math.min(start!.y, y), r: Math.max(start!.x, x), b: Math.max(start!.y, y) });
    pane.addEventListener("pointerdown", (ev) => {
      if (ev.pointerType !== "mouse" || ev.button !== 0 || ev.shiftKey || !this.ctl.host.visualEnabled()) return;
      const t = hitThroughOverlay(ev);
      if (!(t instanceof Element) || !t.closest("svg.score-page, svg.omr-recognize")) return;
      if (this.ctl.host.entryAtTarget(t) || t.closest(".vis-break")) return;
      start = { x: ev.clientX, y: ev.clientY, id: ev.pointerId };
    });
    pane.addEventListener("pointermove", (ev) => {
      if (!start || ev.pointerId !== start.id) return;
      if (!box && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) < 4) return;
      if (!box) {
        box = document.createElement("div");
        box.className = "vis-marquee";
        document.body.appendChild(box);
        pane.setPointerCapture(ev.pointerId);
      }
      const r = rectOf(ev.clientX, ev.clientY);
      Object.assign(box.style, { left: `${r.l}px`, top: `${r.t}px`, width: `${r.r - r.l}px`, height: `${r.b - r.t}px` });
    });
    const end = (ev: PointerEvent): void => {
      if (!start || ev.pointerId !== start.id) return;
      const dragged = box !== null;
      const r = rectOf(ev.clientX, ev.clientY);
      box?.remove();
      box = null;
      start = null;
      if (!dragged) return;
      this.swallowClick = true;
      setTimeout(() => (this.swallowClick = false), 0); // 松开在别处时不会补发 click，别让标志留到下一次
      const inside = this.ctl.nav.navigable().filter((e) => {
        if (e.kind === "break") return false;
        const el = this.ctl.overlay.geom.elOf(e);
        const b = clientBoxOf(el);
        if (!b || (b.width === 0 && b.height === 0)) return false;
        const cx = (b.left + b.right) / 2;
        const cy = (b.top + b.bottom) / 2;
        return cx >= r.l && cx <= r.r && cy >= r.t && cy <= r.b;
      });
      if (inside.length === 0) return;
      this.ctl.select(inside[0]!.from, this.ctl.groupEnd(inside[inside.length - 1]!));
      this.ctl.host.scorePane.focus({ preventScroll: true });
    };
    pane.addEventListener("pointerup", end);
    pane.addEventListener("pointercancel", end);
  }

  /**
   * 拖动挂件（识谱软件 PhotoScore / Audiveris 那样）：在**已选中**的力度、文字、和弦名、歌词字、圆滑线（按下处离哪一端近就拖哪一端）上按下，
   * 移过 4px 起拖；拖动中离指针最近的那个音描框、从挂件拉一条虚线过去，松手按「隔了几个音」走一次挪动（与 Alt+←/→ 同一个动作，一步撤销）。
   * 从空白按下仍是框选、在没选中的东西上按下仍是点选，三者不冲突；触屏不开（拖动是平移）。
   */
  attachDrag(pane: HTMLElement): void {
    type Drag = { id: number; x: number; y: number; entry: SyncEntry; which: "both" | "start" | "end"; anchor: ElementId; from: { svg: SVGSVGElement; x: number; y: number } | null; target: SyncEntry | null; moving: boolean };
    let drag: Drag | null = null;
    // 文本格式的装饰（`!mf!`、`!fermata!` 写在音前面）也能搬；MusicXML 的奏法装饰长在音符上，不挪
    const movable = (e: SyncEntry): boolean => e.kind === "lyric" ||
      (e.kind === "mark" && (e.markKind === "slur" || e.markKind === "dynamic" || e.markKind === "annotation" || e.markKind === "harmony" || e.markKind === "dir" ||
        (e.markKind === "deco" && !this.ctl.host.modelEditing())));
    const center = (b: Box): { x: number; y: number } => ({ x: b.x + b.w / 2, y: b.y + b.h / 2 });
    const toSvg = (svg: SVGSVGElement, x: number, y: number): { x: number; y: number } | null => {
      const m = svg.getScreenCTM();
      if (!m) return null;
      const p = new DOMPoint(x, y).matrixTransform(m.inverse());
      return { x: p.x, y: p.y };
    };
    /** 指针下离得最近的音（同一页；纵向差出一个音的高度以外加重罚，免得挂到别的谱行） */
    const nearest = (cx: number, cy: number): { e: SyncEntry; svg: SVGSVGElement; box: Box } | null => {
      const under = document.elementFromPoint(cx, cy)?.closest<SVGSVGElement>("svg.score-page, svg.omr-recognize");
      if (!under) return null;
      const p = toSvg(under, cx, cy);
      if (!p) return null;
      let best: { e: SyncEntry; svg: SVGSVGElement; box: Box } | null = null;
      let bd = Infinity;
      for (const e of this.ctl.host.sync.ordered()) {
        if (e.kind !== "note") continue;
        const b = this.ctl.overlay.geom.boxOf(e);
        if (!b || b.svg !== under) continue;
        const c = center(b.box);
        const d = Math.abs(c.x - p.x) + 3 * Math.max(0, Math.abs(c.y - p.y) - b.box.h);
        if (d < bd) (bd = d), (best = { e, ...b });
      }
      return best;
    };
    pane.addEventListener("pointerdown", (ev) => {
      if (ev.pointerType !== "mouse" || ev.button !== 0 || ev.shiftKey || ev.altKey || !this.ctl.host.visualEnabled()) return;
      const sel = this.ctl.host.view.state.selection.main;
      if (sel.empty) return;
      // 按在选中那一样的框里（略放宽）就算按住了它：细线（弧）不好按准，与别的记号叠在一起时也以选中的为准
      let e = this.ctl.host.entryAtTarget(hitThroughOverlay(ev));
      const cur = this.ctl.host.sync.ordered().find((x) => x.from === sel.from && x.to === sel.to && movable(x));
      if (cur && e !== cur) {
        const r = clientBoxOf(cur.kind === "mark" && cur.markKind === "slur" ? this.ctl.host.slurEl(cur) : null) ?? clientBoxOf(this.ctl.overlay.geom.elOf(cur));
        const pad = r ? Math.max(r.height, 6) * 0.3 : 0;
        if (r && ev.clientX >= r.left - pad && ev.clientX <= r.right + pad && ev.clientY >= r.top - pad && ev.clientY <= r.bottom + pad) e = cur;
      }
      if (!e || !movable(e)) return;
      const picked = (e.from === sel.from && e.to === sel.to) || (!!e.pair && e.pair.from === sel.from && e.pair.to === sel.to);
      if (!picked) return;
      let which: Drag["which"] = "both";
      let anchor = e.id;
      if (e.kind === "mark" && e.markKind === "slur" && e.end !== undefined) {
        // 按在弧的右半边拖终点、左半边拖起点（短弧两头的音挨得近，按离哪个音近判会判反）
        const r = clientBoxOf(this.ctl.host.slurEl(e) ?? this.ctl.overlay.geom.elOf(e));
        which = !r || ev.clientX >= r.left + r.width / 2 ? "end" : "start";
        anchor = which === "end" ? e.end : e.id;
      }
      ev.stopImmediatePropagation();
      const own = this.ctl.overlay.geom.boxOf(e);
      drag = { id: ev.pointerId, x: ev.clientX, y: ev.clientY, entry: e, which, anchor, from: own ? { svg: own.svg, ...center(own.box) } : null, target: null, moving: false };
    });
    pane.addEventListener("pointermove", (ev) => {
      if (!drag || ev.pointerId !== drag.id) return;
      if (!drag.moving && Math.hypot(ev.clientX - drag.x, ev.clientY - drag.y) < 4) return;
      if (!drag.moving) {
        drag.moving = true;
        try {
          pane.setPointerCapture(ev.pointerId);
        } catch {
          // 指针已经松开（合成事件、窗口外松手）：不抓也照样能拖完
        }
      }
      const n = nearest(ev.clientX, ev.clientY);
      drag.target = n?.e ?? null;
      if (n) {
        const from = drag.from && drag.from.svg === n.svg ? drag.from : toSvg(n.svg, drag.x, drag.y) ?? center(n.box);
        drawDragHint(n.svg, from, n.box);
      } else clearDragHints();
    });
    const end = (ev: PointerEvent): void => {
      if (!drag || ev.pointerId !== drag.id) return;
      const d = drag;
      drag = null;
      clearDragHints();
      if (!d.moving) return;
      this.swallowClick = true;
      setTimeout(() => (this.swallowClick = false), 0);
      if (!d.target || ev.type === "pointercancel") return;
      let delta = this.ctl.nav.voiceSteps(d.anchor, d.target.id, d.entry);
      if (delta === null) {
        this.ctl.host.setStatus(tr("ve.dragSameVoice"));
        return;
      }
      // 挂在小节末（最后一个音之后）的：拖到第 n 个音前，往前（含那最后一个音）要多算一格，与键盘的 Alt+← 口径对上
      if (d.entry.dirEnd && delta <= 0) delta -= 1;
      if (delta === 0) return;
      this.ctl.host.scorePane.focus({ preventScroll: true });
      if (this.ctl.host.modelEditing()) moveSelected(this.ctl.modelCtx, delta, false, d.which);
      else this.ctl.moveText(delta, false, d.which);
    };
    pane.addEventListener("pointerup", end);
    pane.addEventListener("pointercancel", end);
  }

  /**
   * Alt+点原图补漏识：选中的是小节线就在那儿补一条小节线（拆小节）；否则补一个音——五线谱音高按点的位置、时值照选中的音，
   * 简谱照抄选中的那个音的原文（没选中音时说明一下）。插完选中新音（编辑模式），接着 ↑↓、数字键改。
   */
  private insertAtSource(sp: { after: ElementId | null; before: ElementId | null; pitch?: { step: "A" | "B" | "C" | "D" | "E" | "F" | "G"; octave: number } }): boolean {
    const sync = this.ctl.host.sync;
    const sel = this.ctl.host.view.state.selection.main;
    const picked = sync.ordered().find((e) => e.from === sel.from && e.to === sel.to);
    const after = sp.after !== null ? sync.ordered().find((e) => e.kind === "note" && e.id === sp.after) : undefined;
    const before = sp.before !== null ? sync.ordered().find((e) => e.kind === "note" && e.id === sp.before) : undefined;
    this.ctl.host.scorePane.focus({ preventScroll: true });
    if (picked?.kind === "barline") {
      if (!after) return this.ctl.status(tr("ve.cantInsert"));
      const at = this.ctl.groupEnd(after);
      this.ctl.select(at, at);
      return this.ctl.runById("bar.insert");
    }
    if (this.ctl.host.modelEditing()) {
      if (!sp.pitch) return this.ctl.status(tr("ve.cantInsert"));
      return insertAtSourceModel(this.ctl.modelCtx, { after: sp.after, before: sp.before }, sp.pitch);
    }
    const c = this.ctl.editCtx();
    if (!c) return true;
    const ref = this.ctl.selectedEntries().find((e) => e.kind === "note");
    if (!ref) return this.ctl.status(tr("ve.altClickNeedsNote"));
    // 照抄选中的音（连同它的增时线）：简谱的音高从位置推不出来，PhotoScore 的 Alt+点也是复制选中的那一样。
    // 五线谱识别的对照（原文换成了 ABC / 123）给了音高：音头改成点的那个音高，时值照抄
    let tok = c.state.doc.sliceString(ref.from, this.ctl.groupEnd(ref));
    const pos = after ? this.ctl.groupEnd(after) : before ? before.from : null;
    if (pos === null) return this.ctl.status(tr("ve.cantInsert"));
    const doc = this.ctl.host.syncDoc();
    const refPitch = sp.pitch && doc ? pitchAt(doc, ref.id) : undefined;
    if (sp.pitch && refPitch) {
      const head = retargetToken(c, ref.from, c.state.doc.sliceString(ref.from, ref.to), refPitch, sp.pitch);
      if (typeof head !== "string") return this.ctl.status(head.error);
      tok = head + tok.slice(ref.to - ref.from);
    }
    const out = insertToken(c, pos, tok);
    if (isError(out)) return this.ctl.apply(out);
    // 选中刚补的那个音（跳过前面补的空格；补丁就这一处，落点就是 `pos`）
    const lead = /^\s*/.exec(out.changes[0]!.insert)?.[0].length ?? 0;
    return this.ctl.apply({ ...out, anchor: pos + lead, head: pos + lead + (tok.length - (this.ctl.groupEnd(ref) - ref.to)) });
  }

  /** 谱面上的双击：文字对象由此进插入模式——光标落在原文里点中的那个字前后，焦点交给代码区，
   *  接着打字就是改原文（谱面焦点下数字键是插音符，不能留在谱面上）。处理了返回 true。
   *
   *  浏览器先发两次 `click` 再发 `dblclick`：第一下已经把这个文字对象选中了，这里再覆盖成插入光标，
   *  所以不必自己做点击计时。 */
  handleDoubleClick(ev: MouseEvent, entry: SyncEntry | null): boolean {
    if (!this.ctl.host.visualEnabled()) return false;
    // 双击小节里的空白：选中整小节（第一下 click 已落了插入光标，这里覆盖成选区；双击音符不做事）
    if (!entry) return this.selectMeasureAt(ev.clientX, ev.clientY);
    if (!isText(entry) && !isChordName(entry)) return false;
    // 看不到源码（`.musicxml` 没有，别的格式是收起了）：就地弹输入框改字
    if (this.ctl.host.modelEditing()) {
      if (!isText(entry)) return false;
      this.ctl.entry.editTextInline(entry);
      return true;
    }
    if (!this.ctl.host.codeVisible()) return this.ctl.entry.editInPlace(entry);
    const at = this.textCaretAt(entry, ev.clientX, ev.clientY);
    // 先置上改字会话再挪焦点：谱面失焦那次重画要认得出这是改字（字里照画光标），最后按新状态再画一遍
    this.ctl.entry.textEditing = true;
    this.ctl.select(at, at);
    this.ctl.host.view.focus();
    this.ctl.refresh();
    return true;
  }

  /** 点在文字条目的哪个字前后 → 原文偏移。字对不上（`♭B` 对 `bB`、叠排的拍号）时按点在那一项的左半还是右半落到字段两端。 */
  private textCaretAt(e: SyncEntry, cx: number, cy: number): number {
    const src = this.ctl.host.view.state.doc.sliceString(e.from, e.to);
    let best: SVGTextElement | null = null;
    let bestD = Infinity;
    for (const el of this.ctl.host.textEls(e)) {
      for (const t of textsOf(el)) {
        const r = t.getBoundingClientRect();
        const d = Math.max(0, r.left - cx, cx - r.right) + Math.max(0, r.top - cy, cy - r.bottom);
        if (d < bestD) {
          bestD = d;
          best = t;
        }
      }
    }
    if (!best) return e.to;
    const disp = best.textContent ?? "";
    const i = charIndexAt(best, cx, cy);
    const shift = textShift(disp, src);
    if (shift === null) return i <= disp.length / 2 ? e.from : e.to;
    return e.from + Math.max(0, Math.min(src.length, i + shift));
  }

  /** 点击点落在哪条小节线 / 增时线**附近**（它们画出来只有一两像素厚，正中很难点）。
   *  只在点空了的时候才问它——落在音符上的点击照旧归音符，不抢。 */
  private thinAtPoint(cx: number, cy: number): SyncEntry | null {
    const PAD = 5; // 屏幕像素
    let best: { e: SyncEntry; d: number } | null = null;
    for (const e of this.ctl.host.sync.ordered()) {
      if (!thin(e)) continue;
      // 只认它自己的 `<g>`：取不到时 `elOf` 会退回宿主音符，那个框大得会乱抢点击
      const el = this.ctl.overlay.geom.ownEl(e);
      if (!el) continue;
      const r = clientBoxOf(el);
      if (!r) continue;
      const dx = Math.max(0, r.left - cx, cx - r.right);
      const dy = Math.max(0, r.top - cy, cy - r.bottom);
      if (dx > PAD || dy > PAD) continue;
      if (!best || dx + dy < best.d) best = { e, d: dx + dy };
    }
    return best?.e ?? null;
  }

  /** 点击点落在哪个音符的附点上（先看点中的那个音符，再看同一带里别的音符）；返回附点的原文区间。 */
  private dotAtPoint(cx: number, cy: number, entry: SyncEntry | null): { from: number; to: number } | null {
    const c = this.ctl.editCtx(true);
    if (!c) return null;
    const notes = entry?.kind === "note" ? [entry] : [];
    for (const e of this.ctl.nav.navigable()) if (e.kind === "note" && e !== entry) notes.push(e);
    for (const e of notes) {
      const els = this.ctl.host.augDotEls(e.id);
      if (els.length === 0) continue;
      const hit = els.some((el) => {
        const r = clientBoxOf(el);
        if (!r) return false;
        const pad = Math.max(4, r.height);
        return cx >= r.left - pad && cx <= r.right + pad && cy >= r.top - pad && cy <= r.bottom + pad;
      });
      if (!hit) continue;
      const dots = noteSpans(c, e).dots;
      if (dots) return dots;
    }
    return null;
  }

  /** 点击点落在哪个音符的减时线上（音头正下方那一条带）。
   *
   *  减时线在模型里不是对象（时值的派生量，见 `docs/模块/模型.md`），谱面上也没有独立 `<g>`，
   *  所以照附点那套按几何认：认出来选中的是 token 里那串减时线符号（`_` / 文本谱的 `/`）。 */
  private beamAtPoint(cx: number, cy: number): { from: number; to: number } | null {
    const c = this.ctl.editCtx(true);
    if (!c) return null;
    for (const e of this.ctl.nav.navigable()) {
      if (e.kind !== "note") continue;
      const beams = noteSpans(c, e).beams;
      if (!beams) continue;
      const el = this.ctl.host.entryEl(e);
      // 量的是**音头那个数字**（`<g>` 里第一个子项，同 `musicBox` 的锚），不是整个音符格——
      // 格子是连歌词一起算的，下缘会落到歌词底下去
      const digit = el?.firstElementChild ?? el;
      if (!digit) continue;
      const r = digit.getBoundingClientRect();
      if (r.height <= 0) continue;
      // 减时线紧贴数字下缘：旧简谱引擎画在外框下缘**略上方**（字形墨迹之下、外框之内），
      // 原样文档画在下缘之下。带子按字高取比例罩住这两处，**不能再往下伸**——
      // 歌词行紧接着就从下缘起头（实测第一个字的顶就在下缘 ±0），伸过去就把歌词的点击抢了
      if (cx < r.left - 3 || cx > r.right + 3) continue;
      if (cy < r.bottom - r.height * 0.35 || cy > r.bottom + r.height * 0.4) continue;
      return beams;
    }
    return null;
  }

  /** 点中的是不是某个音符**写在 token 里**的增时线（`.jpwabc`）画出来的那一格；是就给出那个 `-` 的区间。
   *
   *  这种增时线在模型里没有自己的对象（写在音符 token 里），谱面上却各画一格——
   *  点中第几格就选 token 里第几个 `-`，照附点、减时线那套「选 token 里的一段」。 */
  private inlineSustainAt(entry: SyncEntry, target: EventTarget | null): { from: number; to: number } | null {
    if (entry.kind !== "note" || !(target instanceof Element)) return null;
    const cells = this.ctl.host.inlineSustainEls(entry.id);
    const i = cells.findIndex((el) => el === target || el.contains(target));
    if (i < 0) return null;
    const c = this.ctl.editCtx(true);
    const run = c && noteSpans(c, entry).sustains;
    if (!run || run.from + i >= run.to) return null;
    return { from: run.from + i, to: run.from + i + 1 };
  }

  /** 选区恰好是 token 里的一个 `-` 时，返回那个音符与它是第几条。 */
  pickedInlineSustain(): { note: SyncEntry; index: number } | null {
    const sel = this.ctl.host.view.state.selection.main;
    if (sel.empty || sel.to - sel.from !== 1) return null;
    const c = this.ctl.editCtx(true);
    const e = c && this.ctl.host.sync.at(sel.from);
    if (!c || !e || e.kind !== "note") return null;
    const run = noteSpans(c, e).sustains;
    if (!run || sel.from < run.from || sel.from >= run.to) return null;
    return { note: e, index: sel.from - run.from };
  }

  /** 选区恰好是某个音符的减时线时，返回那串减时线的区间。 */
  pickedBeams(): { from: number; to: number } | null {
    const sel = this.ctl.host.view.state.selection.main;
    if (sel.empty) return null;
    const c = this.ctl.editCtx(true);
    const e = c && this.ctl.host.sync.at(sel.from);
    if (!c || !e || e.kind !== "note") return null;
    const beams = noteSpans(c, e).beams;
    return beams && beams.from === sel.from && beams.to === sel.to ? beams : null;
  }

  /** 选区恰好是某个音符的附点时，返回那个音符。 */
  pickedDot(): SyncEntry | null {
    const sel = this.ctl.host.view.state.selection.main;
    if (sel.empty) return null;
    const c = this.ctl.editCtx(true);
    const e = c && this.ctl.host.sync.at(sel.from);
    if (!c || !e || e.kind !== "note" || sel.to > e.to) return null;
    const dots = noteSpans(c, e).dots;
    return dots && dots.from === sel.from && dots.to === sel.to ? e : null;
  }

  /** 屏幕坐标 → 插入位置：同一行（纵向覆盖点击点）里水平最近的元素，点在它中线左边就落在它前面。 */
  private caretAtPoint(cx: number, cy: number): number | null {
    let best: { e: SyncEntry; r: DOMRect; d: number } | null = null;
    for (const e of this.ctl.nav.navigable()) {
      if (e.kind === "break") continue;
      const el = this.ctl.host.entryEl(e);
      if (!el) continue;
      const r = clientBoxOf(el);
      if (!r) continue;
      const pad = r.height * 0.6;
      if (cy < r.top - pad || cy > r.bottom + pad) continue;
      const d = cx < r.left ? r.left - cx : cx > r.right ? cx - r.right : 0;
      if (!best || d < best.d) best = { e, r, d };
    }
    if (!best || best.d > best.r.height * 3) return null;
    const span = this.ctl.spanOfEntry(best.e);
    return cx < (best.r.left + best.r.right) / 2 ? span.from : this.ctl.groupEnd(best.e);
  }
}
