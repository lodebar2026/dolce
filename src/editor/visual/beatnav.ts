// 小节时值自检（可视化编辑）：拍数不对的小节与原文里的空小节，按原文顺序排成一张表（计数标签、F8 逐个跳），
// 并在谱面上圈出来。弱起只在打开文档后第一次查时认（首小节就不满的声部），之后改短了首小节照样报。
// 选中、跳转这些动作在控制器（`controller.ts`）；这里只管查、排、画。

import type { ScoreDoc } from "../../model/doc";
import { type BeatIssue, beatTag, checkMeasureDurations, describeBeatIssue } from "../../model/beatcheck";
import { t as tr } from "../../i18n";
import { type Box, sameRow, setBeatIssues } from "./overlay";
import { type CaretGeom, type PageBox, union } from "./caretgeom";
import type { VisualHost } from "./controller";

export type BeatNavHost = Pick<VisualHost, "view" | "sync" | "noteEl" | "chordEls" | "beatConfirmed">;
type Span = { from: number; to: number };
/** 表里的一处：拍数不对的小节，或空小节 */
export type BeatMark = { at: number; issue: BeatIssue } | { at: number; empty: Span };

export class BeatNav {
  constructor(private readonly host: BeatNavHost) {}

  issues: BeatIssue[] = [];
  /** 原文里的空小节 `| |`（整小节的音删光了）。模型里没有它（解析时空小节不成小节），小节时值自检看不见，另从原文认 */
  empties: Span[] = [];
  /** 打开时首小节就不满（弱起）的声部 `songIndex:partIndex`；null = 刚打开、还没查过（`documentLoaded`） */
  private pickups: Set<string> | null = null;
  /** 计数标签点一下跳到下一处：上次跳到第几处 */
  private cursor = -1;

  /** 换了一份文档：弱起重新认 */
  reset(): void {
    this.pickups = null;
  }

  get count(): number {
    return this.issues.length + this.empties.length;
  }

  /** 重排之后重查（`on` = 自检开着且能可视化编辑）；回代码区要标的原文范围 */
  recompute(doc: ScoreDoc | null, on: boolean): Span[] {
    if (doc && this.pickups === null) {
      // 打开后第一次查：不放过弱起查一遍，首小节不满的声部才认它是弱起。之后改谱把首小节改短了照样报
      const strict = checkMeasureDurations(doc, { pickup: () => false });
      this.pickups = new Set(strict.filter((i) => i.measureIndex === 0 && i.got < i.want).map((i) => `${i.songIndex}:${i.partIndex}`));
    }
    const pickups = this.pickups;
    this.issues = on && doc
      ? checkMeasureDurations(doc, { pickup: (s, p) => pickups?.has(`${s}:${p}`) ?? true }).filter((i) => !this.host.beatConfirmed?.(i))
      : [];
    this.empties = on && doc ? this.findEmptyBars() : [];
    this.cursor = -1;
    return [
      ...this.issues.flatMap((i) => (i.source ? [{ from: i.source.offset, to: i.source.offset + i.source.length }] : [])),
      ...this.empties,
    ].sort((a, b) => a.from - b.from);
  }

  /** 拍数不对的小节与空小节，按原文顺序（计数标签逐个跳）。 */
  marks(): BeatMark[] {
    const out: BeatMark[] = [];
    for (const issue of this.issues) {
      const first = this.host.sync.ordered().find((e) => e.kind === "note" && issue.ids.includes(e.id));
      out.push({ at: first?.from ?? issue.source?.offset ?? 0, issue });
    }
    for (const empty of this.empties) out.push({ at: empty.from, empty });
    return out.sort((a, b) => a.at - b.at);
  }

  /** 计数标签往前 / 往后走一处；没有问题为 null */
  step(dir: 1 | -1): BeatMark | null {
    const marks = this.marks();
    if (marks.length === 0) return null;
    this.cursor = ((this.cursor < 0 && dir < 0 ? 0 : this.cursor) + dir + marks.length) % marks.length;
    return marks[this.cursor]!;
  }

  /** 原文里的空小节：同一行里两条小节线之间只有空白，且这一行是曲谱行（行里有音符）。 */
  private findEmptyBars(): Span[] {
    const doc = this.host.view.state.doc;
    const text = doc.toString();
    const musicLines = new Set(this.host.sync.ordered().filter((e) => e.kind === "note").map((e) => doc.lineAt(e.from).number));
    const out: Span[] = [];
    for (const m of text.matchAll(/\|(?=([ \t]+)\|)/g)) {
      const from = m.index!;
      if (!musicLines.has(doc.lineAt(from).number)) continue;
      out.push({ from, to: from + 1 + m[1]!.length + 1 });
    }
    return out;
  }

  /** 拍数不对的小节：它的音符按行各圈一个淡红底；空小节圈前后两个音之间的空当。`on` 为假时清掉。 */
  draw(pages: readonly SVGSVGElement[], geom: CaretGeom, on: boolean): void {
    const issues = on ? this.issues : [];
    const empties = on ? this.empties : [];
    const perPage = new Map<SVGSVGElement, { box: Box; title: string; tag?: string }[]>(pages.map((p) => [p, []]));
    for (const issue of issues) {
      const boxes: PageBox[] = [];
      for (const id of issue.ids) {
        // 整个和弦框进来（只框第一个音，差额标签就抬到和弦上音的音名上去了）
        const one = this.host.noteEl(id);
        let hit: PageBox | null = null;
        for (const el of this.host.chordEls?.(id) ?? (one ? [one] : [])) {
          const h = geom.elBox(el);
          if (h) hit = hit && hit.svg === h.svg ? { svg: hit.svg, box: union(hit.box, h.box) } : hit ?? h;
        }
        if (!hit) continue;
        const same = boxes.find((b) => b.svg === hit.svg && sameRow(b.box, hit.box));
        if (same) same.box = union(same.box, hit.box);
        else boxes.push(hit);
      }
      const title = tr("beat.measure", { n: issue.measureIndex + 1, issue: describeBeatIssue(issue) });
      const tag = beatTag(issue);
      // 一小节跨了几处（换行、几行谱）只在第一处标差额
      boxes.forEach((b, k) => perPage.get(b.svg)?.push({ box: b.box, title, ...(k === 0 ? { tag } : {}) }));
    }
    // 空小节：谱面上没有它的音符，框住前后两个音之间的空当（前后不在同一行就在前一个音后面留一格）
    const notes = empties.length ? this.host.sync.ordered().filter((e) => e.kind === "note") : [];
    for (const empty of empties) {
      const prev = [...notes].reverse().find((e) => e.to <= empty.from);
      const next = notes.find((e) => e.from >= empty.to);
      const pb = prev ? geom.boxOf(prev) : null;
      const nb = next ? geom.boxOf(next) : null;
      const ref = pb ?? nb;
      if (!ref) continue;
      const h = ref.box.h;
      let x0 = pb ? pb.box.x + pb.box.w + h * 0.6 : nb!.box.x - h * 1.8;
      let x1 = x0 + h * 1.2;
      if (pb && nb && nb.svg === pb.svg && sameRow(pb.box, nb.box)) {
        x0 = pb.box.x + pb.box.w + h * 0.4;
        x1 = Math.max(x0 + h * 0.6, nb.box.x - h * 0.4);
      }
      perPage.get(ref.svg)?.push({ box: { x: x0, y: ref.box.y, w: x1 - x0, h }, title: tr("beat.empty") });
    }
    for (const [svg, items] of perPage) setBeatIssues(svg, items);
  }
}
