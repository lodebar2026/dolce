// 手写谱的转写稿（123，LLM 看整页图写的，`crates/omr/src/llm/hand.rs`）→ `RecognizedScore`，好让核对、对照、点选、换输出格式
// 与印刷简谱走同一套。
//
// 「是什么」全以转写稿为准，输出各格式直接用它（`RecognizedScore.transcript`，见 `emit.ts`）；这里的 `rows` 只管「在哪里」：
// - 音的次序与 `meta.ts` 的口径一致（倚音、无时值占位不算，其余元素各占一个 num），点选映射才对得上。
// - 位置借本机识别的框（Rust `handalign.rs` 对齐出来的）：对上了的用那个音的框；本机漏认的给大概范围（`JpNum.approx`）；
//   对不上的不给（框宽 0，各处用 `placed` 跳过），**不乱指**——指错比没有更误人。
import { parse123 } from "../abcfamily/parse";
import type { Element, ElementId, ScoreDoc } from "../model/doc";
import type { HandTranscript } from "../omrrust/engine";
import { verseBands } from "./overlay";
import { numOf } from "./reproject";
import { median } from "./geom";
import { placed, rcx, rcy, type JpNum, type RecognizedScore, type Rect, type StaffRow, type TextRegion } from "./types";

type Placed = Pick<HandTranscript, "text" | "places" | "issues">;
interface Local {
  row: number;
  num: JpNum;
}
interface Item {
  num: JpNum;
  line: number;
  column: number;
  /** 对上的本机那个音 */
  from?: Local;
}

const NOWHERE: Rect = { x: 0, y: 0, w: 0, h: 0 };
const blank = (bbox: Rect): JpNum => ({ digit: 0, bbox, dot: 0, octave: 0, div: 0, augment: 0 });

/** 转写稿配上位置。`local` 是本机识别的结果（没识别成为 null：照样出稿，只是都没有位置）。 */
export function transcribedScore(tr: Placed, local: RecognizedScore | null): RecognizedScore {
  const doc = parse123(tr.text);
  const items = itemsOf(doc, tr, local);
  const rows = rowsOf(items, local);
  const song = doc.songs[0];
  const title = song?.work.title;
  const [subtitle, ...more] = song?.work.subtitles ?? [];
  const headerRegions = (local?.headerRegions ?? []).filter((r) => title && r.text.trim() === local?.title?.trim());
  return {
    key: local?.key ?? "C",
    fifths: song?.key?.fifths ?? 0,
    beats: Number(song?.time?.beats) || 4,
    beatType: Number(song?.time?.beatType) || 4,
    rows: rows.map((r) => r.row),
    ...(title ? { title } : {}),
    ...(subtitle ? { subtitle } : {}),
    ...(more.length ? { subtitlesMore: more } : {}),
    ...(headerRegions.length ? { headerRegions: headerRegions.map((r) => ({ text: title!, bbox: r.bbox })) } : {}),
    ...(local ? { lyricRegions: lyricRegions(rows, local) } : {}),
    ...(local?.dotDiam === undefined ? {} : { dotDiam: local.dotDiam }),
    transcript: tr.text,
    transcriptNotes: tr.issues.map((x) => {
      const i = x.at && nearestTo(items, x.at);
      return { kind: x.kind, text: x.note, ...(x.msg ? { msg: x.msg } : {}), ...(i === undefined ? {} : { i }) };
    }),
  };
}

/** 各元素一个 num，按 `meta.ts::elementMeta` 的次序。 */
function itemsOf(doc: ScoreDoc, tr: Placed, local: RecognizedScore | null): Item[] {
  const flat = (local?.rows ?? []).flatMap((r, row) => r.nums.map((num): Local => ({ row, num })));
  const at = new Map(tr.places.map((p) => [p.at.join(), p]));
  const items: Item[] = [];
  const byId = new Map<ElementId, JpNum>();
  // 连着几个音挤在同一段大概范围里：横向均分，各自点得到
  let run: { near: Rect; items: Item[] } | null = null;
  const flush = (): void => {
    run?.items.forEach((x, k, all) => {
      const w = run!.near.w / all.length;
      x.num.bbox = { ...run!.near, x: run!.near.x + w * k, w };
    });
    run = null;
  };
  const els: Element[] = (doc.songs[0]?.parts ?? []).flatMap((p) => p.measures.flatMap((m) => m.elements));
  for (const el of els) {
    if (el.kind === "chord" ? el.grace : el.kind === "space" && el.spacer === "y") continue;
    const line = el.source?.line ?? items[items.length - 1]?.line ?? 0;
    const column = el.source?.column ?? 0;
    const p = at.get(`${line},${column}`);
    const from = p?.num === undefined ? undefined : flat[p.num];
    const base = blank({ ...(from?.num.bbox ?? NOWHERE) });
    if (from?.num.augmentRects) {
      base.augment = from.num.augment; // 条数与转写稿相同才留（`numOf` 按它判）
      base.augmentRects = from.num.augmentRects;
    }
    const num: JpNum = el.kind === "chord" ? numOf(el, base) : base;
    const lyrics: string[] = [];
    for (const l of el.lyrics ?? []) for (let v = l.number; v <= (l.numberTo ?? l.number); v++) lyrics[v - 1] = l.text;
    if (lyrics.length) num.lyrics = Array.from(lyrics, (x) => x ?? "");
    const item: Item = { num, line, column, ...(from ? { from } : {}) };
    items.push(item);
    byId.set(el.id, num);
    const near = from ? undefined : p?.near;
    if (!near || !run || (["x", "y", "w", "h"] as const).some((k) => run!.near[k] !== near[k])) flush();
    if (near) {
      num.approx = true;
      (run ??= { near, items: [] }).items.push(item);
    }
  }
  flush();
  for (const mk of doc.songs[0]?.marks ?? []) {
    const a = byId.get(mk.start);
    const b = byId.get(mk.end);
    if (!a || !b) continue;
    if (mk.type === "slur") {
      a.slurStart = (a.slurStart ?? 0) + 1;
      b.slurStop = (b.slurStop ?? 0) + 1;
    } else if (mk.type === "tied") {
      a.tieStart = true;
      b.tieStop = true;
    }
  }
  return items;
}

/** 稿里一个文本行一行；行的上下沿、小节线借多数音对上的那一行本机谱行（`src`）。 */
function rowsOf(items: readonly Item[], local: RecognizedScore | null): { row: StaffRow; src?: number }[] {
  const groups: Item[][] = [];
  for (const x of items) {
    const cur = groups[groups.length - 1];
    if (cur?.[0]!.line === x.line) cur.push(x);
    else groups.push([x]);
  }
  const out = groups.map((g): { row: StaffRow; src?: number } => {
    const votes = new Map<number, number>();
    for (const x of g) if (x.from) votes.set(x.from.row, (votes.get(x.from.row) ?? 0) + 1);
    const src = [...votes].sort((a, b) => b[1] - a[1])[0]?.[0];
    const at = src === undefined ? undefined : local?.rows[src];
    const nums = g.map((x) => x.num);
    if (at) return { row: { topY: at.topY, bottomY: at.bottomY, nums, barlineXs: at.barlineXs }, src: src! };
    const ys = nums.filter(placed).map((n) => n.bbox);
    const top = ys.length ? Math.min(...ys.map((b) => b.y)) : NaN;
    return { row: { topY: top, bottomY: ys.length ? Math.max(...ys.map((b) => b.y + b.h)) : NaN, nums, barlineXs: [] } };
  });
  // 整行没有位置的：零高，贴在下一个有位置的行顶上（没有就在末行之下），上一行到它之间的歌词带才还归上一行
  const last = local?.rows[local.rows.length - 1];
  let below = last ? last.bottomY + (last.bottomY - last.topY) * 4 : 0;
  for (const { row } of [...out].reverse()) {
    if (Number.isNaN(row.topY)) row.topY = row.bottomY = below;
    below = row.topY;
  }
  return out;
}

/** 歌词字的位置：借本机歌词行的高低与字高，横向落在各自的音上，字取转写稿的。本行下方的歌词行数与稿里的段数对不上就不给——说不准哪行是哪段。 */
function lyricRegions(rows: { row: StaffRow; src?: number }[], local: RecognizedScore): TextRegion[] {
  const all = local.lyricRegions ?? [];
  const h = median(all.map((r) => r.bbox.h));
  if (!h) return [];
  return rows.flatMap(({ row, src }) => {
    if (src === undefined) return [];
    const next = local.rows[src + 1]?.topY ?? Infinity;
    const bands = verseBands(all.filter((r) => rcy(r.bbox) > row.bottomY && rcy(r.bbox) < next), h);
    const verses = Math.max(0, ...row.nums.map((n) => n.lyrics?.length ?? 0));
    if (bands.length !== verses) return [];
    return row.nums.flatMap((n) => (placed(n) && !n.approx
      ? (n.lyrics ?? []).flatMap((text, v) => (text ? [{ text, bbox: { x: rcx(n.bbox) - h / 2, y: bands[v]! - h / 2, w: h, h } }] : []))
      : []));
  });
}

/** 稿里 `[行, 列]` 处的音：那一列上或它前面最近的，没有就这一行的第一个；这一行没有音（页眉、歌词行）为 undefined。 */
function nearestTo(items: readonly Item[], [line, column]: readonly [number, number]): number | undefined {
  const row = items.flatMap((x, i) => (x.line === line ? [{ i, column: x.column }] : []));
  return (row.filter((x) => x.column <= column).pop() ?? row[0])?.i;
}
