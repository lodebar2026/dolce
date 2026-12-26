// 谱面上的换行、换页：插入、删除、点中自动换行处固定下来，按乐句 / 版面档时改走版面的断点。
import type { WrittenBreak } from "../../jianpu/layoutbreak";
import type { ElementId } from "../../model/doc";
import type { BreakMark, SyncEntry } from "../sync";
import { deleteBreak, insertBreak, pageBreakBlocked } from "./breaks";
import { type EditCtx } from "./ops";
import { t as tr } from "../../i18n";
import { diffRegion } from "../../common/lines";
import type { VisualEditController } from "./controller";
import { voiceOrdinal, elementAtOrdinal } from "./entries";

/** 谱面上一处版面写明的断点（投影档每遍各一处）；`key` 在重画之间认它 */
export interface LayoutBreakMark extends WrittenBreak {
  key: string;
  el: SVGGraphicsElement;
  song: number;
  pass: number;
}

export interface LayoutBreakMarks {
  marks: LayoutBreakMark[];
  /** 原文里的 `$` / 换页在这一档不起作用，不画 */
  sourceOff: boolean;
}

export class BreakEditor {
  constructor(private readonly ctl: VisualEditController) {}

  /** 点中的一处**原文里没有符号**的换行（文本谱另起一行 `Q:`；`layout`：版面写明的断点）：选区表达不了它，另记一份；
   *  `sel` 是点中时的光标位置，选区一挪开就作废 */
  pickedBreak: { after: ElementId; sel: number; layout?: LayoutBreakMark } | null = null;

  /** 点中版面写明的断点：光标落在它前面那个音后，Delete / 退格都删它 */
  pickLayoutBreak(m: LayoutBreakMark): void {
    const host = this.ctl.host;
    host.pickSpot?.(m.el);
    const at = host.sync.spanOfNote(m.after)?.to ?? host.view.state.selection.main.head;
    this.ctl.select(at, at);
    this.pickedBreak = { after: m.after, sel: at, layout: m };
    host.setStatus(tr(m.page ? "vis.pageBreakSelected" : "vis.lineBreakSelected"));
    this.ctl.refresh();
  }

  /** 换行前那个元素所在代码行的行末（换行符的位置）。 */
  newlineOf(b: BreakMark): number | null {
    const note = this.ctl.host.sync.spanOfNote(b.after);
    if (!note) return null;
    return this.ctl.host.view.state.doc.lineAt(note.to).to;
  }

  newlineSelected(b: BreakMark, from: number, to: number): boolean {
    if (to !== from + 1) return false;
    return this.newlineOf(b) === from;
  }

  /** 原文里没有符号可指的换行（ABC 的代码行末、文本谱另起一行 `Q:`），连同它的位置：挂换行那个音所在代码行的行末。
   *  它们不进索引条目，方向键、插入模式的删除要另外认。 */
  virtualBreaks(): { b: BreakMark; nl: number }[] {
    if (this.ctl.host.modelEditing()) return [];
    const out: { b: BreakMark; nl: number }[] = [];
    for (const b of this.ctl.host.sync.breaks()) {
      if (b.span) continue;
      const nl = this.newlineOf(b);
      if (nl !== null) out.push({ b, nl });
    }
    return out;
  }

  /** 插入光标贴着一处虚拟换行时（往前删在本行行首、往后删在本行行末），返回这处换行与它两边同一声线的元素。
   *  按光标所在的声线看：多声部时换行符只挂在第一声部上（换的是整个系统），别的声部那一行的行首、行末也算贴着它；
   *  原文顺序上的前一个元素可能是别的声部的，不能拿来比。 */
  virtualBreakBeside(pos: number, dir: -1 | 1): { b: BreakMark; nl: number; prev: SyncEntry; next: SyncEntry } | null {
    const vbs = this.virtualBreaks();
    const doc = this.ctl.host.syncDoc();
    if (!vbs.length || !doc) return null;
    const nav = this.ctl.nav.navigable();
    const text = this.ctl.host.view.state.doc;
    const line = text.lineAt(pos);
    const onLine = (e: SyncEntry): boolean => e.from >= line.from && e.to <= line.to;
    const isNote = (e: SyncEntry): boolean => e.kind === "note" || e.kind === "sustain";
    // 光标那一侧在本行不能再有元素
    if (nav.some((e) => onLine(e) && (dir < 0 ? e.to <= pos : e.from >= pos))) return null;
    // 光标另一侧本行紧挨着的那个音，与它在同一声线里隔着换行的邻居
    const near = dir < 0 ? nav.find((e) => e.from >= pos && onLine(e) && isNote(e)) : [...nav].reverse().find((e) => e.to <= pos && onLine(e) && isNote(e));
    if (!near) return null;
    const ord = voiceOrdinal(doc, near.id);
    const otherId = ord ? elementAtOrdinal(doc, ord.key, ord.k + (dir < 0 ? -1 : 1)) : null;
    const other = otherId === null ? null : this.entryOfElement(otherId);
    if (!other || text.lineAt(other.from).number === line.number) return null;
    const [prev, next] = dir < 0 ? [other, near] : [near, other];
    // prev 与 next 之间的那处：next 之前最后一处
    const v = [...vbs].reverse().find((x) => x.nl < next.from);
    if (!v) return null;
    // ABC 各声部的代码行各管各的：只认挂换行的那条声线自己（别的声部那里删不了第一声部的代码行）
    if (this.ctl.host.editDialect()?.lyricBlockByCodeLine && v.b.after !== prev.id) return null;
    return { ...v, prev, next };
  }

  /** 一个元素（音符 / 休止）的索引条目。 */
  entryOfElement(id: ElementId): SyncEntry | null {
    const span = this.ctl.host.sync.spanOfNote(id);
    return span ? this.ctl.nav.navigable().find((e) => e.kind === "note" && e.from === span.from) ?? null : null;
  }

  /** 选中一处虚拟换行：ABC 选中代码行末的换行符，文本谱光标落行末并记下「点中了这处换行」（与点谱面上的换行符同）。 */
  pickVirtualBreak(v: { b: BreakMark; nl: number }): void {
    if (this.ctl.host.editDialect()?.lyricBlockByCodeLine) {
      this.ctl.select(v.nl, v.nl + 1);
      return;
    }
    this.ctl.select(v.nl, v.nl);
    this.pickedBreak = { after: v.b.after, sel: v.nl };
    this.ctl.host.setStatus(tr("vis.fanqieBreakSelected"));
    this.ctl.refresh();
  }

  /** 删一处虚拟换行：ABC 两条代码行接成一条（`w:` 跟着并），文本谱与下一行合并。 */
  deleteVirtualBreak(c: EditCtx, v: { b: BreakMark; nl: number }): boolean {
    if (c.dialect.relayoutBreaks) return this.relayoutBreak(c, v.b.after, false, false);
    return this.ctl.apply(deleteBreak(c, { kind: "break", from: v.nl, to: v.nl + 1, id: -1, verse: null }));
  }

  /** 换行不是符号的格式（文本谱）：整份重切行，补丁只取前后不同的那一段。 */
  relayoutBreak(c: EditCtx, afterId: ElementId, add: boolean, page: boolean): boolean {
    const fn = c.dialect.relayoutBreaks;
    const doc = this.ctl.host.syncDoc();
    if (!fn || !doc) return true;
    const text = fn(c.state, doc, afterId, add, page);
    if (text === null) {
      this.ctl.host.setStatus(tr(add ? "vis.cantBreak" : "vis.cantUnbreak"));
      return true;
    }
    const old = c.state.doc.toString();
    if (text === old) return true;
    const change = diffRegion(old, text);
    const cs = c.state.changes([change]);
    const at = cs.mapPos(c.state.selection.main.head, 1);
    return this.ctl.apply({ changes: [change], anchor: at, head: at });
  }

  /** 版面断点（宿主接手了回 true）：选中的音；没选中音时按插入光标，光标在歌词里按那个字的音。换行、换页时选中小节线等算光标在它后面 */
  layoutBreak(op: "line" | "page" | "back" | "forward", all: boolean): boolean {
    const host = this.ctl.host;
    const sel = host.view.state.selection.main;
    const picked = this.pickedBreak;
    if (picked?.layout && (op === "back" || op === "forward") && sel.empty && sel.head === picked.sel) {
      this.pickedBreak = null;
      host.removeLayoutBreak?.(picked.layout);
      return true;
    }
    let ids = this.ctl.selectedEntries().filter((e) => e.kind === "note").map((e) => e.id);
    if (ids.length === 0 && (op === "line" || op === "page")) {
      const word = host.sync.ordered().find((e) => e.kind === "lyric" && e.from <= sel.from && e.to >= sel.to);
      if (word) ids = [word.id];
    }
    const caret = ids.length > 0 ? null : sel.empty || op === "line" || op === "page" ? sel.to : null;
    return host.layoutBreak?.(op, all, ids, caret) ?? false;
  }

  /** 选中的最后一个音（休止）后面那处写明的换行 / 换页：版面断点，或写在谱里、这一档照它断的 */
  breakAfterSelection(): BreakMark | LayoutBreakMark | null {
    const last = this.ctl.selectedEntries().filter((e) => e.kind === "note").pop();
    const laid = last && this.ctl.host.layoutBreakMarks?.();
    if (laid) {
      const el = this.ctl.host.noteEl(last.id);
      const m = laid.marks.find((x) => x.el === el);
      if (m || laid.sourceOff) return m ?? null;
    }
    return last ? this.ctl.host.sync.breaks().find((b) => b.after === last.id) ?? null : null;
  }

  /** 版面右栏「自动 / 换行 / 换页」：改成别的就先去掉原来那处。加不了换页的先说明，原来的换行留着 */
  setAfterSelection(kind: "auto" | "line" | "page"): void {
    const now = this.breakAfterSelection();
    if (kind === "page") {
      const c = this.ctl.editCtx();
      const blocked = now && !("plan" in now) && c ? pageBreakBlocked(c) : null;
      if (blocked) return this.ctl.host.setStatus(blocked);
    }
    if (kind === "auto" || now) this.clearAfterSelection();
    if (kind !== "auto") void this.ctl.runById(kind === "line" ? "brk.line" : "brk.page");
  }

  /** 取消选中的音后面的手动换行 / 换页，选区留在原来的音上。没有可取消的说一声，不动音符 */
  private clearAfterSelection(): void {
    if (this.layoutBreak("forward", false)) return;
    const b = this.breakAfterSelection();
    if (!b || "plan" in b) return this.ctl.host.setStatus(tr("status.layoutBreakAuto"));
    // 整行重切的格式（文本谱）改完元素 id 与前面的位置都会变，按「同一声线里的第几个元素」找回来
    const doc = this.ctl.host.syncDoc();
    const ord = doc ? voiceOrdinal(doc, b.after) : null;
    const sel = this.ctl.host.view.state.selection.main;
    const c = this.ctl.editCtx();
    // 文本谱的换页符 `[fenye]` 有位置，但只删它还剩分组空行，仍是一处换行：与换行一样整行重切
    if (c?.dialect.relayoutBreaks) this.relayoutBreak(c, b.after, false, false);
    else {
      if (b.span) this.ctl.select(b.span.from, b.span.to);
      else {
        const nl = this.newlineOf(b);
        if (nl === null) return;
        this.pickVirtualBreak({ b, nl });
      }
      void this.ctl.runById("del.forward");
    }
    const after = this.ctl.host.syncDoc();
    const id = ord && after ? elementAtOrdinal(after, ord.key, ord.k) : null;
    const span = id !== null ? this.ctl.host.sync.spanOfNote(id) : null;
    if (span) this.ctl.select(span.from, span.to);
    else this.ctl.select(sel.from, sel.to);
  }

  /** 换行 / 换页：换行是符号的格式插符号（`breaks.ts`），不是符号的（文本谱）重切行。`at` 缺省取光标处 / 选中段之后。 */
  insertBreakAt(page: boolean, at?: number): boolean {
    const c = this.ctl.editCtx();
    if (!c) return true;
    const pos = at ?? this.ctl.insertPos(c);
    if (c.dialect.relayoutBreaks) {
      const prev = [...this.ctl.nav.navigable()].reverse().find((e) => e.to <= pos && (e.kind === "note" || e.kind === "sustain"));
      if (!prev) {
        this.ctl.host.setStatus(tr("vis.lineStart"));
        return true;
      }
      // 重切行的补丁按整段前后差异算，光标映射过去落不准；重排后元素 id 也会变。
      // 按「同一声线里的第几个元素」对回换行后的那个元素，落到它前面（小节末换行时小节线留在上一行，不能按原文顺序取下一个）
      const doc0 = this.ctl.host.syncDoc();
      const ord = doc0 ? voiceOrdinal(doc0, prev.id) : null;
      const before = c.state.doc.toString();
      this.relayoutBreak(c, prev.id, true, page);
      const doc1 = this.ctl.host.syncDoc();
      if (ord && doc1 && this.ctl.host.view.state.doc.toString() !== before) {
        const id = elementAtOrdinal(doc1, ord.key, ord.k + 1);
        const span = id !== null ? this.ctl.host.sync.spanOfNote(id) : null;
        if (span) this.ctl.select(span.from, span.from);
      }
      return true;
    }
    return this.ctl.apply(insertBreak(c, pos, page));
  }
}
