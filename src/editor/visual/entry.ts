// 在谱面上直接敲字：歌词逐音录入、和弦名、文字与力度、标题等字段的就地修改。
import type { SyncEntry } from "../sync";
import { attachedTextOf, chordEntryOf, DYNAMICS, chordNameOf, noteCtx, setAttachedText, setChordName } from "./ops";
import { directionTextOf, locate } from "../../model/edit";
import { harmonyText } from "../../model/jianpu";
import { lyricTextOf, setLyricText } from "./lyrics";
import { type InlineDone, openInlineEditor } from "./inline";
import { directionModel, harmonyModel, lyricModel } from "./modelops";
import { t as tr } from "../../i18n";
import { escapeXml, unescapeXml } from "./xmltext";
import type { VisualEditController } from "./controller";
import { isText, isChordName } from "./entries";

export class TextEntry {
  constructor(private readonly ctl: VisualEditController) {}

  /** 双击文字进了代码区改字（`handleDoubleClick` 置上；代码区失焦、在代码区按下鼠标即清）：
   *  只有这时代码区的 Enter 才归 `textEnter`，直接在代码区打字时照常换行 */
  textEditing = false;

  /**
   * 内联改字（`.musicxml`）：改的是 XML 原文里那几个字（纯文字改动直接局部补丁，不必整份重写）。
   * 标题在 `<work-title>` 与 `<credit-words>` 里常各写一份，原字相同的一起改，免得两处对不上。
   * 歌词里 Enter / Tab 提交后跳到同一段的下一个字接着改（Shift+Tab 往前），Esc 放弃。
   */
  editTextInline(e: SyncEntry): void {
    const el = this.ctl.host.textEls(e)[0];
    if (!el) return;
    const raw = this.ctl.host.view.state.doc.sliceString(e.from, e.to);
    const sameVerse = (x: SyncEntry): boolean => x.kind === "lyric" && x.verseNo === e.verseNo;
    const before = this.ctl.host.sync.ordered().filter(sameVerse);
    const ord = before.findIndex((x) => x.from === e.from);
    openInlineEditor(el, unescapeXml(raw), ({ value, nav }) => {
      // 下一个 / 当前这个字按音认（改成空串时这个字的条目没了，按序号数会跳过一个）
      const nextId = e.kind === "lyric" && nav !== 0 ? before[ord + nav]?.id : undefined;
      if (value !== null && value !== unescapeXml(raw)) {
        const targets = e.kind === "header"
          ? this.ctl.host.sync.ordered().filter((x) => x.kind === "header" && this.ctl.host.view.state.doc.sliceString(x.from, x.to) === raw)
          : [e];
        this.ctl.host.view.dispatch({
          changes: targets.map((x) => ({ from: x.from, to: x.to, insert: escapeXml(value) })),
          userEvent: "input.visual",
        });
        void this.ctl.host.reloadNow();
      }
      const list = this.ctl.host.sync.ordered().filter(sameVerse);
      const next = nextId !== undefined ? list.find((x) => x.id === nextId) : undefined;
      const cur = list.find((x) => x.id === e.id);
      if (next) {
        this.ctl.select(next.from, next.to);
        // 谱面是异步重排的（五线谱档），等排完、元素绑好再开下一个框
        void this.ctl.host.whenIdle().then(() => this.editTextInline(next));
        return;
      }
      if (e.kind === "lyric" && cur) this.ctl.select(cur.from, cur.to);
      this.ctl.host.scorePane.focus({ preventScroll: true });
    });
  }

  /** 源码收起时双击文字：歌词、和弦名从那一个开始接着填，页眉与别的文字就地改原文那一段。 */
  editInPlace(e: SyncEntry): boolean {
    if (e.kind === "lyric") {
      const at = this.lyricNotes().findIndex((n) => n.id === e.id);
      if (at >= 0) {
        this.openLyricBox(at, e.verseNo ?? (e.verse ?? 0) + 1);
        return true;
      }
    } else if (e.kind === "mark") {
      const at = this.chordNotes().findIndex((n) => n.id === e.id);
      if (at < 0) return false;
      this.openChordBox(at);
      return true;
    }
    const el = this.ctl.host.textEls(e)[0];
    if (!el) return false;
    const raw = this.ctl.host.view.state.doc.sliceString(e.from, e.to);
    openInlineEditor(el, raw, ({ value }) => {
      // 换行会把一条拆成两条，原文是一行一条的
      const next = value?.replace(/[\r\n]+/g, " ");
      if (next !== undefined && next !== raw) {
        this.ctl.host.view.dispatch({ changes: { from: e.from, to: e.to, insert: next }, userEvent: "input.visual" });
        void this.ctl.host.reloadNow();
      }
      this.ctl.host.scorePane.focus({ preventScroll: true });
    });
    return true;
  }

  /** 双击文字进来、焦点在代码区改字时的 Enter / Shift+Enter（代码区键位，`app.ts`）：
   *  歌词里在这个字的音处换行 / 换页（光标在字前 = 这个音之前，否则之后），按格式改原文，焦点回谱面；
   *  页眉字段里结束改字，回到谱面选中这个字段。光标不在文字里时返回 false，代码区照常插换行。 */
  textEnter(page: boolean): boolean {
    if (!this.textEditing || !this.ctl.host.visualEnabled() || this.ctl.host.modelEditing()) return false;
    if (!this.ctl.host.syncFresh()) void this.ctl.host.reloadNow();
    const sel = this.ctl.host.view.state.selection.main;
    if (!sel.empty) return false;
    const head = sel.head;
    const e = this.ctl.host.sync.ordered().find((x) => (isText(x) || isChordName(x)) && head >= x.from && head <= x.to);
    if (!e) return false;
    this.textEditing = false;
    const pane = this.ctl.host.scorePane;
    if (e.kind === "header" || isChordName(e)) {
      this.ctl.select(e.from, e.to);
      pane.focus({ preventScroll: true });
      return true;
    }
    const note = this.ctl.breaks.entryOfElement(e.id);
    pane.focus({ preventScroll: true });
    if (!note) {
      this.ctl.host.setStatus(tr("vis.selectNote"));
      return true;
    }
    return this.ctl.breaks.insertBreakAt(page, head === e.from ? note.from : this.ctl.groupEnd(note));
  }

  // ---------------- 歌词录入（`lyrics.ts`；MusicXML 走 `model/edit.ts::setLyric`） ----------------

  /** 可配字的音（不含休止），按原文顺序、一个音一条。 */
  private lyricNotes(): SyncEntry[] {
    const doc = this.ctl.host.syncDoc();
    const c = this.ctl.host.modelEditing() ? null : this.ctl.editCtx(true);
    const seen = new Set<number>();
    return this.ctl.nav.navigable().filter((e) => {
      if (e.kind !== "note" || seen.has(e.id)) return false;
      seen.add(e.id);
      // 与对位格同口径（`isLyricSlot`）：倚音、延续半截、第二声线不配字
      const ch = doc ? locate(doc, e.id)?.chord : undefined;
      if (ch && (ch.grace || ch.continued || ch.voice > 1)) return false;
      if (c) return (c.dialect.parseNote(c.state.doc.sliceString(e.from, e.to), noteCtx(c, e.from))?.degree ?? 1) !== 0;
      return !(doc && locate(doc, e.id)?.chord.rest);
    });
  }

  /** Ctrl/⌘+L：从选中的音（选中的是字就从它的音、它那一段）开始逐字填词。 */
  startLyrics(): boolean {
    const notes = this.lyricNotes();
    if (!notes.length) return false;
    const sel = this.ctl.host.view.state.selection.main;
    const es = this.ctl.selectedEntries();
    const lyr = es.find((e) => e.kind === "lyric");
    const id = es.find((e) => e.kind === "note")?.id ?? lyr?.id ?? [...this.ctl.nav.navigable()].reverse().find((e) => e.kind === "note" && e.to <= sel.head)?.id;
    const at = Math.max(0, notes.findIndex((e) => e.id === id));
    const verse = lyr ? lyr.verseNo ?? (lyr.verse ?? 0) + 1 : 1;
    this.openLyricBox(at, verse);
    return true;
  }

  /** 在第 `idx` 个可配字的音下面开歌词框。 */
  private openLyricBox(idx: number, verse: number): void {
    const note = this.lyricNotes()[idx];
    if (!note) {
      this.ctl.host.scorePane.focus({ preventScroll: true });
      return;
    }
    const span = this.ctl.noteSel(note);
    this.ctl.select(span.from, span.to);
    const anchor = this.ctl.host.noteEl(note.id) ?? this.ctl.overlay.elOfEntry(note) ?? this.ctl.host.scorePane;
    const raw = lyricTextOf(this.ctl.host.view.state, this.ctl.host.sync.ordered(), note, verse);
    const cur = this.ctl.host.modelEditing() ? unescapeXml(raw) : raw;
    openInlineEditor(anchor, cur, (d) => this.lyricDone(idx, verse, cur, d), tr("ve.verseN", { n: verse }), {
      keys: { " ": "next", "-": "hyphen", _: "extend", "/": "skip", "Shift+ ": "prev", Enter: "verse" },
    });
  }

  private lyricDone(idx: number, verse: number, old: string, d: InlineDone): void {
    if (d.value === null) {
      this.ctl.host.scorePane.focus({ preventScroll: true });
      return;
    }
    const value = d.value.trim();
    const tag = d.tag ?? (d.nav === 0 ? "stop" : d.nav < 0 ? "prev" : "next");
    let last = idx;
    if (tag !== "skip" && (value !== old || tag === "hyphen" || tag === "extend")) {
      // 一次打了几个汉字：一字一音往后分（最后一个字带上这次的连字符 / 续记号）
      const chars = /^[㐀-鿿豈-﫿]{2,}$/.test(value) ? [...value] : [value];
      chars.forEach((ch, k) => {
        const final = k === chars.length - 1;
        this.writeLyric(idx + k, verse, ch, final && tag === "hyphen", final && tag === "extend");
      });
      last = idx + chars.length - 1;
    }
    const next = tag === "verse" ? idx : tag === "prev" ? idx - 1 : tag === "extend" ? last + 2 : tag === "stop" ? -1 : last + 1;
    if (next < 0) {
      this.ctl.host.scorePane.focus({ preventScroll: true });
      return;
    }
    void this.ctl.host.whenIdle().then(() => this.openLyricBox(next, tag === "verse" ? verse + 1 : verse));
  }

  private writeLyric(idx: number, verse: number, text: string, hyphen: boolean, extend: boolean): void {
    if (!this.ctl.host.syncFresh()) void this.ctl.host.reloadNow();
    const note = this.lyricNotes()[idx];
    if (!note) return;
    if (this.ctl.host.modelEditing()) {
      lyricModel(this.ctl.modelCtx, note.id, verse, text, hyphen, extend);
      return;
    }
    const c = this.ctl.editCtx();
    if (!c) return;
    this.ctl.apply(setLyricText(c, note, verse, text, hyphen, extend));
  }

  // ---------------- 和弦名录入 ----------------

  /** 能挂和弦名的音（休止也能挂），按原文顺序、一个音一条。 */
  private chordNotes(): SyncEntry[] {
    const seen = new Set<number>();
    return this.ctl.nav.navigable().filter((e) => e.kind === "note" && !seen.has(e.id) && (seen.add(e.id), true));
  }

  /** Ctrl/⌘+K：从选中的音（或光标前那个）开始逐个填和弦名。 */
  startChords(): boolean {
    const notes = this.chordNotes();
    if (!notes.length) return false;
    const sel = this.ctl.host.view.state.selection.main;
    const es = this.ctl.selectedEntries();
    const id = es.find((e) => e.kind === "note" || e.kind === "mark")?.id ?? [...this.ctl.nav.navigable()].reverse().find((e) => e.kind === "note" && e.to <= sel.head)?.id;
    this.openChordBox(Math.max(0, notes.findIndex((e) => e.id === id)));
    return true;
  }

  private openChordBox(idx: number): void {
    const note = this.chordNotes()[idx];
    if (!note) {
      this.ctl.host.scorePane.focus({ preventScroll: true });
      return;
    }
    const span = this.ctl.noteSel(note);
    this.ctl.select(span.from, span.to);
    let cur = "";
    if (this.ctl.host.modelEditing()) {
      const doc = this.ctl.host.syncDoc();
      const h = doc ? locate(doc, note.id)?.chord.harmony : undefined;
      cur = h ? harmonyText(h) : "";
    } else {
      const c = this.ctl.editCtx(true);
      const e = c ? chordEntryOf(c, note) : null;
      cur = c && e ? chordNameOf(c, e) : "";
    }
    const anchor = this.ctl.host.noteEl(note.id) ?? this.ctl.overlay.elOfEntry(note) ?? this.ctl.host.scorePane;
    openInlineEditor(anchor, cur, (d) => this.chordDone(idx, cur, d), tr("ve.chordName"), { keys: { " ": "next", "Shift+ ": "prev", Enter: "stop" } });
  }

  private chordDone(idx: number, old: string, d: InlineDone): void {
    if (d.value === null) {
      this.ctl.host.scorePane.focus({ preventScroll: true });
      return;
    }
    const value = d.value.trim();
    if (value !== old) {
      if (!this.ctl.host.syncFresh()) void this.ctl.host.reloadNow();
      const note = this.chordNotes()[idx];
      if (note && this.ctl.host.modelEditing()) harmonyModel(this.ctl.modelCtx, note.id, value);
      else if (note) {
        const c = this.ctl.editCtx();
        if (c) this.ctl.apply(setChordName(c, note, value));
      }
    }
    const tag = d.tag ?? (d.nav === 0 ? "stop" : d.nav < 0 ? "prev" : "next");
    if (tag === "stop") {
      this.ctl.host.scorePane.focus({ preventScroll: true });
      return;
    }
    void this.ctl.host.whenIdle().then(() => this.openChordBox(idx + (tag === "prev" ? -1 : 1)));
  }

  // ---------------- 文字 / 力度 ----------------

  startAttached(kind: "annotation" | "dynamic"): boolean {
    const notes = this.chordNotes();
    if (!notes.length) return false;
    const sel = this.ctl.host.view.state.selection.main;
    const id = this.ctl.selectedEntries().find((e) => e.kind === "note" || e.kind === "mark")?.id ??
      [...this.ctl.nav.navigable()].reverse().find((e) => e.kind === "note" && e.to <= sel.head)?.id;
    this.openAttachedBox(kind, Math.max(0, notes.findIndex((e) => e.id === id)));
    return true;
  }

  private openAttachedBox(kind: "annotation" | "dynamic", idx: number): void {
    const note = this.chordNotes()[idx];
    if (!note) {
      this.ctl.host.scorePane.focus({ preventScroll: true });
      return;
    }
    const span = this.ctl.noteSel(note);
    this.ctl.select(span.from, span.to);
    const type = kind === "annotation" ? "words" : "dynamics";
    const doc = this.ctl.host.syncDoc();
    const c = this.ctl.host.modelEditing() ? null : this.ctl.editCtx(true);
    const cur = c ? attachedTextOf(c, note, kind) : doc ? directionTextOf(doc, note.id, type) : "";
    const anchor = this.ctl.host.noteEl(note.id) ?? this.ctl.overlay.elOfEntry(note) ?? this.ctl.host.scorePane;
    const keys: Record<string, string> = kind === "dynamic" ? { " ": "next", "Shift+ ": "prev", Enter: "stop" } : { Enter: "stop" };
    openInlineEditor(anchor, cur, (d) => {
      if (d.value === null) {
        this.ctl.host.scorePane.focus({ preventScroll: true });
        return;
      }
      const value = d.value.trim();
      if (kind === "dynamic" && value && !DYNAMICS.test(value)) {
        this.ctl.host.setStatus(tr("ve.notDynamic", { v: value }));
        this.ctl.host.scorePane.focus({ preventScroll: true });
        return;
      }
      if (value !== cur) {
        if (!this.ctl.host.syncFresh()) void this.ctl.host.reloadNow();
        const n = this.chordNotes()[idx];
        if (n && this.ctl.host.modelEditing()) directionModel(this.ctl.modelCtx, n.id, type, value);
        else if (n) {
          const cc = this.ctl.editCtx();
          if (cc) this.ctl.apply(setAttachedText(cc, n, kind, value));
        }
      }
      const tag = d.tag ?? (d.nav === 0 ? "stop" : d.nav < 0 ? "prev" : "next");
      if (tag === "stop" || kind === "annotation") {
        this.ctl.host.scorePane.focus({ preventScroll: true });
        return;
      }
      void this.ctl.host.whenIdle().then(() => this.openAttachedBox(kind, idx + (tag === "prev" ? -1 : 1)));
    }, kind === "annotation" ? tr("ve.text") : tr("ve.dynamic"), { keys });
  }
}
