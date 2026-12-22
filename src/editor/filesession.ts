// 文件会话：打开 / 保存 / 另存、上次文件、自动保存草稿与未保存保护、存识别项目。
//
// 从 `app.ts` 原样搬出来的一块（照 `PlaybackController` / `OmrController` 的做法）：文档本身的状态
// （原文、格式、`filePath`）仍在 App，这里只通过 `FileHost` 要；读进来的内容怎么落地（`importBytes` /
// `openProject` / `adoptText`）也仍是 App 的事。

import { isOtherAppData, isTauriRuntime, saveBytes } from "./fileio";
import { DOC_EXT, acceptAttr, isConvertedFile, isProjectFile } from "../common/filetypes";
import { signal } from "@preact/signals-core";
import { clearDraft, loadDraft, loadKept, saveDraft, saveKept, type Draft } from "./autosave";
import { formatOf, type DocFormatId, type FormatAdapter } from "./formats";
import { describeLosses, planSave, TARGET_LABEL } from "../convert/capability";
import { scoreDocToGp, type GpTarget } from "./gp-import";
import { packProject, PROJECT_EXT, type ProjectSnapshot } from "./omrproject";
import { clearLastFile, forgetRecent, loadLastFile, loadRecent, pushRecent, saveLastFile } from "./settings";
import { targetSpec, type ConvertTarget } from "../convert/targets";
import { askChoice, askConfirm } from "./ask";
import { ensureJcx } from "../common/jcx";
import { t } from "../i18n";
import { targetLabel } from "../i18n/labels";
import type { ScoreDoc } from "../model/doc";

/** 文件会话向 App 要的那些能力（**列全**）。 */
export interface FileHost {
  filePath: string | null;
  readonly docFormat: DocFormatId;
  readonly adapter: FormatAdapter;
  readonly omr: { snapshot(): ProjectSnapshot | null; readonly review: { readonly confirmed: { peek(): ReadonlySet<string> } } };
  getText(): string;
  setStatus(s: string): void;
  importBytes(bytes: Uint8Array, name: string): void;
  /** MIDI、Guitar Pro 不走 `importBytes`：先转成谱，落地后不记路径（存不回原格式） */
  openConverted(bytes: Uint8Array, path: string): Promise<boolean>;
  openProject(bytes: Uint8Array, name: string, opts?: { draft?: boolean }): Promise<boolean>;
  adoptText(format: DocFormatId, text: string, filePath: string | null): void;
  readonly style: { loadBookSheet(): Promise<void> };
  /** 按谱种类进默认档 */
  showKindView(): Promise<void>;
  setKind(): void;
  onDocumentOpened(): Promise<void>;
  /** 当前文档的 `ScoreDoc`（丢失清单要用） */
  scoreDoc(): ScoreDoc | null;
  /** 当前文档 → 目标格式的文本；转不了返回 null */
  convertTo(target: ConvertTarget): string | null;
  documentTitle(): string;
  /** 存到 XML 路径上时写的那份 MusicXML（`export.ts::buildMusicXml`） */
  musicXmlForSave(): Promise<string>;
}

export class FileSession {
  constructor(private host: FileHost) {}

  /** 记住上次打开/保存的文件路径（仅 Tauri：浏览器路径不可复读）。 */
  rememberLastFile(path: string): void {
    saveLastFile(path);
    this.recent.value = pushRecent(path);
  }

  /** 最近打开、存过的文件（仅桌面版有路径可记），新的在前 */
  readonly recent = signal<readonly string[]>(isTauriRuntime() ? loadRecent() : []);

  /** 按路径打开（打开对话框选的、拖入的、最近文件）。读不出就报在状态栏，并从最近文件里去掉。 */
  async openPath(path: string): Promise<boolean> {
    let bytes: Uint8Array;
    try {
      const { readFile } = await import("@tauri-apps/plugin-fs");
      bytes = await readFile(path);
    } catch (e) {
      this.recent.value = forgetRecent(path);
      this.host.setStatus(t("file.openFailed", { name: path.replace(/^.*[\\/]/, ""), error: e instanceof Error ? e.message : String(e) }));
      return false;
    }
    if (isConvertedFile(path)) return this.host.openConverted(bytes, path);
    this.host.importBytes(bytes, path);
    this.host.filePath = path;
    this.rememberLastFile(path);
    void this.host.onDocumentOpened();
    return true;
  }

  /** 启动时尝试复读上次打开的文件（仅 Tauri）。返回 true 表示已加载，false 则保持示例文本。 */
  async tryRestoreLastFile(): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    const path = loadLastFile();
    // 别的应用的数据目录里的（微信收的文件等）不自动重开：没经用户点选去读，macOS 每次开机都要弹授权框（见 `isOtherAppData`）
    if (!path || isOtherAppData(path)) return false;
    try {
      const { readFile } = await import("@tauri-apps/plugin-fs");
      const bytes = await readFile(path);
      if (isProjectFile(path)) {
        if (!(await this.host.openProject(bytes, path))) throw new Error("bad project");
      } else this.host.importBytes(bytes, path);
      this.host.filePath = path;
      void this.host.style.loadBookSheet();
      if (!isProjectFile(path)) await this.host.showKindView();
      return true;
    } catch {
      // 文件已被移动/删除/不可读 — 忘掉它，回退到示例
      clearLastFile();
      return false;
    }
  }

  async openFile(): Promise<boolean> {
    // 没有没存的内容时不 await：浏览器版下面的 `input.click()` 得留在点击手势的同步调用栈里（Safari 隔一个 await 就不弹选文件框）
    if (this.isDirty() && !(await this.confirmReplace())) return false;
    if (isTauriRuntime()) {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const sel = await open({
        multiple: false,
        filters: [
          {
            name: t("filter.scoreDocs"),
            // 白名单只在 `common/filetypes.ts` 写一次；`.jpwabc` 另给大写形（部分系统区分）
            extensions: [...DOC_EXT, "JPWABC"],
          },
        ],
      });
      return typeof sel === "string" && this.openPath(sel);
    }

    return await new Promise<boolean>((resolve) => {
      const input = document.createElement("input");
      let settled = false;
      let changeStarted = false;
      const finish = (opened: boolean) => {
        if (settled) return;
        settled = true;
        resolve(opened);
      };
      input.type = "file";
      input.accept = acceptAttr(DOC_EXT);
      input.onchange = async () => {
        changeStarted = true;
        const file = input.files?.[0];
        if (!file) { finish(false); return; }
        const buf = new Uint8Array(await file.arrayBuffer());
        if (isConvertedFile(file.name)) {
          finish(await this.host.openConverted(buf, file.name));
          return;
        }
        this.host.importBytes(buf, file.name);
        this.host.filePath = file.name;
        finish(true);
        void this.host.onDocumentOpened();
      };
      window.addEventListener("focus", () => setTimeout(() => {
        if (!changeStarted) finish(false);
      }, 500), { once: true });
      input.click();
    });
  }

  /** 保存。返回存成了没有（对话框里取消了为 false）。 */
  async saveFile(): Promise<boolean> {
    // 有识别会话：存成识别项目（原图、识别结果、在改的原文一起），重开接着核对；只要文本用「另存为」
    if (this.host.omr.snapshot()) {
      return this.saveProject(false);
    }
    if (this.host.filePath && isTauriRuntime()) {
      // 存回原文件 = 原格式进原格式出，不会丢东西，不必问
      await this.writeTo(this.host.filePath);
      this.markClean();
      return true;
    }
    return this.saveFileAs();
  }

  async saveFileAs(): Promise<boolean> {
    // 落盘细节（对话框 / a[download]）统一在 fileio.saveBytes，这里只管记住路径。
    const dest = await saveBytes(await this.encodeForSave(), this.defaultSaveName());
    // 桌面版没给路径 = 对话框里取消了，没存
    if (!dest && isTauriRuntime()) return false;
    // 浏览器版下载不回路径，也算存过了
    this.markClean();
    if (!dest) return true;
    this.host.filePath = dest;
    this.rememberLastFile(dest);
    return true;
  }

  /** 跨格式另存为：**先算会丢什么，列给用户，确认了再写**（`convert/capability.ts`）。
   *  同格式存回不走这条——那是原文进原文出。 */
  async saveAsFormat(target: ConvertTarget): Promise<void> {
    const doc = this.host.scoreDoc();
    if (doc) {
      const losses = planSave(doc, target);
      if (losses.length) {
        const ok = await askConfirm({ title: t("saveAs.lossTitle"), message: describeLosses(target, losses), ok: t("saveAs.anyway", { format: TARGET_LABEL[target] }), danger: true });
        if (!ok) return;
      }
    }
    const text = this.host.convertTo(target);
    if (text === null) {
      this.host.setStatus(t("status.saveAsUnsupported", { target }));
      return;
    }
    const adapter = formatOf(targetSpec(target).docFormat);
    if (adapter.id === "jcx") await ensureJcx();
    const dest = await saveBytes(adapter.encode(text), (this.host.documentTitle() || t("file.untitled")) + adapter.defaultExt);
    if (!dest) return;
    const warn = adapter.encodeWarning?.(text);
    this.host.setStatus(t("status.savedAs", { format: targetLabel(target), ext: adapter.defaultExt }) + (warn ? `；${warn}` : ""));
  }

  /** 另存为 Guitar Pro（二进制，编辑器里仍是原文档）：先列装不下的、确认后写；写时略去的（多余声部、连音…）报在状态栏。 */
  async saveAsGp(target: GpTarget): Promise<void> {
    const doc = this.host.scoreDoc();
    if (!doc) {
      this.host.setStatus(t("status.saveAsUnsupported", { target: TARGET_LABEL[target] }));
      return;
    }
    const losses = planSave(doc, target);
    if (losses.length) {
      const ok = await askConfirm({ title: t("saveAs.lossTitle"), message: describeLosses(target, losses), ok: t("saveAs.anyway", { format: TARGET_LABEL[target] }), danger: true });
      if (!ok) return;
    }
    const ext = target === "gp5" ? ".gp5" : ".gp";
    const { bytes, warnings } = scoreDocToGp(doc, target);
    const dest = await saveBytes(bytes, (this.host.documentTitle() || t("file.untitled")) + ext);
    if (!dest) return;
    this.host.setStatus([t("status.savedAs", { format: TARGET_LABEL[target], ext }), ...warnings].join("；"));
  }

  // ---------------- 自动保存与崩溃恢复（`autosave.ts`） ----------------
  /** 与盘上（或刚打开时）一致的那份原文；null = 还没有这样一份（刚识别完、恢复的草稿） */
  private _cleanText: string | null = null;
  /** 那时确认过的待检查项（识别项目连它一起存） */
  private _cleanReview = "";
  private reviewStamp(): string {
    return [...this.host.omr.review.confirmed.peek()].join("\n");
  }
  /** 有没有没存的内容（标题旁的圆点）；`isDirty()` 随时现算，这个给界面用 */
  readonly dirty = signal(false);
  syncDirty(): void {
    this.dirty.value = this.isDirty();
  }
  /** 这份原文算是存过的（启动时的示例、新建的空谱） */
  adoptClean(text: string): void {
    this._cleanText = text;
    this._cleanReview = this.reviewStamp();
    this.syncDirty();
  }
  private _draftTimer: ReturnType<typeof setTimeout> | undefined;

  /** 有没存的内容：与盘上（或刚打开时）那份不一样，或根本没有那样一份（刚识别完、恢复的草稿）。 */
  isDirty(): boolean {
    return this.host.getText() !== this._cleanText || this.reviewStamp() !== this._cleanReview;
  }

  /** 要用别的内容换掉当前文档（打开、拖入、示例、识别）或关窗之前：有没存的内容就先问。返回 false = 用户不换了。 */
  async confirmReplace(closing = false): Promise<boolean> {
    if (!this.isDirty()) return true;
    const pick = await askChoice({
      title: t("unsaved.title"),
      message: t(closing ? "unsaved.closeBody" : "unsaved.body"),
      choices: [{ value: "discard", label: t("unsaved.discard"), kind: "danger" }, { value: "save", label: t("unsaved.save"), kind: "primary" }],
      cancel: t("dlg.cancel"),
    });
    if (pick === "discard") return true;
    if (pick !== "save") return false;
    // 没存成（取消了选路径、写盘出错）就停下，内容还在
    try {
      return await this.saveFile();
    } catch (e) {
      this.host.setStatus(t("file.saveFailed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    }
  }

  /** 现在的内容与盘上一致（刚存盘、刚打开）：草稿作废。 */
  markClean(): void {
    this.adoptClean(this.host.getText());
    clearTimeout(this._draftTimer);
    void clearDraft();
  }

  /** 改过之后 3 秒存一份草稿；内容与盘上一致就删掉草稿。识别会话连原图一起打包（恢复后不必重新识别）。 */
  _scheduleDraft(): void {
    clearTimeout(this._draftTimer);
    this._draftTimer = setTimeout(() => void this.writeDraft(), 3000);
  }

  private async writeDraft(): Promise<void> {
    const text = this.host.getText();
    if (!this.isDirty()) return clearDraft();
    const snap = this.host.omr.snapshot();
    await saveDraft({
      time: Date.now(), filePath: this.host.filePath, docFormat: this.host.docFormat, text,
      ...(snap ? { project: packProject(snap, __APP_VERSION__, true) } : {}),
    });
  }

  /** 上几次没存、还没决定要不要的草稿，新的在前（开始页列出来）。单独留着，新的草稿盖不掉它们。 */
  readonly kept = signal<readonly Draft[]>([]);

  /** 启动时先调：把上次的草稿收进 `kept`——之后重开上次的文件会 `markClean` 删掉「当前草稿」那一份。 */
  async keepDrafts(): Promise<void> {
    const [cur, old] = [await loadDraft(), await loadKept()];
    if (!cur) {
      this.kept.value = old;
      return;
    }
    this.kept.value = [cur, ...old.filter((d) => d.text !== cur.text)].slice(0, 3);
    if (await saveKept(this.kept.value)) await clearDraft();
  }

  /** 与现在打开的一字不差的草稿没有恢复的必要 */
  async dropSameDrafts(): Promise<void> {
    const text = this.host.getText();
    if (this.kept.value.some((d) => d.text === text)) await this.setKept(this.kept.value.filter((d) => d.text !== text));
  }

  private async setKept(list: readonly Draft[]): Promise<void> {
    this.kept.value = list;
    await saveKept(list);
  }

  discardDraft(d: Draft): Promise<void> {
    return this.setKept(this.kept.value.filter((x) => x !== d));
  }

  /** 恢复一份草稿（现在开着的没存就先问）。恢复了返回 true。 */
  async restoreDraft(d: Draft): Promise<boolean> {
    if (!(await this.confirmReplace())) return false;
    // 恢复回来的还没存：当场再写成「当前草稿」，再从 `kept` 里去掉。打不开识别项目就只恢复文本
    if (!d.project || !(await this.host.openProject(d.project, d.filePath ?? "", { draft: true }))) {
      this.host.adoptText(d.docFormat as DocFormatId, d.text, d.filePath);
      this.host.setKind();
      await this.host.showKindView();
    }
    this._cleanText = null;
    this.syncDirty();
    clearTimeout(this._draftTimer);
    await this.writeDraft();
    await this.discardDraft(d);
    this.host.setStatus(t("draft.restored"));
    return true;
  }

  // ---------------- 识别项目 `.dolce`（`omrproject.ts`） ----------------
  /** 存识别项目。桌面版已有 `.dolce` 路径且不是「另存」就直接覆盖，否则问路径（浏览器版下载）。 */
  async saveProject(asNew: boolean): Promise<boolean> {
    const snap = this.host.omr.snapshot();
    if (!snap) {
      this.host.setStatus(t("proj.nothing"));
      return false;
    }
    const bytes = packProject(snap, __APP_VERSION__);
    if (!asNew && this.host.filePath && isProjectFile(this.host.filePath) && isTauriRuntime()) {
      const { writeFile } = await import("@tauri-apps/plugin-fs");
      await writeFile(this.host.filePath, bytes);
    } else {
      const dest = await saveBytes(bytes, `${this.host.documentTitle() || t("proj.defaultName")}.${PROJECT_EXT}`, "application/zip");
      if (!dest && isTauriRuntime()) return false; // 对话框里取消了，没存
      if (dest) {
        this.host.filePath = dest;
        this.rememberLastFile(dest);
      }
    }
    this.markClean();
    this.host.setStatus(t("proj.saved"));
    return true;
  }

  /** 存盘用的文件名：扩展名由适配器给。 */
  private defaultSaveName(): string {
    return (this.host.documentTitle() || t("file.untitled")) + this.host.adapter.defaultExt;
  }

  /** 存盘编码：文本谱等是 UTF-8 原文，`.jpwabc` 是 JP-Word 的 UTF-16LE+BOM。 */
  private async encodeForSave(): Promise<Uint8Array> {
    // .jcx 的编解码那份 wasm 按需载（开机后空闲时已在后台取）
    if (this.host.adapter.id === "jcx") await ensureJcx();
    const text = this.host.getText();
    // 编码装不下的字（Muse `.jcx` 的 GBK）：照存，但要说
    const warn = this.host.adapter.encodeWarning?.(text);
    if (warn) this.host.setStatus(warn);
    return this.host.adapter.encode(text);
  }

  /** 盘上那份文件是不是 MusicXML（文本格式另存到 XML 路径时，编辑器里是简谱文本、盘上是 XML）。 */
  private get onDiskIsXml(): boolean {
    return this.host.filePath !== null && /\.(xml|musicxml)$/i.test(this.host.filePath);
  }

  private async writeTo(path: string): Promise<void> {
    const { writeFile } = await import("@tauri-apps/plugin-fs");
    // `.musicxml` 那一档：文档里就是 XML（未改动是原文，改过的已由 `editScoreDoc` 整份重写）。
    // 其余格式存到 XML 路径上：由唯一写出端整份重写。
    const bytes = this.host.docFormat === "musicxml"
      ? await this.encodeForSave()
      : this.onDiskIsXml
        ? new TextEncoder().encode(await this.host.musicXmlForSave())
        : await this.encodeForSave();
    await writeFile(path, bytes);
  }
}
