import "./ui/tokens.css";
import "./styles.css";
import "./ui/kit/kit.css";
import "./ui/shell/shell.css";
import "./ui/panels/panels.css";
import "./ui/help/help.css";
import { MetaData } from "./smufl/smufl";
import { recordMeasure, setMeasureBackend } from "./common/measure";
import { browserMeasure, ensureFontsReady } from "./common/measure.browser";
import { asset } from "./common/asset";
import { App } from "./editor/app";
import { closeStaleDialogs, notify } from "./editor/ask";
import { isTauriRuntime } from "./editor/fileio";
import { OpenFlow } from "./editor/openflow";
import { attachPinchZoom } from "./editor/pinchzoom";
import { SAMPLE } from "./editor/sample";
import { setupSplitters } from "./editor/splitters";
import { initTheme } from "./editor/theme";
import { maybeAutoCheck } from "./editor/update";
import { PaintResources, ScorePainter } from "./layout/painter";
import { installLayoutHost, wasmPages, wireDump } from "./layout/rustlayout";
import { initLang, onLangChange, t } from "./i18n";
import { mountOverlays } from "./ui/overlays";
import { mountShell } from "./ui/shell/mount";
import { openSettings } from "./ui/panels/SettingsDialog";
import { draftName } from "./ui/shell/StartScreen";
import { loadDolce } from "./common/dolce";
import { preloadJcx } from "./common/jcx";

// 注册 Bravura 与 Bravura Text @font-face（替代 styles.css 里的静态声明），按 Vite base
// 解析字体 URL。和弦内的 csym 字形必须走真实 Text 变体，不能用普通 Bravura 等比模拟。
// Text 变体用的是只含 6 个 csym 字形的子集 BravuraText.otf（2.6 KB）。**别换回完整的那份**：
// 从前随仓库带的 BravuraText.woff2 浏览器根本加载不了（OTS：cmap 末段不是 0xFFFF-0xFFFF，
// Chromium/Edge 一律拒绝，`FontFace.load()` 抛 SyntaxError，boot 一路失败），
// 何况整份 500 KB 只为这 6 个字形也不值得。子集的 advance/bbox 与原字体逐字形相同。
async function registerBravura() {
  if (typeof FontFace === "undefined") return;
  const faces = [
    new FontFace("Bravura", `url(${asset("redist/Bravura.woff2")}) format("woff2")`),
    new FontFace("Bravura Text", `url(${asset("redist/BravuraText.otf")}) format("opentype")`),
  ];
  await Promise.all(faces.map((face) => face.load()));
  for (const face of faces) (document.fonts as FontFaceSet).add(face);
}

async function boot() {
  // 界面语言最先定：之后建的对话框、状态栏文字都按它走。
  initLang();
  initTheme();
  mountOverlays();
  setMeasureBackend(browserMeasure);
  // 演唱顺序、断句、时间轴、MIDI 在 dolce-wasm：排版与试听都同步调它，先载好；
  // .jcx 编解码那份码表大，空闲时后台取（开 / 存 .jcx 的入口再兜底等）
  await Promise.all([loadDolce(import.meta.env.BASE_URL), registerBravura()]);
  preloadJcx(import.meta.env.BASE_URL);
  await ensureFontsReady([
    { family: "Bravura", size: 40 },
    { family: "Bravura Text", size: 20 },
    { family: "PingFang SC", size: 28 },
  ]);
  const meta = await MetaData.shared();
  // 排版在 dolce-wasm：量字回调浏览器后端，SMuFL 元数据原文交过去（同一个文件，HTTP 缓存里取）
  installLayoutHost(await (await fetch(asset("redist/bravura_metadata.json"))).text());

  const codePane = document.getElementById("code-pane")!;
  const scorePane = document.getElementById("score-pane")!;

  const app = new App(meta, scorePane);
  app.loadSettings();
  app.visual.attach();
  app.omr.review.start(); // 没存过设置时 loadSettings 直接返回，不能挂在它后面
  app.mountEditor(codePane, SAMPLE);
  const win = window as unknown as { __app: App; __paint: ReturnType<typeof paintProbe>; __project: unknown; __xmlout: unknown; __fanqie: unknown;
    __j123: unknown; __pptx: unknown; __play: unknown };
  win.__app = app;
  // 统一排版器暴露（`new __paint.ScorePainter(__paint.resources)` + 请求），供混排 / 原样文档的无头回归脚本用。
  win.__paint = paintProbe(meta);
  // 桌面测速构建（VITE_DOLCE_BENCH=1）：按 DOLCE_BENCH 配置自动识别、量 OCR 各段后退出；正式构建整段剔除
  if (import.meta.env.VITE_DOLCE_BENCH) void import("./editor/desktopbench").then((b) => b.maybeRunDesktopBench());
  // 识别项目打包 / 自动保存草稿：`omr-project-check.mjs` 拿字节做存—开往返
  win.__project = Promise.all([import("./editor/omrproject"), import("./editor/autosave")]).then(([p, a]) => ({ ...p, ...a }));
  // 文本谱（番茄 / 有谱）解析与排版暴露，供 fanqie-*.mjs 回归。
  win.__fanqie = import("./fanqie");
  // PPTX 导出（拼料 + 投影档另排一遍那个 painter）暴露。
  win.__pptx = Promise.all([import("./editor/pptxexport"), import("./editor/export")])
    .then(([pptx, exp]) => ({ ...pptx, pptxPainter: exp.pptxPainter }));
  // 试听（PlaySource / 时间轴 / MIDI）与 MusicXML 读入暴露，供 play-check.mjs、sections-check.mjs 回归。
  win.__play = Promise.all([import("./score/play"), import("./model/fromxml")]).then(([play, fromxml]) => ({ ...play, ...fromxml }));
  // 123 格式与语义模型暴露，供要在页面里排版出图的回归脚本用（只读写模型的走 Node 侧的 `out/cli/j123.js`）。
  win.__j123 = Promise.all([
    import("./abcfamily/parse"), import("./abcfamily/emit"),
    import("./model/fromjpw"), import("./fanqie/parse"), import("./model/helpers"),
    import("./jianpu/jianpuinput"), import("./fanqie"),
    import("./model/fromxml"), import("./model/toxml"), import("./convert/capability"),
    import("./model/jianpuproject"), import("./model/jianpu"), import("./model/xmlproject"),
    import("./model/breaks"), import("./convert/jpwabc"),
  ]).then((
    [parse, emit, fromjpw, fromfanqie, helpers, jianpuinput, fanqie,
     fromxml, toxml, capability, jianpuproject, jianpu, xmlproject, breaks, jpwabc],
  ) => ({
    ...parse, ...emit, ...fromjpw, ...fromfanqie, ...helpers, ...jianpuinput, fanqie,
    ...fromxml, ...toxml, ...capability, ...jianpuproject, ...jianpu, ...xmlproject, ...breaks, ...jpwabc,
  }));
  // `.jpwabc` ↔ MusicXML 的读入与导出版面（`engravedMusicXml`：五线谱引擎排出导出版面，交给写出端）暴露，供 scripts/xml-roundtrip.mjs 回归
  // （写出端只有 `model/toxml.ts`，在 `__j123` 里）。
  win.__xmlout = Promise.all([
    import("./editor/xmllayout"), import("./jianpu/jianpuinput"), import("./model/fromxml"),
    import("./model/fromjpw"), import("./jpword/jpwfile"), import("./jpword/lex"),
  ]).then(([layout, jianpuinput, fromxml, fromjpw, jpwfile, parse]) =>
    ({ ...layout, ...jianpuinput, ...fromxml, ...fromjpw, ...jpwfile, ...parse }));

  const flow = new OpenFlow(app);
  flow.openSettings = () => openSettings(app);
  mountShell(app, flow);
  setupSplitters();
  app.pages.attachScroll();
  app.omr.sideView.attach(document.getElementById("omr-side")!);
  // 指针锚定的滚轮 / 捏合缩放（与并排原图栏共用）
  attachPinchZoom(scorePane, {
    get: () => app.zoom,
    set: (z) => app.setZoom(z),
    pages: () => scorePane.querySelectorAll(".score-page-wrap"),
  });
  wireKeys(app);
  // 切换界面语言：已开的对话框关掉（下次打开按新语言建），代码写的控件文字重出
  onLangChange(() => {
    closeStaleDialogs();
    app.relabel();
  });
  await flow.attachDrop(document.getElementById("body")!);
  await guardClose(app);

  // 上次没存的内容（自动保存的草稿）先收起来：自动加载上次的文件会把草稿当作已存删掉
  await app.files.keepDrafts();
  // 自动加载上次打开的文件（仅 Tauri；失败则保持示例文本，停在开始页）
  if (await app.tryRestoreLastFile()) app.task.enterWork();
  await app.files.dropSameDrafts();
  // 草稿在开始页列着；已经直接进了工作台就用提示条说一声
  const draft = app.files.kept.value[0];
  if (draft && !app.task.atStart.value) {
    notify({ id: "draft", message: t("start.draftToast", { what: draftName(draft) }), actions: [
      { label: t("start.draftRestore"), run: () => void flow.restoreDraft(draft) },
      { label: t("start.draftDiscard"), run: () => void app.files.discardDraft(draft) },
    ] });
  }

  // 静默检查新版本（仅桌面版，自身还会判开关与 24h 节流）。延后是为了不和
  // 启动页、OMR 模型加载抢资源；查不到就什么都不做。
  setTimeout(() => void maybeAutoCheck(), 8000);
}

/** 不分板块、不看焦点的键：缩放、翻页、帮助、取消识别。谱面、弹窗已经接走的（`defaultPrevented`）不再管 */
function wireKeys(app: App): void {
  window.addEventListener("keydown", (e) => {
    if (e.defaultPrevented) return;
    const mod = e.ctrlKey || e.metaKey;
    const act = (fn: () => void): void => {
      e.preventDefault();
      fn();
    };
    if (e.key === "F1") return act(() => app.task.openHelp());
    if (e.key === "Escape") return void (app.omr.run.busy && act(() => app.omr.run.cancel()));
    if (app.task.atStart.value) return;
    if (mod && (e.key === "=" || e.key === "+")) act(() => app.zoomBy(1.2));
    else if (mod && e.key === "-") act(() => app.zoomBy(1 / 1.2));
    else if (mod && e.key === "0") act(() => app.resetZoom());
    else if (e.key === "PageDown") app.pages.nextPage();
    else if (e.key === "PageUp") app.pages.prevPage();
    else if (e.key === "Home" && e.ctrlKey) app.pages.goToPage(0);
    else if (e.key === "End" && e.ctrlKey) app.pages.goToPage(1e9);
  });
}

/** 关页 / 关窗前有没存的内容先拦一下（草稿照存，真关了下次还能恢复）。 */
async function guardClose(app: App): Promise<void> {
  if (isTauriRuntime()) {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    let asking = false; // 确认框开着时再点关闭：不叠第二个框
    void getCurrentWindow().onCloseRequested(async (ev) => {
      if (asking) {
        ev.preventDefault();
        return;
      }
      asking = true;
      try {
        if (!(await app.confirmReplace(true))) ev.preventDefault();
      } finally {
        asking = false;
      }
    });
    return;
  }
  // 无头回归脚本（`navigator.webdriver`）不拦：没人去点那个离开确认框
  if (navigator.webdriver) return;
  window.addEventListener("beforeunload", (ev) => {
    if (app.isDirty()) ev.preventDefault();
  });
}

window.addEventListener("DOMContentLoaded", () => {
  boot().catch((e) => {
    console.error(e);
    // 错误文字可能带用户文件里的内容，按文本放、不拼 HTML
    const pre = document.createElement("pre");
    pre.style.cssText = "color:red;white-space:pre-wrap";
    pre.textContent = String(e?.stack ?? e);
    document.body.append(pre);
  });
});

/** 无头回归脚本用的排版入口：唯一的 `ScorePainter`、就绪的资源、五线谱缺省排版选项。 */
function paintProbe(meta: MetaData) {
  return {
    ScorePainter,
    resources: PaintResources.fixed(meta),
    // 宿主对账（dev layout-node-parity.mjs）：录下当前请求、在本页 wasm 上重排
    wireDump,
    wasmPages,
    // 录下此后的量字调用（交 `dolce-dev measure-check` 对原生）
    recordMeasure: () => recordMeasure(),
  };
}
