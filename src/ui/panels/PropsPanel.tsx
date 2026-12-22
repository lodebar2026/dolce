// 编辑板块的右栏：选中了什么就写什么的属性，没选时是全曲的。改动立即生效、可撤销。
import type { App } from "../../editor/app";
import type { ScoreKind } from "../../editor/scorekind";
import type { SyncEntry } from "../../editor/sync";
import { NEW_TIMES } from "../../editor/newscore";
import { TRANSCRIPTION_FIFTHS } from "../../editor/transcription";
import { parseTempoInput, parseTimeInput } from "../../editor/visual/measureinput";
import { noteState } from "../../editor/visual/notestate";
import { selectionParts } from "../../editor/visual/selinfo";
import { harmonyText, keySpelling } from "../../model/jianpu";
import type { Key } from "../../model/doc";
import type { ComponentChildren } from "preact";
import { useSignal } from "@preact/signals";
import { t } from "../lang";
import { watchScore } from "../watch";
import { Panel, Row } from "../kit/controls";
import { ACTIONS, ActionButton, canDo } from "../shell/ActionButton";

const enterCommits = (e: KeyboardEvent): void => {
  if (e.key === "Enter") (e.currentTarget as HTMLElement).blur();
};

const isNote = (e: SyncEntry): boolean => e.kind === "note" || e.kind === "grace";

/** 选中的条目。连线、歌词这些不在光标走的那一串里，按选区起止对条目 */
function pickedEntries(app: App): SyncEntry[] {
  const sel = app.view.state.selection.main;
  if (sel.empty) return [];
  const picked = app.visual.selectedEntries();
  if (picked.some(isNote)) return picked;
  const same = app.sync.ordered().find((e) => e.from === sel.from && e.to === sel.to);
  return same ? [same] : picked;
}

/** 选中的是什么、它的属性 */
function current(app: App): { title: string; body: ComponentChildren } {
  watchScore(app);
  const picked = pickedEntries(app);
  const notes = picked.filter(isNote);
  if (notes.length) return { title: t(notes.length > 1 ? "props.notes" : "props.note", { n: notes.length }), body: <NoteProps app={app} notes={notes} /> };
  const one = picked[0];
  if (one && one.kind !== "header") return { title: kindName(one), body: <MarkProps app={app} entry={one} /> };
  return { title: t("props.song"), body: <SongForm app={app} /> };
}

export function PropsPanel({ app }: { app: App }) {
  const { title, body } = current(app);
  const close = (): void => { if (app.omr.sideView.showing) app.task.review.value = false; else app.task.setProps(false); };
  return <Panel id="props-panel" title={title} onHelp={() => app.task.openHelp("props")} onClose={close}>{body}</Panel>;
}

/** 与待检查分两页摆时的「属性」页 */
export function PropsBody({ app }: { app: App }) {
  const { title, body } = current(app);
  return <><h3 class="sh-group">{title}</h3>{body}</>;
}

/** 一排动作按钮；这份谱做不了的不列（音上已经有的照列，好去掉），一个都没有就整组不要 */
function Actions({ app, title, ids, on }: { app: App; title: string; ids: readonly string[]; on?: ReadonlySet<string> }) {
  const can = ids.filter((id) => canDo(app, id) || on?.has(id));
  if (!can.length) return null;
  return (
    <>
      <h3 class="sh-group">{title}</h3>
      <div class="p-symbols">{can.map((id) => <ActionButton key={id} app={app} id={id} class="p-symbol" on={on?.has(id)} />)}</div>
    </>
  );
}

const ACC = ["acc.sharp", "acc.flat", "acc.natural"];
const LINES = ["dur.dot", "tie.toggle", "slur.toggle", "grace.toggle"];
const DECO = ["deco.fermata", "deco.fermataInv", "deco.accent", "deco.staccato", "deco.tenuto", "deco.marcato", "deco.staccatissimo", "deco.trill", "deco.mordent", "deco.turn"];

function NoteProps({ app, notes }: { app: App; notes: readonly SyncEntry[] }) {
  const doc = app.syncDoc();
  const st = noteState(doc, notes.map((e) => e.id));
  // 123 / ABC 的倚音只能改音高、改回正音：记号、歌词都写在正音上
  const graces = notes.every((e) => e.kind === "grace");
  const only = notes.length === 1 ? st?.chords[0] : undefined;
  const info = only ? selectionParts(doc, only.id) : null;
  const text = (id: string, value: string) => canDo(app, id) && (
    <button type="button" class="p-text" title={ACTIONS.get(id)!.help} onClick={() => app.visual.runById(id)}>
      <span>{t(id === "lyric.entry" ? "ui.tool.lyric" : "ui.tool.chord")}</span>{value ? <b>{value}</b> : <i>{t("props.empty")}</i>}
    </button>
  );
  return (
    <>
      {info && <p class="p-read">{info.map((x) => <span key={x}>{x}</span>)}</p>}
      <Actions app={app} title={t("props.acc")} ids={ACC} on={st?.on} />
      <Actions app={app} title={t("props.lines")} ids={graces ? ["grace.toggle"] : LINES} on={st?.on} />
      {!graces && <Actions app={app} title={t("props.marks")} ids={DECO} on={st?.on} />}
      {only && !graces && (
        <>
          <h3 class="sh-group">{t("props.text")}</h3>
          {text("lyric.entry", (only.lyrics ?? []).map((l) => l.text).filter(Boolean).join(" / "))}
          {text("chord.entry", only.harmony ? harmonyText(only.harmony) : "")}
        </>
      )}
    </>
  );
}

/** 音符以外的：说清选中的是什么，列出键盘上才找得到的那几个动作 */
function MarkProps({ app, entry }: { app: App; entry: SyncEntry }) {
  const raw = app.getText().slice(entry.from, entry.to);
  const spans = entry.kind === "mark" && (entry.markKind === "slur" || entry.markKind === "dir");
  const moves = entry.kind === "lyric" || (entry.kind === "mark" && entry.markKind !== "tied" && entry.markKind !== "deco");
  const inText = entry.kind === "lyric" || (entry.kind === "mark" && ["harmony", "annotation", "dynamic"].includes(entry.markKind ?? ""));
  return (
    <>
      {inText && raw.length < 60 && !raw.includes("<") && <p class="p-read"><b>{raw}</b></p>}
      {entry.kind === "barline" && <Actions app={app} title={t("menu.bars")} ids={["bar.single", "bar.double", "bar.final", "bar.repeatStart", "bar.repeatEnd", "volta.1", "volta.2"]} />}
      {moves && <Actions app={app} title={t("props.move")} ids={["move.prev", "move.next"]} />}
      {spans && <Actions app={app} title={t("props.end")} ids={["span.endPrev", "span.endNext"]} />}
      <Actions app={app} title={t("props.edit")} ids={["del.forward"]} />
    </>
  );
}

function kindName(e: SyncEntry): string {
  if (e.kind !== "mark") return t(`props.kind.${e.kind as "lyric" | "sustain" | "barline" | "break"}`);
  return t(`props.kind.${e.markKind === "harmonyUpper" ? "harmony" : e.markKind ?? "deco"}`);
}

const pretty = (s: string): string => s.replace(/#/g, "♯").replace(/b/g, "♭");
/** 调号怎么称呼：简谱写 `1=♭B`；五线谱写 `B♭ 大调`，小调写自己的主音 */
function keyLabel(fifths: number, kind: ScoreKind, mode: string | undefined): string {
  if (kind === "jianpu") return `1=${pretty(keySpelling({ fifths }))}`;
  const minor = mode === "minor";
  const name = keySpelling({ fifths: minor ? fifths + 3 : fifths }).replace(/^([#b])(.)$/, "$2$1");
  return t(minor ? "props.minor" : "props.major", { key: pretty(name) });
}

function SongForm({ app }: { app: App }) {
  watchScore(app);
  const p = app.visual.songProps();
  const kind = app.scoreKind.value;
  const bad = useSignal<"time" | "tempo" | null>(null);
  if (!p) return <p class="k-hint">{t("props.none")}</p>;
  const { now, can } = p;
  const key: Key = now.key ?? { fifths: 0 };
  const time = now.time ? `${now.time.beats}/${now.time.beatType}` : "";
  // 小调的主音往关系大调右边数三个，两头的几个调没有写法
  const fifths = TRANSCRIPTION_FIFTHS.filter((f) => f === key.fifths || key.mode !== "minor" || kind === "jianpu" || f <= 4);
  const tempo = (s: string): void => {
    const v = parseTempoInput(s);
    bad.value = v === null ? "tempo" : null;
    if (v !== null && v !== (now.tempo ?? 0)) app.visual.setSongProp("tempo", v);
  };
  const setTime = (s: string): void => {
    const v = parseTimeInput(s);
    bad.value = v ? null : "time";
    if (v) app.visual.setSongProp("time", `${v.beats}/${v.beatType}`);
  };
  return (
    <>
      {can.has("title") && (
        <Row label={t("props.title")}>
          <input id="props-title" class="k-input" value={now.title} onKeyDown={enterCommits}
            onChange={(e) => { const v = e.currentTarget.value.trim(); if (v !== now.title) app.visual.setSongProp("title", v); }} />
        </Row>
      )}
      {can.has("key") && (
        <>
          <Row label={t("props.key")}>
            <select id="props-key" class="k-select" value={String(key.fifths)} onChange={(e) => app.visual.setSongProp("key", Number(e.currentTarget.value))}>
              {[...fifths].sort((a, b) => a - b).map((f) => <option key={f} value={String(f)}>{keyLabel(f, kind, key.mode)}</option>)}
            </select>
          </Row>
          <p class="k-hint">
            {t(app.docFormat === "musicxml" ? "props.key.keepPitch" : kind === "jianpu" ? "props.key.jianpu" : "props.key.staff")}{" "}
            <button type="button" class="k-link" onClick={() => app.visual.runById("edit.transpose")}>{t("props.key.more")}</button>
          </p>
        </>
      )}
      {can.has("time") && (
        <Row label={t("props.time")} error={bad.value === "time" ? t("props.time.bad") : undefined}>
          <input id="props-time" class="k-input" list="props-times" value={time} onKeyDown={enterCommits} onChange={(e) => setTime(e.currentTarget.value)} />
          <datalist id="props-times">{NEW_TIMES.map((x) => <option key={x} value={x} />)}</datalist>
        </Row>
      )}
      {can.has("tempo") && (
        <Row label={t("props.tempo")} error={bad.value === "tempo" ? t("props.tempo.bad") : undefined}>
          <input id="props-tempo" class="k-input" inputMode="numeric" value={now.tempo ?? ""} placeholder={t("props.tempo.none")} onKeyDown={enterCommits}
            onChange={(e) => tempo(e.currentTarget.value)} />
        </Row>
      )}
      <Row label={t("props.kind")} hint={t("props.kind.hint")}>
        <select id="props-kind" class="k-select" value={kind} onChange={(e) => { app.kindOverride.value = e.currentTarget.value as ScoreKind; }}>
          {(["jianpu", "staff", "guitar"] as const).map((k) => <option key={k} value={k}>{t(`new.${k}`)}</option>)}
        </select>
      </Row>
      <p class="k-hint p-props-tip">{t("props.tip")}</p>
    </>
  );
}
