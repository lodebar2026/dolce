// 待检查清单：对照原图时把三种要人看一眼的地方排成一张表——拍数不对的小节（`visual/beatnav.ts`）、识别拿不准的音与字
// （`JpNum.doubt` / `RustDoubt`）、AI 建议（`omrllm.ts`）。右栏列它，工具行与 F8 逐处走，原图上照它画框。
//
// 一处什么时候消失：改好了（拍数对了、那个音或字改过了），或点了「确认无误」。确认过的记在 `confirmed`，随识别项目与草稿一起存。
// 键（`ReviewItem.key`）用**识别时的编号**（五线谱 `<note id>`、简谱框序），不用小节号：前面插删小节之后确认记录不会串到别处。
// 拍数问题的键另带差额：确认过「就是少一拍」的小节又改成别的拍数，要重新报。
import { placed } from "../omr/types";
import { computed, effect, signal, untracked } from "@preact/signals-core";
import type { BeatIssue } from "../model/beatcheck";
import { describeBeatIssue } from "../model/beatcheck";
import type { ElementId, ScoreDoc } from "../model/doc";
import { msgText } from "../model/msg";
import { doubtBox, doubtItems, doubtRect, reasonsText } from "../omr/overlay";
import type { RustReviewResult } from "../omrrust/adapter";
import { t } from "../i18n";
import { notify } from "./ask";
import type { OmrController } from "./omrctl";
import { llmDesc } from "./omrllm";
import type { StaffView } from "./omrlinks";
import type { BeatMark } from "./visual/beatnav";

/** 第几页（0 起）与框（底图像素，同叠加视图、并排原图的坐标） */
export interface ReviewBox { page: number; x: number; y: number; w: number; h: number }

export interface ReviewItem {
  key: string;
  kind: "beat" | "doubt" | "ai";
  /** 在谱里的次序（`placesOf`）；对不上谱的排在最后 */
  at: number;
  /** 第几小节（1 起）、哪个声部（只有一个声部时为空） */
  where: string;
  text: string;
  /** 涉及的音；空小节、对不上谱的为空 */
  ids: readonly ElementId[];
  /** 歌词字：第几段（0 起） */
  verse?: number;
  box: ReviewBox | null;
  mark?: BeatMark;
  /** AI 建议在 `omrllm` 清单里的下标 */
  ai?: number;
}

interface Place { at: number; measure: number; part: number; song: number }

/** 各音在谱里的次序：先小节、再声部、再小节内——逐处检查时一小节一小节往前走，不先走完一个声部 */
export function placesOf(doc: ScoreDoc | null): Map<ElementId, Place> {
  const out = new Map<ElementId, Place>();
  doc?.songs.forEach((song, si) => song.parts.forEach((part, pi) => part.measures.forEach((m, mi) => m.elements.forEach((el, k) => {
    out.set(el.id, { at: (((si * 1e4 + mi) * 1e2 + pi) * 1e3) + k, measure: mi, part: pi, song: si });
  }))));
  return out;
}

/** 从 `at` 往后 / 往前的那一处（到头绕回）；`list` 按 `at` 排好 */
export function nextFrom<T extends { at: number }>(list: readonly T[], at: number, dir: 1 | -1): T | undefined {
  return dir > 0 ? list.find((x) => x.at > at) ?? list[0] : [...list].reverse().find((x) => x.at < at) ?? list[list.length - 1];
}

/** 说的就是「拍数不对」的可疑码：拍数自检开着时由它逐小节报（改了随时重算），不重复列 */
const BEAT_CODES = new Set(["beat.short", "beat.over"]);

/** 说的是一条弧，不是哪个音、哪个小节 */
const isArc = (d: { code: string }): boolean => d.code.startsWith("slur.");
const LAST = Number.MAX_SAFE_INTEGER;

export class OmrReview {
  constructor(private readonly omr: OmrController) {}

  /** 用户点过「确认无误」的那些 */
  readonly confirmed = signal<ReadonlySet<string>>(new Set());
  /** 正在看哪一处（键） */
  readonly current = signal<string | null>(null);
  /** 上一次看到哪儿：那一处改好、消失之后接着往后走 */
  private at = -1;

  readonly items = computed<readonly ReviewItem[]>(() => this.collect());
  readonly currentItem = computed<ReviewItem | null>(() => this.items.value.find((x) => x.key === this.current.value) ?? null);

  /** 走到这一处时谱面上选中的是哪个音：没有自己的音的那些（谱号、调号），靠它认「还在看这一处」 */
  private picked: ElementId | null = null;

  /** 眼下在看的那一处：谱面上另选了别的音就看那个音有没有要检查的，没有为 null——
   *  那时不给「确认无误」，免得把没在看的那一处确认掉。选区不是 signal，界面跟着 `visual.tick` 重取 */
  looking(): ReviewItem | null {
    const cur = this.currentItem.value;
    const sel = this.selectedId();
    if (sel === null || sel === this.picked || cur?.ids.includes(sel)) return cur;
    return this.items.value.find((x) => x.ids.includes(sel)) ?? null;
  }

  /** 界面都建好之后接上（构造时 `host` 还没有 `visual`）：框跟着清单重画；最后一处处理完报一声 */
  start(): void {
    let had = 0;
    let gen = -1;
    effect(() => {
      const n = this.items.value.length;
      void this.current.value;
      untracked(() => {
        this.drawMarks();
        if (had > 0 && n === 0 && gen === this.omr.run.gen && this.omr.sideView.showing) notify({ id: "review", message: t("review.done") });
        had = n;
        gen = this.omr.run.gen;
      });
    });
  }

  /** 正对照着原图：F8、确认、切换并排叠加这些键有用 */
  get active(): boolean {
    return this.omr.sideView.showing && this.omr.run.pending === null && this.omr.run.failed.value === null;
  }

  // ---------------- 收集 ----------------
  private collect(): ReviewItem[] {
    const { omr } = this;
    const { visual } = omr.host;
    void visual.rebuilt.value; // 原文改了、谱面重排了
    void omr.ai.state.value;
    const skip = this.confirmed.value;
    if (!this.active) return [];
    const doc = omr.host.currentScoreDoc();
    const places = placesOf(omr.host.syncDoc() ?? doc);
    const out: ReviewItem[] = [];
    const add = (x: Omit<ReviewItem, "at" | "where"> & { near?: ElementId }): void => {
      if (skip.has(x.key)) return;
      const { near, ...item } = x;
      const p = places.get(x.ids[0] ?? near ?? -1);
      const parts = p ? doc?.songs[p.song]?.parts ?? [] : [];
      const part = p && parts.length > 1 ? parts[p.part]?.name || t("review.part", { n: p.part + 1 }) : "";
      out.push({ ...item, at: p?.at ?? LAST, where: p ? t("review.measure", { n: p.measure + 1 }) + (part ? ` · ${part}` : "") : "" });
    };
    this.beats(add);
    if (omr.staff.staffResult) this.staffDoubts(add);
    else if (omr.score?.transcript) this.transcriptDoubts(add, doc);
    else if (omr.score) this.jianpuDoubts(add, doc);
    for (const { s, k } of omr.ai.llmPending()) {
      const box = s.at ? this.scaled(s.at.page - 1, s.at.rect) : null;
      const near = box ? this.noteIn(box) : undefined;
      add({ key: `ai:${k}`, kind: "ai", text: llmDesc(s), ids: near === undefined ? [] : [near], box, ai: k });
    }
    return out.sort((a, b) => a.at - b.at);
  }

  private beats(add: (x: Omit<ReviewItem, "at" | "where"> & { near?: ElementId }) => void): void {
    const { visual, sync } = this.omr.host;
    for (const mark of visual.nav.beat.marks()) {
      if ("issue" in mark) {
        add({ key: this.beatKey(mark.issue), kind: "beat", text: describeBeatIssue(mark.issue), ids: mark.issue.ids, box: this.boxOfNotes(mark.issue.ids), mark });
        continue;
      }
      const prev = [...sync.ordered()].reverse().find((e) => e.kind === "note" && e.to <= mark.empty.from);
      add({ key: `empty:${prev ? this.anchorOf(prev.id) : ""}`, kind: "beat", text: t("beat.empty"), ids: [], ...(prev ? { near: prev.id } : {}), box: null, mark });
    }
  }

  /** 手写转写稿：转写时查出来的、模型自己说没把握的、与本机读法不同的。说的那个音改过了就不再列 */
  private transcriptDoubts(add: (x: Omit<ReviewItem, "at" | "where">) => void, doc: ScoreDoc | null): void {
    const map = this.omr.hits.idMapOf(doc);
    const now = this.omr.reprojected()?.score.rows.flatMap((r) => r.nums as readonly { state?: unknown }[]);
    (this.omr.score!.transcriptNotes ?? []).forEach((x, k) => {
      if (x.kind === "beat" && this.omr.host.visual.beatCheck) return; // 拍数正由编辑器照现在的谱查
      if (x.i !== undefined && now?.[x.i]?.state) return;
      const id = x.i === undefined ? undefined : map?.toId[x.i];
      add({ key: `hand:${k}`, kind: "doubt", text: x.msg ? msgText(x.msg) : x.text, ids: id === undefined ? [] : [id], box: id === undefined ? null : this.boxOfNote(id) });
    });
  }

  private jianpuDoubts(add: (x: Omit<ReviewItem, "at" | "where">) => void, doc: ScoreDoc | null): void {
    const shown = this.omr.reprojected();
    const score = shown?.score ?? this.omr.score!;
    const map = this.omr.hits.idMapOf(doc);
    const flat = score.rows.flatMap((r) => r.nums);
    const beatOn = this.omr.host.visual.beatCheck;
    for (const it of doubtItems(score, shown?.lyricFixes ?? [])) {
      const codes = it.verse === null ? (flat[it.i]!.doubt ?? []).filter((c) => !beatOn || !BEAT_CODES.has(c)) : [];
      if (it.verse === null && !codes.length) continue;
      const id = map?.toId[it.i];
      const r = doubtRect(score, it);
      add({
        key: it.verse === null ? `n${it.i}:${codes.join(",")}` : `n${it.i}v${it.verse}`, kind: "doubt", ids: id === undefined ? [] : [id],
        text: it.verse === null ? reasonsText(codes) : t("review.lyric", { ch: flat[it.i]!.lyrics?.[it.verse] ?? "", n: it.verse + 1 }),
        ...(it.verse === null ? {} : { verse: it.verse }), box: r ? { page: 0, ...r } : null,
      });
    }
  }

  /** 五线谱（`RustDoubt.note` 是给开发看的内部叫法，不列）：可疑清单里那个音改过、删掉了就不再列；没有识别 id 的（谱号、调号、拍号）看它框里的音动过没有 */
  private staffDoubts(add: (x: Omit<ReviewItem, "at" | "where">) => void): void {
    const res = this.omr.staff.staffResult as RustReviewResult;
    const diff = this.omr.staff.diffNow();
    if (!diff) return;
    const beatOn = this.omr.host.visual.beatCheck;
    // 同一个音有几条理由的合成一处
    const byAnchor = new Map<string, { codes: string[]; ids: ElementId[]; box: ReviewBox }>();
    for (const d of res.doubts ?? []) {
      if (beatOn && BEAT_CODES.has(d.code)) continue;
      const box = this.scaled(d.at.page - 1, d.rect);
      let id: ElementId | undefined;
      if (d.rid) {
        const now = diff.now.get(d.rid);
        if (!now || now.changed) continue;
        id = diff.staffNoteOfOmr.get(d.rid)?.chord;
      } else {
        // 弧自成一处：不与同一小节的拍数、谱号并成一条，框里的音改过也不算它处理过了
        const inside = isArc(d) ? [] : [...res.noteBoxes].filter(([, b]) => b.page === box.page && within(center(b.box), box));
        if (inside.some(([rid]) => !diff.now.has(rid) || diff.now.get(rid)!.changed)) continue;
        id = this.noteIn(box);
      }
      const anchor = d.rid ?? `s${d.at.page}.${d.at.system ?? 0}.${d.at.row ?? 0}.${d.at.measure ?? 0}${isArc(d) ? `.${Math.round(d.rect.x)}.${Math.round(d.rect.y)}` : ""}`;
      const same = byAnchor.get(anchor);
      if (!same) byAnchor.set(anchor, { codes: [d.code], ids: id === undefined ? [] : [id], box });
      else if (!same.codes.includes(d.code)) same.codes.push(d.code);
    }
    for (const [anchor, x] of byAnchor) {
      add({ key: `${anchor}:${x.codes.join(",")}`, kind: "doubt", text: reasonsText(x.codes), ids: x.ids, box: x.box });
    }
  }

  // ---------------- 谱里的音 ↔ 识别时的编号 ↔ 原图上的框 ----------------
  private view: { doc: ScoreDoc; links: unknown; format: string; first: Map<ElementId, string> } | null = null;

  /** 五线谱：音 → 识别 id（不靠对照数据，项目重开、数据还没补回来时也认得） */
  private staffIds(): Map<ElementId, string> {
    const doc = this.omr.host.currentScoreDoc();
    const { staff } = this.omr;
    const format = this.omr.host.docFormat;
    if (!doc) return new Map();
    if (this.view?.doc !== doc || this.view.links !== staff.staffLinks || this.view.format !== format) {
      const first = new Map<ElementId, string>();
      const sv: StaffView | null = staff.staffViewOf(doc);
      for (const part of sv?.song.parts ?? []) for (const m of part.measures) for (const el of m.elements) {
        const rid = el.kind === "chord" ? sv!.idsOf(el).find((x) => x) : undefined;
        if (rid) first.set(el.id, rid);
      }
      this.view = { doc, links: staff.staffLinks, format, first };
    }
    return this.view.first;
  }

  /** 这个音识别时的编号；手插的音没有 */
  ridOf(id: ElementId): string | undefined {
    if (this.omr.staff.staffSession) return this.staffIds().get(id);
    const i = this.omr.hits.idMapOf(this.omr.host.currentScoreDoc())?.toI.get(id);
    return i === undefined ? undefined : `n${i}`;
  }

  private anchorOf(id: ElementId | undefined): string {
    return (id === undefined ? undefined : this.ridOf(id)) ?? "";
  }

  private beatKey(i: BeatIssue): string {
    const id = i.ids.find((x) => this.ridOf(x) !== undefined);
    return `beat:${id === undefined ? `m${i.songIndex}.${i.partIndex}.${i.measureIndex}` : this.anchorOf(id)}:${i.got.toFixed(3)}/${i.want}`;
  }

  /** 拍数自检用：这一小节已经确认过就是这样 */
  beatConfirmed(i: BeatIssue): boolean {
    return this.confirmed.peek().size > 0 && this.confirmed.peek().has(this.beatKey(i));
  }

  private scaled(page: number, r: { x: number; y: number; w: number; h: number }): ReviewBox {
    const k = this.omr.staff.staffResult?.pages[page]?.scale ?? 1;
    return { page, x: r.x * k, y: r.y * k, w: r.w * k, h: r.h * k };
  }

  /** 这个音在原图上的框（和弦连几个音头）；手插的音没有 */
  boxOfNote(id: ElementId): ReviewBox | null {
    const res = this.omr.staff.staffResult;
    if (res) {
      const rids = [...(this.omr.staff.diffNow()?.staffNoteOfOmr ?? [])].filter(([, v]) => v.chord === id).map(([k]) => k);
      const bs = rids.flatMap((r) => res.noteBoxes.get(r) ?? []);
      if (!bs.length) return null;
      return bs.map((b): ReviewBox => ({ page: b.page, x: b.box.left, y: b.box.top, w: b.box.right - b.box.left, h: b.box.bottom - b.box.top })).reduce(join);
    }
    const i = this.omr.hits.idMapOf(this.omr.host.currentScoreDoc())?.toI.get(id);
    const b = i === undefined ? undefined : this.omr.score?.rows.flatMap((r) => r.nums)[i]?.bbox;
    return b?.w ? { page: 0, x: b.x, y: b.y, w: b.w, h: b.h } : null;
  }

  /** 几个音合成一个框：只合与第一个同一行的（小节可能跨行） */
  private boxOfNotes(ids: readonly ElementId[]): ReviewBox | null {
    const bs = ids.flatMap((id) => this.boxOfNote(id) ?? []);
    const a = bs[0];
    return a ? bs.filter((b) => b.page === a.page && Math.abs(b.y + b.h / 2 - a.y - a.h / 2) < a.h * 6).reduce(join) : null;
  }

  /** 框里的音；框里没有（行首的谱号调号拍号）取它右边最近的 */
  private noteIn(box: ReviewBox): ElementId | undefined {
    const cy = box.y + box.h / 2;
    let best: { id: ElementId; d: number } | undefined;
    const see = (id: ElementId | undefined, c: { x: number; y: number }, size: number): void => {
      if (id === undefined || Math.abs(c.y - cy) > box.h / 2 + size * 6) return;
      const d = within(c, box) ? c.x - box.x - 1e6 : c.x >= box.x ? c.x - box.x : 1e6 + box.x - c.x;
      if (!best || d < best.d) best = { id, d };
    };
    const res = this.omr.staff.staffResult;
    if (res) {
      const of = this.omr.staff.diffNow()?.staffNoteOfOmr;
      for (const [rid, b] of res.noteBoxes) if (b.page === box.page) see(of?.get(rid)?.chord, center(b.box), b.box.bottom - b.box.top);
    } else {
      const map = this.omr.hits.idMapOf(this.omr.host.currentScoreDoc());
      this.omr.score?.rows.flatMap((r) => r.nums).forEach((n, i) => placed(n) && see(map?.toId[i], { x: n.bbox.x + n.bbox.w / 2, y: n.bbox.y + n.bbox.h / 2 }, n.bbox.h));
    }
    return best?.id;
  }

  // ---------------- 逐处走 ----------------
  /** 谱面上选中的第一个音 */
  selectedId(): ElementId | null {
    const { visual } = this.omr.host;
    if (!visual.host.visualEnabled() || visual.mode !== "edit") return null;
    return visual.selectedEntries().find((e) => e.kind === "note" || e.kind === "lyric")?.id ?? null;
  }

  go(item: ReviewItem): void {
    const { host } = this.omr;
    this.current.value = item.key;
    this.at = item.at;
    const list = this.items.peek();
    if (item.mark) host.visual.nav.goBeat(item.mark);
    else if (item.ids[0] !== undefined) {
      const id = item.ids[0];
      const lyric = item.verse === undefined ? undefined : host.sync.all().find((e) => e.kind === "lyric" && e.id === id && e.verse === item.verse);
      if (lyric) host.visual.select(lyric.from, lyric.to);
      else host.selectNote(id);
    }
    this.picked = this.selectedId();
    host.setStatus(t("review.at", { i: list.findIndex((x) => x.key === item.key) + 1, n: list.length, text: [item.where, item.text].filter(Boolean).join("　") }));
    this.reveal();
  }

  /** 原图、叠加视图滚到当前这一处 */
  reveal(): void {
    const side = this.omr.host.mode !== "recognize";
    document.querySelector(`${side ? "#omr-side" : "#score-pane"} .omr-review .on`)?.scrollIntoView({ block: "center", inline: "nearest" });
  }

  /** 下一处 / 上一处：从正在看的那一处走；谱面上另选了别的音就从那个音走 */
  step(dir: 1 | -1): void {
    const list = this.items.value;
    if (!list.length) return this.omr.host.setStatus(t("review.none"));
    const k = list.findIndex((x) => x.key === this.current.value);
    const sel = this.selectedId();
    const cur = list[k];
    if (cur && (sel === null || !cur.ids.length || cur.ids.includes(sel))) return this.go(list[(k + dir + list.length) % list.length]!);
    const from = (sel === null ? undefined : placesOf(this.omr.host.syncDoc()).get(sel)?.at) ?? this.at;
    this.go(nextFrom(list, from, dir)!);
  }

  /** 看过了，没错：不再列，接着去下一处。AI 建议的「没错」= 不要这条 */
  confirm(item: ReviewItem | null = this.looking()): void {
    if (!item) return this.step(1);
    const list = this.items.peek();
    const k = list.findIndex((x) => x.key === item.key);
    const next = list[k + 1] ?? list.find((x) => x.key !== item.key);
    if (item.ai !== undefined) this.omr.ai.reject(item.ai);
    else this.setConfirmed([...this.confirmed.peek(), item.key]);
    const again = this.items.peek().find((x) => x.key === next?.key);
    if (again) this.go(again);
  }

  /** 确认记录换成这些：拍数问题的红底也跟着重查 */
  setConfirmed(keys: Iterable<string>, byUser = true): void {
    this.confirmed.value = new Set(keys);
    const { host } = this.omr;
    if (host.syncFresh()) host.visual.afterRebuild();
    if (byUser) host.reviewChanged();
  }

  reset(): void {
    this.picked = null;
    this.at = -1;
    this.current.value = null;
    if (this.confirmed.peek().size) this.confirmed.value = new Set();
  }

  // ---------------- 框 ----------------
  drawMarks(): void {
    for (const svg of document.querySelectorAll<SVGSVGElement>("#omr-side .omr-side-page[data-page]")) this.markPage(svg, true);
    for (const svg of document.querySelectorAll<SVGSVGElement>("#score-pane svg.omr-recognize")) this.markPage(svg, false);
  }

  /** 一页上的待检查框（不挡点击）。叠加视图里拍数问题另有红框（`BeatNav.draw`），这里只在并排的原图上画 */
  markPage(svg: SVGSVGElement, side: boolean): void {
    svg.querySelector(".omr-review")?.remove();
    const page = Number(svg.dataset.page ?? 0);
    const cur = this.current.peek();
    const mine = this.items.peek().filter((x) => x.box?.page === page && (side || x.kind !== "beat"));
    if (!mine.length) return;
    const g = document.createElementNS("http://www.w3.org/2000/svg", "g");
    g.setAttribute("class", "omr-review");
    for (const x of mine) {
      const r = doubtBox(x.box!, Math.max(3, Math.min(x.box!.w, x.box!.h) * 0.25), x.text);
      r.setAttribute("class", `${x.kind === "ai" ? "omr-llm-box" : "omr-doubt-box"}${x.key === cur ? " on" : ""}`);
      r.dataset.key = x.key;
      g.appendChild(r);
    }
    svg.insertBefore(g, svg.querySelector(":scope > .omr-hits"));
  }
}

const center = (b: { left: number; right: number; top: number; bottom: number }): { x: number; y: number } => ({ x: (b.left + b.right) / 2, y: (b.top + b.bottom) / 2 });
const within = (p: { x: number; y: number }, b: { x: number; y: number; w: number; h: number }): boolean => p.x >= b.x && p.x <= b.x + b.w && p.y >= b.y && p.y <= b.y + b.h;
const join = (a: ReviewBox, b: ReviewBox): ReviewBox => {
  const x = Math.min(a.x, b.x), y = Math.min(a.y, b.y);
  return { page: a.page, x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
};
