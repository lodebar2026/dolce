// 盖在谱面上的编辑标记：选中框、插入光标、录入中的文字光标、换行符。
import type { BreakMark, SyncEntry } from "../sync";
import {
  type Box, boxInPage, inkBoxInPage, drawBlock, drawBreak, caretWidth, drawCaret, rightEdgeInBand, sameRow,
  textCaretInPage,
} from "./overlay";
import { textsOf } from "./xmltext";
import { CaretGeom, union } from "./caretgeom";
import type { VisualEditController } from "./controller";
import type { LayoutBreakMark } from "./breakedit";
import { isText, textShift, thin, plump } from "./entries";

export class EditOverlay {
  constructor(private readonly ctl: VisualEditController) {
    this.geom = new CaretGeom(ctl.host, () => ctl.nav.navigable());
  }

  /** 条目图元与光标框几何（`caretgeom.ts`） */
  readonly geom: CaretGeom;
  /** 叠加层里画出来的换行符号 → 它那一处换行 */
  breakEls = new Map<Element, BreakMark | LayoutBreakMark>();

  /** 条目在谱面上的元素（给弹出框定位）。 */
  elOfEntry(e: SyncEntry): SVGGraphicsElement | null {
    return this.geom.elOf(e);
  }

  drawBreaks(selFrom: number, selTo: number): void {
    const cache = new Map<SVGSVGElement, Box[]>();
    const picked = this.ctl.breaks.pickedBreak;
    const laid = this.ctl.host.layoutBreakMarks?.();
    for (const m of laid?.marks ?? []) {
      const hit = this.geom.elBox(m.el);
      if (!hit) continue;
      const x = rightEdgeInBand(hit.svg, hit.box, cache);
      this.breakEls.set(drawBreak(hit.svg, x, hit.box, m.page, picked?.layout?.key === m.key), m);
    }
    // 不起作用的 `$` 不画：画了也点不出效果，还与版面断点混在一起
    if (laid?.sourceOff) return;
    for (const b of this.ctl.host.sync.breaks()) {
      const el = this.ctl.host.noteEl(b.after);
      const hit = el && this.geom.elBox(el);
      if (!hit) continue;
      const selected = b.span
        ? b.span.from >= selFrom && b.span.to <= selTo && selTo > selFrom
        : (picked && !picked.layout && picked.after === b.after) || this.ctl.breaks.newlineSelected(b, selFrom, selTo);
      const x = rightEdgeInBand(hit.svg, hit.box, cache);
      this.breakEls.set(drawBreak(hit.svg, x, hit.box, b.page, selected), b);
    }
  }

  /** 插入光标：画在光标前那个元素的右缘；光标在行首（前后两个元素不同行）时画在后一个的左缘。 */
  drawInsertCaret(head: number): void {
    if (this.drawTextCaret(head)) return;
    const inside = this.ctl.host.sync.at(head);
    if (inside && inside.from < head) return; // 光标落在 token 中间：那是在改原文，谱面上已高亮该元素
    const nav = this.ctl.nav.navigable();
    let prev: SyncEntry | null = null;
    let next: SyncEntry | null = null;
    for (const e of nav) {
      if (e.to <= head) prev = e;
      else if (e.from >= head) {
        next = e;
        break;
      }
    }
    let pb = prev && prev.kind !== "break" ? this.geom.boxOf(prev) : null;
    const nb = next && next.kind !== "break" ? this.geom.boxOf(next) : null;
    // 前一项在谱面上没有框（识别核对里的小节线），后一项也没有：退到再往前最近一个有框的，别让光标消失
    if (prev && !pb && !nb && prev.kind !== "break") {
      for (let k = nav.indexOf(prev) - 1; k >= 0 && !pb; k--) {
        if (nav[k]!.kind === "break") break;
        pb = this.geom.boxOf(nav[k]!);
        if (pb) prev = nav[k]!;
      }
    }
    const brokeBetween = prev?.kind === "break";
    const gap = (b: Box): number => Math.min(b.h, b.w * 2) * 0.12;
    const staff = this.ctl.host.surfaceKind() !== "jianpu";
    // 五线谱 / 识别核对：同一行的两个音之间，光标画在正中（贴着符头右缘会压在符干、符尾上；核对框又紧）
    if (staff && pb && nb && !brokeBetween && nb.svg === pb.svg && sameRow(pb.box, nb.box) && nb.box.x > pb.box.x) {
      drawCaret(pb.svg, (pb.box.x + pb.box.w + nb.box.x) / 2, this.geom.caretBox(prev!, pb));
      return;
    }
    if (pb && !brokeBetween && (!nb || nb.svg !== pb.svg || sameRow(pb.box, nb.box))) {
      drawCaret(pb.svg, pb.box.x + pb.box.w + gap(pb.box), this.geom.caretBox(prev!, pb));
    } else if (nb) {
      drawCaret(nb.svg, nb.box.x - gap(nb.box), this.geom.caretBox(next!, nb));
    } else if (pb) {
      drawCaret(pb.svg, pb.box.x + pb.box.w + gap(pb.box), this.geom.caretBox(prev!, pb));
    }
  }

  /** 光标落在文字条目（歌词、页眉字段）里或两端：谱面上画在那串字里对应的位置。画了返回 true。 */
  private drawTextCaret(head: number): boolean {
    const e = this.ctl.host.sync.ordered().find((x) => isText(x) && head >= x.from && head <= x.to);
    if (!e) return false;
    const src = this.ctl.host.view.state.doc.sliceString(e.from, e.to);
    const texts = this.ctl.host.textEls(e).flatMap(textsOf);
    for (const t of texts) {
      const disp = t.textContent ?? "";
      const shift = textShift(disp, src);
      if (shift === null) continue;
      const di = head - e.from - shift;
      if (di < 0 || di > disp.length) continue;
      const c = textCaretInPage(t, di);
      if (!c) continue;
      drawCaret(c.svg, c.x, c.box, this.textCaretStyle(c.svg));
      return true;
    }
    // 字对不上（`♭B` 对 `bB`、叠排的拍号）：画在这一项的右边
    const els = this.ctl.host.textEls(e);
    const boxes = els.map((el) => boxInPage(el)).filter((b): b is { svg: SVGSVGElement; box: Box } => !!b);
    if (boxes.length === 0) return false;
    const box = boxes.slice(1).reduce((a, b) => (b.svg === a.svg ? { svg: a.svg, box: union(a.box, b.box) } : a), boxes[0]!);
    drawCaret(box.svg, box.box.x + box.box.w + box.box.h * 0.12, box.box, this.textCaretStyle(box.svg));
    return true;
  }

  /** 文字 / 和弦名里的光标与音符间的光标同一个样子：线宽取这一页音符光标的（按音符那一带的高度）。 */
  private textCaretStyle(svg: SVGSVGElement): { width?: number } {
    for (const e of this.ctl.nav.navigable()) {
      if (e.kind !== "note") continue;
      const hit = this.geom.boxOf(e);
      if (hit?.svg === svg) return { width: caretWidth(this.geom.caretBox(e, hit).h) };
    }
    return {};
  }

  /** 编辑方块：选区罩住的元素，按页、按行各画一个。 */
  drawEditBlock(from: number, to: number): void {
    // Alt+点击选中的和弦音：方块只罩那个符头
    const pn = this.ctl.pointer.pickedChordNote();
    if (pn) {
      const e = this.ctl.host.sync.ordered().find((x) => x.kind === "note" && x.id === pn.id);
      const head = e ? this.ctl.pointer.noteheadsOf(e)[pn.index] : undefined;
      const hit = head ? inkBoxInPage(head.el) : null;
      if (hit) {
        drawBlock(hit.svg, hit.box);
        return;
      }
    }
    const dotOf = this.ctl.pointer.pickedDot();
    if (dotOf) {
      // 选中的是附点：方块只罩附点
      let hit: { svg: SVGSVGElement; box: Box } | null = null;
      for (const el of this.ctl.host.augDotEls(dotOf.id)) {
        const b = boxInPage(el);
        if (b) hit = hit ? { svg: hit.svg, box: union(hit.box, b.box) } : b;
      }
      if (hit) {
        drawBlock(hit.svg, hit.box);
        return;
      }
    }
    // 选中的是 token 里的一条增时线：方块罩它画出来的那一格
    const inline = this.ctl.pointer.pickedInlineSustain();
    if (inline) {
      const el = this.ctl.host.inlineSustainEls(inline.note.id)[inline.index];
      const hit = el && this.geom.elBox(el);
      if (hit) {
        drawBlock(hit.svg, hit.box);
        return;
      }
    }
    // 选中的是减时线：方块罩音头下方那一带（减时线没有自己的图元，按音头的框推）
    if (this.ctl.pointer.pickedBeams()) {
      const e = this.ctl.host.sync.at(from);
      const el = e && e.kind === "note" ? this.ctl.host.entryEl(e) : null;
      const b = el?.firstElementChild ? boxInPage(el.firstElementChild as SVGGraphicsElement) : null;
      if (b) {
        drawBlock(b.svg, { x: b.box.x, y: b.box.y + b.box.h, w: b.box.w, h: b.box.h * 0.5 });
        return;
      }
    }
    const boxes: { svg: SVGSVGElement; box: Box }[] = [];
    const seen = new Set<Element>();
    const add = (hit: { svg: SVGSVGElement; box: Box }): void => {
      const same = boxes.find((b) => b.svg === hit.svg && sameRow(b.box, hit.box));
      if (same) same.box = union(same.box, hit.box);
      else boxes.push(hit);
    };
    for (const e of this.ctl.host.sync.range(from, to)) {
      if (e.kind === "break") continue;
      // 文字条目（歌词、页眉）：单击选中的就是它，罩它画出来的那几个 `<g>`
      //（署名可能多行、调号拍号一组不止一个）
      if (isText(e)) {
        for (const el of this.ctl.host.textEls(e)) {
          if (seen.has(el)) continue;
          seen.add(el);
          const hit = boxInPage(el);
          if (hit) add(hit);
        }
        continue;
      }
      const el = this.geom.elOf(e);
      if (!el || seen.has(el)) continue;
      seen.add(el);
      const hit = this.geom.elBox(el);
      if (!hit) continue;
      add(thin(e) ? { svg: hit.svg, box: plump(hit.box) } : hit);
    }
    for (const b of boxes) drawBlock(b.svg, b.box);
  }
}
