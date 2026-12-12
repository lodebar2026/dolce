// 可视化编辑的谱面几何：条目在谱面上是哪个图元、框多大、光标竖线罩哪一带。
// 只读宿主（`VisualHost` 里取图元的那几样），不碰选区与原文。

import type { SyncEntry } from "../sync";
import { type Box, boxInPage, inkBoxInPage, musicBox, sameRow } from "./overlay";
import type { VisualHost } from "./controller";

export type CaretGeomHost = Pick<VisualHost, "entryEl" | "barlineEl" | "sustainEl" | "slurEl" | "surfaceKind" | "caretBand">;
export type PageBox = { svg: SVGSVGElement; box: Box };

export function union(a: Box, b: Box): Box {
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  return { x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
}

export class CaretGeom {
  /** `navigable`：按原文顺序、方向键能停的条目（找同一行的邻音用） */
  constructor(private readonly host: CaretGeomHost, private readonly navigable: () => SyncEntry[]) {}

  /** 一个条目在谱面上的 `<g>`。小节线与增时线有自己的（它们在模型里不按自己的 id 定位，
   *  见 `VisualHost.barlineEl` / `sustainEl`）；取不到就退回宿主音符那个（旧行为）。 */
  elOf(entry: SyncEntry): SVGGraphicsElement | null {
    return this.ownEl(entry) ?? this.host.entryEl(entry);
  }

  /** 条目**自己**那个图元（没有就 null，不退回宿主音符）：小节线、增时线、弧。 */
  ownEl(entry: SyncEntry): SVGGraphicsElement | null {
    if (entry.kind === "barline") return this.host.barlineEl(entry);
    if (entry.kind === "sustain") return this.host.sustainEl(entry);
    if (entry.kind === "mark" && entry.markKind === "slur") return this.host.slurEl(entry);
    return null;
  }

  boxOf(entry: SyncEntry): PageBox | null {
    const el = this.elOf(entry);
    return el ? this.elBox(el) : null;
  }

  /** 元素的框：简谱取音乐那部分（`musicBox`）；五线谱的和弦组没有「数字 + 歌词」那种结构，
   *  整组就是音乐部分，而 Bravura 字形要按墨迹量（`inkBoxInPage`）。 */
  elBox(el: SVGGraphicsElement): PageBox | null {
    return this.host.surfaceKind() === "staff" ? inkBoxInPage(el) : musicBox(el);
  }

  /** 光标竖线要罩的那一带：五线谱 / 识别核对取谱表带（横向仍按元素框），简谱取本行音符数字的字框（`digitBand`）。 */
  caretBox(entry: SyncEntry, hit: PageBox): Box {
    const band = this.host.caretBand(entry) ?? (this.host.surfaceKind() === "jianpu" ? this.digitBand(entry, hit) : null);
    return band && band.svg === hit.svg ? { x: hit.box.x, y: band.y, w: hit.box.w, h: band.h } : hit.box;
  }

  /** 简谱：离这个条目最近、同一行的音符的数字字框（音符 `<g>` 的第一个子元素）。同字号的数字字框等高、同基线，
   *  光标在一行音符里走就不再随和弦、八度点、小节线的框忽高忽低。 */
  private digitBand(entry: SyncEntry, hit: PageBox): { svg: SVGSVGElement; y: number; h: number } | null {
    const nav = this.navigable();
    const k = nav.indexOf(entry);
    if (k < 0) return null;
    for (let d = 0; d < 8; d++) {
      for (const e of d === 0 ? [nav[k]] : [nav[k - d], nav[k + d]]) {
        if (e?.kind !== "note") continue;
        const digit = this.host.entryEl(e)?.firstElementChild;
        const b = digit instanceof SVGGraphicsElement ? boxInPage(digit) : null;
        if (b && b.svg === hit.svg && b.box.h > 0 && sameRow(b.box, hit.box)) return { svg: b.svg, y: b.box.y, h: b.box.h };
      }
    }
    return null;
  }
}
