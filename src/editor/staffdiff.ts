// 五线谱识别对照的改动比对（纯逻辑，不碰 DOM）：当前模型与识别落地时的样子比，得出每个识别框现在标什么、改过没有，
// 新插的音按前后有框的音插值出虚框，源图小节线按两边的音现在落在第几小节认归属（并掉的为 null），
// 歌词字、弧、力度、文字按识别 id（文本格式按宿主音的位置反查）比签名。
// 控制器（`omrctl.ts`）调 `staffBaseFrom` 定基准、`staffDiff` 出各页要画的东西，再交 `omr/staffoverlay.ts` 画。
// 放在 editor/ 而不是 omr/：要用 `omrlinks.ts` 的识别 id 读法，omr/ 不依赖编辑器。
import type { Chord, ElementId, ScoreDoc } from "../model/doc";
import type { StaffBarMark, StaffMark, StaffSourceMark } from "../omr/staffoverlay";
import type { StaffReviewResult } from "../omr/review";
import { carryIds, COVERED, staffMarksOf, surfaceIds, xmlShape, type StaffView } from "./omrlinks";

/** 识别落地时歌词字、弧、力度、文字的样子：识别 id → 签名；位置（`StaffMarkNow.key`）→ 识别 id（文本格式按它反查） */
export interface StaffMarkBase {
  sig: Map<string, string>;
  idsByKey: Map<string, string[]>;
}

/** 识别（或上次重建）刚落地时的样子：各音的签名（识别 id → `chordSig`）、没有识别 id 的音数、音以外的记号 */
export interface StaffBase {
  sig: Map<string, string>;
  noId: number;
  marks: StaffMarkBase;
}

/** `chordSig` 去掉歌词那一段：歌词有自己的框（`staffMarksOf`），改字只标那个字，不再把音标成改过 */
export const soundSig = (sig: string): string => sig.split("/").slice(0, 4).join("/");

/** 一个和弦在对照视图里算不算「改过」的签名：音高（各音）、休止、时值、附点、连音、倚音、各段歌词。 */
export function chordSig(c: Chord): string {
  // 各音按音高排：123 的和音自下而上写，读回的音序与 MusicXML 的不同
  const ps = c.rest ? "r" : c.notes.map((n) => (n.pitch ? `${n.pitch.step}${n.pitch.alter}${n.pitch.octave}` : "?")).sort().join(",");
  const tm = c.duration.timeMod ? `${c.duration.timeMod.actual}:${c.duration.timeMod.normal}` : "";
  const ly = (c.lyrics ?? []).map((l) => `${l.number}:${l.text}`).join(",");
  return `${ps}/${c.duration.type ?? ""}${c.duration.dots}/${tm}/${c.grace ? "g" : ""}/${ly}`;
}

/**
 * 整份谱的语义签名（不看版面坐标、符干、临时记号印不印）：各声部各小节的调号拍号谱号、小节线、记号文字、每个和弦（`chordSig` + 声线谱表、
 * 奏法装饰、和弦名、延音线），以及跨音记号（按「第几声部第几小节第几个元素」认端点）。重建前判手改能不能全回放用。
 */
export function semanticSig(doc: ScoreDoc): string {
  const song = doc.songs[0];
  if (!song) return "";
  const where = new Map<ElementId, string>();
  const parts = song.parts.map((p, pi) => p.measures.map((m, mi) => {
    m.elements.forEach((e, i) => where.set(e.id, `${pi}.${mi}.${i}`));
    const a = m.attrs;
    return {
      attrs: a ? [a.key?.fifths, a.time && `${a.time.beats}/${a.time.beatType}`, (a.clefs ?? []).map((c) => `${c.sign}${c.line ?? ""}${c.octaveChange ?? ""}@${c.staff ?? 1}`).join(",")] : null,
      later: (m.laterAttrs ?? []).map((la) => [la.afterElements, la.attrs.key?.fifths, (la.attrs.clefs ?? []).map((c) => `${c.sign}${c.line ?? ""}`).join(",")]),
      bars: (m.barlines ?? []).map((b) => [b.location, b.style ?? "", b.repeat ?? "", b.ending ? `${b.ending.numbers.join(",")}${b.ending.type}` : ""]).sort(),
      dirs: (m.directions ?? []).map((d) => [d.type, d.text ?? "", d.spanType ?? "", d.wedgeType ?? "", d.afterElements ?? 0, d.staff ?? 1, d.tempo?.perMinute ?? ""].join("|")).sort(),
      els: m.elements.map((e) => e.kind !== "chord" ? e.kind
        : [chordSig(e), e.voice, e.staff, JSON.stringify(e.notations ?? {}), e.harmony?.text ?? (e.harmony ? `${e.harmony.root.step}${e.harmony.root.alter}${e.harmony.kind}` : ""),
          e.notes.map((n) => `${n.tie?.start ? "s" : ""}${n.tie?.stop ? "e" : ""}`).join(",")].join("|")),
    };
  }));
  const marks = song.marks.map((mk) => `${mk.type}:${where.get(mk.start)}-${where.get(mk.end)}`).sort();
  return JSON.stringify({ parts, marks });
}

/**
 * 识别落地时那份（MusicXML 读成的 `xmlDoc`）各音与音以外记号的签名。当前不是 MusicXML 时，基准也先过一遍同一种格式
 * （`via`：写出再读回、投影），两边在同一个口径上比：简谱把二分休止拆成几拍、时值类型换算，不该都算成「改过」。
 * `via` 为 null 表示当前就是 MusicXML。
 */
export function staffBaseFrom(xmlDoc: ScoreDoc, via: ((doc: ScoreDoc) => ScoreDoc | null) | null): StaffBase {
  const sig = new Map<string, string>();
  let noId = 0;
  let view: StaffView = { song: xmlDoc.songs[0]!, idsOf: surfaceIds };
  if (via) {
    const v = via(xmlDoc);
    const song = v ? xmlShape(v) : null;
    if (song) {
      const ids = carryIds(view, song);
      view = { song, idsOf: (el) => ids.get(el.id) ?? [] };
    }
  }
  for (const part of view.song.parts) for (const m of part.measures) for (const el of m.elements) {
    if (el.kind !== "chord") continue;
    const id = view.idsOf(el).find((x) => x);
    if (id) sig.set(id, chordSig(el));
    else if (!el.grace && !(el.rest && el.printObject === false) && !view.idsOf(el).includes(COVERED)) noId++;
  }
  // 歌词字、弧、力度、文字：id 从 MusicXML 那份读（元素上的 `id`），签名按当前格式那份的同一位置取（同上，两边一个口径）
  const xmlMarks = staffMarksOf({ song: xmlDoc.songs[0]!, idsOf: surfaceIds }, true);
  const viaSig = new Map<string, string>();
  if (via) for (const mk of staffMarksOf(view, false)) for (const k of [mk.key, mk.alt]) if (k) viaSig.set(k, mk.sig);
  const marks: StaffMarkBase = { sig: new Map(), idsByKey: new Map() };
  for (const mk of xmlMarks) {
    for (const id of mk.ids) marks.sig.set(id, (mk.key && viaSig.get(mk.key)) || (mk.alt && viaSig.get(mk.alt)) || mk.sig);
    if (mk.ids.length) for (const k of [mk.key, mk.alt]) if (k) marks.idsByKey.set(k, mk.ids);
  }
  return { sig, noId, marks };
}

type Pitch = { step: string; alter: number; octave: number };

/** 对照视图各页要画的东西，与控制器要留着认点击的几张表 */
export interface StaffDiff {
  /** 识别 id → 现在标的字、改过没有（不在表里 = 删掉了） */
  now: Map<string, { label: string; changed: boolean }>;
  /** 各页新插的音的虚框（插值出来的） */
  insertedByPage: Map<number, StaffMark[]>;
  barsByPage: Map<number, StaffBarMark[]>;
  /** 各页歌词字、弧、力度、文字的框 */
  othersByPage: Map<number, StaffSourceMark[]>;
  /** 当前模型的和弦 id → 它写在 `<note id>` 里的识别 id（对照框按它认） */
  staffIdOf: Map<ElementId, string>;
  /** 识别 id（和弦里每个音各一个）→ 现在是哪个和弦的第几个音（Alt+点补音按它取参照音高） */
  staffNoteOfOmr: Map<string, { chord: ElementId; k: number }>;
  /** 索引条目（`omrlinks.ts::markEntryKey`）→ 它现在对的那个歌词 / 弧 / 力度 / 文字的识别 id */
  staffMarkOf: Map<string, { id: string; stopId?: string }>;
}

/** 新插的音（没有识别 id）：按前后有框的音插值画 */
interface Inserted { id: ElementId; label: string; prev: string | null; next: string | null; nth: number; diat: number | null }

const DIAT: Record<string, number> = { C: 0, D: 1, E: 2, F: 3, G: 4, A: 5, B: 6 };
const diatOf = (p: { step: string; octave: number } | undefined): number | null => (p ? p.octave * 7 + DIAT[p.step]! : null);

/**
 * 当前模型（`sv`，识别 id 已挂好）与识别落地时的样子（`base`；项目重开后没有为 null）比，得出对照视图各页要画的框。
 * `xml`：当前是 MusicXML（音以外的记号按元素上的 id 认；否则按位置反查）。`restLabel`：休止框上标的字。
 */
export function staffDiff(res: StaffReviewResult, sv: StaffView | null, base: StaffBase | null, xml: boolean, restLabel: string): StaffDiff {
  const pitchLabel = (p: Pitch | undefined): string =>
    p ? `${p.step}${p.alter > 0 ? "♯".repeat(p.alter) : "♭".repeat(-p.alter)}${p.octave}` : restLabel;
  const now = new Map<string, { label: string; changed: boolean }>();
  const staffIdOf = new Map<ElementId, string>();
  const staffNoteOfOmr = new Map<string, { chord: ElementId; k: number }>();
  /** 和弦 id → 全曲第几小节（小节线按它认）；识别 id（和弦里每个音各一个）→ 和弦 id */
  const measureOf = new Map<ElementId, number>();
  const chordOfOmr = new Map<string, ElementId>();
  const inserted: Inserted[] = [];
  for (const part of sv?.song.parts ?? []) {
    const lastWithId = new Map<number, string>();
    const pending = new Map<number, Inserted[]>();
    part.measures.forEach((m, mi) => {
      for (const el of m.elements) {
        if (el.kind !== "chord") continue;
        measureOf.set(el.id, mi);
        const ids = sv!.idsOf(el);
        // 简谱拆开的休止接着前一个识别休止：不对应框、也不是新插的
        if (ids.includes(COVERED) && !ids.some((x) => x)) continue;
        let first: string | null = null;
        ids.forEach((id, k) => {
          if (!id || !res.noteBoxes.has(id)) return;
          if (first === null) first = id;
          if (k === 0) staffIdOf.set(el.id, id);
          chordOfOmr.set(id, el.id);
          staffNoteOfOmr.set(id, { chord: el.id, k });
          const orig = res.noteBoxes.get(id)!;
          const p = el.notes[k]?.pitch;
          const label = el.rest ? restLabel : pitchLabel(p);
          // 有识别落地时的样子就整个和弦比（音高、时值、附点、连音、倚音、和弦音数）；没有（项目重开）只比音高
          const was = k === 0 ? base?.sig.get(id) : undefined;
          const changed = was !== undefined ? soundSig(was) !== soundSig(chordSig(el))
            : el.rest ? !orig.rest : !p || orig.rest || p.step !== orig.step || p.octave !== orig.octave || p.alter !== orig.alter;
          if (!now.has(id)) now.set(id, { label, changed });
        });
        const voice = el.voice;
        if (first !== null) {
          for (const x of pending.get(voice) ?? []) x.next = first;
          pending.delete(voice);
          lastWithId.set(voice, first);
        } else if (!el.grace && !(el.rest && el.printObject === false)) {
          // 不可见休止（ABC 第二支 `&` 补齐用的 `x`）识别里本来没有，不当新插的画
          const list = pending.get(voice) ?? [];
          const it = { id: el.id, label: el.rest ? restLabel : pitchLabel(el.notes[0]?.pitch), prev: lastWithId.get(voice) ?? null, next: null, nth: list.length, diat: diatOf(el.notes[0]?.pitch) };
          list.push(it);
          pending.set(voice, list);
          inserted.push(it);
        }
      }
    });
  }
  const omrPitch = new Map<string, number | null>();
  for (const part of sv?.song.parts ?? []) for (const m of part.measures) for (const el of m.elements) {
    if (el.kind === "chord" && staffIdOf.has(el.id)) omrPitch.set(staffIdOf.get(el.id)!, diatOf(el.notes[0]?.pitch));
  }
  const { markNow, staffMarkOf } = marksNow(sv, base, xml);
  return {
    now,
    insertedByPage: insertedBoxes(res, inserted, omrPitch),
    barsByPage: barMarks(res, measureOf, chordOfOmr),
    othersByPage: otherMarks(res, base, markNow),
    staffIdOf,
    staffNoteOfOmr,
    staffMarkOf,
  };
}

/** 新插的音的框：同页前后两个有框的音之间等分（不在同一行时接在前一个后面）；纵向按与前一个音的音级差、本行谱线间距挪 */
function insertedBoxes(res: StaffReviewResult, inserted: readonly Inserted[], omrPitch: Map<string, number | null>): Map<number, StaffMark[]> {
  const insertedByPage = new Map<number, StaffMark[]>();
  for (const it of inserted) {
    const pb = it.prev ? res.noteBoxes.get(it.prev) : undefined;
    const nb = it.next ? res.noteBoxes.get(it.next) : undefined;
    const ref = pb ?? nb;
    if (!ref) continue;
    const w = ref.box.right - ref.box.left;
    const hgt = ref.box.bottom - ref.box.top;
    const sameRow = pb && nb && pb.page === nb.page && Math.abs((pb.box.top + pb.box.bottom) / 2 - (nb.box.top + nb.box.bottom) / 2) < hgt * 6 && nb.box.left > pb.box.right;
    const count = inserted.filter((x) => x.prev === it.prev && x.next === it.next).length;
    const cx = sameRow ? pb!.box.right + ((nb!.box.left - pb!.box.right) * (it.nth + 1)) / (count + 1)
      : pb ? pb.box.right + w * (1.6 + it.nth * 1.4) : nb!.box.left - w * (1.6 + (count - 1 - it.nth) * 1.4);
    const refDiat = omrPitch.get((pb ? it.prev : it.next)!) ?? null;
    const k = res.pages[ref.page]?.scale ?? 1;
    const cyRef = (ref.box.top + ref.box.bottom) / 2;
    const st = (res.pages[ref.page]?.result.page.staves ?? []).find((s) => s.lineYs.length >= 5 && cyRef / k > s.lineYs[0]! - (s.lineYs[4]! - s.lineYs[0]!) && cyRef / k < s.lineYs[4]! + (s.lineYs[4]! - s.lineYs[0]!));
    const half = st ? ((st.lineYs[4]! - st.lineYs[0]!) / 8) * k : hgt / 2;
    const cy = it.diat !== null && refDiat !== null ? cyRef - (it.diat - refDiat) * half : cyRef;
    const list = insertedByPage.get(ref.page) ?? [];
    list.push({ id: "", elementId: it.id, box: { left: cx - w / 2, right: cx + w / 2, top: cy - hgt / 2, bottom: cy + hgt / 2 }, label: it.label, state: "inserted" });
    insertedByPage.set(ref.page, list);
  }
  return insertedByPage;
}

/** 小节线：识别出的每一小节的右端。按小节里最后一个音现在落在第几小节认；它与下一小节的第一个音落在同一小节 = 这条线删掉了（并小节） */
function barMarks(res: StaffReviewResult, measureOf: Map<ElementId, number>, chordOfOmr: Map<string, ElementId>): Map<number, StaffBarMark[]> {
  const boxKey = (pg: number, b: { left: number; top: number }): string => `${pg}:${Math.round(b.left)}:${Math.round(b.top)}`;
  const idAt = new Map<string, string>();
  for (const [id, b] of res.noteBoxes) idAt.set(boxKey(b.page, b.box), id);
  const measureOfSym = (pg: number, k: number, box: { left: number; top: number } | undefined): number | undefined => {
    const id = box ? idAt.get(boxKey(pg, { left: box.left * k, top: box.top * k })) ?? idAt.get(boxKey(pg, box)) : undefined;
    const ch = id ? chordOfOmr.get(id) : undefined;
    return ch === undefined ? undefined : measureOf.get(ch);
  };
  const barsByPage = new Map<number, StaffBarMark[]>();
  res.pages.forEach((pg, i) => {
    const k = pg.scale ?? 1;
    const out: StaffBarMark[] = [];
    for (const st of pg.result.page.staves) {
      if (st.lineYs.length < 5) continue;
      // 小节里的音按横坐标取最右 / 最左那个（`Bar.notes` 不按横坐标排）
      const edge = (bar: (typeof st.bars)[number] | undefined, right: boolean): { left: number; top: number } | undefined =>
        bar?.notes.reduce<(typeof bar.notes)[number] | undefined>((a, b) => (!a || (right ? b.box.left > a.box.left : b.box.left < a.box.left) ? b : a), undefined)?.box;
      st.bars.forEach((bar, bi) => {
        const last = measureOfSym(i, k, edge(bar, true));
        if (last === undefined) return;
        const nextFirst = measureOfSym(i, k, edge(st.bars[bi + 1], false));
        out.push({ x: bar.right * k, top: st.lineYs[0]! * k, bottom: st.lineYs[4]! * k, measure: nextFirst !== undefined && nextFirst === last ? null : last });
      });
    }
    barsByPage.set(i, out);
  });
  return barsByPage;
}

/** 歌词字、弧、力度、文字现在的签名：MusicXML 按元素上的 id 认（挪了跟着走），文本格式按宿主音的位置反查 */
function marksNow(sv: StaffView | null, base: StaffBase | null, xml: boolean): { markNow: Map<string, string>; staffMarkOf: Map<string, { id: string; stopId?: string }> } {
  const markNow = new Map<string, string>();
  const staffMarkOf = new Map<string, { id: string; stopId?: string }>();
  if (sv) {
    for (const mk of staffMarksOf(sv, xml)) {
      const ids = xml ? mk.ids : (mk.key && base?.marks.idsByKey.get(mk.key)) || (mk.alt && base?.marks.idsByKey.get(mk.alt)) || [];
      for (const id of ids) if (!markNow.has(id)) markNow.set(id, mk.sig);
      if (!ids[0]) continue;
      // 跨行接上的弧：止端那半截另有 id。文本格式按位置反查得到的是 [起端, 止端] 两个
      const stopId = xml ? mk.stopId : ids[1];
      for (const k of [mk.entry, mk.alsoEntry]) if (k && !staffMarkOf.has(k)) staffMarkOf.set(k, { id: ids[0], ...(stopId ? { stopId } : {}) });
    }
  }
  return { markNow, staffMarkOf };
}

/** 歌词字、弧、力度、文字的框：与落地时的签名不同 = 改过 */
function otherMarks(res: StaffReviewResult, base: StaffBase | null, markNow: Map<string, string>): Map<number, StaffSourceMark[]> {
  const othersByPage = new Map<number, StaffSourceMark[]>();
  for (const [id, b] of res.markBoxes ?? []) {
    const was = base?.marks.sig.get(id);
    const cur = markNow.get(id);
    // 落地时就没写出来的（接不上的半截弧、和弦里被并掉的）不画；没有落地样子（项目重开前）只画还在的
    if (was === undefined && (base || cur === undefined)) continue;
    const state = cur === undefined ? "deleted" as const : was !== undefined && was !== cur ? "edited" as const : undefined;
    const list = othersByPage.get(b.page) ?? [];
    list.push({ id, kind: b.kind, box: b.box, ...(state ? { state } : {}) });
    othersByPage.set(b.page, list);
  }
  return othersByPage;
}

/** 一页的识别框：还在的标现在的音名（改过的标青），删掉的标识别时的音名划掉 */
export function pageNoteMarks(res: StaffReviewResult, now: StaffDiff["now"], page: number, restLabel: string): StaffMark[] {
  return [...res.noteBoxes].filter(([, b]) => b.page === page).map(([id, b]) => {
    const cur = now.get(id);
    return cur
      ? { id, box: b.box, label: cur.label, ...(cur.changed ? { state: "edited" as const } : {}) }
      : { id, box: b.box, label: b.rest ? restLabel : `${b.step}${b.octave}`, state: "deleted" as const };
  });
}
