// 把谱带进来的几条路：打开、最近文件、识别（选图、拖入）、新建、示例、恢复草稿，以及回开始页。
// 落地由 `FileSession` / `Importer` / `OmrRun` 做，这里管前后：没存的先问、进工作台、识别没成退回开始页说明原因。
import { isTauriRuntime } from "./fileio";
import { byFileName, IMAGE_ACCEPT, IMAGE_EXT, isConvertedFile, isDocFile, isImageFile } from "../common/filetypes";
import { encodeJpwabc } from "./fileio";
import { newScoreText, type NewScoreSpec } from "./newscore";
import { notify } from "./ask";
import { SAMPLE } from "./sample";
import { t } from "../i18n";
import type { App } from "./app";
import type { Draft } from "./autosave";
import type { RecogInput } from "./omrrun";

export class OpenFlow {
  constructor(private readonly app: App) {
    // 识别一开始就有原图可看：撤掉遮罩、进工作台，不等识别完
    app.omr.run.onEarlyView = () => this.app.task.enterWork();
  }

  home(): void {
    this.app.playback.stop();
    this.app.task.enterStart();
  }

  async openScore(): Promise<void> {
    if (await this.app.openFile()) this.app.task.enterWork();
  }

  async openRecent(path: string): Promise<void> {
    if (!(await this.app.confirmReplace())) return;
    if (await this.app.files.openPath(path)) this.app.task.enterWork();
    else this.app.task.startMessage.value = { text: this.app.status, retry: false };
  }

  async sample(): Promise<void> {
    if (!(await this.app.confirmReplace())) return;
    // 走导入那条路：当前开着别的格式或识别会话时，示例（`.jpwabc`）也按自己的格式读
    await this.app.importer.importBytes(encodeJpwabc(SAMPLE), "sample.jpwabc");
    this.app.filePath = null;
    this.app.markClean(); // 示例谱不算没存的内容
    await this.app.showKindView();
    this.app.task.enterWork();
  }

  /** 新建空谱：选中第一拍，接着就能输入 */
  async create(spec: NewScoreSpec): Promise<void> {
    if (!(await this.app.confirmReplace())) return;
    const { format, text } = newScoreText({ ...spec, title: spec.title.trim() || t("new.untitled") });
    await this.app.importer.importBytes(new TextEncoder().encode(text), format === "123" ? "new.123" : "new.abc");
    this.app.filePath = null;
    this.app.setKind(spec.kind === "jianpu" ? "jianpu" : "staff");
    this.app.markClean(); // 一个音还没写，不算没存的内容
    await this.app.showKindView();
    this.app.task.enterWork();
    const first = this.app.syncView.index.ordered().find((e) => e.kind === "note");
    if (first) this.app.visual.select(first.from, first.to);
    this.app.scorePane.focus({ preventScroll: true });
  }

  async restoreDraft(d: Draft): Promise<void> {
    if (await this.app.files.restoreDraft(d)) this.app.task.enterWork();
  }

  // ---------------- 识别 ----------------
  /** 选图识别。没有没存的内容时不 await：浏览器版的 `input.click()` 得留在点击手势的同步调用栈里 */
  async pickImages(): Promise<void> {
    if (this.app.isDirty() && !(await this.app.confirmReplace())) return;
    if (isTauriRuntime()) {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const sel = await open({ multiple: true, filters: [{ name: t("start.filterImage"), extensions: [...IMAGE_EXT] }] });
      await this.recognizePaths(Array.isArray(sel) ? sel : typeof sel === "string" ? [sel] : []);
      return;
    }
    const input = document.createElement("input");
    input.type = "file";
    input.accept = IMAGE_ACCEPT;
    input.multiple = true;
    input.onchange = () => void this.recognizeWebFiles([...(input.files ?? [])]);
    input.click();
  }

  private async recognizePaths(paths: readonly string[]): Promise<void> {
    const { readFile } = await import("@tauri-apps/plugin-fs");
    const files: RecogInput[] = [];
    for (const p of [...paths].sort(byFileName)) files.push({ bytes: await readFile(p), name: p });
    await this.recognize(files);
  }

  private async recognizeWebFiles(picked: readonly File[]): Promise<void> {
    const files: RecogInput[] = [];
    for (const f of [...picked].sort((a, b) => byFileName(a.name, b.name))) {
      files.push({ bytes: new Uint8Array(await f.arrayBuffer()), mime: f.type, name: f.name });
    }
    await this.recognize(files);
  }

  /** 几张图（五线谱的多页）按文件名排成一首。选好就开始，中间不问设置；简谱还是五线谱自动判断 */
  private async recognize(files: readonly RecogInput[]): Promise<void> {
    if (!files.length) return;
    this.app.omr.kind = "auto";
    await this.watch(() => this.app.omr.run.recognizeFiles(files));
  }

  /** 识别前后的界面：开始时盖一层进度；没成的，从开始页来的退回去说明原因，在工作台里的出提示条 */
  private async watch(job: () => Promise<boolean>): Promise<void> {
    const { task } = this.app;
    const fromStart = task.atStart.peek();
    task.startMessage.value = null;
    task.board.value = "edit";
    task.covering.value = true;
    let ok = false;
    try {
      ok = await job();
    } finally {
      task.covering.value = false;
      if (ok) task.enterWork();
      else if (fromStart) {
        task.enterStart();
        task.startMessage.value = { text: this.app.status || t("start.recognizeFailed"), retry: this.app.omr.run.hasInputs };
      } else notify({ id: "recognize", kind: "warn", message: this.app.status || t("start.recognizeFailed") });
    }
  }

  /** 识别没成：转正、裁掉页边再认一次（横着拍、带了邻页的照片常见） */
  retryAdjusted(): void {
    void this.app.omr.run.showPages((ok) => {
      if (ok) this.app.task.enterWork();
      else this.app.task.startMessage.value = { text: this.app.status || t("start.recognizeFailed"), retry: true };
    });
  }

  // ---------------- 拖放 ----------------
  /** 整个窗口都能放：图片去识别，乐谱文件打开，别的不理 */
  async attachDrop(target: HTMLElement): Promise<void> {
    if (isTauriRuntime()) {
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      await getCurrentWebview().onDragDropEvent(async (event) => {
        target.classList.toggle("drag-active", event.payload.type === "enter" || event.payload.type === "over");
        if (event.payload.type !== "drop") return;
        const paths = event.payload.paths;
        const path = paths[0];
        if (!path || (!isImageFile(path) && !isDocFile(path))) return;
        if (!(await this.app.confirmReplace())) return;
        if (isImageFile(path)) await this.recognizePaths(paths.filter((p) => isImageFile(p)));
        else if (await this.app.files.openPath(path)) this.app.task.enterWork();
      });
      return;
    }
    target.addEventListener("dragover", (e) => {
      e.preventDefault();
      target.classList.add("drag-active");
    });
    target.addEventListener("dragleave", (e) => {
      if (!target.contains(e.relatedTarget as Node | null)) target.classList.remove("drag-active");
    });
    target.addEventListener("drop", (e) => {
      e.preventDefault();
      target.classList.remove("drag-active");
      // 文件清单在事件回调返回后就读不到了：先全取出来
      void this.dropWebFiles([...(e.dataTransfer?.files ?? [])]);
    });
  }

  private async dropWebFiles(files: readonly File[]): Promise<void> {
    const isImage = (f: File): boolean => isImageFile(f.name) || f.type.startsWith("image/");
    const file = files[0];
    if (!file || (!isImage(file) && !isDocFile(file.name))) return;
    if (!(await this.app.confirmReplace())) return;
    if (isImage(file)) return this.recognizeWebFiles(files.filter(isImage));
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (isConvertedFile(file.name)) {
      if (await this.app.importer.openConverted(bytes, file.name)) this.app.task.enterWork();
      return;
    }
    await this.app.importer.importBytes(bytes, file.name);
    this.app.task.enterWork();
    void this.app.onDocumentOpened();
  }
}
