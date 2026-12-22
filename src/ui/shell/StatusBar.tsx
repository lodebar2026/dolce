// 状态栏：位置、读数、问题数、页码、缩放。功能钮不放这里。
import { useComputed } from "@preact/signals";
import { ChevronLeft, ChevronRight, Minus, Plus, X } from "lucide-preact";
import type { App } from "../../editor/app";
import { popMenu } from "../../editor/popmenu";
import { t } from "../lang";
import { Button } from "../kit/Button";

/** 数字键当什么用：按谱种类，或固定成一种 */
function digitMenu(app: App, at: HTMLElement): void {
  const { visual } = app;
  const r = at.getBoundingClientRect();
  popMenu(r.left, r.top, [
    ...(["auto", "jianpu", "staff"] as const).map((v) => ({
      kind: "item" as const, label: t(v === "auto" ? "keyset.auto" : `keyset.always.${v}`), checked: visual.digitKeys.peek() === v,
      run: () => { visual.setDigitKeys(v); visual.runner.refocus(); },
    })),
    ...(visual.tab.selectionStringed() ? [{ kind: "sep" as const }, {
      kind: "item" as const, label: t("va.tab.focus.label"), checked: visual.keySet() === "tab", key: "Shift+T",
      run: () => { visual.tab.setTabFocus(!visual.tab.tabFocus); visual.runner.refocus(); },
    }] : []),
  ]);
}

export function StatusBar({ app }: { app: App }) {
  const { visual, omr, pages } = app;
  // 这几处直接把 signal 交给 DOM：当场更新，不等下一轮重画（播放、连续按键时改得很勤，脚本也会紧跟着读）
  const noSel = useComputed(() => !visual.selInfo.value);
  // 对照原图时拍数问题并在待检查里，不另报
  const noBeats = useComputed(() => visual.beatIssues.value === 0 || omr.review.active);
  const noReview = useComputed(() => omr.review.items.value.length === 0);
  const left = useComputed(() => t("review.left", { n: omr.review.items.value.length }));
  const beats = useComputed(() => t("beat.count", { n: visual.beatIssues.value }));
  const modeText = useComputed(() => visual.modeInfo.value?.text ?? "");
  const mode = visual.modeInfo.value?.mode;
  void visual.tick.value;
  void visual.digitKeys.value;
  void app.scoreKind.value;
  const total = pages.pageEls.length;
  const at = pages.pageIndex + 1;
  return (
    <>
      <div id="status" role="status" aria-live="polite">{app.statusText}</div>
      {omr.run.busy && <Button id="btn-cancel-recognize" kind="quiet" size="small" icon={X} onClick={() => omr.run.cancel()}>{t("progress.cancel")}</Button>}
      <span id="sel-info" title={t("pane.selInfo.title")} hidden={noSel}>{visual.selInfo}</span>
      <button id="beat-count" type="button" class="sh-issue" title={t("pane.beatCount.title")} hidden={noBeats} onClick={() => visual.nav.nextBeatIssue(1)}>{beats}</button>
      <button id="review-count" type="button" class="sh-issue" title={t("review.left.title")} hidden={noReview} onClick={() => omr.review.step(1)}>{left}</button>
      <span id="visual-mode" data-mode={mode} title={t("pane.visualMode.title")} hidden={!mode}>{modeText}</span>
      {mode && <button id="btn-digit-keys" type="button" class="sh-num" title={t("keyset.title")} onClick={(e) => digitMenu(app, e.currentTarget)}>{t("keyset.now", { what: t(`keyset.${visual.runner.keySet}`) })}</button>}
      {total > 1 && (
        <div class="sh-status-group">
          <Button id="btn-prev" kind="quiet" size="small" icon={ChevronLeft} title={t("toolbar.prev")} disabled={at <= 1} onClick={() => pages.prevPage()} />
          <span class="sh-num" title={t("ui.page", { n: at, total })}>{at} / {total}</span>
          <Button id="btn-next" kind="quiet" size="small" icon={ChevronRight} title={t("toolbar.next")} disabled={at >= total} onClick={() => pages.nextPage()} />
        </div>
      )}
      <div class="sh-status-group">
        <Button id="btn-zoom-out" kind="quiet" size="small" icon={Minus} title={t("toolbar.zoomOut.title")} onClick={() => app.zoomBy(1 / 1.2)} />
        <button id="btn-zoom-reset" type="button" class="sh-num" title={t("toolbar.zoomReset.title")} onClick={() => app.resetZoom()}>{Math.round(app.zoom * 100)}%</button>
        <Button id="btn-zoom-in" kind="quiet" size="small" icon={Plus} title={t("toolbar.zoomIn.title")} onClick={() => app.zoomBy(1.2)} />
      </div>
    </>
  );
}
