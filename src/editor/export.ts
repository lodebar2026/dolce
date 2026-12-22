// Export: PNG (rasterize page SVG), PDF, MIDI (SMF), PPTX.
import type { App } from "./app";
import { toMidi } from "../score/play";
import { buildPptx } from "./pptxexport";
import { pptxPainter } from "./paintreq";
import { ScorePainter } from "../layout/painter";
import { pageScenes } from "../layout/scenejson";
import { isTauriRuntime, saveBytes } from "./fileio";
import { CONVERT_TARGETS, targetSpec, type ConvertTarget } from "../convert/targets";
import { asset } from "../common/asset";
import { scoreDocToMusicXml } from "../model/toxml";
import { sectionLineStarts, staffLayoutDoc } from "../jianpu/layoutdoc";
import { loadScoreDoc } from "../model/fromxml";
import { jpwToScoreDoc } from "../model/fromjpw";
import type { ScoreDoc } from "../model/doc";
import { JpwFile } from "../jpword/jpwfile";
import { engravedMusicXml } from "./xmllayout";
import { KIND_CONFIG, type ExportUse } from "./scorekind";
import { colorToCss } from "../common/geom";
import { t, type MsgKey } from "../i18n";

const SVG_NS = "http://www.w3.org/2000/svg";

function svgSize(svg: SVGSVGElement): { width: number; height: number } {
  const viewBox = svg.getAttribute("viewBox")?.trim().split(/[\s,]+/).map(Number);
  if (viewBox?.length === 4 && viewBox[2] > 0 && viewBox[3] > 0) {
    return { width: viewBox[2], height: viewBox[3] };
  }
  const width = Number.parseFloat(svg.getAttribute("width") ?? "");
  const height = Number.parseFloat(svg.getAttribute("height") ?? "");
  if (width > 0 && height > 0) return { width, height };
  const rect = svg.getBoundingClientRect();
  if (rect.width > 0 && rect.height > 0) return { width: rect.width, height: rect.height };
  throw new Error(t("export.noPageSize"));
}

const musicFontDataUrls = new Map<string, Promise<string>>();
async function musicFontDataUrl(file: string): Promise<string> {
  if (!musicFontDataUrls.has(file)) {
    musicFontDataUrls.set(file, fetch(asset(`redist/${file}`))
      .then((r) => r.arrayBuffer())
      .then((buf) => {
        let bin = "";
        const bytes = new Uint8Array(buf);
        for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
        return `data:font/woff2;base64,${btoa(bin)}`;
      }));
  }
  return musicFontDataUrls.get(file)!;
}

/** Serialize a page <svg> with Bravura embedded so it rasterizes faithfully.
 *  `bg` 是纸张底色（CSS 颜色）——SVG 自身是透明的，不铺底导出的 PNG 会是透明背景。 */
async function svgToBytes(svg: SVGSVGElement, scale: number, bg = "#fff"): Promise<Uint8Array> {
  const { width: w, height: h } = svgSize(svg);
  const clone = svg.cloneNode(true) as SVGSVGElement;
  clone.setAttribute("xmlns", SVG_NS);
  clone.setAttribute("width", String(w));
  clone.setAttribute("height", String(h));
  clone.removeAttribute("style");

  const style = document.createElementNS(SVG_NS, "style");
  const [bravura, bravuraText] = await Promise.all([
    musicFontDataUrl("Bravura.woff2"),
    musicFontDataUrl("BravuraText.otf"),
  ]);
  style.textContent =
    `@font-face{font-family:"Bravura";src:url("${bravura}") format("woff2");}` +
    `@font-face{font-family:"Bravura Text";src:url("${bravuraText}") format("opentype");}`;
  clone.insertBefore(style, clone.firstChild);

  const svgText = new XMLSerializer().serializeToString(clone);
  const url = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svgText);

  const img = new Image();
  await new Promise<void>((res, rej) => {
    img.onload = () => res();
    img.onerror = () => rej(new Error("svg image load failed"));
    img.src = url;
  });

  const canvas = document.createElement("canvas");
  canvas.width = Math.round(w * scale);
  canvas.height = Math.round(h * scale);
  const ctx = canvas.getContext("2d")!;
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(img, 0, 0, canvas.width, canvas.height);

  const blob = await new Promise<Blob | null>((res) => canvas.toBlob(res, "image/png"));
  if (!blob) throw new Error("toBlob failed");
  return new Uint8Array(await blob.arrayBuffer());
}

function baseName(app: App): string {
  // 五线谱/混排档不重排简谱那侧（在这两档里打开的文档，简谱排版器还停在上一份），标题取混排排版器的
  const mixedTitle = app.mode === "mixed" ? app.mixedPainter?.title.split("\n")[0] : "";
  if (mixedTitle) return mixedTitle;
  return app.painter.title.split("\n")[0] || t("file.untitled");
}

export async function exportMidi(app: App): Promise<void> {
  const src = app.playable();
  if (!src) throw new Error(t("export.noLines"));
  const bytes = toMidi(src, app.playback.options());
  await saveBytes(bytes, `${baseName(app)}.mid`, "audio/midi");
}

export async function exportPptx(app: App): Promise<void> {
  // 一律按**投影档**出片（两种格式同一条投影档排版）：屏幕在简谱档也导得出 PPT 观感，
  // 切到投影档预览则是所见即所得。字号/纸张取投影档那一套设置。
  const bytes = await buildPptx(await (await pptxPainter(app)).pptxSource(), app.style.colorsOf("expanded").bg);
  await saveBytes(
    bytes,
    `${baseName(app)}.pptx`,
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
  );
}

/** 投影档那份排版器，见 `paintreq.ts::pptxPainter`（无头排版会话也用它）。 */
export { pptxPainter };

const MUSICXML_MIME = "application/vnd.recordare.musicxml+xml";

/** 导出 MusicXML（简谱档与混排档）。 */
export async function exportMusicXml(app: App): Promise<void> {
  await saveBytes(
    new TextEncoder().encode(await buildMusicXml(app)),
    `${baseName(app)}.musicxml`,
    MUSICXML_MIME,
  );
}

/** 当前文档 → MusicXML 文本。**保存回 `.musicxml` 原文件与「导出 MusicXML」共用这一条**。
 *
 *  只有两条路：混排预览有底本 → 底本原样；否则由唯一写出端
 *  `toxml.ts::scoreDocToMusicXml` 整份重写——`.jpwabc` 先经 `jpwToScoreDoc` 进模型，速度、房号（由 `.Repeat` 反推）、
 *  绝对音高都由投影层 `xmlproject.ts` 补（与 123/文本谱同一条路）。 */
export async function buildMusicXml(app: App): Promise<string> {
  const base = app.mixedDoc?.source;
  // `.musicxml` 的混排：底本即五线谱原文，原样给出（文本格式的混排底本是由下面这条派生的，不算原文）
  if (base && app.docFormat === "musicxml" && app.mode === "mixed") return base;
  return sourceMusicXml(app);
}

/** 当前**源文**经唯一写出端投成 MusicXML（不看混排底本），带上给第三方软件看的版面坐标：
 *  由五线谱引擎按设置里的纸排一遍（`editor/xmllayout.ts`），与屏幕上的五线谱同一套分行，坐标交给写出端。
 *  谱里自带版面的原样不动。 */
export async function sourceMusicXml(app: App): Promise<string> {
  return engravedMusicXml(loadScoreDoc(sourceMusicXmlBare(app)), app.staffPage, app.docFormat === "abc" && !app.lines.phraseOn);
}

/** 同上，但**不带版面坐标**。文本格式进五线谱/混排走这一份（`App._ensureMixedDoc` 写出后再读回成 `mixedDoc`）：
 *  排版器见了坐标就照用，不带坐标才自己铺排（`layoutpass.ts`，五线谱识别的产物也走这条）。 */
export function sourceMusicXmlBare(app: App, opts: { sourceIds?: boolean } = {}): string {
  // `.jpwabc` 用排版器那份模型，元素 id 才对得上
  let doc: ScoreDoc | null;
  if (app.docFormat === "jpwabc") {
    const f = JpwFile.fromString(app.getText());
    if (!f) throw new Error(t("export.jpwUnreadable"));
    doc = app.jpwDoc ?? jpwToScoreDoc(f);
  } else {
    doc = app.currentScoreDoc();
    if (!doc) throw new Error(t("export.noLines"));
  }
  // 换行：乐句档按五线谱自己量宽断句（小节中间的也原位断）；ABC 照源文的换行（`App.staffRequest` 当硬断点）；
  // 否则照简谱视图实际排出的行。后两种以外都是自动铺排的优选断点
  // 123 / ABC 的五线谱系版面写了照源、每行 N 小节、装满或段落断点：落在副本上、照写的换行（`App.staffRequest` 当硬断点）
  const inText = app.docFormat === "123" || app.docFormat === "abc";
  const laid = inText ? staffLayoutDoc(doc, app.staffLayoutName) : null;
  if (laid) return scoreDocToMusicXml(laid, { lineStarts: null, midLineStarts: false, sourceIds: opts.sourceIds });
  let phrase = app.lines.phraseOn ? app.staffPhraseLineStarts(doc) : null;
  if (phrase && inText) phrase = new Set([...phrase, ...sectionLineStarts(doc, app.staffLayoutName)]);
  const lineStarts = phrase ?? (app.docFormat === "abc" ? null : app.jianpuLineStarts());
  // `sourceIds`：`<note>` 带源元素 id，读回的五线谱模型靠它对回代码区（只给 `App._ensureMixedDoc`，导出不带）
  return scoreDocToMusicXml(doc, { lineStarts, midLineStarts: phrase !== null, sourceIds: opts.sourceIds });
}

/** 文本谱/123/ABC → MusicXML。`.musicxml` 那一档文档里就是 XML（原文或 `editScoreDoc` 整份重写过的），原样给出。 */
export async function exportFanqieMusicXml(app: App): Promise<void> {
  const text = app.docFormat === "musicxml" ? app.getText() : await buildMusicXml(app);
  await saveBytes(new TextEncoder().encode(text), `${baseName(app)}.musicxml`, MUSICXML_MIME);
}

/** 五线谱这一路的会话：五线谱 / 混排档，或五线谱识别（`.musicxml`）的核对视图。导出图按五线谱排版出。 */
// 五线谱识别的对照视图，原文换成了 ABC / 123 也是五线谱会话
const isStaffSession = (app: App): boolean => app.mode === "mixed" || (app.mode === "recognize" && app.omr.staff.staffSession);

/** 简谱档排版器。屏幕上已是简谱档就直接用；识别模式（谱面区是核对视图、不随改动重排）与别的档另排一份。 */
async function originalPainter(app: App, paged: boolean): Promise<ScorePainter> {
  const cur = app.painter;
  if (!paged && app.mode === "jp" && cur.renderer === "jianpu" && cur.jianpuView === "original") return cur;
  const req = app.originalRequest(paged);
  if (!req) throw new Error(t("export.noLines"));
  const p = new ScorePainter(cur.resources);
  await p.load(req);
  return p;
}

/** 五线谱 / 混排排版器。混排档用屏幕上那个；五线谱识别的核对视图按混排档的设置另排一份。 */
async function staffPainter(app: App, paged: boolean): Promise<ScorePainter> {
  if (!paged && app.mixedPainter) return app.mixedPainter;
  const req = app.staffRequest(paged);
  if (!req) throw new Error(t("export.noLines"));
  const p = new ScorePainter(app.painter.resources);
  await p.load(req);
  return p;
}

/** 眼下的纸是长图 */
const isLong = (app: App): boolean => (isStaffSession(app) ? app.staffPage.heightPt === null : app.jpLongImage);

/** 按排版效果出图的那个排版器与文件名（不带扩展名）。`paged`：长图也要分页，另排一份。 */
async function layoutPainter(app: App, paged = false): Promise<{ painter: ScorePainter; name: string }> {
  const painter = isStaffSession(app) ? await staffPainter(app, paged) : await originalPainter(app, paged);
  if (painter.pageCount === 0) throw new Error(t("export.noSvg"));
  return { painter, name: painter.title.split("\n")[0] || baseName(app) };
}

/** 长图：整张出 PNG（长图不分页，只有一页；万一多页就逐页各出一张）。 */
export async function exportLayoutPng(app: App): Promise<void> {
  const { painter, name } = await layoutPainter(app);
  for (let i = 0; i < painter.pageCount; i++) {
    const bytes = await svgToBytes(painter.renderPage(i), 2, colorToCss(app.style.bgColor));
    const file = painter.pageCount === 1 ? `${name}.png` : t("export.pngName", { name, n: i + 1 });
    await saveBytes(bytes, file, "image/png");
  }
}

/** 全部页出一份 PDF；纸选的是长图时照同宽的纸分页。桌面版走原生矢量（`export_scene_pdf`）；网页版有本地字体授权出矢量、否则逐页栅格（`pdfexport.ts`）。 */
export async function exportLayoutPdf(app: App): Promise<void> {
  const { painter, name } = await layoutPainter(app, isLong(app));

  if (isTauriRuntime()) {
    const { invoke } = await import("@tauri-apps/api/core");
    const { save } = await import("@tauri-apps/plugin-dialog");
    const outPath = await save({ defaultPath: `${name}.pdf`, filters: [{ name: "PDF", extensions: ["pdf"] }] });
    if (!outPath) return;
    // 场景交 Rust 写出端（`dolce_export::scene`）：真文字（可选可搜）、字体嵌子集，嵌不了的转曲并叠不可见文字层
    const scenes = await pageScenes(painter);
    const pages = scenes.map((scene, i) => ({ scene, ...painter.pageSize(i) }));
    // 命令只回字节，写盘走 fs 插件，受 capability 的写入范围管（见 `src-tauri/src/lib.rs::export_scene_pdf`）
    const bytes = await invoke<ArrayBuffer>("export_scene_pdf", { pages, bg: app.style.bgColor, title: name });
    const { writeFile } = await import("@tauri-apps/plugin-fs");
    await writeFile(outPath, new Uint8Array(bytes));
  } else {
    // 写出端在 Rust（dolce-export-wasm，按需载入）：给了本地字体出矢量，否则逐页栅格
    const { vectorPdf, rasterPdf } = await import("./pdfexport");
    let bytes = await vectorPdf(painter, app.style.bgColor, name);
    if (!bytes) {
      const pages = [];
      for (let i = 0; i < painter.pageCount; i++) {
        pages.push({ png: await svgToBytes(painter.renderPage(i), 2, colorToCss(app.style.bgColor)), ...painter.pageSize(i) });
      }
      bytes = await rasterPdf(pages, name);
    }
    await saveBytes(bytes, `${name}.pdf`, "application/pdf");
  }
}

/** 一个导出项。`note`：一句补充（按哪个版面排、是什么） */
export interface ExportItem {
  id: string;
  label: string;
  note?: string;
  run(app: App): Promise<void>;
}

/** 导出页的一组，按用途分。`more` 收在「更多格式」里 */
export interface ExportGroup {
  id: ExportUse;
  items: ExportItem[];
  more?: ExportItem[];
}

/** 当前文档就是这种格式（文本谱按方言分）。 */
const isCurrentFormat = (app: App, id: ConvertTarget): boolean => {
  const spec = targetSpec(id);
  return app.docFormat === spec.docFormat && (spec.docFormat !== "fanqie" || app.fanqieDialect === id);
};

/** 换一种源格式另存（`FileSession.saveAsFormat`）：**写之前先列出目标格式装不下的东西**（`convert/capability.ts`），确认了才写，编辑器里仍是原文档。
 *  `.musicxml` 没有代码区，另存成文本格式就是「转成它再编辑」——转过去（`convertToTextDoc`）再落盘，之后编辑的就是新存的那份。 */
async function saveAsText(app: App, id: ConvertTarget): Promise<void> {
  if (app.docFormat !== "musicxml") return app.saveAsFormat(id);
  await app.importer.convertToTextDoc(id);
  if ((app.docFormat as string) !== "musicxml") await app.saveFileAs(); // 用户在丢失提示里取消了就还是 musicxml
}

/** 当前格式的显示名 */
function currentFormatName(app: App): string {
  if (app.docFormat === "musicxml") return "MusicXML";
  const same = CONVERT_TARGETS.find((x) => isCurrentFormat(app, x.id));
  return same?.label ?? app.adapter.defaultExt.replace(/^\./, "").toUpperCase();
}

/** 导出页摆什么。**版面图与 PPTX 不看现在停在哪一档**：打印一律出简谱档（在五线谱 / 混排档就出那一档），投影一律出投影档，
 *  不必先切过去才找得到。PDF 总有；纸选的是长图时另给一张 PNG。各组的次序、「给其他软件用」里谁在前随谱的种类（`scorekind.ts`）。识别来的谱出的是排版稿，不是原图上的叠加。 */
export function exportGroups(app: App): ExportGroup[] {
  const staff = isStaffSession(app);
  const view = staff ? (app.mixedShowJianpuLayer ? "mixed" : "staff") : "original";
  const note = t("export.byView", { view: t(`view.${view}` as MsgKey) });
  const long = isLong(app);
  const kind = app.scoreKind.value;
  const text = CONVERT_TARGETS.filter((x) => !isCurrentFormat(app, x.id))
    .map((x): ExportItem => ({ id: x.id, label: x.label, run: (a) => saveAsText(a, x.id) }));
  const save: ExportItem[] = [
    ...(app.omr.snapshot() ? [{ id: "project", label: t("export.project"), note: t("export.projectNote"), run: async (a: App) => void (await a.saveProject(true)) }] : []),
    { id: "current", label: t("export.currentFormat", { format: currentFormatName(app) }), run: async (a) => void (await a.saveFileAs()) },
  ];
  const xml: ExportItem = { id: "musicxml", label: "MusicXML", note: "MuseScore · Dorico · Sibelius · Finale", run: app.adapter.caps.layout === "scoredoc" && app.mode !== "mixed" ? exportFanqieMusicXml : exportMusicXml };
  const gp = (["gp5", "gp"] as const).map((g): ExportItem => ({ id: g, label: t(`fmt.target.${g}`), run: (a) => a.saveAsGp(g) }));
  const groups: ExportGroup[] = [
    { id: "print", items: [
      { id: "pdf", label: "PDF", note: long ? t("export.pagedNote", { by: note }) : note, run: exportLayoutPdf },
      ...(long ? [{ id: "png", label: "PNG", note: t("export.longNote", { by: note }), run: exportLayoutPng }] : []),
    ] },
    { id: "slides", items: [{ id: "pptx", label: "PPTX", note: t("export.byView", { view: t("view.expanded") }), run: exportPptx }] },
    { id: "listen", items: [{ id: "midi", label: "MIDI", run: exportMidi }] },
    { id: "apps", items: kind === "guitar" ? [...gp, xml] : [xml, ...gp], more: text },
    { id: "save", items: save },
  ];
  return KIND_CONFIG[kind].exports.map((id) => groups.find((g) => g.id === id)!);
}
