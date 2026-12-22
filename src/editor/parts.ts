// 声部的改动：增删、排序、改名、谱号、拆合、歌词复制。界面在 `ui/panels/PartsPanel.tsx`，这里不碰 DOM。
//
// 参照 MuseScore「乐器」面板（增删、上下移、长短名、Explode / Implode）、Sibelius「Arrange / Reduce」、Dorico「演奏者」。
// 每一步立刻生效（经 `PartSession.editParts` 改模型再写回原文，撤销照常）。
// 能改到哪一步看格式（`PartSession.partsEditable`）：MusicXML、123、ABC 能改结构；文本谱与 `.jpwabc` 只有试听设置。

import type { App } from "./app";
import type { ScoreDoc } from "../model/doc";
import {
  addPart, copyLyrics, deletePart, duplicatePart, mergeInto, movePart, setPartProps, splitByChord, splitByVoice,
  type ClefName, type PartProps,
} from "../model/parts";
import { askConfirm } from "./ask";
import { undoNotice } from "./undonotice";
import { t } from "../i18n";

/** 一个声部的概况：几条声线、有没有和弦（闭合谱）、有没有词。 */
export function partShape(doc: ScoreDoc, pi: number): { voices: number; chords: boolean; lyrics: boolean; measures: number } {
  const part = doc.songs[0]?.parts[pi];
  let voices = 1;
  let chords = false;
  let lyrics = false;
  for (const m of part?.measures ?? []) {
    for (const e of m.elements) {
      voices = Math.max(voices, e.voice);
      if (e.kind === "chord" && e.notes.length > 1) chords = true;
      if (e.kind === "chord" && e.lyrics?.length) lyrics = true;
    }
  }
  return { voices, chords, lyrics, measures: part?.measures.length ?? 0 };
}

/** 原文里有没有会被整份重出丢掉的注释（`%` 开头的行；版本声明 `%abc` / `%123` 与 `%%` 指令不算）。 */
function hasComments(text: string): boolean {
  return text.split("\n").some((l) => /^\s*%(?!%|abc|123)/i.test(l));
}

/**
 * 123 / ABC：改第 `pi` 个声部的名字、简称、谱号——直接改它的 `V:` 声明行的属性（局部补丁，不整份重出）。
 * 声部按 `V:` 号第一次出现的先后排（与解析同口径）。单声部没有 `V:` 行时在 `K:` 行后面补一行 `V:1`。
 * 改不了（找不到这个声部的声明）返回 null，调用方再走整份重出。
 */
export function patchVoiceLine(text: string, pi: number, props: { name?: string; abbrev?: string; clef?: ClefName }): string | null {
  const lines = text.split("\n");
  const seen: string[] = [];
  let at = -1;
  // 只看第一首（面板列的是第一首的声部）：多曲文件后面曲子的 `V:` 不算
  let tunes = 0;
  let end = lines.length;
  for (const [i, l] of lines.entries()) {
    if (/^\s*X:/.test(l) && ++tunes > 1) {
      end = i;
      break;
    }
  }
  for (const [i, l] of lines.slice(0, end).entries()) {
    const m = /^\s*V:\s*(\S+)/.exec(l);
    if (!m || seen.includes(m[1]!)) continue;
    seen.push(m[1]!);
    if (seen.length - 1 === pi) {
      at = i;
      break;
    }
  }
  const setAttr = (line: string, key: string, value: string | undefined, quoted: boolean): string => {
    // ABC 的简写 `nm=` / `snm=` 与全称是同一个属性：一起换掉，免得改完两个名字
    const alias = key === "name" ? "|nm" : key === "subname" ? "|snm" : "";
    const re = new RegExp(`\\s(?:${key}${alias})=(?:"[^"]*"|\\S+)`, "g");
    const stripped = line.replace(re, "");
    if (!value) return stripped;
    return `${stripped} ${key}=${quoted ? `"${value.replace(/"/g, "'")}"` : value}`;
  };
  const apply = (line: string): string => {
    let out = line.replace(/\s+$/, "");
    if (props.name !== undefined) out = setAttr(out, "name", props.name, true);
    if (props.abbrev !== undefined) out = setAttr(out, "subname", props.abbrev, true);
    if (props.clef !== undefined) out = setAttr(out, "clef", props.clef === "treble" ? undefined : props.clef, false);
    return out;
  };
  if (at >= 0) {
    lines[at] = apply(lines[at]!);
    return lines.join("\n");
  }
  if (seen.length === 0 && pi === 0) {
    const k = lines.slice(0, end).findIndex((l) => /^\s*K:/.test(l));
    if (k < 0) return null;
    lines.splice(k + 1, 0, apply("V:1"));
    return lines.join("\n");
  }
  return null;
}

/** 声部序号怎么变（旧 → 新，删掉或并走为 -1），按声部记的会话设置跟着走 */
type Remap = (i: number) => number;
const swapped = (a: number, b: number): Remap => (i) => (i === a ? b : i === b ? a : i);
const insertedAfter = (at: number): Remap => (i) => (i > at ? i + 1 : i);
const removed = (at: number): Remap => (i) => (i === at ? -1 : i > at ? i - 1 : i);

export class PartActions {
  constructor(private readonly app: App) {}

  /** 走改模型的一步。123 / ABC 要整份重出，原文里有注释会丢，先问。`remap` 只有改了声部增减次序的才给。 */
  private async run(what: string, mutate: (doc: ScoreDoc) => boolean | number | void, remap?: Remap | null, notice?: string): Promise<boolean> {
    const { app } = this;
    if (app.docFormat !== "musicxml" && hasComments(app.getText())
      && !(await askConfirm({ title: what, message: t("parts.confirmComments"), ok: what }))) return false;
    const restore = app.parts.sessionSnapshot();
    if (!app.parts.editParts(mutate, remap !== null)) {
      app.setStatus(t("parts.failed", { what: what.toLowerCase() }));
      return false;
    }
    if (remap) app.parts.remapParts(remap);
    if (notice) undoNotice(app, notice, restore);
    else app.setStatus(t("parts.doneStatus", { what }));
    return true;
  }

  /** 改名、简称、谱号：123 / ABC 直接改 `V:` 行（不整份重出），MusicXML 改模型 */
  async setProps(what: string, pi: number, p: PartProps): Promise<boolean> {
    const { app } = this;
    // 弦乐器几项 `V:` 行补丁管不了（`tab=` 的调弦按记谱八度写，由写出端出），走改模型整份重出
    const strings = p.tabPreset !== undefined || p.tuning !== undefined || p.capo !== undefined || p.tabDisplay !== undefined || p.tabRhythm !== undefined;
    if (!strings && (app.docFormat === "123" || app.docFormat === "abc")) {
      const next = patchVoiceLine(app.getText(), pi, p);
      if (next !== null && app.replaceText(next, "input.parts")) {
        app.setStatus(t("parts.doneStatus", { what }));
        return true;
      }
    }
    return this.run(what, (d) => setPartProps(d, 0, pi, p), null);
  }

  move(pi: number, dir: -1 | 1): Promise<boolean> {
    return this.run(t(dir < 0 ? "parts.op.up" : "parts.op.down"), (d) => movePart(d, 0, pi, pi + dir), swapped(pi, pi + dir));
  }
  duplicate(pi: number): Promise<boolean> {
    return this.run(t("parts.op.dup"), (d) => duplicatePart(d, 0, pi), insertedAfter(pi));
  }
  splitVoices(pi: number): Promise<boolean> {
    return this.run(t("parts.op.splitVoice"), (d) => splitByVoice(d, 0, pi), insertedAfter(pi));
  }
  splitChords(pi: number): Promise<boolean> {
    return this.run(t("parts.op.splitChord"), (d) => splitByChord(d, 0, pi), insertedAfter(pi));
  }
  /** 并进上一个声部。123 / ABC 的写出端不写小节内临时声部（`&`），并成第二声线会丢音：只对 MusicXML */
  mergeUp(pi: number): Promise<boolean> {
    return this.run(t("parts.op.merge"), (d) => mergeInto(d, 0, pi - 1, pi), removed(pi));
  }
  remove(pi: number, name: string): Promise<boolean> {
    return this.run(t("parts.op.delete"), (d) => deletePart(d, 0, pi), removed(pi), t("parts.removed", { name }));
  }
  add(clef: ClefName = "treble"): Promise<boolean> {
    return this.run(t("parts.add"), (d) => addPart(d, 0, { clef }));
  }
  copyLyrics(from: number, to: number): Promise<boolean> {
    return this.run(t("parts.copyLyrics"), (d) => copyLyrics(d, 0, from, to) > 0);
  }
}
