// 移动与跳转：上一个、下一个、上下行、按小节跳、跳到第几小节，拍数不对的小节逐处跳，按连音组选中。
import type { Chord, ElementId } from "../../model/doc";
import { describeBeatIssue } from "../../model/beatcheck";
import type { SyncEntry } from "../sync";
import { beamGroupOf, locate } from "../../model/edit";
import { sameRow } from "./overlay";
import { t as tr } from "../../i18n";
import { BeatNav, type BeatMark } from "./beatnav";
import type { VisualEditController } from "./controller";
import { NAVIGABLE, SELECTABLE, isPickup } from "./entries";

export class Navigator {
  constructor(private readonly ctl: VisualEditController) {
    this.beat = new BeatNav(ctl.host);
  }

  /** 小节时值自检的查、排、画（`beatnav.ts`） */
  readonly beat: BeatNav;

  /** 计数标签：选中下一处拍数不对的小节的第一个音；空小节把插入光标放进两条小节线中间。 */
  nextBeatIssue(dir: 1 | -1 = 1): void {
    const m = this.beat.step(dir);
    if (m) this.goBeat(m);
    else this.ctl.host.setStatus(tr("issue.none"));
  }

  goBeat(m: BeatMark): void {
    if ("empty" in m) {
      this.ctl.select(m.empty.from + 1, m.empty.from + 1);
      this.ctl.host.setStatus(tr("beat.emptyCursor"));
      return;
    }
    const first = this.ctl.host.sync.ordered().find((e) => e.kind === "note" && m.issue.ids.includes(e.id));
    if (first) {
      const span = this.ctl.noteSel(first);
      this.ctl.select(span.from, span.to);
    }
    this.ctl.host.setStatus(tr("beat.measure", { n: m.issue.measureIndex + 1, issue: describeBeatIssue(m.issue) }));
  }

  /** 按原文顺序、方向键能停的条目。 */
  navigable(): SyncEntry[] {
    return this.ctl.host.sync.ordered().filter((e) => NAVIGABLE.has(e.kind));
  }

  /** 选得中的条目：方向键能停的，加上写在 `{…}` 里的倚音（插入光标不停在那里面，所以不算进 `navigable`）。 */
  selectable(): SyncEntry[] {
    return this.ctl.host.sync.ordered().filter((e) => SELECTABLE.has(e.kind));
  }

  /** 选中的是倚音时，它挂的那个正音（歌词、和弦、文字都写在正音上） */
  graceHost(es: readonly SyncEntry[]): SyncEntry | undefined {
    const g = es.find((e) => e.kind === "grace");
    return g && this.ctl.host.sync.ordered().find((e) => e.kind === "note" && e.from >= g.to);
  }

  /** 全选：谱面上第一个到最后一个元素（不带页眉、文字）。 */
  selectAll(): boolean {
    const nav = this.selectable().filter((e) => e.kind !== "break");
    if (nav.length === 0) return false;
    this.ctl.select(nav[0]!.from, this.ctl.groupEnd(nav[nav.length - 1]!));
    return true;
  }

  /**
   * 从 `from` 那个音到 `to` 那个音，在同一声部同一声线里隔了几个「能挂的音」（往后为正）；不在同一声线为 null。
   * 能挂的音照各动作的口径：弧跳过休止与倚音，歌词只算能配字的（休止只在本来挂着字时算），其余跳过倚音。
   */
  voiceSteps(from: ElementId, to: ElementId, what: SyncEntry): number | null {
    const doc = this.ctl.host.syncDoc();
    const a = doc ? locate(doc, from) : null;
    const b = doc ? locate(doc, to) : null;
    if (!a || !b || a.si !== b.si || a.pi !== b.pi || a.chord.voice !== b.chord.voice) return null;
    const ok = (c: Chord): boolean => !c.grace && (what.kind === "lyric" ? (c.lyricAnchor ?? (!c.rest || !!c.lyrics?.length))
      : what.markKind === "slur" ? !c.rest : true);
    const seq = a.part.measures.flatMap((m) => m.elements.filter((e): e is Chord => e.kind === "chord" && e.voice === a.chord.voice && ok(e)));
    const i = seq.indexOf(a.chord);
    const j = seq.indexOf(b.chord);
    return i < 0 || j < 0 ? null : j - i;
  }

  move(dir: -1 | 1, extend: boolean): boolean {
    const nav = this.navigable();
    if (nav.length === 0) return false;
    const sel = this.ctl.host.view.state.selection.main;
    // 点中的文本谱换行（光标在行末、另记了一笔）：当它是选中的元素，往两边走到相邻的元素
    if (this.ctl.breaks.pickedBreak && sel.empty && sel.head === this.ctl.breaks.pickedBreak.sel && !extend) {
      this.ctl.breaks.pickedBreak = null;
      const target = dir > 0 ? nav.find((e) => e.from >= sel.head) : [...nav].reverse().find((e) => e.to <= sel.head);
      if (!target) return false;
      const span = this.ctl.noteSel(target);
      this.ctl.select(span.from, span.to);
      return true;
    }
    if (sel.empty && !extend) {
      // 插入模式：光标跨过一个元素（连同音符的增时线一起跨）；跨过虚拟换行算一步（行末 → 下一行行首）
      const vb = this.ctl.breaks.virtualBreakBeside(sel.head, dir);
      if (vb) {
        const at = dir > 0 ? vb.next.from : this.ctl.groupEnd(vb.prev);
        this.ctl.select(at, at);
        return true;
      }
      if (dir > 0) {
        const next = nav.find((e) => e.from >= sel.head);
        if (!next) return false;
        const at = this.ctl.groupEnd(next);
        this.ctl.select(at, at);
      } else {
        const prev = [...nav].reverse().find((e) => e.to <= sel.head);
        if (!prev) return false;
        // 跨过的是增时线时一直退到它的音符前面
        let from = prev.from;
        if (prev.kind === "sustain") from = this.ctl.host.sync.spanOfNote(prev.id)?.from ?? from;
        this.ctl.select(from, from);
      }
      return true;
    }
    const cur = this.ctl.selectedEntries();
    const stops = this.selectable();
    if (extend) {
      // 以选区的另一端为锚，往 dir 那边多罩一个
      if (dir > 0) {
        const next = stops.find((e) => e.from >= sel.to);
        if (!next) return false;
        this.ctl.select(sel.from, next.to);
      } else {
        const prev = [...stops].reverse().find((e) => e.to <= sel.from);
        if (!prev) return false;
        this.ctl.select(sel.to, prev.from);
      }
      return true;
    }
    let target: SyncEntry | undefined;
    let edge: number;
    if (dir > 0) {
      edge = cur.length ? cur[cur.length - 1]!.to : sel.to;
      target = stops.find((e) => e.from >= edge);
    } else {
      edge = cur.length ? cur[0]!.from : sel.from;
      target = [...stops].reverse().find((e) => e.to <= edge);
    }
    // 中间夹着虚拟换行：先停在换行上（选中的换行符本身不算夹着）
    const selNl = sel.to === sel.from + 1 ? sel.from : -1;
    const vb = this.ctl.breaks.virtualBreaks().find((v) => v.nl !== selNl && (dir > 0
      ? edge <= v.nl && (!target || v.nl < target.from)
      : v.nl < edge && (!target || target.to <= v.nl)));
    if (vb) {
      this.ctl.breaks.pickVirtualBreak(vb);
      return true;
    }
    if (!target) return false;
    const span = this.ctl.noteSel(target);
    this.ctl.select(span.from, span.to);
    return true;
  }

  /** 按原文顺序把可停的条目按小节线 / 换行切成一段段（每段一小节，空段不要）。 */
  private measureRuns(): SyncEntry[][] {
    const runs: SyncEntry[][] = [];
    let cur: SyncEntry[] = [];
    for (const e of this.navigable()) {
      if (e.kind === "barline" || e.kind === "break") {
        if (cur.length) runs.push(cur);
        cur = [];
      } else cur.push(e);
    }
    if (cur.length) runs.push(cur);
    return runs;
  }

  /** Ctrl/⌘+←→：跳到上 / 下一小节开头；`extend` 时以选区另一端为锚扩到那一小节的尾（往后）或头（往前）。 */
  measureJump(dir: -1 | 1, extend: boolean): boolean {
    const runs = this.measureRuns();
    if (!runs.length) return false;
    const sel = this.ctl.host.view.state.selection.main;
    const first = (r: SyncEntry[]): SyncEntry => r[0]!;
    const last = (r: SyncEntry[]): SyncEntry => r[r.length - 1]!;
    // 选区（光标）所在那一小节：往后跳看选区尾，往前跳看选区头
    const edge = dir > 0 ? sel.to : sel.from;
    let i = runs.findIndex((r) => this.ctl.groupEnd(last(r)) > edge || (sel.empty && this.ctl.groupEnd(last(r)) >= edge));
    if (i < 0) i = runs.length - 1;
    if (extend) {
      const atEnd = sel.to >= this.ctl.groupEnd(last(runs[i]!));
      const atStart = sel.from <= first(runs[i]!).from;
      const j = dir > 0 ? (atEnd ? i + 1 : i) : (atStart ? i - 1 : i);
      const r = runs[Math.max(0, Math.min(runs.length - 1, j))]!;
      if (dir > 0) this.ctl.select(sel.from, this.ctl.groupEnd(last(r)));
      else this.ctl.select(sel.to, first(r).from);
      return true;
    }
    const atStart = sel.empty ? sel.head <= first(runs[i]!).from : sel.from <= first(runs[i]!).from;
    const j = dir > 0 ? i + 1 : atStart ? i - 1 : i;
    const r = runs[j];
    if (!r) return false;
    if (sel.empty) this.ctl.select(first(r).from, first(r).from);
    else {
      const span = this.ctl.noteSel(first(r));
      this.ctl.select(span.from, span.to);
    }
    return true;
  }

  /** 跳到第 `si` 首第一声部的第 `mi` 个小节（都从 0 数，弱起也算一个） */
  gotoMeasureAt(si: number, mi: number): boolean {
    if (!this.ctl.host.syncFresh()) void this.ctl.host.reloadNow();
    const m = this.ctl.host.syncDoc()?.songs[si]?.parts[0]?.measures[mi];
    const ids = new Set(m?.elements.map((e) => e.id));
    const hit = this.navigable().find((e) => e.kind === "note" && ids.has(e.id));
    if (!hit) return false;
    const span = this.ctl.noteSel(hit);
    this.ctl.select(span.from, span.to);
    return true;
  }

  /** 跳到第 `n` 小节（按模型的小节数，从 1 数；多声部时在选区所在声部里数）。 */
  gotoMeasure(n: number): boolean {
    const doc = this.ctl.host.syncDoc();
    if (!doc || !Number.isInteger(n) || n < 0) {
      this.ctl.host.setStatus(tr("ve.measureInt"));
      return true;
    }
    const nav = this.navigable();
    const byId = new Map<number, SyncEntry>();
    for (const e of nav) if (e.kind === "note" && !byId.has(e.id)) byId.set(e.id, e);
    const sel = this.ctl.host.view.state.selection.main;
    const here = this.ctl.selectedEntries()[0] ?? [...nav].reverse().find((e) => e.to <= sel.head) ?? nav[0];
    // 选区所在那首、那个声部先找（多曲文档里第 n 小节按当前这首数）
    let si0 = 0;
    let pi0 = 0;
    doc.songs.forEach((song, si) => song.parts.forEach((part, pi) => {
      if (here && part.measures.some((m) => m.elements.some((el) => el.id === here.id))) [si0, pi0] = [si, pi];
    }));
    const order = [si0, ...doc.songs.map((_, si) => si).filter((si) => si !== si0)];
    for (const si of order) {
      const song = doc.songs[si]!;
      const part = song.parts[pi0] ?? song.parts[0];
      if (!part) continue;
      // 曲首弱起小节（不满一小节）是第 0 小节，之后从 1 数（同打谱软件）
      const pickup = isPickup(song, part);
      if (n === 0 && !pickup) continue;
      const m = part.measures[pickup ? n : n - 1];
      const hit = m?.elements.map((el) => byId.get(el.id)).find((e): e is SyncEntry => !!e);
      if (!hit) continue;
      if (sel.empty) this.ctl.select(hit.from, hit.from);
      else {
        const span = this.ctl.noteSel(hit);
        this.ctl.select(span.from, span.to);
      }
      return true;
    }
    this.ctl.host.setStatus(tr("ve.noMeasure", { n }));
    return true;
  }

  /** Home / End：沿同一行谱走到头（按谱面上的行认，与原文怎么分行无关）。 */
  rowEdge(dir: -1 | 1): boolean {
    const nav = this.navigable().filter((e) => e.kind !== "break");
    const sel = this.ctl.host.view.state.selection.main;
    let i = nav.findIndex((e) => e.to > sel.from);
    if (i < 0) i = nav.length - 1;
    if (i < 0) return false;
    const cur = this.ctl.overlay.geom.boxOf(nav[i]!);
    if (!cur) return false;
    let j = i;
    for (;;) {
      const k = j + dir;
      const nb = nav[k] && this.ctl.overlay.geom.boxOf(nav[k]!);
      if (!nb || nb.svg !== cur.svg || !sameRow(nb.box, cur.box)) break;
      j = k;
    }
    const e = nav[j]!;
    if (sel.empty) {
      const at = dir < 0 ? e.from : this.ctl.groupEnd(e);
      this.ctl.select(at, at);
    } else {
      const span = this.ctl.noteSel(e);
      this.ctl.select(span.from, span.to);
    }
    return true;
  }

  /** 选中这个音所在那一组连杠的音（接着 `_` / `=` 整组减半 / 加倍 = 补 / 删一层符杠）。 */
  selectBeamGroup(): boolean {
    const doc = this.ctl.host.syncDoc();
    const note = this.ctl.selectedEntries().find((e) => e.kind === "note");
    if (!doc || !note) {
      this.ctl.host.setStatus(tr("ve.selectNote"));
      return true;
    }
    const group = beamGroupOf(doc, note.id);
    const spans = group.map((ch) => this.ctl.host.sync.spanOfNote(ch.id)).filter((x): x is { from: number; to: number } => !!x);
    if (!spans.length) return true;
    this.ctl.select(Math.min(...spans.map((x) => x.from)), Math.max(...spans.map((x) => x.to)));
    this.ctl.host.setStatus(tr("ve.beamGroupSelected", { n: group.length }));
    return true;
  }

  /**
   * F8 / Shift+F8：下一处 / 上一处问题（PhotoScore 的坏小节导航）。拍数不对的小节按原文位置排，从当前选区往后 / 往前找，到头绕回；
   * 对照原图时走待检查清单（`VisualHost.review`），那里连可疑的音与字一起排。
   */
  nextIssue(dir: 1 | -1): boolean {
    const review = this.ctl.host.review?.();
    if (review) {
      review.step(dir);
      return true;
    }
    // 按跳过去之后选区落在哪儿比（空小节光标落在小节线后一格、音符只罩音头），否则往回找会一直找到同一处
    const land = (m: BeatMark): number => {
      if ("empty" in m) return m.empty.from + 1;
      const first = this.ctl.host.sync.ordered().find((e) => e.kind === "note" && m.issue.ids.includes(e.id));
      return first ? this.ctl.noteSel(first).from : m.at;
    };
    const stops = this.beat.marks().map((m) => ({ at: land(m), go: () => this.goBeat(m) })).sort((a, b) => a.at - b.at);
    if (!stops.length) {
      this.ctl.host.setStatus(tr("issue.none"));
      return true;
    }
    const sel = this.ctl.host.view.state.selection.main;
    const pick = dir > 0 ? stops.find((x) => x.at > sel.from) ?? stops[0]! : [...stops].reverse().find((x) => x.at < sel.from) ?? stops[stops.length - 1]!;
    pick.go();
    return true;
  }
}
