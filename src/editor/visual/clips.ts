// 谱面选区的复制、剪切、粘贴（跨格式按唱名重写）与重复上一段。
import { graceBraces, noteCtx, spacedInsert } from "./ops";
import { type Clip, clipFor, itemsToText, setClip } from "./clipboard";
import { clipOfChords } from "../../model/edit";
import { inlineEditing } from "./inline";
import { pasteModel } from "./modelops";
import { t as tr } from "../../i18n";
import type { VisualEditController } from "./controller";
import { actionById } from "./keys";

/** 键盘上这几样交给浏览器的剪贴板事件（`onClipboardEvent`）：那里拿得到系统剪贴板的字 */
export const CLIPBOARD_ACTIONS = new Set(["edit.copy", "edit.cut", "edit.paste"]);

export class ClipboardInput {
  constructor(private readonly ctl: VisualEditController) {}

  // ---------------- 剪贴板（`clipboard.ts`） ----------------

  onClipboardEvent(ev: ClipboardEvent, kind: "copy" | "cut" | "paste"): void {
    if (!this.ctl.host.visualEnabled() || inlineEditing()) return;
    if (!this.ctl.host.syncFresh()) void this.ctl.host.reloadNow();
    ev.preventDefault();
    if (kind === "paste") {
      const text = ev.clipboardData?.getData("text/plain") ?? "";
      this.paste(clipFor(text), text);
      return;
    }
    const c = kind === "cut" ? this.cutClip() : this.copy(false);
    if (c) ev.clipboardData?.setData("text/plain", c.text);
  }

  /** 选区 → 剪贴板内容（不动剪贴板）。只收音、增时线、小节线。 */
  private buildClip(): Clip | null {
    const sel = this.ctl.host.view.state.selection.main;
    const es = sel.empty ? [] : this.ctl.selectedEntries().filter((e) => e.kind === "note" || e.kind === "sustain" || e.kind === "barline");
    if (!es.length) {
      this.ctl.host.setStatus(tr("ve.selectToCopy"));
      return null;
    }
    if (this.ctl.host.modelEditing()) {
      const doc = this.ctl.host.syncDoc();
      const ids = [...new Set(es.filter((e) => e.kind === "note").map((e) => e.id))];
      return doc ? { dialect: null, text: "", items: clipOfChords(doc, ids) } : null;
    }
    const c = this.ctl.editCtx();
    if (!c) return null;
    const items: Clip["items"] = [];
    for (const e of es) {
      if (e.kind === "barline") items.push({ kind: "bar" });
      else if (e.kind === "sustain") items.push({ kind: "sustain" });
      else {
        const t = c.dialect.parseNote(c.state.doc.sliceString(e.from, e.to), noteCtx(c, e.from));
        if (!t) continue;
        items.push({ kind: "note", degree: t.degree, octave: t.octave, acc: t.acc, halvings: t.halvings, dots: t.dots });
        for (let k = 0; k < t.inlineSustains; k++) items.push({ kind: "sustain" });
      }
    }
    // 打头那个音带着的倚音也在选区里：连 `{…}` 一起拷
    const lead = this.ctl.selectedEntries()[0]!;
    const from = lead.kind === "grace" ? graceBraces(c.state, lead).from : es[0]!.from;
    const to = this.ctl.groupEnd(es[es.length - 1]!);
    return { dialect: c.dialect, text: c.state.doc.sliceString(from, to), items };
  }

  /** 复制：记进剪贴板；`system` 时（菜单、面板点的）顺手写进系统剪贴板（键盘那一下由 copy 事件写）。 */
  copy(system = true): Clip | null {
    const c = this.buildClip();
    if (!c) return null;
    setClip(c);
    if (system && c.text) void navigator.clipboard?.writeText(c.text).catch(() => undefined);
    this.ctl.host.setStatus(tr("ve.copied", { n: c.items.filter((i) => i.kind === "note").length }));
    return c;
  }

  private cutClip(): Clip | null {
    const c = this.copy(false);
    if (c) this.ctl.run(actionById("del.forward"));
    return c;
  }

  cut(): boolean {
    const c = this.cutClip();
    if (c?.text) void navigator.clipboard?.writeText(c.text).catch(() => undefined);
    return true;
  }

  /**
   * 粘贴：插入模式贴在光标处，编辑模式贴在选区后面（不覆盖），贴完选中贴进来的那段。
   * 同一种格式原样贴原文；别的格式按 `ClipItem` 重写；外面拷来的字（`raw`，对不上上次复制的）当这种格式的原文贴。
   */
  paste(clip: Clip | null, raw: string | null): boolean {
    if (this.ctl.host.modelEditing()) {
      if (!clip) {
        this.ctl.host.setStatus(raw ? tr("ve.pasteXmlOnly") : tr("ve.clipEmpty"));
        return true;
      }
      return pasteModel(this.ctl.modelCtx, clip.items);
    }
    const c = this.ctl.editCtx();
    if (!c) return true;
    const pos = this.ctl.insertPos(c);
    const text = clip ? (clip.dialect === c.dialect && clip.text ? clip.text : itemsToText(clip.items, c.dialect, noteCtx(c, pos))) : raw;
    if (!text?.trim()) {
      this.ctl.host.setStatus(tr("ve.clipEmpty"));
      return true;
    }
    const r = spacedInsert(c, pos, text.trim());
    const sel = c.state.selection.main;
    return this.ctl.apply({ changes: [r.change], anchor: sel.empty ? r.end : r.start, head: r.end });
  }

  /** `R`：把选区原样再贴一遍在它后面（不动剪贴板），选中新贴的那段——再按接着往后重复。 */
  repeat(): boolean {
    const c = this.buildClip();
    return c ? this.paste(c, null) : true;
  }
}
