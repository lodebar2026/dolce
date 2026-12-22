// 全曲属性（标题、调号、拍号、速度）的读与改，右栏「属性」用。改的都是文件头那一处，与光标在哪无关；
// 曲中换调、换拍号仍走小节动作（`measureops.ts`）。文本格式只动原文里那个字段，MusicXML 改模型。
import type { ChangeSpec } from "@codemirror/state";
import type { Direction, Key, ScoreDoc, Song, Time } from "../../model/doc";
import { setKeyAt, setTempoAt, setTimeAt } from "../../model/edit";
import type { EditCtx } from "./ops";
import { headerValue } from "./measureops";
import { retonic } from "./transpose";
import { escapeXml } from "./xmltext";
import { EDIT_HOOKS } from "../modelbridge";

export type SongField = "title" | "key" | "time" | "tempo";

export interface SongProps {
  title: string;
  /** 首调号；读不出为 null */
  key: Key | null;
  time: Time | null;
  /** 每分钟拍数；没写为 null */
  tempo: number | null;
}

/** 开头的速度：简谱形状记在歌上，MusicXML 记在第一小节的 `<metronome>` */
function tempoOf(song: Song): number | null {
  const n = song.tempos?.find((t): t is number => typeof t === "number");
  if (n !== undefined) return n;
  const atHead = (d: Direction): boolean => d.type === "metronome" && !d.afterElements && d.tempo?.perMinute !== undefined;
  for (const p of song.parts) {
    const d = p.measures[0]?.directions?.find(atHead);
    if (d) return d.tempo!.perMinute!;
  }
  return null;
}

export function readSongProps(doc: ScoreDoc | null): SongProps | null {
  const song = doc?.songs[0];
  if (!song) return null;
  const first = song.parts[0]?.measures[0]?.attrs;
  return {
    title: song.work.title ?? song.work.movementTitle ?? "",
    key: song.key ?? first?.key ?? null,
    time: song.time ?? first?.time ?? null,
    tempo: tempoOf(song),
  };
}

/** 标题在原文里的区间（第一处 `T:`；`.jpwabc` 是 `Title = {…}`） */
function titleSpan(text: string): { from: number; to: number } | null {
  const m = /^([ \t]*T[ \t]*[:：][ \t]*)([^\r\n]*)/m.exec(text) ?? /^([ \t]*Title[ \t]*=[ \t]*\{?)([^}\r\n]*)/m.exec(text);
  if (!m) return null;
  const from = m.index + m[1]!.length;
  return { from, to: from + m[2]!.trimEnd().length };
}

/** 从 `from` 个升号的调换到 `to`，主音移几个半音 */
const semis = (from: number, to: number): number => ((((to - from) * 7) % 12) + 12) % 12;

/** 这种格式改得了哪几样 */
export function songFieldsOf(c: EditCtx): ReadonlySet<SongField> {
  const text = c.state.doc.toString();
  const out = new Set<SongField>();
  if (titleSpan(text) || headerValue(text, "X")) out.add("title");
  if (c.dialect.measure && headerValue(text, "K")) return new Set([...out, "key", "time", "tempo"] as const);
  for (const f of c.dialect.headerFields?.(text) ?? []) {
    const v = text.slice(f.from, f.to);
    if ((f.role === "key" || f.role === "keytime") && retonic(v, 0) !== null) out.add("key");
    if ((f.role === "time" || f.role === "keytime") && TIME.test(v)) out.add("time");
  }
  return out;
}

const TIME = /\d+\s*\/\s*\d+/;

/** 文本格式：改文件头那个字段要动原文哪几处；做不了为 null。`value`：调号是升号个数，速度 0 = 去掉 */
export function songFieldText(c: EditCtx, field: SongField, value: string | number, now: SongProps): ChangeSpec[] | null {
  const text = c.state.doc.toString();
  const syn = c.dialect.measure;
  const lineOf = (at: number): { from: number; to: number } => c.state.doc.lineAt(at);
  if (field === "title") {
    const span = titleSpan(text);
    if (span) return [{ ...span, insert: String(value) }];
    const x = headerValue(text, "X");
    return x ? [{ from: lineOf(x.from).to, insert: `\nT:${value}` }] : null;
  }
  const fifths = now.key?.fifths ?? 0;
  if (syn) {
    const k = headerValue(text, "K");
    if (!k) return null;
    const put = (f: "M" | "Q", v: string): ChangeSpec[] => {
      const h = headerValue(text, f);
      return h ? [{ ...h, insert: v }] : [{ from: lineOf(k.from).from, insert: `${f}:${v}\n` }];
    };
    if (field === "time") return put("M", String(value));
    if (field === "tempo") {
      const h = headerValue(text, "Q");
      if (!Number(value)) return h ? [{ from: lineOf(h.from).from, to: Math.min(text.length, lineOf(h.from).to + 1) }] : [];
      const old = h ? text.slice(h.from, h.to) : "";
      // `"行板" 3/8=60`：只换数字，拍单位与文字留着
      if (/=\s*\d+/.test(old)) return put("Q", old.replace(/(=\s*)\d+(?:\.\d+)?/, `$1${value}`));
      return put("Q", /^\d*$/.test(old) ? syn.tempoValue(Number(value)) : `${old} ${syn.tempoValue(Number(value))}`);
    }
    // 小调等带调式的照样是那个调式（`K:Am` 换成 `K:Em`），后面跟的 `clef=` 之类也留着
    const old = text.slice(k.from, k.to);
    const plain = /^(?:1\s*=\s*)?[#b]?[A-G][#b]?(?=\s|$)/.exec(old);
    const next = plain ? syn.keyValue(Number(value)) + old.slice(plain[0].length) : retonic(old, semis(fifths, Number(value))) ?? syn.keyValue(Number(value));
    return [{ ...k, insert: next }];
  }
  for (const f of c.dialect.headerFields?.(text) ?? []) {
    const v = text.slice(f.from, f.to);
    if (field === "key" && f.role !== "text" && f.role !== "time") {
      const next = retonic(v, semis(fifths, Number(value)));
      if (next !== null) return [{ from: f.from, to: f.to, insert: next }];
    }
    if (field === "time" && (f.role === "time" || f.role === "keytime") && TIME.test(v)) return [{ from: f.from, to: f.to, insert: v.replace(TIME, String(value)) }];
  }
  return null;
}

/** MusicXML 的标题：`<work-title>` 与印在页眉的 `<credit-words>` 常各写一份，字相同的一起改；没有就补一个 `<work-title>` */
export function xmlTitleText(text: string, now: string, value: string): ChangeSpec[] {
  const out: ChangeSpec[] = [];
  const old = escapeXml(now);
  if (now) {
    for (const m of text.matchAll(/(<(?:work-title|movement-title|credit-words)(?:\s[^>]*)?>)([^<]*)(?=<)/g)) {
      if (m[2]!.trim() === old) out.push({ from: m.index + m[1]!.length, to: m.index + m[0].length, insert: escapeXml(value) });
    }
  }
  if (out.length) return out;
  const work = /<work>\s*/.exec(text);
  const root = /<score-partwise[^>]*>/.exec(text);
  const title = `<work-title>${escapeXml(value)}</work-title>`;
  // `<work-title>` 排在 `<work-number>` 后面
  const num = /<work-number>[^<]*<\/work-number>/.exec(text);
  if (num) return [{ from: num.index + num[0].length, insert: title }];
  if (work) return [{ from: work.index + work[0].length, insert: title }];
  return root ? [{ from: root.index + root[0].length, insert: `\n  <work>${title}</work>` }] : [];
}

/** MusicXML 的调号、拍号、速度：在读出的模型上改第一小节 */
export function songFieldModel(doc: ScoreDoc, field: Exclude<SongField, "title">, value: string | number): void {
  if (field === "key") setKeyAt(doc, 0, 0, Number(value), EDIT_HOOKS);
  else if (field === "tempo") setTempoAt(doc, 0, 0, Number(value));
  else {
    const [beats, beatType] = String(value).split("/").map(Number);
    setTimeAt(doc, 0, 0, beats!, beatType!, EDIT_HOOKS);
  }
}
