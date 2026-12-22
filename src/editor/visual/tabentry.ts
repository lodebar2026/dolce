// 六线谱上输品位：焦点在六线谱还是五线谱、连按两位数字拼成一个品位。
import type { ElementId } from "../../model/doc";
import { TAB_TECHNIQUES } from "./keys";
import { locate, midiOfPitch } from "../../model/edit";
import { t as tr } from "../../i18n";
import type { VisualEditController } from "./controller";

/** 六线谱上的改法（弦乐器声部才有）：`.musicxml` 直接改模型，ABC / 123 借道 */
export const TAB_EDITS = new Set(["tab.fret", "tab.stringUp", "tab.stringDown", "tech.legato", ...TAB_TECHNIQUES.map((k) => `tech.${k}`)]);

/** 六线谱输入里连按两个数字拼成两位品位的时限（毫秒）：1 秒内接着按算同一个数，再慢就当新的一位数（打谱软件输品的通行手感） */
export const FRET_JOIN_MS = 1000;

/** 拼两位品位的上限（缺省品数）；超过就按新的一位数算 */
export const FRET_JOIN_MAX = 24;

export class TabEntry {
  constructor(private readonly ctl: VisualEditController) {}

  /** 用户切到（或切离）六线谱；null = 还没切过，吉他谱默认在六线谱上 */
  private chosen: boolean | null = null;
  /** 上一次输的品位（连按两个数字拼两位数用）；别的动作一做就作废 */
  lastFret: { v: number; at: number } | null = null;
  /** 刚按的这一位与上一位拼成了两位数：输入模式改刚插的那个音，不再插一个 */
  joined = false;
  /** 输入模式下 ↑↓ 选定的弦；null = 跟前一个音 */
  string: number | null = null;

  /** 输入焦点在六线谱上。点五线谱引擎六线谱上的品位自动打开、点五线谱上的音关掉，Shift+T 手动切换 */
  get tabFocus(): boolean {
    return this.chosen ?? this.ctl.guitarByDefault();
  }
  set tabFocus(on: boolean) {
    this.chosen = on;
    this.resetInput();
    this.ctl.refresh();
  }

  /** 换了一份谱 */
  documentLoaded(): void {
    this.chosen = null;
    this.resetInput();
  }

  private resetInput(): void {
    this.lastFret = null;
    this.string = null;
  }

  /** 这个和弦在弦乐器声部里 */
  stringedId(id: ElementId): boolean {
    const doc = this.ctl.host.syncDoc();
    return !!(doc && locate(doc, id)?.part.strings);
  }

  /** 选中的（或光标前的，前面没有就光标后的）音在弦乐器声部里 */
  selectionStringed(): boolean {
    const id = this.hereId();
    return id !== null && this.stringedId(id);
  }

  private hereId(): ElementId | null {
    const head = this.ctl.host.view.state.selection.main.head;
    const nav = this.ctl.nav.navigable();
    const e = this.ctl.selectedEntries().find((x) => x.kind === "note") ??
      [...nav].reverse().find((x) => x.kind === "note" && x.to <= head) ?? nav.find((x) => x.kind === "note" && x.from >= head);
    return e?.id ?? null;
  }

  /** 开关六线谱输入（状态栏说一声）。 */
  setTabFocus(on: boolean): boolean {
    if (on && !this.selectionStringed()) {
      this.ctl.host.setStatus(tr("ve.tabOnlyStringed"));
      return true;
    }
    this.tabFocus = on;
    this.ctl.host.setStatus(tr(on ? "ve.tabFocusOn" : "ve.tabFocusOff"));
    return true;
  }

  /** 按了一位品位数字：1 秒内接着上一位按就拼成两位数（不超过 24）。返回要写的品位 */
  typeFret(d: number): number {
    const now = Date.now();
    const prev = this.lastFret;
    this.joined = !!prev && now - prev.at < FRET_JOIN_MS && prev.v > 0 && prev.v * 10 + d <= FRET_JOIN_MAX;
    const v = this.joined ? prev!.v * 10 + d : d;
    this.lastFret = { v, at: now };
    return v;
  }

  /** ↑↓：选中和弦时移到相邻弦上的那个音（到头就停）；输入模式选定往哪根弦上写。`dir` = −1 往高音弦 */
  moveString(dir: -1 | 1): boolean {
    const id = this.hereId();
    const l = id === null ? null : locate(this.ctl.host.syncDoc()!, id);
    if (!l) return true;
    const say = (n: number): true => this.ctl.status(tr("ve.tabString", { n }));
    if (this.ctl.mode === "insert") {
      const n = l.part.strings?.tuning.length ?? 6;
      const cur = this.string ?? l.chord.notes[0]?.tab?.string ?? 1;
      this.string = Math.min(n, Math.max(1, cur + dir));
      return say(this.string);
    }
    const notes = l.chord.notes.map((x, i) => ({ i, string: x.tab?.string ?? 0, midi: x.pitch ? midiOfPitch(x.pitch) : 0 }));
    if (notes.length < 2) return this.ctl.status(tr("ve.tabOneString"));
    // 没写弦号的（弦由排版时推）按音高排：高音在高音弦上
    const known = notes.every((x) => x.string > 0);
    notes.sort((a, b) => (known ? a.string - b.string : b.midi - a.midi));
    const p = this.ctl.pointer.pickedChordNote();
    const at = p && p.id === id ? notes.findIndex((x) => x.i === p.index) : -1;
    const to = at < 0 ? (dir > 0 ? 0 : notes.length - 1) : Math.min(notes.length - 1, Math.max(0, at + dir));
    this.ctl.pointer.pickNote(l.chord.id, notes[to]!.i);
    return known ? say(notes[to]!.string) : true;
  }
}
