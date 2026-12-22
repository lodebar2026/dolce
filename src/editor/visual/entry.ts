// 在谱面上直接敲字：歌词逐音录入、和弦名、文字与力度、标题等字段的就地修改。
import type { SyncEntry } from "../sync";
import { attachedTextOf, chordEntryOf, DYNAMICS, chordNameOf, noteCtx, setAttachedText, setChordName } from "./ops";
import { directionTextOf, locate } from "../../model/edit";
import { harmonyText } from "../../model/jianpu";
import { lyricEntry, lyricTextOf, setLyricText } from "./lyrics";
import { type InlineDone, type InlinePlace, openInlineEditor } from "./inline";
import { directionModel, harmonyModel, lyricModel } from "./modelops";
import { t as tr } from "../../i18n";
import { escapeXml, textsOf, unescapeXml } from "./xmltext";
import type { VisualEditController } from "./controller";
import { isChordName } from "./entries";

/** 逐字填词：回车去填这个音的下一段 */
const LYRIC_FILL_KEYS = { " ": "next", "-": "hyphen", _: "extend", "/": "skip", "Shift+ ": "prev", Enter: "verse" } as const;
/** 双击改一个字：回车就是改完，不往下一段走；空格照样能接着改后面的 */
const LYRIC_EDIT_KEYS = { ...LYRIC_FILL_KEYS, Enter: "stop" } as const;

export class TextEntry {
  constructor(private readonly ctl: VisualEditController) {}

  /** 条目 `e` 画出来的那串字：画了好几处的（投影每遍一份）取离 `near` 最近的一处，画成几段的一起给。 */
  private textAt(e: SyncEntry, near?: { x: number; y: number }): InlinePlace | null {
    const els = this.ctl.host.textEls(e).map((el) => {
      const ts = textsOf(el).filter((t) => t.textContent?.trim());
      return { el, page: el.closest("svg"), texts: ts.length ? ts : [el] };
    });
    const all = els.flatMap((g) => g.texts.map((text) => ({ text, el: g.el, page: g.page })));
    if (!all.length) return null;
    const far = (el: Element): number => {
      if (!near) return 0;
      const r = el.getBoundingClientRect();
      return Math.hypot(Math.max(0, r.left - near.x, near.x - r.right), Math.max(0, r.top - near.y, near.y - r.bottom));
    };
    const hit = all.reduce((x, y) => (far(y.text) < far(x.text) ? y : x));
    return { text: hit.text, all: all.filter((x) => (e.kind === "lyric" ? x.el === hit.el : x.page === hit.page)).map((x) => x.text) };
  }

  /** 音 `note` 第 `verse` 段的字在哪改：有字就在那个字上；没有就照同一行歌词的高度与字体，横向对着这个音。
   *  整份都没有歌词时返回 null（框落在音上）。 */
  private lyricPlace(note: SyncEntry, verse: number): InlinePlace | null {
    const all = this.ctl.host.sync.ordered().filter((e) => e.kind === "lyric");
    const x = this.ctl.host.noteEl(note.id) ?? this.ctl.overlay.elOfEntry(note);
    const own = lyricEntry(all, note, verse);
    const at = own && this.textAt(own);
    if (at) return at;
    if (!x) return null;
    const nr = x.getBoundingClientRect(), svg = x.closest("svg");
    // 正下方最近的那行歌词；同一行里先取同一段的，再取横向最近的
    let best: { text: Element; verse: number; score: number } | null = null;
    for (const e of all) {
      const el = this.textAt(e)?.text;
      if (!el || el.closest("svg") !== svg) continue;
      const r = el.getBoundingClientRect();
      // 简谱的音符格连歌词一起框着，所以拿字的下沿比音的上沿，不要求整个字在音下面
      const dy = r.bottom - nr.top;
      if (dy <= nr.height * 0.3) continue;
      const v = e.verseNo ?? (e.verse ?? 0) + 1;
      const score = dy * 100 + Math.abs(v - verse) * r.height * 400 + Math.abs(r.left - nr.left) * 0.01;
      if (!best || score < best.score) best = { text: el, verse: v, score };
    }
    return best && { text: best.text, x, rows: verse - best.verse };
  }

  /** 要改的字滚出了可视范围就先滚进来（框是按屏幕坐标摆的）。 */
  private reveal(el: Element): void {
    const r = el.getBoundingClientRect(), p = this.ctl.host.scorePane.getBoundingClientRect();
    if (r.top < p.top || r.bottom > p.bottom || r.left < p.left || r.right > p.right) el.scrollIntoView({ block: "nearest", inline: "nearest" });
  }

  /**
   * 内联改字（`.musicxml`）：改的是 XML 原文里那几个字（纯文字改动直接局部补丁，不必整份重写）。
   * 标题在 `<work-title>` 与 `<credit-words>` 里常各写一份，原字相同的一起改，免得两处对不上。
   * 歌词里空格 / Tab 提交后跳到同一段的下一个字接着改（Shift 往前），Enter 改完，Esc 放弃。
   */
  editTextInline(e: SyncEntry, near?: { x: number; y: number }): void {
    const place = this.textAt(e, near);
    const el = place?.text;
    if (!place || !el) return;
    this.reveal(el);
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
    }, "", { place, keys: e.kind === "lyric" ? LYRIC_EDIT_KEYS : { Enter: "stop" } });
  }

  /** 这个和弦名是不是它那个音自己的（逐个填和弦改的就是那一个）。长音中途换的、同一个音上第二个不是，得按原文那一段改。 */
  private ownChord(e: SyncEntry): boolean {
    const first = this.ctl.host.sync.ordered().find((x) => x.id === e.id && x.kind === "mark" && x.markKind === e.markKind && isChordName(x));
    return e.own === undefined && (!first || first.from === e.from);
  }

  /** 双击文字（点在屏幕 `near`）：就在那串字上改。歌词、和弦名可以从那一个接着往后填，页眉与别的文字改原文那一段。 */
  editInPlace(e: SyncEntry, near: { x: number; y: number }): boolean {
    if (e.kind === "lyric") {
      const at = this.lyricNotes().findIndex((n) => n.id === e.id);
      if (at >= 0) {
        this.openLyricBox(at, e.verseNo ?? (e.verse ?? 0) + 1, LYRIC_EDIT_KEYS, this.textAt(e, near));
        return true;
      }
    } else if (isChordName(e) && this.ownChord(e)) {
      const at = this.chordNotes().findIndex((n) => n.id === e.id);
      if (at < 0) return false;
      this.openChordBox(at, this.textAt(e, near));
      return true;
    }
    const place = this.textAt(e, near);
    const el = place?.text;
    if (!place || !el) return false;
    const raw = this.ctl.host.view.state.doc.sliceString(e.from, e.to);
    openInlineEditor(el, raw, ({ value }) => {
      // 换行会把一条拆成两条，原文是一行一条的
      const next = value?.replace(/[\r\n]+/g, " ");
      if (next !== undefined && next !== raw) {
        this.ctl.host.view.dispatch({ changes: { from: e.from, to: e.to, insert: next }, userEvent: "input.visual" });
        void this.ctl.host.reloadNow();
      }
      this.ctl.host.scorePane.focus({ preventScroll: true });
    }, "", { place, keys: { Enter: "stop" } });
    return true;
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
    const id = es.find((e) => e.kind === "note")?.id ?? lyr?.id ?? this.ctl.nav.graceHost(es)?.id ?? [...this.ctl.nav.navigable()].reverse().find((e) => e.kind === "note" && e.to <= sel.head)?.id;
    const at = Math.max(0, notes.findIndex((e) => e.id === id));
    const verse = lyr ? lyr.verseNo ?? (lyr.verse ?? 0) + 1 : 1;
    this.openLyricBox(at, verse);
    return true;
  }

  /** 改第 `idx` 个可配字的音第 `verse` 段的字。 */
  private openLyricBox(idx: number, verse: number, keys: Readonly<Record<string, string>> = LYRIC_FILL_KEYS, clicked: InlinePlace | null = null): void {
    const note = this.lyricNotes()[idx];
    if (!note) {
      this.ctl.host.scorePane.focus({ preventScroll: true });
      return;
    }
    const span = this.ctl.noteSel(note);
    // 点进来的已经选中了，再选一次谱面会滚走
    if (!clicked) this.ctl.select(span.from, span.to);
    const place = clicked ?? this.lyricPlace(note, verse) ?? undefined;
    const anchor = place?.x ?? place?.text ?? this.ctl.host.noteEl(note.id) ?? this.ctl.overlay.elOfEntry(note) ?? this.ctl.host.scorePane;
    this.reveal(anchor);
    const raw = lyricTextOf(this.ctl.host.view.state, this.ctl.host.sync.ordered(), note, verse);
    const cur = this.ctl.host.modelEditing() ? unescapeXml(raw) : raw;
    openInlineEditor(anchor, cur, (d) => this.lyricDone(idx, verse, cur, d, keys), tr("ve.verseN", { n: verse }), { keys, place });
  }

  private lyricDone(idx: number, verse: number, old: string, d: InlineDone, keys: Readonly<Record<string, string>>): void {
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
    void this.ctl.host.whenIdle().then(() => this.openLyricBox(next, tag === "verse" ? verse + 1 : verse, keys));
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
    const id = es.find((e) => e.kind === "note" || e.kind === "mark")?.id ?? this.ctl.nav.graceHost(es)?.id ?? [...this.ctl.nav.navigable()].reverse().find((e) => e.kind === "note" && e.to <= sel.head)?.id;
    this.openChordBox(Math.max(0, notes.findIndex((e) => e.id === id)));
    return true;
  }

  private openChordBox(idx: number, clicked: InlinePlace | null = null): void {
    const note = this.chordNotes()[idx];
    if (!note) {
      this.ctl.host.scorePane.focus({ preventScroll: true });
      return;
    }
    const span = this.ctl.noteSel(note);
    if (!clicked) this.ctl.select(span.from, span.to);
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
    const own = this.ctl.host.sync.ordered().find((e) => e.id === note.id && isChordName(e));
    const place = clicked ?? (own && this.textAt(own)) ?? undefined;
    const anchor = place?.text ?? this.ctl.host.noteEl(note.id) ?? this.ctl.overlay.elOfEntry(note) ?? this.ctl.host.scorePane;
    this.reveal(anchor);
    openInlineEditor(anchor, cur, (d) => this.chordDone(idx, cur, d), tr("ve.chordName"), { place, keys: { " ": "next", "Shift+ ": "prev", Enter: "stop" } });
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

  /** 文字、力度加在哪个音上：选中的头一个，没选就是光标前那个。`chordNotes()` 里的下标，没有音是 -1 */
  private attachIndex(): number {
    const notes = this.chordNotes();
    if (!notes.length) return -1;
    const sel = this.ctl.host.view.state.selection.main;
    const es = this.ctl.selectedEntries();
    const id = es.find((e) => e.kind === "note" || e.kind === "mark")?.id ?? this.ctl.nav.graceHost(es)?.id ??
      [...this.ctl.nav.navigable()].reverse().find((e) => e.kind === "note" && e.to <= sel.head)?.id;
    return Math.max(0, notes.findIndex((e) => e.id === id));
  }

  startAttached(kind: "annotation" | "dynamic"): boolean {
    const idx = this.attachIndex();
    if (idx < 0) return false;
    this.openAttachedBox(kind, idx);
    return true;
  }

  private attachedText(note: SyncEntry, kind: "annotation" | "dynamic"): string {
    const c = this.ctl.host.modelEditing() ? null : this.ctl.editCtx(true);
    if (c) return attachedTextOf(c, note, kind);
    const doc = this.ctl.host.syncDoc();
    return doc ? directionTextOf(doc, note.id, kind === "annotation" ? "words" : "dynamics") : "";
  }

  private writeAttached(idx: number, kind: "annotation" | "dynamic", value: string): void {
    if (!this.ctl.host.syncFresh()) void this.ctl.host.reloadNow();
    const note = this.chordNotes()[idx];
    if (note && this.ctl.host.modelEditing()) directionModel(this.ctl.modelCtx, note.id, kind === "annotation" ? "words" : "dynamics", value);
    else if (note) {
      const c = this.ctl.editCtx();
      if (c) this.ctl.apply(setAttachedText(c, note, kind, value));
    }
  }

  /** 符号库上的 p、mf、f……：没有就加，已是别的就换，已是它就去掉 */
  toggleDynamic(name: string): boolean {
    const idx = this.attachIndex();
    const note = this.chordNotes()[idx];
    if (!note) return false;
    this.writeAttached(idx, "dynamic", this.attachedText(note, "dynamic") === name ? "" : name);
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
    const cur = this.attachedText(note, kind);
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
      if (value !== cur) this.writeAttached(idx, kind, value);
      const tag = d.tag ?? (d.nav === 0 ? "stop" : d.nav < 0 ? "prev" : "next");
      if (tag === "stop" || kind === "annotation") {
        this.ctl.host.scorePane.focus({ preventScroll: true });
        return;
      }
      void this.ctl.host.whenIdle().then(() => this.openAttachedBox(kind, idx + (tag === "prev" ? -1 : 1)));
    }, kind === "annotation" ? tr("ve.text") : tr("ve.dynamic"), { keys });
  }
}
