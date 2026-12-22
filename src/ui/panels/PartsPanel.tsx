// 左栏「声部」：每个声部只露名称、显示、静音、独奏，其余点开才有。改动立即生效、可撤销（动作在 editor/parts.ts）。
import { useMemo } from "preact/hooks";
import { useSignal } from "@preact/signals";
import { ChevronDown, Eye, EyeOff, Headphones, Plus, Volume2, VolumeX } from "lucide-preact";
import type { App } from "../../editor/app";
import { PartActions, partShape } from "../../editor/parts";
import type { Part, Pitch, ScoreDoc } from "../../model/doc";
import {
  CLEF_LABEL, clefNameOf, parsePitchName, pitchName, tabPresetOf, tabPresets, TRANSPOSE_PRESETS, transposeKeyOf,
  type ClefName, type PartProps,
} from "../../model/parts";
import type { MsgKey } from "../../i18n";
import { t } from "../lang";
import { Button } from "../kit/Button";
import { Fold, Panel, Row, Switch } from "../kit/controls";

/** 输入框里回车 = 提交（失焦触发 change） */
const enterCommits = (e: KeyboardEvent): void => {
  if (e.key === "Enter") (e.currentTarget as HTMLElement).blur();
};

export function PartsPanel({ app }: { app: App }) {
  void app.revision.value;
  // 静音、隐藏这类会话设置没有 signal：改完自己重画
  const tick = useSignal(0);
  void tick.value;
  const session = (run: () => void): void => {
    run();
    tick.value++;
  };
  const open = useSignal(-1);
  const act = useMemo(() => new PartActions(app), [app]);
  const doc = app.parts.partsDoc();
  const parts = doc?.songs[0]?.parts ?? [];
  const can = app.parts.partsEditable() === "structure";
  const names = parts.map((p, i) => p.name || t("parts.defaultName", { n: i + 1 }));
  return (
    <Panel id="parts-panel" title={t("parts.title")} onHelp={() => app.task.openHelp("parts")} onClose={() => app.task.setPanel("none")}>
      {!can && <p class="k-hint">{t(app.docFormat === "jpwabc" ? "parts.note.jpw" : "parts.note.fanqie")}</p>}
      {!doc || !parts.length ? <p class="k-hint">{t("parts.note.none")}</p> : (
        <>
          <ul class="p-parts">
            {parts.map((part, pi) => (
              <PartItem key={pi} app={app} act={act} doc={doc} part={part} pi={pi} count={parts.length} name={names[pi]!} can={can}
                open={open.value === pi} onOpen={(at) => { open.value = at; }} session={session} />
            ))}
          </ul>
          {can && (
            <Button id="btn-part-add" size="small" icon={Plus} title={t("parts.add.title")} onClick={() => {
              void act.add().then((ok) => { if (ok) open.value = parts.length; });
            }}>{t("parts.add")}</Button>
          )}
          {parts.length > 1 && (
            <>
              <h3 class="sh-group">{t("parts.jianpu")}</h3>
              <Row label={t("parts.melody")} hint={t("parts.melody.title")}>
                <select id="sel-melody-part" class="k-select" value={String(app.parts.melodyPart)}
                  onChange={(e) => { const v = Number(e.currentTarget.value); session(() => app.parts.setMelodyPart(v)); }}>
                  {names.map((n, i) => <option key={i} value={String(i)}>{n}</option>)}
                </select>
              </Row>
              {app.docFormat === "musicxml" && (
                <Row label={t("parts.lyrics")} hint={t("parts.lyric.title")}>
                  <select id="sel-lyric-part" class="k-select" value={String(app.parts.lyricPart ?? "")}
                    onChange={(e) => { const v = e.currentTarget.value; session(() => app.parts.setLyricPart(v === "" ? null : Number(v))); }}>
                    <option value="">{t("parts.auto")}</option>
                    {names.map((n, i) => <option key={i} value={String(i)}>{n}</option>)}
                  </select>
                </Row>
              )}
              {can && <CopyLyrics act={act} names={names} />}
            </>
          )}
          <Assignment app={app} />
        </>
      )}
    </Panel>
  );
}

function PartItem({ app, act, doc, part, pi, count, name, can, open, onOpen, session }: {
  app: App; act: PartActions; doc: ScoreDoc; part: Part; pi: number; count: number; name: string; can: boolean;
  open: boolean; onOpen: (at: number) => void; session: (run: () => void) => void;
}) {
  const { playback } = app;
  const hidden = app.parts.hiddenParts.has(pi), muted = !!playback.partMuted[pi], solo = playback.solo === pi;
  const xml = app.docFormat === "musicxml";
  const set = (what: MsgKey, p: PartProps): void => void act.setProps(t(what), pi, p);
  const shape = open && can ? partShape(doc, pi) : null;
  const trKey = transposeKeyOf(part), tabKey = tabPresetOf(part);
  return (
    <li class={`p-part${open ? " open" : ""}`}>
      <div class="p-part-head">
        {can
          ? <input class="k-input p-part-name" value={part.name ?? ""} placeholder={name} aria-label={t("parts.col.name")} onKeyDown={enterCommits}
              onChange={(e) => set("parts.op.rename", { name: e.currentTarget.value.trim() })} />
          : <span class="p-part-name">{name}</span>}
        {count > 1 && (
          <>
            <Button class="p-visible" kind="quiet" size="small" icon={hidden ? EyeOff : Eye} pressed={hidden} title={t("parts.visible.title")}
              onClick={() => session(() => app.parts.setPartVisible(pi, hidden))} />
            <Button class="p-mute" kind="quiet" size="small" icon={muted ? VolumeX : Volume2} pressed={muted} title={t("parts.mute.title")}
              onClick={() => session(() => playback.setPartMuted(pi, !muted))} />
            <Button class="p-solo" kind="quiet" size="small" icon={Headphones} pressed={solo} title={t("parts.solo.title")}
              onClick={() => session(() => playback.setSolo(solo ? null : pi))} />
          </>
        )}
        <button type="button" class="k-btn k-quiet k-small k-icon-only p-more" aria-expanded={open} aria-label={t("parts.more", { name })}
          title={t("parts.more", { name })} onClick={() => onOpen(open ? -1 : pi)}><ChevronDown size={16} aria-hidden="true" /></button>
      </div>
      {open && (
        <div class="p-part-body">
          <Row label={t("parts.col.volume")}>
            <input class="p-volume" type="range" min="0" max="100" title={t("parts.volume.title")} value={String(Math.round(playback.getPartVolume(pi) * 100))}
              onChange={(e) => playback.setPartVolume(pi, Number(e.currentTarget.value) / 100)} />
          </Row>
          {can && (
            <>
              <Row label={t("parts.col.abbr")}>
                <input class="k-input p-abbr" value={part.abbrev ?? ""} placeholder={t("parts.abbrPlaceholder")} onKeyDown={enterCommits}
                  onChange={(e) => set("parts.op.rename", { abbrev: e.currentTarget.value.trim() })} />
              </Row>
              {/* ABC 的谱号解析不读（音名本就是实际音高），改了也看不出来 */}
              {app.docFormat !== "abc" && (
                <Row label={t("parts.col.clef")}>
                  <select class="k-select p-clef" value={clefNameOf(part)} onChange={(e) => set("parts.op.clef", { clef: e.currentTarget.value as ClefName })}>
                    {Object.keys(CLEF_LABEL).map((k) => <option key={k} value={k}>{t(`parts.clef.${k}` as MsgKey)}</option>)}
                  </select>
                </Row>
              )}
              {/* 移调乐器只有 MusicXML 写得出 */}
              {xml && (
                <Row label={t("parts.col.transpose")}>
                  <select class="k-select p-transpose" title={t("parts.tr.title")} value={trKey} onChange={(e) => {
                    const pr = TRANSPOSE_PRESETS.find((x) => x.key === e.currentTarget.value);
                    if (pr) set("parts.op.transpose", { transpose: pr.t });
                  }}>
                    {TRANSPOSE_PRESETS.map((p) => <option key={p.key} value={p.key}>{t(`parts.tr.${p.key}` as MsgKey)}</option>)}
                    {trKey === "other" && <option value="other">{t("parts.tr.other")}</option>}
                  </select>
                </Row>
              )}
              <Row label={t("parts.col.tab")}>
                <select class="k-select p-tab" title={t("parts.tab.title")} value={tabKey} onChange={(e) => set("parts.op.tab", { tabPreset: e.currentTarget.value })}>
                  {["none", ...tabPresets().map((x) => x.key), ...(tabKey === "other" ? ["other"] : [])]
                    .map((k) => <option key={k} value={k}>{t(`parts.tab.${k}` as MsgKey)}</option>)}
                </select>
              </Row>
              {part.strings && <Strings part={part} commit={(p) => set("parts.op.tab", p)} />}
              <div class="p-part-ops">
                {pi > 0 && <Button size="small" onClick={() => void act.move(pi, -1).then((ok) => { if (ok) onOpen(pi - 1); })}>{t("parts.up")}</Button>}
                {pi < count - 1 && <Button size="small" onClick={() => void act.move(pi, 1).then((ok) => { if (ok) onOpen(pi + 1); })}>{t("parts.down")}</Button>}
                <Button size="small" title={t("parts.dup.title")} onClick={() => void act.duplicate(pi)}>{t("parts.dup")}</Button>
                {shape!.voices > 1 && <Button size="small" title={t("parts.splitVoice.title")} onClick={() => void act.splitVoices(pi)}>{t("parts.splitVoice")}</Button>}
                {shape!.chords && <Button size="small" title={t("parts.splitChord.title")} onClick={() => void act.splitChords(pi)}>{t("parts.splitChord")}</Button>}
                {xml && pi > 0 && <Button size="small" title={t("parts.merge.title")} onClick={() => void act.mergeUp(pi).then((ok) => { if (ok) onOpen(pi - 1); })}>{t("parts.merge")}</Button>}
                {count > 1 && <Button size="small" onClick={() => void act.remove(pi, name).then((ok) => { if (ok) onOpen(-1); })}>{t("parts.delete")}</Button>}
              </div>
            </>
          )}
        </div>
      )}
    </li>
  );
}

/** 弦乐器：逐弦调弦（从高音弦起，`E2` 这样的实际音高）、变调夹、显示、纯六线谱节奏 */
function Strings({ part, commit }: { part: Part; commit: (p: PartProps) => void }) {
  const s = part.strings!;
  const bad = useSignal("");
  return (
    <>
      <Row label={t("parts.tab.tuning")} error={bad.value || undefined}>
        <span class="p-tuning">
          {s.tuning.map((p, i) => (
            <input key={i} class="k-input" value={pitchName(p)} aria-label={t("parts.tab.tuningTitle", { n: i + 1 })} title={t("parts.tab.tuningTitle", { n: i + 1 })}
              onKeyDown={enterCommits} onChange={(e) => {
                const all = [...e.currentTarget.parentElement!.querySelectorAll("input")].map((x) => x.value);
                const tuning = all.map((v) => parsePitchName(v));
                const at = tuning.indexOf(null);
                bad.value = at < 0 ? "" : t("parts.tab.badPitch", { v: all[at]! });
                if (at < 0) commit({ tuning: tuning as Pitch[] });
              }} />
          ))}
        </span>
      </Row>
      <Row label={t("parts.tab.capo")}>
        <input class="k-input p-capo" type="number" min="0" max="12" value={String(s.capo ?? 0)} title={t("parts.tab.capoTitle")} onKeyDown={enterCommits}
          onChange={(e) => commit({ capo: Math.max(0, Math.round(Number(e.currentTarget.value) || 0)) })} />
      </Row>
      <Row label={t("parts.tab.display")}>
        <select class="k-select p-display" value={s.display} onChange={(e) => commit({ tabDisplay: e.currentTarget.value as typeof s.display })}>
          {(["standard", "tab", "both"] as const).map((k) => <option key={k} value={k}>{t(`parts.tab.disp.${k}`)}</option>)}
        </select>
      </Row>
      {s.display === "tab" && <Switch checked={!!s.tabRhythm} title={t("parts.tab.rhythmTitle")} onChange={(v) => commit({ tabRhythm: v })}>{t("parts.tab.rhythm")}</Switch>}
    </>
  );
}

function CopyLyrics({ act, names }: { act: PartActions; names: string[] }) {
  const from = useSignal(0), to = useSignal(1);
  const pick = (s: typeof from, id: string) => (
    <select id={id} class="k-select" value={String(s.value)} onChange={(e) => { s.value = Number(e.currentTarget.value); }}>
      {names.map((n, i) => <option key={i} value={String(i)}>{n}</option>)}
    </select>
  );
  return (
    <Fold title={t("parts.copyLyrics")}>
      <Row label={t("parts.lyricFrom")}>{pick(from, "sel-copy-from")}</Row>
      <Row label={t("parts.lyricTo")}>{pick(to, "sel-copy-to")}</Row>
      <p class="k-hint">{t("parts.copyLyrics.title")}</p>
      <Button id="btn-copy-lyrics" size="small" disabled={from.value === to.value} onClick={() => void act.copyLyrics(from.value, to.value)}>{t("parts.copyLyrics")}</Button>
    </Fold>
  );
}

/**
 * 识别出的五线谱：每个系统里的各行谱归哪个声部（参照 Audiveris 的逻辑声部：跨系统把每行谱对到同一个声部）。
 * 每行谱一个下拉：第几个声部 / 新声部 / 忽略（钢琴伴奏不要时）。应用后按新的对应重建，不重跑识别。
 */
function Assignment({ app }: { app: App }) {
  const staff = app.omr.staff;
  const draft = useSignal<{ key: string; slots: number[][] } | null>(null);
  const a = staff.staffAssignment();
  if (!a?.slots.length) return null;
  const key = JSON.stringify(a.slots);
  // 重建过（或换了一份）就从新的对应起
  const slots = draft.value?.key === key ? draft.value.slots : a.slots;
  const k = Math.max(0, ...a.slots.flat()) + 1;
  return (
    <Fold title={t("parts.assign.title")} open>
      <div class="p-assign">
        <p class="k-hint">{t("parts.assign.note")}</p>
        {slots.map((row, si) => (
          <fieldset key={si}>
            <legend>{t("parts.assign.sysPage", { n: si + 1, page: a.systems[si]!.page + 1 })}</legend>
            {row.map((v, c) => (
              <Row key={c} label={t("parts.assign.staff", { n: c + 1 })}>
                <select class="k-select" value={String(v)} onChange={(e) => {
                  const next = slots.map((r) => [...r]);
                  next[si]![c] = Number(e.currentTarget.value);
                  draft.value = { key, slots: next };
                }}>
                  {Array.from({ length: k }, (_, i) => <option key={i} value={String(i)}>{t("parts.assign.row", { n: i + 1 })}</option>)}
                  <option value={String(k)}>{t("parts.assign.new")}</option>
                  <option value="-1">{t("parts.assign.ignore")}</option>
                </select>
              </Row>
            ))}
          </fieldset>
        ))}
        <Button size="small" disabled={slots === a.slots} title={t("parts.assign.apply.title")} onClick={() => void staff.rebuildStaff(slots)}>{t("parts.assign.apply")}</Button>
      </div>
    </Fold>
  );
}
