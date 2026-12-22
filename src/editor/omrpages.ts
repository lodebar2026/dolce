// 识别用的原图：按什么顺序、哪几张合成一首。左栏「原图页」改的就是这张表（`src/ui/panels/PagesPanel.tsx`）。
//
// 可以挪、删、再加几张，图片还能旋转 90°、裁掉边上不要的部分；改完整首重新识别。
// 不做「只重跑一页」：整曲识别里各页串着前一页的拍号调号，一页单独重跑会和前后对不上；
// 其余页原样输入、识别是确定的，重跑结果不变，只是要等。
// PDF 只能挪和删（页面里的位图要另外取，不在这里改）。

import { computed, signal } from "@preact/signals-core";
import type { OmrRun, RecogInput } from "./omrrun";
import { t } from "../i18n";

export const isPdf = (f: RecogInput): boolean => f.mime === "application/pdf" || /\.pdf$/i.test(f.name ?? "");

/** 图片字节 → 位图（读不了的抛错） */
async function bitmapOf(f: RecogInput): Promise<ImageBitmap> {
  return createImageBitmap(new Blob([f.bytes as BlobPart], { type: f.mime ?? "image/png" }));
}

/** 画布 → PNG（无损：简谱路要二值化，JPEG 的块状噪声会伤细线） */
async function pngOf(canvas: HTMLCanvasElement, name: string | undefined): Promise<RecogInput> {
  const blob = await new Promise<Blob>((resolve, reject) => canvas.toBlob((b) => (b ? resolve(b) : reject(new Error(t("pages.encodeFailed")))), "image/png"));
  return { bytes: new Uint8Array(await blob.arrayBuffer()), mime: "image/png", name: (name ?? "page").replace(/\.[^.]+$/, "") + ".png" };
}

/** 顺时针转 90°。 */
export async function rotateImage(f: RecogInput): Promise<RecogInput> {
  const bmp = await bitmapOf(f);
  const c = document.createElement("canvas");
  c.width = bmp.height;
  c.height = bmp.width;
  const g = c.getContext("2d")!;
  g.translate(c.width, 0);
  g.rotate(Math.PI / 2);
  g.drawImage(bmp, 0, 0);
  bmp.close();
  return pngOf(c, f.name);
}

/** 按比例框（0–1）裁剪。 */
export async function cropImage(f: RecogInput, r: { x: number; y: number; w: number; h: number }): Promise<RecogInput> {
  const bmp = await bitmapOf(f);
  const sx = Math.round(r.x * bmp.width);
  const sy = Math.round(r.y * bmp.height);
  const sw = Math.max(1, Math.round(r.w * bmp.width));
  const sh = Math.max(1, Math.round(r.h * bmp.height));
  const c = document.createElement("canvas");
  c.width = sw;
  c.height = sh;
  c.getContext("2d")!.drawImage(bmp, sx, sy, sw, sh, 0, 0, sw, sh);
  bmp.close();
  return pngOf(c, f.name);
}

/** 裁剪框：整张图铺在遮罩上，按住拖出要留的那块，「裁剪」确认。返回比例框；放弃为 null。 */
function pickCrop(f: RecogInput): Promise<{ x: number; y: number; w: number; h: number } | null> {
  return new Promise((resolve) => {
    const overlay = document.createElement("div");
    overlay.className = "omr-crop-overlay";
    const url = URL.createObjectURL(new Blob([f.bytes as BlobPart], { type: f.mime ?? "image/png" }));
    const wrap = document.createElement("div");
    wrap.className = "omr-crop-wrap";
    const img = document.createElement("img");
    img.src = url;
    img.draggable = false;
    const box = document.createElement("div");
    box.className = "omr-crop-box";
    box.hidden = true;
    wrap.append(img, box);
    const bar = document.createElement("div");
    bar.className = "omr-crop-bar";
    const hint = document.createElement("span");
    hint.textContent = t("pages.crop.hint");
    const ok = document.createElement("button");
    ok.className = "modal-button-primary";
    ok.textContent = t("pages.crop");
    ok.disabled = true;
    const cancel = document.createElement("button");
    cancel.textContent = t("pages.cancel");
    bar.append(hint, cancel, ok);
    overlay.append(wrap, bar);
    document.body.append(overlay);
    let rect: { x: number; y: number; w: number; h: number } | null = null;
    let start: { x: number; y: number } | null = null;
    const frac = (ev: PointerEvent): { x: number; y: number } => {
      const b = img.getBoundingClientRect();
      return { x: Math.min(1, Math.max(0, (ev.clientX - b.left) / b.width)), y: Math.min(1, Math.max(0, (ev.clientY - b.top) / b.height)) };
    };
    const draw = (): void => {
      if (!rect) return;
      box.hidden = false;
      Object.assign(box.style, { left: `${rect.x * 100}%`, top: `${rect.y * 100}%`, width: `${rect.w * 100}%`, height: `${rect.h * 100}%` });
    };
    wrap.addEventListener("pointerdown", (ev) => {
      start = frac(ev);
      wrap.setPointerCapture(ev.pointerId);
    });
    wrap.addEventListener("pointermove", (ev) => {
      if (!start) return;
      const p = frac(ev);
      rect = { x: Math.min(start.x, p.x), y: Math.min(start.y, p.y), w: Math.abs(p.x - start.x), h: Math.abs(p.y - start.y) };
      draw();
    });
    wrap.addEventListener("pointerup", () => {
      start = null;
      ok.disabled = !rect || rect.w < 0.02 || rect.h < 0.02;
    });
    // Esc 只关裁剪框：捕获阶段先截下，别的快捷键不跟着响应
    const onKey = (ev: KeyboardEvent): void => {
      if (ev.key !== "Escape") return;
      ev.stopImmediatePropagation();
      ev.preventDefault();
      done(null);
    };
    document.addEventListener("keydown", onKey, true);
    const done = (r: typeof rect): void => {
      document.removeEventListener("keydown", onKey, true);
      overlay.remove();
      URL.revokeObjectURL(url);
      resolve(r);
    };
    ok.addEventListener("click", () => done(rect));
    cancel.addEventListener("click", () => done(null));
  });
}

const ACCEPTED = /\.(pdf|png|jpe?g|webp|bmp|gif|tiff?)$/i;

/** 左栏「原图页」正在改的列表。没动过就是这次识别用的那几份；换了一次识别，改了一半的作废 */
export class OmrPages {
  constructor(private readonly run: OmrRun) {}

  private readonly edited = signal<{ of: readonly RecogInput[]; list: readonly RecogInput[] } | null>(null);
  readonly list = computed<readonly RecogInput[]>(() => {
    const e = this.edited.value;
    return e && e.of === this.run.inputs ? e.list : this.run.inputs;
  });
  readonly changed = computed(() => this.list.value !== this.run.inputs);
  /** 正在旋转、裁剪（编码要一会儿）：这期间整张表锁住 */
  readonly busy = signal(false);
  readonly error = signal("");

  private set(list: readonly RecogInput[]): void {
    const of = this.run.inputs;
    // 挪回原样 = 没改
    this.edited.value = list.length === of.length && list.every((f, i) => f === of[i]) ? null : { of, list };
  }

  /** 第 `from` 份挪到第 `to` 个位置 */
  move(from: number, to: number): void {
    const list = [...this.list.peek()];
    if (this.busy.peek() || from === to || !list[from] || to < 0 || to >= list.length) return;
    const [f] = list.splice(from, 1);
    list.splice(to, 0, f!);
    this.set(list);
  }

  /** 至少留一份 */
  remove(i: number): void {
    const list = this.list.peek();
    if (!this.busy.peek() && list.length > 1) this.set(list.filter((_, k) => k !== i));
  }

  async add(files: readonly File[]): Promise<void> {
    const more: RecogInput[] = [];
    for (const f of files) {
      if (!/^image\/|^application\/pdf$/.test(f.type) && !ACCEPTED.test(f.name)) continue;
      more.push({ bytes: new Uint8Array(await f.arrayBuffer()), ...(f.type ? { mime: f.type } : {}), name: f.name });
    }
    if (more.length) this.set([...this.list.peek(), ...more]);
  }

  rotate(f: RecogInput): Promise<void> {
    return this.change(f, () => rotateImage(f));
  }

  crop(f: RecogInput): Promise<void> {
    return this.change(f, async () => {
      const r = await pickCrop(f);
      return r && cropImage(f, r);
    });
  }

  /** 做完按对象找回它现在的位置：期间可能加过图；整次识别都换了就不写回 */
  private async change(f: RecogInput, job: () => Promise<RecogInput | null>): Promise<void> {
    if (this.busy.peek()) return;
    this.busy.value = true;
    this.error.value = "";
    try {
      const out = await job();
      if (out && this.list.peek().includes(f)) this.set(this.list.peek().map((x) => (x === f ? out : x)));
    } catch (e) {
      this.error.value = t("pages.failed") + (e instanceof Error ? e.message : String(e));
    } finally {
      this.busy.value = false;
    }
  }
}
