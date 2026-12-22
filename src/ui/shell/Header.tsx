// 顶栏：返回开始、标题、三个板块、对照原图、撤销重做、试听、保存、「⋯」。全应用只有「保存」是主按钮。
import { useComputed, useSignal } from "@preact/signals";
import { CircleHelp, Ellipsis, House, LoaderCircle, Metronome, Pause, Play, Redo2, Repeat, Save, Settings, Square, Undo2 } from "lucide-preact";
import type { App } from "../../editor/app";
import { showOptionsDialog } from "../../editor/dialogs";
import { showAboutDialog, showHelpDialog } from "../../editor/help";
import type { OpenFlow } from "../../editor/openflow";
import { fmtTime } from "../../editor/playback";
import { popMenu, type PopItem } from "../../editor/popmenu";
import type { Board } from "../../editor/task";
import { asset } from "../../common/asset";
import { SPEED_STEPS } from "../../score/playtypes";
import { t } from "../lang";
import { Button } from "../kit/Button";
import { Segmented, Switch } from "../kit/controls";

function openMenu(app: App, flow: OpenFlow, anchor: Element): void {
  const { visual, omr } = app;
  const common: PopItem[] = [
    { kind: "item", label: t("toolbar.options"), run: () => showOptionsDialog(app) },
    { kind: "item", label: t("toolbar.help"), key: "F1", run: () => showHelpDialog(app) },
    { kind: "item", label: t("ui.menu.about"), run: () => showAboutDialog() },
  ];
  const doc: PopItem[] = app.task.atStart.peek() ? [] : [
    { kind: "item", label: `${t("header.saveAs")}…`, run: () => { app.task.board.value = "export"; } },
    { kind: "sep" },
    { kind: "item", label: t("ui.menu.transpose"), run: () => void visual.runById("edit.transpose") },
    { kind: "sub", label: t("ui.menu.hanzi"), items: (["t2s", "s2t"] as const).map((d): PopItem => (
      { kind: "item", label: t(`han.${d}`), run: () => void app.conv.convertHanzi(d) })) },
    { kind: "item", label: t("ui.menu.sing"), run: () => {
      app.task.board.value = "edit";
      app.task.setPanel("sing");
    } },
    { kind: "sep" },
    { kind: "item", label: t("ui.menu.marks"), checked: visual.showFormatMarks, run: () => visual.toggleFormatMarks() },
    { kind: "item", label: t("ui.menu.beats"), checked: visual.beatCheck, run: () => visual.toggleBeatCheck() },
    ...(omr.ai.usable && !omr.ai.state.peek().busy && omr.ai.state.peek().pending === null ? [{ kind: "item" as const, label: t("omr.llm.ask"), run: () => void omr.ai.ask() }] : []),
    ...(omr.review.confirmed.peek().size ? [{ kind: "item" as const, label: t("review.restoreAll", { n: omr.review.confirmed.peek().size }), run: () => omr.review.setConfirmed([]) }] : []),
    ...(omr.sideView.available && omr.run.inputs.length ? [{
      kind: "sub" as const, label: t("ui.menu.rerun"),
      items: (["auto", "jianpu", "staff"] as const).map((k): PopItem => ({
        kind: "item", label: t(`recogKind.${k}`), checked: omr.kind === k, run: () => { if (k !== omr.kind) void flow.recognizeAgain(undefined, k); },
      })),
    }] : []),
    { kind: "sep" },
  ];
  const rc = anchor.getBoundingClientRect();
  popMenu(rc.right, rc.bottom + 4, [...doc, ...common]);
}

/** 播放钮与时间常驻；正在播或点了时间才展开进度、速度、循环、节拍器 */
function Playback({ app }: { app: App }) {
  const pb = app.playback;
  const pinned = useSignal(false);
  const state = pb.stateSig.value;
  void app.revision.value;
  const { at, dur } = pb.progress.value;
  const open = pinned.value || state !== "stopped";
  const time = useComputed(() => `${fmtTime(pb.progress.value.at)} / ${fmtTime(pb.progress.value.dur)}`);
  const { marked, bpm } = open ? pb.tempo() : { marked: 0, bpm: 0 };
  const playing = state === "playing", loading = state === "loading";
  const title = t(playing ? "play.titlePause" : loading ? "play.titleLoading" : state === "paused" ? "play.titleResume" : "play.titlePlay");
  const can = app.canPlay;
  return (
    <div class="sh-play">
      <Button id="btn-play" kind="quiet" icon={playing ? Pause : loading ? LoaderCircle : Play} title={title} disabled={!can}
        class={loading ? "is-loading" : ""} onClick={() => void pb.toggle()} />
      <div class="sh-play-more" hidden={!open}>
        <Button id="btn-stop" kind="quiet" size="small" icon={Square} title={t("play.stop.title")} disabled={state === "stopped"} onClick={() => pb.stop()} />
        <input id="play-progress" type="range" min="0" max={dur || 1} step="any" value={at} disabled={!dur} aria-label={t("play.progress")}
          style={{ "--progress": `${dur ? (at / dur) * 100 : 0}%` }}
          onInput={(e) => pb.scrub(Number(e.currentTarget.value))} onChange={(e) => pb.seekSec(Number(e.currentTarget.value))} />
      </div>
      <button id="play-time" type="button" class="sh-time" aria-expanded={open} title={t("ui.play.toggle")} disabled={!can}
        onClick={() => { pinned.value = !pinned.value; }}>{time}</button>
      <div class="sh-play-more" hidden={!open}>
        <select id="sel-speed" class="k-select" aria-label={t("play.speed")} value={String(pb.speed)}
          title={t("play.speedTitle", { marked: marked ? t("play.marked", { tempo: marked }) : t("play.unmarked"), bpm })}
          onChange={(e) => pb.setSpeed(Number(e.currentTarget.value))}>
          {SPEED_STEPS.map((v) => <option key={v} value={String(v)}>{v === 1 ? t("play.normal") : `×${v}`}</option>)}
        </select>
        <Button id="btn-loop" kind="quiet" size="small" icon={Repeat} title={t("play.loop.title")} pressed={pb.loop} onClick={() => pb.setLoop(!pb.loop)} />
        <Button id="btn-metronome" kind="quiet" size="small" icon={Metronome} title={t("play.metronome.title")} pressed={pb.metronome} onClick={() => pb.setMetronome(!pb.metronome)} />
      </div>
    </div>
  );
}

export function Header({ app, flow }: { app: App; flow: OpenFlow }) {
  const { task, omr, visual } = app;
  if (task.atStart.value) {
    return (
      <>
        <div class="sh-brand">
          <img src={asset("favicon.svg")} alt="" width="28" height="28" aria-hidden="true" />
          <strong>{t("app.windowTitle")}</strong>
          <span>{t("header.subtitle")}</span>
        </div>
        <span class="sh-spacer" />
        <Button kind="quiet" icon={Settings} title={t("toolbar.options")} onClick={() => showOptionsDialog(app)} />
        <Button kind="quiet" icon={CircleHelp} title={t("toolbar.help")} onClick={() => showHelpDialog(app)} />
        <Button id="btn-more" kind="quiet" icon={Ellipsis} title={t("header.more")} onClick={(e) => openMenu(app, flow, e.currentTarget)} />
      </>
    );
  }
  void app.revision.value;
  // 识别还没出结果（或没识别成）：编辑器里仍是上一份谱，标题写正在识别的那份，能改的都收起来（`mount.tsx` 的 `is-recognizing`）
  const incoming = omr.run.pending || omr.run.failed.value ? omr.run.inputs[0]?.name?.replace(/^.*[\\/]/, "") ?? t("omr.running") : null;
  const name = incoming ?? (app.documentTitle() || app.filePath?.replace(/^.*[\\/]/, "") || t("file.untitled"));
  const dirty = app.files.dirty.value && incoming === null;
  return (
    <>
      <Button id="btn-home" kind="quiet" icon={House} title={t("header.home")} onClick={() => flow.home()} />
      <div class="sh-title" title={incoming ?? app.filePath ?? name}>
        <span>{name}</span>
        {dirty && <i class="sh-dirty" role="img" title={t("ui.unsaved")} aria-label={t("ui.unsaved")} />}
      </div>
      <div class="sh-center">
        <Segmented<Board> label={t("ui.board")} value={task.board.value} onChange={(b) => { task.board.value = b; }}
          items={(["edit", "layout", "export"] as const).map((b) => ({ value: b, label: t(`ui.board.${b}`), id: `board-${b}` }))} />
        {omr.sideView.available && task.board.value === "edit" &&
          <Switch id="chk-compare" checked={omr.sideView.on} title={t("ui.compare.title")} onChange={(v) => void omr.sideView.setOn(v)}>{t("ui.compare")}</Switch>}
      </div>
      <div class="sh-actions">
        <Button id="btn-undo" kind="quiet" icon={Undo2} title={`${t("ui.undo")}（Ctrl/⌘+Z）`} keepFocus onClick={() => visual.runById("edit.undo")} />
        <Button id="btn-redo" kind="quiet" icon={Redo2} title={`${t("ui.redo")}（Ctrl/⌘+Shift+Z）`} keepFocus onClick={() => visual.runById("edit.redo")} />
        <Playback app={app} />
        <Button id="btn-save" kind="primary" icon={Save} title={omr.snapshot() ? t("export.projectNote") : undefined}
          onClick={() => void app.saveFile().catch((e: unknown) => app.setStatus(t("file.saveFailed", { error: e instanceof Error ? e.message : String(e) })))}>{t("header.save")}</Button>
        <Button id="btn-more" kind="quiet" icon={Ellipsis} title={t("header.more")} onClick={(e) => openMenu(app, flow, e.currentTarget)} />
      </div>
    </>
  );
}
