// 格式参考里示例谱的渲染：一次性的 painter，不碰实时谱面，只共用 SMuFL 元数据。
import { PaintResources, ScorePainter } from "../layout/painter";
import type { PageBox } from "../layout/scoreindex";
import { JpwFile, LayoutSection } from "../jpword/jpwfile";
import { jpwToScoreDoc } from "../model/fromjpw";
import { parse123 } from "../abcfamily/parse";
import type { ScoreDoc } from "../model/doc";
import type { StyleSheet } from "../style/sheet";
import { THEMES, computeStyleForPaper, themeOfMode } from "../style/themes";
import type { MetaData } from "../smufl/smufl";

/**
 * Render a standalone `.jpwabc` snippet to its own `<svg>` for the help /
 * notation documentation examples. Returns null on parse/layout failure so
 * the caller can silently drop unsupported examples.
 * The svg's viewBox is cropped to the page's ink box (from the layout).
 *
 * `titlePage: true` renders the standalone title page (Title/SubTitle/credit/
 * expression layout); otherwise renders the first content page with its
 * footer (running title + page number) stripped so only the music remains.
 */
export function renderExampleSvg(meta: MetaData, jpwabc: string, opts: ExampleOpts = {}): SVGSVGElement | null {
  let f: JpwFile | null;
  try {
    f = JpwFile.fromString(jpwabc);
  } catch {
    return null;
  }
  if (!f) return null;
  let doc;
  try {
    doc = jpwToScoreDoc(f);
  } catch {
    return null;
  }
  return renderExampleScore(meta, doc, f.getSection(LayoutSection)?.desc ?? null, opts);
}

/** 同上，源码是 123（与编辑器里 123 的简谱档同一条路）。有 error 诊断即不画。 */
export function render123ExampleSvg(meta: MetaData, text: string, opts: ExampleOpts = {}): SVGSVGElement | null {
  let doc;
  try {
    doc = parse123(text);
    if (doc.diagnostics.some((d) => d.severity === "error")) return null;
  } catch {
    return null;
  }
  return renderExampleScore(meta, doc, null, opts);
}

interface ExampleOpts { width?: number; height?: number; titlePage?: boolean }

/** 示例用的样式表：**出厂的简谱档**（印刷主题），不带当前文档与用户的纸张、字体层。
 *  与编辑器简谱档同一套预设——多段词叠排、反复不展开、和弦与段落词、标题块排在谱行上方。 */
let exampleStyle: StyleSheet | null = null;
function exampleStyleSheet(): StyleSheet {
  return (exampleStyle ??= computeStyleForPaper([THEMES[themeOfMode("original")]], { mode: "original", engine: "jianpu" }));
}

/** 一次性 painter 排一份文档、取第一页（不碰实时谱面，共用 App 的 SMuFL 元数据）。 */
function renderExampleScore(
  meta: MetaData,
  doc: ScoreDoc,
  breakDesc: string | null,
  opts: ExampleOpts,
): SVGSVGElement | null {
  // 纸宽约等于卡片宽（1:1 显示）：长示例在纸上折行，而不是排成一长条再整体缩小
  const width = opts.width ?? 760;
  const height = opts.height ?? 540;
  const p = new ScorePainter(PaintResources.fixed(meta));
  try {
    p.loadSync({
      view: "original",
      doc,
      breakDesc,
      style: exampleStyleSheet(),
      // 示例画在压暗的米白纸上（styles.css 的 --help-paper），墨色也从纯黑收一档，
      // 免得深色界面上黑白对比过硬。真正的谱面预览仍是纯白纸 + 用户设定的颜色。
      ink: 0xff1a1a1a,
      page: { w: width, h: height },
      // 带标题的示例排简谱档的第一页（标题块 + 谱行）；其余只排谱行
      snippet: !opts.titlePage,
    });
    if (p.pageCount === 0) return null;
    const svg = p.renderPage(0);
    cropToInk(svg, p.pageInk(0));
    return svg;
  } catch {
    return null;
  }
}

/** 示例 svg 默认是整页 viewBox：裁到整页**墨迹**的紧包围盒（排版给的，文字按字形实量、SMuFL 字按元数据紧盒），
 *  按 1:1 显示、超宽按比例缩。不能按字体盒裁：Bravura 的行盒有两个字号高，一个升降号、三连音数字就把裁出来的一块撑出一大片空白。 */
function cropToInk(svg: SVGSVGElement, ink: PageBox | undefined): void {
  if (!ink || ink.x1 <= ink.x0 || ink.y1 <= ink.y0) return;
  const pad = 6;
  const vw = ink.x1 - ink.x0 + pad * 2;
  const vh = ink.y1 - ink.y0 + pad * 2;
  svg.setAttribute("viewBox", `${ink.x0 - pad} ${ink.y0 - pad} ${vw} ${vh}`);
  svg.style.width = `${vw}px`;
  svg.style.maxWidth = "100%";
  svg.style.height = "auto";
  svg.style.aspectRatio = `${vw} / ${vh}`;
}
