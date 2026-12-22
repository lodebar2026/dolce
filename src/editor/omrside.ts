// 并排原图面板（识别控制器 `omrctl.ts`）：原图整页渲染的缓存，原图按识别时的拼法 / 底图位置铺到识别位图坐标里，
// 以及一页的 SVG（原图 + 每个音一个命中框）。
import type { Binary } from "../omr";
import type { StaffReviewResult } from "../omr/review";
import { baseImage } from "../omr/svgkit";
import { omrEngine, renderPageUrl, type OmrDocHandle, type PageBinary } from "../omrrust/engine";
import type { ElementId } from "../model/doc";

/** 一张整页原图：图的地址与它在识别位图坐标里的位置 */
export type PageTile = { url: string; x: number; y: number; w: number; h: number };
/** 并排原图一页的底图：显示范围（识别位图坐标，可伸出位图）与铺在上面的整页原图（简谱几张图拼的有几张）；画不出为 null */
export type PageView = { x: number; y: number; w: number; h: number; tiles: PageTile[] } | null;
/** 原图一页：尺寸（PDF 是点，图片是像素）与整页渲染图（画不出为 null） */
export type OriginalPage = { w: number; h: number; rendered: Promise<{ url: string; w: number; h: number } | null> };
/** 并排原图整页渲染的目标宽（像素）与每点至多几像素 */
const ORIGINAL_W = 2400;
const ORIGINAL_MAX_SCALE = 4;

/** 一份识别输入的原图：Rust 文档与各页整页渲染图 */
export interface Originals {
  doc: Promise<OmrDocHandle>;
  pages: Promise<OriginalPage[]>;
}

/** 原图（各份按次序接成一份 Rust 文档，`omrrust/engine.ts`）与各页的整页渲染图，按输入列表缓存：开始识别时就画起来，不等识别；
 *  识别、补对照数据、会话都用这同一份文档。 */
export class OriginalCache {
  private cur: (Originals & { inputs: readonly { bytes: Uint8Array }[] }) | null = null;

  of(inputs: readonly { bytes: Uint8Array }[]): Originals {
    const cur = this.cur;
    if (cur && cur.inputs.length === inputs.length && cur.inputs.every((x, i) => x.bytes === inputs[i]!.bytes)) return cur;
    this.release();
    const doc = omrEngine().then((e) => e.open(inputs.map((f) => f.bytes)));
    // 一页一页接着画（渲染与识别同一份文档，几页同时画只会排队）
    const pages = doc.then((d) => {
      let prev: Promise<unknown> = Promise.resolve();
      return d.sizes.map((sz, i): OriginalPage => {
        const draw = () => renderPageUrl(d, i, Math.min(ORIGINAL_MAX_SCALE, ORIGINAL_W / sz.w));
        // 图片直接给浏览器显示原文件：渲染与识别排在同一个 Worker 里，等它画就要等识别完才看得到原图
        if (!d.pdf && d.sizes.length === inputs.length) return { ...sz, rendered: imageUrl(inputs[i]!.bytes, sz).then((r) => r ?? draw()).catch(() => null) };
        const rendered = prev.then(draw).catch(() => null);
        prev = rendered;
        return { ...sz, rendered };
      });
    });
    this.cur = { inputs: [...inputs], doc, pages };
    return this.cur;
  }

  release(): void {
    const o = this.cur;
    this.cur = null;
    if (!o) return;
    void o.pages.then((ps) => ps.forEach((p) => void p.rendered.then((r) => r && URL.revokeObjectURL(r.url)))).catch(() => undefined);
    void o.doc.then((d) => d.close()).catch(() => undefined);
  }
}

/** 原图文件的地址；浏览器解不开、或尺寸与 Rust 解出的对不上（两边都按 EXIF 摆正，应当一样）回 null */
async function imageUrl(bytes: Uint8Array, size: { w: number; h: number }): Promise<{ url: string; w: number; h: number } | null> {
  const url = URL.createObjectURL(new Blob([bytes as BlobPart], { type: "image/png" })); // 类型只要是图片就行，浏览器按内容认
  const img = new Image();
  img.src = url;
  const ok = await img.decode().then(() => img.naturalWidth === size.w && img.naturalHeight === size.h, () => false);
  if (ok) return { url, ...size };
  URL.revokeObjectURL(url);
  return null;
}

/** 还没有对照数据时（项目重开、正从原图补）并排面板先放的原图：不带框，按页序，画好一页换上一页（之前铺白纸）。 */
export async function plainPages(o: Originals): Promise<Element[]> {
  const NS = "http://www.w3.org/2000/svg";
  const pages = await o.pages.catch(() => [] as OriginalPage[]);
  return pages.map((pg) => {
    const svg = document.createElementNS(NS, "svg");
    svg.setAttribute("class", "omr-side-page");
    svg.setAttribute("viewBox", `0 0 ${pg.w} ${pg.h}`);
    void pg.rendered.then((r) => {
      if (!r) return;
      const img = document.createElementNS(NS, "image");
      for (const [k, v] of [["x", 0], ["y", 0], ["width", pg.w], ["height", pg.h]] as const) img.setAttribute(k, String(v));
      img.setAttribute("href", r.url);
      img.setAttribute("preserveAspectRatio", "none");
      svg.appendChild(img);
    });
    return svg;
  });
}

/** 简谱：各张原图按识别时的拼法铺到位图 `bin` 上（Rust `RasterInk::load`：左对齐、上下接着、不留缝，整体过宽才统一缩）；
 *  PDF 的转曲矢量页（Rust `stack`：各页整页按同一缩放渲出、同样拼起）也这样铺。位图取页里内嵌图的 PDF 底图框不住整页，
 *  与整页拼图宽高比对不上（跳过的空白页同此），不铺；哪张没画出来也不画，为 null */
export async function wholePageView(o: Originals, bin: Binary): Promise<PageView> {
  const d = await o.doc.catch(() => null);
  if (!d || !d.sizes.length) return null;
  const maxW = Math.max(...d.sizes.map((s) => s.w));
  const sumH = d.sizes.reduce((n, s) => n + s.h, 0);
  // 各页渲图取整，几页累下来差几个像素；差到 0.5% 就不是同一种拼法
  if (d.pdf && Math.abs((bin.h / bin.w) / (sumH / maxW) - 1) > 0.005) return null;
  const rendered = await Promise.all((await o.pages.catch(() => [] as OriginalPage[])).map((p) => p.rendered));
  if (rendered.length !== d.sizes.length || rendered.some((r) => !r)) return null;
  const sx = bin.w / maxW;
  const sy = bin.h / sumH;
  let y = 0;
  const tiles = d.sizes.map((s, i): PageTile => {
    const tl = { url: rendered[i]!.url, x: 0, y: y * sy, w: s.w * sx, h: s.h * sy };
    y += s.h;
    return tl;
  });
  return { x: 0, y: 0, w: bin.w, h: bin.h, tiles };
}

/** 并排原图各页的整页底图：整页渲染图按底图在页上的位置（Rust `staff_binary` 交来的 `place`；`docPages` 是各页在原图文档里的页号）
 *  摆到底图坐标里。逐页一个 promise，画好一页先给一页；取不到的页为 null（照旧画底图）。 */
export function staffPageViews(o: Originals, res: StaffReviewResult, place: readonly PageBinary["place"][], docPages: readonly number[]): Promise<PageView>[] {
  return res.pages.map(async (p, i): Promise<PageView> => {
    const bin = p.result.raster?.bin;
    const pl = place[i];
    const dp = docPages[i];
    if (!bin || !pl || dp === undefined) return null;
    const r = await ((await o.pages.catch(() => [] as OriginalPage[]))[dp]?.rendered ?? Promise.resolve(null));
    if (!r) return null;
    const sx = bin.w / pl.rect.w, sy = bin.h / pl.rect.h;
    const tile = { url: r.url, x: -pl.rect.x * sx, y: -pl.rect.y * sy, w: pl.pageW * sx, h: pl.pageH * sy };
    return { ...tile, tiles: [tile] };
  });
}

function tileImages(v: NonNullable<PageView>): SVGImageElement[] {
  return v.tiles.map((tl) => {
    const img = document.createElementNS("http://www.w3.org/2000/svg", "image");
    for (const [k, n] of [["x", tl.x], ["y", tl.y], ["width", tl.w], ["height", tl.h]] as const) img.setAttribute(k, String(n));
    img.setAttribute("href", tl.url);
    img.setAttribute("preserveAspectRatio", "none");
    img.style.setProperty("image-orientation", "none"); // 识别时 JPEG 原样包进 PDF、不认 EXIF 方向，底图也不转
    return img;
  });
}

/** 原图上一小块的放大图：框住 `box`，四周多留几个框高，看得到它在谱里的上下文 */
export function cropPage(bin: Binary, view: PageView, box: { x: number; y: number; w: number; h: number }): SVGSVGElement {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("class", "omr-crop");
  const u = Math.min(box.w, box.h);
  const h = box.h + u * 5;
  const w = Math.max(box.w + u * 4, h * 2);
  svg.setAttribute("viewBox", `${box.x + box.w / 2 - w / 2} ${box.y + box.h / 2 - h / 2} ${w} ${h}`);
  svg.append(...(view ? tileImages(view) : [baseImage(bin)]));
  const r = document.createElementNS(NS, "rect");
  const pad = u * 0.25;
  for (const [k, n] of [["x", box.x - pad], ["y", box.y - pad], ["width", box.w + pad * 2], ["height", box.h + pad * 2], ["rx", pad]] as const) r.setAttribute(k, String(n));
  svg.appendChild(r);
  return svg;
}

/** 并排面板的一页：原图 + 每个音一个框（`data-id` = 排版稿里的元素 id）。 */
export function sidePage(bin: Binary, boxes: { id: ElementId; x: number; y: number; w: number; h: number }[], view?: Promise<PageView>): SVGSVGElement {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("class", "omr-side-page");
  svg.setAttribute("viewBox", `0 0 ${bin.w} ${bin.h}`);
  if (view) {
    // 整页原图画好之前先铺白纸（不然面板黑着），画好了铺上（白纸留着垫几张图宽窄不齐的空当）：框仍按位图坐标，viewBox 把页面伸出去的那截框进来
    const paper = document.createElementNS(NS, "rect");
    for (const [k, v] of [["x", 0], ["y", 0], ["width", bin.w], ["height", bin.h]] as const) paper.setAttribute(k, String(v));
    paper.setAttribute("fill", "#fff");
    svg.appendChild(paper);
    void view.then((v) => {
      if (!v) return void paper.replaceWith(baseImage(bin));
      svg.setAttribute("viewBox", `${v.x} ${v.y} ${v.w} ${v.h}`);
      paper.after(...tileImages(v));
    });
  } else {
    svg.appendChild(baseImage(bin));
  }
  for (const b of boxes) {
    const pad = Math.max(3, b.h * 0.25);
    const r = document.createElementNS(NS, "rect");
    r.setAttribute("class", "omr-side-hit");
    r.dataset.id = String(b.id);
    r.setAttribute("x", String(b.x - pad));
    r.setAttribute("y", String(b.y - pad));
    r.setAttribute("width", String(b.w + pad * 2));
    r.setAttribute("height", String(b.h + pad * 2));
    r.setAttribute("rx", String(pad));
    svg.appendChild(r);
  }
  return svg;
}
