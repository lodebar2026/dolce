// 把谱带进来的几条路：打开、最近文件、识别（选图、拖入）、新建、示例、恢复草稿，以及回开始页。
// 落地由 `FileSession` / `Importer` / `OmrRun` 做，这里管前后：没存的先问、进工作台、识别没成停在原图上说明原因。
import { signal } from "@preact/signals-core";
import { isTauriRuntime } from "./fileio";
import { byFileName, IMAGE_ACCEPT, IMAGE_EXT, isConvertedFile, isDocFile, isImageFile } from "../common/filetypes";
import { encodeJpwabc } from "./fileio";
import { newScoreText, type NewScoreSpec } from "./newscore";
import { askConfirm, notify } from "./ask";
import { SAMPLE } from "./sample";
import { t } from "../i18n";
import type { App } from "./app";
import type { Draft } from "./autosave";
import type { RecogInput, RecogKind } from "./omrrun";

export class OpenFlow {
  constructor(private readonly app: App) {
    // 识别一开始就有原图可看：撤掉遮罩、进工作台，不等识别完
    app.omr.run.onEarlyView = () => this.app.task.enterWork();
  }

  /** 没识别成时有没有原来的谱可回 */
  readonly canReturn = signal(false);

  home(): void {
    this.app.playback.stop();
    if (this.app.omr.run.failed.peek()) {
      this.app.omr.run.dropFailed();
      this.app.task.visited.value = this.canReturn.peek();
    }
    this.app.task.enterStart();
  }

  async openScore(): Promise<void> {
    if (await this.app.openFile()) this.app.task.enterWork();
  }

  async openRecent(path: string): Promise<void> {
    if (!(await this.app.confirmReplace())) return;
    if (await this.app.files.openPath(path)) this.app.task.enterWork();
    else this.app.task.startMessage.value = this.app.status;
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
    await this.watch(files);
  }

  /** 换了原图（转正、裁剪、增删）或改判简谱 / 五线谱，整首重新识别。改过谱的先说明会丢掉；没成就留着原来的结果 */
  async recognizeAgain(files: readonly RecogInput[] = this.app.omr.run.inputs, kind: RecogKind = this.app.omr.kind): Promise<boolean> {
    const { omr, task } = this.app;
    const was = omr.kind;
    if (kind === "hand" && !(await this.handAllowed())) return false;
    if (omr.run.failed.peek() || omr.sessionKind === null) {
      omr.kind = kind;
      return this.watch(files);
    }
    if (omr.run.editedSinceRecognition() && !(await askConfirm({ title: t("pages.lose.title"), message: t("pages.lose.body"), ok: t("pages.rerun"), danger: true }))) return false;
    omr.kind = kind;
    const ok = await omr.run.recognizeFiles(files);
    if (ok) {
      task.enterReview();
      this.offerHand();
    } else {
      omr.kind = was;
      if (omr.run.error !== null) notify({ id: "recognize", kind: "warn", message: t("omr.failed", { error: omr.run.error }) });
    }
    return ok;
  }

  /** 打开设置（界面建好后接上） */
  openSettings: (() => void) | null = null;

  /** 能不能把整页图交给 AI：没选 agent 的去设置；头一回说明整页图会发出去 */
  private async handAllowed(): Promise<boolean> {
    const { ai } = this.app.omr;
    if (!ai.ready) {
      this.openSettings?.();
      return false;
    }
    if (ai.llm.handTold) return true;
    if (!(await askConfirm({ title: t("omr.hand.told.title"), message: t("omr.hand.told.body"), ok: t("omr.hand.go") }))) return false;
    ai.llm = { ...ai.llm, handTold: true };
    this.app.saveSettings();
    return true;
  }

  /** 自动判断按印刷谱认完、看着却像手写的：提议改用 AI 转写。不自己发图，用户点了才发 */
  private offerHand(): void {
    const { run, ai, kind } = this.app.omr;
    if (!run.looksHand || kind !== "auto" || !isTauriRuntime()) return;
    notify({
      id: "hand", message: t(ai.ready ? "omr.hand.offer" : "omr.hand.offerSetup"),
      actions: [ai.ready ? { label: t("omr.hand.go"), run: () => void this.recognizeAgain(undefined, "hand") } : { label: t("omr.hand.setup"), run: () => this.openSettings?.() }],
    });
  }

  /** 不要没识别成的那批图了，回到原来的谱 */
  backToScore(): void {
    this.app.omr.run.dropFailed();
  }

  /** 识别前后的界面：开始时盖一层进度，原图一出来就进工作台。没成的停在原图上说明原因；取消的回到来的地方 */
  private async watch(files: readonly RecogInput[]): Promise<boolean> {
    const { task, omr } = this.app;
    const again = omr.run.failed.peek() !== null;
    const fromStart = task.atStart.peek(), visited = task.visited.peek();
    if (!again) this.canReturn.value = visited || !fromStart;
    task.startMessage.value = null;
    task.board.value = "edit";
    task.covering.value = true;
    try {
      const ok = await omr.run.recognizeFiles(files, { stay: true });
      if (ok) {
        task.enterReview();
        this.offerHand();
      } else if (omr.run.failed.peek()) task.enterWork();
      else if (omr.run.cancelled && (fromStart || again && !this.canReturn.peek())) {
        task.enterStart();
        task.visited.value = this.canReturn.peek();
      }
      return ok;
    } finally {
      task.covering.value = false;
    }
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
