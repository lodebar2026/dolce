// 可视化编辑的**动作**：每个动作算出对原文的局部补丁（`changes`）与补丁之后的选区。
//
// 与格式无关，格式差异全在 `EditDialect`（`dialect.ts`）。动作只读 `SyncIndex` 给的原文区间，
// 不碰模型——补丁落进代码区之后，重排、重建索引照常走。
// token 读不懂（`parseNote` 返回 null）就拒绝执行、说明原因，不硬改。

import type { ChangeSpec, EditorState } from "@codemirror/state";
import type { ScoreDoc } from "../../model/doc";
import { locate } from "../../model/edit";
import type { SyncEntry, SyncIndex } from "../sync";
import { type DecoKind, type EditDialect, keyFifthsAt, type NoteCtx, type NoteDuration, type NoteToken } from "./dialect";
import { decoAction } from "./notestate";
import { t as tr } from "../../i18n";

export interface EditCtx {
  state: EditorState;
  sync: SyncIndex;
  dialect: EditDialect;
  /** 建索引用的那份模型（数对位格、查调号、认已有的弧） */
  doc: ScoreDoc | null;
}

/** 这个位置上读写音符的上下文（dialect 没给就只按模型取调号：发声要它）。 */
export function noteCtx(ctx: EditCtx, pos: number): NoteCtx {
  return ctx.dialect.contextAt?.(ctx.state, ctx.doc, pos) ?? { fifths: keyFifthsAt(ctx.doc, pos), unitQuarters: 1 };
}

/** 读一个音符条目的 token。 */
function readNote(ctx: EditCtx, e: SyncEntry): NoteToken | null {
  return ctx.dialect.parseNote(ctx.state.doc.sliceString(e.from, e.to), noteCtx(ctx, e.from));
}

/** 一个音符条目在原文里的音头、附点与减时线（绝对偏移）。dialect 读不懂时整个 token 算音头。 */
export function noteSpans(ctx: EditCtx, e: SyncEntry): NoteSpans {
  return partsAt(ctx, e.from, ctx.state.doc.sliceString(e.from, e.to), noteCtx(ctx, e.from));
}

type Span = { from: number; to: number };
interface NoteSpans {
  head: Span;
  dots: Span | null;
  /** 减时线那一串；ABC 的时值是数字、没有单独符号可选，为 null */
  beams: Span | null;
  /** 写在 token 里的增时线那一串（`.jpwabc` 的 `5---`）；其余格式的增时线是独立符号，为 null */
  sustains: Span | null;
}

/** token `src` 从 `start` 起时各部分的绝对位置。 */
function partsAt(ctx: EditCtx, start: number, src: string, nc: NoteCtx): NoteSpans {
  const p = ctx.dialect.noteParts?.(src, nc);
  if (!p) return { head: { from: start, to: start + src.length }, dots: null, beams: null, sustains: null };
  return {
    head: { from: start + p.head[0], to: start + p.head[1] },
    dots: p.dots ? { from: start + p.dots[0], to: start + p.dots[1] } : null,
    beams: p.beams ? { from: start + p.beams[0], to: start + p.beams[1] } : null,
    sustains: p.sustains ? { from: start + p.sustains[0], to: start + p.sustains[1] } : null,
  };
}

/** 一次动作的结果：补丁 + 补丁之后的选区（新文档里的偏移）。 */
export interface EditResult {
  changes: { from: number; to: number; insert: string }[];
  anchor: number;
  head: number;
}

export type EditOutcome = EditResult | { error: string };

export const isError = (o: EditOutcome): o is { error: string } => "error" in o;

/** 补丁落下之后，原文偏移映射到新文档。 */
export function mapper(state: EditorState, changes: ChangeSpec[]): (pos: number, assoc?: -1 | 1) => number {
  const cs = state.changes(changes);
  return (pos, assoc = -1) => cs.mapPos(pos, assoc);
}

/** 选区覆盖（或光标所在）的音符条目。`graces`：连倚音一起要——只有改音高的动作要，
 *  时值、弧、记号写在 `{…}` 里要么读不回、要么意思变了，那些动作不碰倚音。 */
export function notesIn(ctx: EditCtx, from: number, to: number, graces = false): SyncEntry[] {
  const ok = (e: SyncEntry): boolean => e.kind === "note" || (graces && e.kind === "grace");
  if (to <= from) {
    const at = ctx.sync.at(from);
    return at && ok(at) ? [at] : [];
  }
  return ctx.sync.range(from, to).filter(ok);
}

/** 选区里没有这个动作改得了的音：只选了倚音的说清楚倚音能改什么 */
export const noNote = (ctx: EditCtx, from: number, to: number): { error: string } =>
  ({ error: tr(ctx.sync.range(from, to).some((e) => e.kind === "grace") ? "ve.graceOnly" : "vis.selectNote") });

/** 倚音 `e` 所在的那对 `{…}`（含花括号） */
export function graceBraces(state: EditorState, e: SyncEntry): { from: number; to: number } {
  const line = state.doc.lineAt(e.from);
  const a = line.text.lastIndexOf("{", e.from - line.from);
  const b = line.text.indexOf("}", e.to - line.from);
  return { from: a < 0 ? e.from : line.from + a, to: b < 0 ? e.to : line.from + b + 1 };
}

/** 一个音符的增时线条目（独立 token 的那种）。 */
function sustainsOf(ctx: EditCtx, note: SyncEntry): SyncEntry[] {
  return ctx.sync.ordered().filter((e) => e.kind === "sustain" && e.id === note.id);
}

/** 音符连同它的增时线的结尾。 */
export function groupEnd(ctx: EditCtx, note: SyncEntry): number {
  // 接着倚音往后插的东西要落在 `}` 外面
  if (note.kind === "grace") return graceBraces(ctx.state, note).to;
  if (note.kind !== "note") return note.to;
  const su = sustainsOf(ctx, note);
  return su.length ? su[su.length - 1]!.to : note.to;
}

// ───────────────────────── 改音符 ─────────────────────────

/** 对选中的每个音符 token 做一次改写。`fn` 返回 null = 这个音符不改；返回字符串 = 出错说明。 */
/** 改一个音符 token：`fn` 改 token，写回原文。方括号和弦（ABC `[CEG]2`）逐个音改、括号与外面的时值照旧。
 *  返回新原文；`fn` 给 null（不改）为 null；出错为 `{ error }`。 */
export function rewriteToken(
  dialect: EditCtx["dialect"], src: string, nc: NoteCtx, fn: (t: NoteToken) => NoteToken | null | string,
): string | null | { error: string } {
  const one = (s: string): string | null | { error: string } => {
    const t = dialect.parseNote(s, nc);
    if (!t) return { error: tr("vis.unreadableNote", { src: s }) };
    const r = fn({ ...t });
    if (typeof r === "string") return { error: r };
    if (!r) return null;
    const bad = dialect.validate?.(r);
    if (bad) return { error: bad };
    return dialect.printNote(r, nc);
  };
  const chord = dialect.bracketChords ? /^\[([^\]]*)\](.*)$/s.exec(src) : null;
  if (!chord) return one(src);
  let err: { error: string } | null = null;
  let changed = false;
  const inner = chord[1]!.replace(/(\^\^|__|\^|_|=)?[A-Ga-g][',]*\d*\/*\d*/g, (n) => {
    if (err) return n;
    const r = one(n);
    if (r && typeof r === "object") {
      err = r;
      return n;
    }
    if (r === null) return n;
    changed = true;
    return r;
  });
  if (err) return err;
  return changed ? `[${inner}]${chord[2]}` : null;
}

function rewriteNotes(
  ctx: EditCtx, from: number, to: number,
  fn: (t: NoteToken, e: SyncEntry) => NoteToken | null | string, graces = false,
): EditOutcome {
  const notes = notesIn(ctx, from, to, graces);
  if (notes.length === 0) return noNote(ctx, from, to);
  const text = ctx.state.doc;
  const changes: EditResult["changes"] = [];
  let single: string | null = null;
  for (const e of notes) {
    const src = text.sliceString(e.from, e.to);
    const nc = noteCtx(ctx, e.from);
    const out = rewriteToken(ctx.dialect, src, nc, (t) => fn(t, e));
    if (out && typeof out === "object") return out;
    if (out === null) continue;
    single = out;
    if (out !== src) changes.push({ from: e.from, to: e.to, insert: out });
  }
  // 只改了额外补丁（加减增时线）时 token 本身没变，交给 `withExtra` 并进去
  changes.sort((a, b) => a.from - b.from);
  const map = mapper(ctx.state, changes);
  // 单个音符：方块罩住改过的 token 的音头（不带减时线、附点）；多个：罩住原选区映射过去的范围
  if (notes.length === 1 && to - from <= notes[0]!.to - notes[0]!.from) {
    const e = notes[0]!;
    const start = map(e.from, -1);
    const { head } = partsAt(ctx, start, single ?? text.sliceString(e.from, e.to), noteCtx(ctx, e.from));
    return { changes, anchor: head.from, head: head.to };
  }
  return { changes, anchor: map(from, -1), head: map(to, 1) };
}

export function setDegree(ctx: EditCtx, from: number, to: number, degree: number): EditOutcome {
  return rewriteNotes(ctx, from, to, (t) => {
    t.degree = degree;
    t.acc = null; // 换了唱名，原来的升降号不跟着走
    if (degree === 0) {
      t.acc = null;
      t.octave = 0;
    }
    return t;
  }, degree !== 0);
}

export function shiftOctave(ctx: EditCtx, from: number, to: number, delta: number): EditOutcome {
  return rewriteNotes(ctx, from, to, (t) => {
    if (t.degree === 0) return null; // 休止不带八度点
    t.octave += delta;
    return Math.abs(t.octave) > 3 ? tr("vis.octMax") : t;
  }, true);
}

// 唱名在八度里的半音位置（大调音阶）；简谱的升降号相对调号（ABC 的 token 也已换算成这样），按它算就与格式无关
const MAJOR = [0, 2, 4, 5, 7, 9, 11];
const ACC_SEMI: Record<string, number> = { sharp: 1, flat: -1, natural: 0, "double-sharp": 2, "double-flat": -2 };

/** 音级走一步（`↑`/`↓`）：调内音阶，`7` 往上成高音 `1`、`1` 往下成低音 `7`；临时升降号去掉。 */
export function stepDegree(ctx: EditCtx, from: number, to: number, delta: 1 | -1): EditOutcome {
  return rewriteNotes(ctx, from, to, (t) => {
    if (t.degree === 0) return null;
    t.acc = null;
    t.degree += delta;
    if (t.degree > 7) (t.degree = 1), (t.octave += 1);
    if (t.degree < 1) (t.degree = 7), (t.octave -= 1);
    return Math.abs(t.octave) > 3 ? tr("ve.octaveMax") : t;
  }, true);
}

/** 半音走一步（`Alt+↑`/`Alt+↓`）：落在调内音上就写成本音，否则升调（`1=G` 等）写升号、降调写降号，C 调按走的方向。 */
export function stepSemitone(ctx: EditCtx, from: number, to: number, delta: 1 | -1): EditOutcome {
  return shiftSemitones(ctx, from, to, delta);
}

/** 选中的音移 `n` 个半音（拼写同 `stepSemitone`）。 */
export function shiftSemitones(ctx: EditCtx, from: number, to: number, n: number): EditOutcome {
  return rewriteNotes(ctx, from, to, (t, e) => {
    if (t.degree === 0) return null;
    const fifths = noteCtx(ctx, e.from).fifths;
    const semi = t.octave * 12 + MAJOR[t.degree - 1]! + (t.acc ? ACC_SEMI[t.acc] ?? 0 : 0) + n;
    const oct = Math.floor(semi / 12);
    const r = semi - oct * 12;
    const dia = MAJOR.indexOf(r);
    if (dia >= 0) Object.assign(t, { degree: dia + 1, acc: null, octave: oct });
    else if (fifths > 0 || (fifths === 0 && n > 0)) Object.assign(t, { degree: MAJOR.indexOf(r - 1) + 1, acc: "sharp", octave: oct });
    else Object.assign(t, { degree: MAJOR.indexOf(r + 1) + 1, acc: "flat", octave: oct });
    return Math.abs(t.octave) > 3 ? tr("ve.octaveMax") : t;
  }, true);
}

/** 音名（`A`–`G`）在这个调里是几：`1=` 那个音名算 1（调号里本来带的升降不另写）。 */
export function degreeOfLetter(letter: string, fifths: number): number {
  const idx = "CDEFGAB".indexOf(letter.toUpperCase());
  const tonic = (((fifths * 4) % 7) + 7) % 7; // 每多一个升号主音往上五度 = 音名进 4 格
  return ((idx - tonic + 7) % 7) + 1;
}

/** 唱名 + 八度在调内音阶上的位置（比远近用）。 */
const stepPos = (degree: number, octave: number): number => octave * 7 + degree - 1;

/** 离 `ref`（音阶位置）最近的那个八度。 */
function nearestOct(degree: number, ref: number): number {
  const o = Math.round((ref - (degree - 1)) / 7);
  return Math.max(-3, Math.min(3, o));
}

/** 编辑模式按音名改：唱名按调换算，八度取离原来那个音最近的（改错音名时不跳八度）。 */
export function setLetter(ctx: EditCtx, from: number, to: number, letter: string): EditOutcome {
  return rewriteNotes(ctx, from, to, (t, e) => {
    const degree = degreeOfLetter(letter, noteCtx(ctx, e.from).fifths);
    const ref = t.degree === 0 ? prevNotePos(ctx, e.from) : stepPos(t.degree, t.octave);
    Object.assign(t, { degree, acc: null, octave: ref === null ? 0 : nearestOct(degree, ref) });
    return t;
  }, true);
}

/**
 * 照抄来的音 token 改成另一个音高（五线谱识别对照里 Alt+点补音：音高按点的高低，时值照选中的音）：
 * 按 `ref`（被抄的那个音现在的实际音高）到 `target` 隔几个音级挪唱名与八度，临时升降去掉（按调号）。
 */
export function retargetToken(
  ctx: EditCtx, at: number, src: string,
  ref: { step: string; octave: number }, target: { step: string; octave: number },
): string | { error: string } {
  const DI = "CDEFGAB";
  const diff = target.octave * 7 + DI.indexOf(target.step) - (ref.octave * 7 + DI.indexOf(ref.step));
  const out = rewriteToken(ctx.dialect, src, noteCtx(ctx, at), (t) => {
    if (t.degree === 0) return null;
    const pos = stepPos(t.degree, t.octave) + diff;
    const octave = Math.floor(pos / 7);
    Object.assign(t, { degree: pos - octave * 7 + 1, octave, acc: null });
    return Math.abs(t.octave) > 3 ? tr("ve.octaveMax") : t;
  });
  return out === null ? src : out;
}

/** `pos` 之前最近一个音符（不是休止）的音阶位置；没有为 null。 */
function prevNotePos(ctx: EditCtx, pos: number): number | null {
  for (const e of [...ctx.sync.ordered()].reverse()) {
    if (e.kind !== "note" || e.to > pos) continue;
    const t = readNote(ctx, e);
    if (t && t.degree > 0) return stepPos(t.degree, t.octave);
  }
  return null;
}

/** 插入模式按音名插：八度取离前一个音最近的（同 MuseScore）。 */
export function insertLetter(ctx: EditCtx, pos: number, letter: string, dur: NoteDuration): EditOutcome {
  const nc = noteCtx(ctx, pos);
  const degree = degreeOfLetter(letter, nc.fifths);
  const ref = prevNotePos(ctx, pos);
  const r = spacedInsert(ctx, pos, newNote(ctx, degree, dur, nc, ref === null ? 0 : nearestOct(degree, ref)));
  return { changes: [r.change], anchor: r.end, head: r.end };
}

export function toggleDot(ctx: EditCtx, from: number, to: number): EditOutcome {
  return rewriteNotes(ctx, from, to, (t) => {
    t.dots = t.dots > 0 ? 0 : 1;
    return t;
  });
}

/** 去掉减时线（时值回到四分音符）：选中一条减时线按 Delete 走它，与选中附点按 Delete 只去附点同构。 */
export function clearBeams(ctx: EditCtx, from: number, to: number): EditOutcome {
  return rewriteNotes(ctx, from, to, (t) => {
    if (t.halvings === 0) return null;
    t.halvings = 0;
    return t;
  });
}

/** 去掉一条**写在 token 里**的增时线（`.jpwabc` 的 `5---` → `5--`）：
 *  那种增时线不是独立符号、索引里没有它自己的条目，删不了「一条」，只能改 token。 */
export function dropInlineSustain(ctx: EditCtx, from: number, to: number): EditOutcome {
  return rewriteNotes(ctx, from, to, (t) => {
    if (t.inlineSustains <= 0) return null;
    t.inlineSustains -= 1;
    return t;
  });
}

export function setAccidental(ctx: EditCtx, from: number, to: number, acc: NoteToken["acc"]): EditOutcome {
  return rewriteNotes(ctx, from, to, (t) => {
    if (t.degree === 0) return null;
    t.acc = t.acc === acc ? null : acc; // 再按一次取消
    return t;
  }, true);
}

/** 直接设成某个时值（`halvings`：0 四分、−1 二分、−2 全音符，附点去掉）：比四分音符长的写成「四分音符 + 增时线」。 */
export function setDuration(ctx: EditCtx, from: number, to: number, halvings: number): EditOutcome {
  const want = extraBeats(halvings);
  const more: EditResult["changes"] = [];
  const out = rewriteNotes(ctx, from, to, (t, e) => {
    t.halvings = Math.max(0, halvings);
    t.dots = 0;
    if (ctx.dialect.sustain === "inline") {
      t.inlineSustains = want;
      return t;
    }
    const su = sustainsOf(ctx, e);
    for (const s of su.slice(want)) more.push(spaceAround(ctx, s.from, s.to));
    if (su.length < want) {
      const at = groupEnd(ctx, e);
      more.push({ from: at, to: at, insert: (ctx.dialect.sep + "-").repeat(want - su.length) });
    }
    return t;
  });
  return withExtra(ctx, out, more);
}

/** 比四分音符长几拍：二分 1、全音符 3 */
const extraBeats = (halvings: number): number => (halvings < 0 ? 2 ** -halvings - 1 : 0);

/** 新写一个音：比四分音符长的，增时线跟着一起写 */
function newNote(ctx: EditCtx, degree: number, dur: NoteDuration, nc: NoteCtx, octave = 0): string {
  const extra = extraBeats(dur.halvings);
  const inline = ctx.dialect.sustain === "inline" ? extra : 0;
  let tok = ctx.dialect.newNote(degree, { ...dur, halvings: Math.max(0, dur.halvings) }, nc);
  const t = octave || inline ? ctx.dialect.parseNote(tok, nc) : null;
  if (t) tok = ctx.dialect.printNote({ ...t, octave, inlineSustains: inline }, nc);
  return inline ? tok : tok + (ctx.dialect.sep + "-").repeat(extra);
}

/** 时值减半：有增时线先去掉一半拍数（`5 - - -` → `5 -`），否则加一条减时线。 */
export function halve(ctx: EditCtx, from: number, to: number): EditOutcome {
  const removals: EditResult["changes"] = [];
  const out = rewriteNotes(ctx, from, to, (t, e) => {
    const su = ctx.dialect.sustain === "token" ? sustainsOf(ctx, e) : [];
    const beats = 1 + (ctx.dialect.sustain === "token" ? su.length : t.inlineSustains);
    if (beats > 1) {
      const keep = Math.floor(beats / 2) - 1;
      if (ctx.dialect.sustain === "inline") t.inlineSustains = keep;
      else for (const s of su.slice(keep)) removals.push(spaceAround(ctx, s.from, s.to));
      return t;
    }
    if (t.halvings >= 4) return tr("vis.durMin");
    t.halvings += 1;
    return t;
  });
  return withExtra(ctx, out, removals);
}

/** 时值加倍：有减时线先去一条，否则拍数翻倍（加增时线）。 */
export function double(ctx: EditCtx, from: number, to: number): EditOutcome {
  const inserts: EditResult["changes"] = [];
  const out = rewriteNotes(ctx, from, to, (t, e) => {
    if (t.halvings > 0) {
      t.halvings -= 1;
      return t;
    }
    const su = ctx.dialect.sustain === "token" ? sustainsOf(ctx, e) : [];
    const beats = 1 + (ctx.dialect.sustain === "token" ? su.length : t.inlineSustains);
    if (beats >= 8) return tr("vis.longEnough");
    if (ctx.dialect.sustain === "inline") t.inlineSustains += beats;
    else {
      const at = groupEnd(ctx, e);
      inserts.push({ from: at, to: at, insert: (ctx.dialect.sep + "-").repeat(beats) });
    }
    return t;
  });
  return withExtra(ctx, out, inserts);
}

/** 把额外的补丁（增删增时线）并进一次改写的结果，选区重新映射。 */
function withExtra(ctx: EditCtx, out: EditOutcome, extra: EditResult["changes"]): EditOutcome {
  if (isError(out) || extra.length === 0) return out;
  // `out` 的选区是按它自己那组补丁映射的；并进额外补丁后要按全部补丁重映射回原文再映射
  const base = out.changes;
  const inv = ctx.state.changes(base);
  const origAnchor = inv.invertedDesc.mapPos(out.anchor, -1);
  const origHead = inv.invertedDesc.mapPos(out.head, 1);
  const changes = [...base, ...extra].sort((a, b) => a.from - b.from);
  const map = mapper(ctx.state, changes);
  // 加在音符后面的增时线不进选区：选区末端贴着原来的 token 尾（assoc -1）
  return { changes, anchor: map(origAnchor, 1), head: map(origHead, -1) };
}

// ───────────────────────── 插入 ─────────────────────────

/** 在 `pos` 处插入一段 token，按需补分隔（两边不是空白、行首行尾、括号时才补）。 */
export function spacedInsert(ctx: EditCtx, pos: number, tok: string): { change: EditResult["changes"][number]; start: number; end: number } {
  const doc = ctx.state.doc;
  const left = pos > 0 ? doc.sliceString(pos - 1, pos) : "\n";
  const right = pos < doc.length ? doc.sliceString(pos, pos + 1) : "\n";
  const sep = ctx.dialect.sep;
  const before = /\s|\(/.test(left) ? "" : sep;
  const after = /\s|\)/.test(right) ? "" : sep;
  const insert = before + tok + after;
  return { change: { from: pos, to: pos, insert }, start: pos + before.length, end: pos + before.length + tok.length };
}

/** 插入一个音符（插入模式）。插完光标落在它后面，仍是插入模式。 */
export function insertNote(ctx: EditCtx, pos: number, degree: number, dur: NoteDuration): EditOutcome {
  const r = spacedInsert(ctx, pos, newNote(ctx, degree, dur, noteCtx(ctx, pos)));
  return { changes: [r.change], anchor: r.end, head: r.end };
}

/** 在 `pos` 处插入一个独立 token（小节线、换行符……），光标落在它后面。 */
export function insertToken(ctx: EditCtx, pos: number, tok: string): EditOutcome {
  const r = spacedInsert(ctx, pos, tok);
  return { changes: [r.change], anchor: r.end, head: r.end };
}

/** 在音符后面加一条增时线（编辑模式：选中音符之后；插入模式：光标前那个音符之后）。 */
export function addSustain(ctx: EditCtx, note: SyncEntry): EditOutcome {
  if (ctx.dialect.sustain === "inline") {
    return rewriteNotes(ctx, note.from, note.to, (t) => {
      t.inlineSustains += 1;
      return t;
    });
  }
  const at = groupEnd(ctx, note);
  const insert = ctx.dialect.sep + "-";
  const map = mapper(ctx.state, [{ from: at, to: at, insert }]);
  const { head } = noteSpans(ctx, note);
  return { changes: [{ from: at, to: at, insert }], anchor: map(head.from, -1), head: map(head.to, -1) };
}

// ───────────────────────── 和弦名 ─────────────────────────

/** 音 `note` 上的和弦名条目（没有为 null）。 */
export function chordEntryOf(ctx: EditCtx, note: SyncEntry): SyncEntry | null {
  return ctx.sync.ordered().find((e) => e.kind === "mark" && e.markKind === "harmony" && e.id === note.id) ?? null;
}

/** 和弦名的原文值（去掉引号）。 */
export function chordNameOf(ctx: EditCtx, e: SyncEntry): string {
  return ctx.state.doc.sliceString(e.from, e.to).trim().replace(/^"(.*)"$/, "$1");
}

/** 音 `note` 的和弦名写成 `name`（空串 = 去掉）：有就换，没有就写在这个音的记号最前面。
 *  `dialect.chordEdit` 优先 —— 和弦不在音符旁边的格式（jianpu-ly 的 `chords=` 行）要按自己的写法来。 */
export function setChordName(ctx: EditCtx, note: SyncEntry, name: string): EditOutcome {
  if (ctx.dialect.chordEdit) return ctx.dialect.chordEdit(ctx, note, name);
  const write = ctx.dialect.chordText;
  if (!write) return { error: tr("ve.chordSrcOnly") };
  if (name.includes('"')) return { error: tr("ve.chordQuote") };
  const sel = ctx.state.selection.main;
  const done = (changes: EditResult["changes"]): EditOutcome => {
    const map = mapper(ctx.state, changes);
    return { changes, anchor: map(sel.anchor, 1), head: map(sel.head, 1) };
  };
  const cur = chordEntryOf(ctx, note);
  const text = ctx.state.doc;
  if (cur) {
    if (name === "") return done([spaceAround(ctx, cur.from, cur.to)]);
    let ins = write(name);
    // 原来后面已经有空白（或改写成带引号的）：不再多补空格
    if (/\s$/.test(ins) && /\s/.test(text.sliceString(cur.to, cur.to + 1))) ins = ins.trimEnd();
    return done([{ from: cur.from, to: cur.to, insert: ins }]);
  }
  if (name === "") return { error: tr("ve.noChord") };
  const marks = ctx.sync.ordered().filter((e) => e.kind === "mark" && e.id === note.id && e.from < note.from);
  const at = Math.min(note.from, ...marks.map((e) => e.from));
  return done([{ from: at, to: at, insert: write(name) }]);
}

/** 力度记号名（`!mf!` 在 123 / ABC 里读成名叫 `mf` 的装饰） */
export const DYNAMICS = /^(?:p{1,4}|f{1,4}|mp|mf|sf|sfz|sffz|sfp|fp|fz|rf|rfz|n)$/;

/** 音 `note` 上那条文字（注记）/ 力度的索引条目。 */
function attachedEntry(ctx: EditCtx, note: SyncEntry, kind: "annotation" | "dynamic"): SyncEntry | undefined {
  return ctx.sync.ordered().find((e) => e.kind === "mark" && e.id === note.id &&
    (e.markKind === kind || (kind === "dynamic" && e.markKind === "deco" && DYNAMICS.test(e.name ?? ""))));
}

/** 挂在音符前的文字 / 力度：音 `note` 上那一条（`kind` = `annotation` / `dynamic`）写成 `value`（空串 = 去掉）。 */
export function setAttachedText(ctx: EditCtx, note: SyncEntry, kind: "annotation" | "dynamic", value: string): EditOutcome {
  const write = kind === "annotation" ? ctx.dialect.annotationText : ctx.dialect.dynamicText;
  if (!write) return { error: kind === "annotation" ? tr("ve.textSrcOnly") : tr("ve.dynSrcOnly") };
  // 原文里文字写在 `"…"`、力度写在 `!…!` 里：同样的符号会把后面整段读乱
  if (/["\n]/.test(value) || (kind === "dynamic" && value.includes("!"))) return { error: kind === "annotation" ? tr("ve.textQuote") : tr("ve.dynQuote") };
  const sel = ctx.state.selection.main;
  const done = (changes: EditResult["changes"]): EditOutcome => {
    const map = mapper(ctx.state, changes);
    return { changes, anchor: map(sel.anchor, 1), head: map(sel.head, 1) };
  };
  const cur = attachedEntry(ctx, note, kind);
  if (cur) return done([value === "" ? spaceAround(ctx, cur.from, cur.to) : { from: cur.from, to: cur.to, insert: write(value) }]);
  if (value === "") return { error: tr("ve.nothingToRemove") };
  const marks = ctx.sync.ordered().filter((e) => e.kind === "mark" && e.id === note.id && e.from < note.from);
  const at = Math.min(note.from, ...marks.map((e) => e.from));
  return done([{ from: at, to: at, insert: write(value) }]);
}

/** 音 `note` 上那条文字 / 力度现在的值（框里预填）。 */
export function attachedTextOf(ctx: EditCtx, note: SyncEntry, kind: "annotation" | "dynamic"): string {
  return attachedEntry(ctx, note, kind)?.name ?? "";
}

// ───────────────────────── 连音 ─────────────────────────

/** 选中的几个音做成连音（123 `(3: … )`、ABC `(3`）；组前已经是连音头（123 还要组后紧跟 `)`）就拆回去。 */
export function toggleTupletText(ctx: EditCtx, from: number, to: number): EditOutcome {
  const tp = ctx.dialect.tuplet;
  if (!tp) return { error: tr("ve.tupletSrcOnly") };
  const notes = notesIn(ctx, from, to);
  if (notes.length < 2) return { error: tr("ve.tupletTwo") };
  const first = notes[0]!;
  const last = notes[notes.length - 1]!;
  const marks = ctx.sync.ordered().filter((e) => e.kind === "mark" && e.id === first.id && e.from < first.from);
  const start = Math.min(first.from, ...marks.map((e) => e.from));
  const end = groupEnd(ctx, last);
  const doc = ctx.state.doc;
  const line = doc.lineAt(start);
  const head = tp.openRe.exec(doc.sliceString(line.from, start));
  const tail = tp.close ? /^\s*\)/.exec(doc.sliceString(end, Math.min(doc.length, end + 8))) : null;
  const sel = ctx.state.selection.main;
  let changes: EditResult["changes"];
  // 只选了一组连音里的几个：拆不了也不能再套一层（123 会嵌出 `(2: …)`，ABC 的头只认个数）
  const grouped = ctx.doc ? notes.filter((e) => locate(ctx.doc!, e.id)?.chord.duration?.timeMod).length : 0;
  const n = head ? Number(/\d+/.exec(head[0])?.[0]) : 0;
  if (head && (tp.close === null || tail) ? n !== notes.length : grouped > 0) {
    return { error: tr("ve.tupletPartial") };
  }
  if (head && (tp.close === null || tail)) {
    changes = [{ from: start - head[0].length, to: start, insert: "" }];
    if (tail) changes.push({ from: end, to: end + tail[0].length, insert: "" });
  } else {
    changes = [{ from: start, to: start, insert: tp.open(notes.length) }];
    if (tp.close) changes.push({ from: end, to: end, insert: tp.close });
  }
  const map = mapper(ctx.state, changes);
  return { changes, anchor: map(sel.from, 1), head: map(sel.to, -1) };
}

// ───────────────────────── 删除 ─────────────────────────

/** 删掉 `[from, to)` 时顺手带走一侧的空白，免得留下两个空格或行尾空格。 */
export function spaceAround(ctx: EditCtx, from: number, to: number): EditResult["changes"][number] {
  const doc = ctx.state.doc;
  const ch = (i: number): string => (i >= 0 && i < doc.length ? doc.sliceString(i, i + 1) : "\n");
  if (ch(from - 1) === " " && /[ \n]/.test(ch(to))) return { from: from - 1, to, insert: "" };
  if (ch(to) === " " && /[\n(]/.test(ch(from - 1))) return { from, to: to + 1, insert: "" };
  return { from, to, insert: "" };
}

/** 一个条目删的时候连带删掉的原文区间：音符带上它的增时线与挂在它上面的和弦名、装饰；弧成对删括号。 */
function spansToDelete(ctx: EditCtx, e: SyncEntry, gone: readonly SyncEntry[]): { from: number; to: number }[] {
  if (e.kind === "note") {
    const out = [{ from: e.from, to: e.to }];
    for (const s of sustainsOf(ctx, e)) out.push({ from: s.from, to: s.to });
    for (const m of ctx.sync.marksOf(e.id)) if (m.markKind !== "slur" && m.id === e.id) out.push({ from: m.from, to: m.to });
    return out;
  }
  if (e.kind === "grace") {
    // 一对 `{…}` 里的都删了，花括号跟着去掉（空的 `{}` 读不回）
    const b = graceBraces(ctx.state, e);
    const all = ctx.sync.range(b.from, b.to).filter((x) => x.kind === "grace");
    return [all.every((x) => gone.includes(x)) ? b : { from: e.from, to: e.to }];
  }
  if (e.kind === "mark" && e.pair) return [{ from: e.from, to: e.to }, e.pair];
  return [{ from: e.from, to: e.to }];
}

/** 删掉这些条目。删完光标落在删除处（插入模式）。 */
export function deleteEntries(ctx: EditCtx, entries: SyncEntry[]): EditOutcome {
  if (entries.length === 0) return { error: tr("vis.nothingToDelete") };
  const raw = entries.flatMap((e) => spansToDelete(ctx, e, entries)).sort((a, b) => a.from - b.from);
  // 合并重叠的区间，再逐段带走空白
  const merged: { from: number; to: number }[] = [];
  for (const r of raw) {
    const last = merged[merged.length - 1];
    if (last && r.from <= last.to) last.to = Math.max(last.to, r.to);
    else merged.push({ ...r });
  }
  const changes = merged.map((r) => spaceAround(ctx, r.from, r.to));
  // 带走的空白可能让相邻两段重叠，再并一次
  const final: EditResult["changes"] = [];
  for (const c of changes) {
    const last = final[final.length - 1];
    if (last && c.from <= last.to) last.to = Math.max(last.to, c.to);
    else final.push({ ...c });
  }
  const map = mapper(ctx.state, final);
  // 只删了一对 `{…}` 里的几颗：光标落到 `}` 外面，免得接着输入的音也成了倚音
  const inBraces = entries.find((e) => e.kind === "grace" && e.from === merged[0]!.from);
  const at = map(inBraces ? graceBraces(ctx.state, inBraces).to : merged[0]!.from, -1);
  return { changes: final, anchor: at, head: at };
}

// ───────────────────────── 圆滑线 / 延音线 ─────────────────────────

/** 已有的一条从 `startId` 到 `endId` 的弧（`(` 条目，带 `pair`）。 */
function slurBetween(ctx: EditCtx, startId: number, endId: number): SyncEntry | null {
  return ctx.sync.ordered().find((e) => e.kind === "mark" && e.markKind === "slur" && e.id === startId && e.end === endId && !!e.pair && e.from < e.pair.from) ?? null;
}

/** 在 `first` 与 `last` 两个音符之间加一条弧；已有同样起止的就去掉（两个括号一起删）。 */
function toggleArc(ctx: EditCtx, first: SyncEntry, last: SyncEntry, keep: { from: number; to: number }): EditOutcome {
  const d = ctx.dialect;
  const existing = slurBetween(ctx, first.id, last.id);
  let changes: EditResult["changes"];
  if (!existing && !d.slurNesting && crossesSlur(ctx, first, last)) {
    return { error: tr("vis.slurNest") };
  }
  if (d.slurInToken) {
    // 括号写在音符 token 里（`.jpwabc`）：起点 token 前加 `(`、终点 token 后加 `)`；已有同样起止的就各去一个
    if (first === last) return { error: tr("vis.slurTwo") };
    const a = readNote(ctx, first);
    const b = readNote(ctx, last);
    if (!a || !b) return { error: tr("vis.unreadableNoteShort") };
    const had = ctx.doc?.songs.some((s) => (s.marks ?? []).some((m) => m.type === "slur" && m.start === first.id && m.end === last.id));
    if (had) {
      if (!a.pre.includes(d.slurOpen) || !b.post.includes(d.slurClose)) return { error: tr("vis.slurBrackets") };
      a.pre = a.pre.replace(d.slurOpen, "");
      b.post = b.post.replace(d.slurClose, "");
    } else {
      a.pre = d.slurOpen + a.pre;
      b.post = b.post + d.slurClose;
    }
    changes = [
      { from: first.from, to: first.to, insert: d.printNote(a, noteCtx(ctx, first.from)) },
      { from: last.from, to: last.to, insert: d.printNote(b, noteCtx(ctx, last.from)) },
    ];
  } else if (existing) {
    changes = [spaceAroundParen(ctx, existing.from, existing.to), spaceAroundParen(ctx, existing.pair!.from, existing.pair!.to)];
  } else {
    const end = groupEnd(ctx, last);
    changes = [
      { from: first.from, to: first.from, insert: d.slurOpen },
      { from: end, to: end, insert: d.slurClose },
    ];
  }
  changes.sort((x, y) => x.from - y.from);
  const map = mapper(ctx.state, changes);
  return { changes, anchor: map(keep.from, 1), head: map(keep.to, -1) };
}

/** `first`–`last` 这一段与已有的弧交叠（一端在里、一端在外）。 */
function crossesSlur(ctx: EditCtx, first: SyncEntry, last: SyncEntry): boolean {
  const lo = first.from;
  const hi = last.to;
  return ctx.sync.ordered().some((e) => {
    if (e.kind !== "mark" || e.markKind !== "slur" || !e.pair || e.from > e.pair.from) return false;
    const a = e.from;
    const b = e.pair.to;
    return (a < lo && b > lo && b < hi) || (a > lo && a < hi && b > hi) || (a > lo && b < hi) || (a < lo && b > hi);
  });
}

/** 删掉弧的一个括号：括号与相邻的音符之间没有空白，只在它两侧都是空白时带走一个空格。 */
function spaceAroundParen(ctx: EditCtx, from: number, to: number): EditResult["changes"][number] {
  const doc = ctx.state.doc;
  const ch = (i: number): string => (i >= 0 && i < doc.length ? doc.sliceString(i, i + 1) : "\n");
  if (ch(from - 1) === " " && ch(to) === " ") return { from: from - 1, to, insert: "" };
  return { from, to, insert: "" };
}

/** 圆滑线：选区首尾两个音符之间加上或去掉。 */
export function toggleSlur(ctx: EditCtx, from: number, to: number): EditOutcome {
  const notes = notesIn(ctx, from, to);
  if (notes.length < 2) return { error: tr("vis.slurSelect") };
  return toggleArc(ctx, notes[0]!, notes[notes.length - 1]!, { from, to });
}

/** 延音线：选中的（第一个）音与它后面那个同音高的音之间加上或去掉——选中两个同音的，连的就是这两个；与模型那一路一致。 */
export function toggleTie(ctx: EditCtx, from: number, to: number): EditOutcome {
  const note = notesIn(ctx, from, to)[0];
  if (!note) return noNote(ctx, from, to);
  const after = groupEnd(ctx, note);
  const next = ctx.sync.ordered().find((e) => e.kind === "note" && e.from >= after);
  if (!next) return { error: tr("vis.noNext") };
  const a = readNote(ctx, note);
  const b = readNote(ctx, next);
  if (!a || !b) return { error: tr("vis.unreadableNoteShort") };
  if (a.degree === 0 || a.degree !== b.degree || a.octave !== b.octave || (a.acc ?? null) !== (b.acc ?? null)) {
    return { error: tr("vis.tieSamePitch") };
  }
  const tie = ctx.dialect.tie;
  if (tie) {
    // 另有写法的延音线（ABC 的 `-`）：紧跟在前一个音后面
    const at = note.to;
    const has = ctx.state.doc.sliceString(at, at + tie.length) === tie;
    const changes = [has ? { from: at, to: at + tie.length, insert: "" } : { from: at, to: at, insert: tie }];
    const map = mapper(ctx.state, changes);
    return { changes, anchor: map(from, -1), head: map(to, 1) };
  }
  return toggleArc(ctx, note, next, { from, to });
}

// ───────────────────────── 装饰 ─────────────────────────

/** `.jpwabc` token 前缀里的记号组 `{YanYin,ZhongYin}`（文法里 `Articulations` 只有一组）加上或去掉一个名字。 */
function toggleInPre(pre: string, name: string): string {
  const m = /\{((?:DunYin|BoYin|YanYin|ZhongYin)(?:,(?:DunYin|BoYin|YanYin|ZhongYin))*)\}/.exec(pre);
  if (!m) return `{${name}}${pre}`;
  const names = m[1]!.split(",");
  const next = names.includes(name) ? names.filter((n) => n !== name) : [...names, name];
  const group = next.length ? `{${next.join(",")}}` : "";
  return pre.slice(0, m.index) + group + pre.slice(m.index + m[0].length);
}

/** 选中的音符加上或去掉一个装饰。 */
export function toggleDeco(ctx: EditCtx, from: number, to: number, kind: DecoKind): EditOutcome {
  const deco = ctx.dialect.deco;
  if (!deco) return { error: tr("vis.noDeco") };
  const name = deco.names[kind];
  if (!name) return { error: tr("vis.noDeco") };
  if (deco.place === "inToken") {
    return rewriteNotes(ctx, from, to, (t) => {
      t.pre = toggleInPre(t.pre, name);
      return t;
    });
  }
  const notes = notesIn(ctx, from, to);
  if (notes.length === 0) return noNote(ctx, from, to);
  const changes: EditResult["changes"] = [];
  for (const e of notes) {
    // 原文里可能是别的叫法（`!dy!`、`!顿音!`）：同一个记号就算有
    const has = ctx.sync.marksOf(e.id).find((m) => m.markKind === "deco" && m.id === e.id && (m.name === name || decoAction(m.name ?? "") === `deco.${kind}`));
    if (has) changes.push({ from: has.from, to: has.to, insert: "" });
    else {
      const at = deco.place === "before" ? e.from : e.to;
      changes.push({ from: at, to: at, insert: deco.text(name) });
    }
  }
  changes.sort((a, b) => a.from - b.from);
  const map = mapper(ctx.state, changes);
  if (notes.length === 1) {
    const { head } = noteSpans(ctx, notes[0]!);
    return { changes, anchor: map(head.from, 1), head: map(head.to, -1) };
  }
  return { changes, anchor: map(from, -1), head: map(to, 1) };
}
