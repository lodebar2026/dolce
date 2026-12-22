// 对照原图用的一组：逐处检查、并排 / 叠加。摆在版面切换器那一行的右边——工具行留给改谱，不然窗口窄一点就折行。
// 「确认无误」只在眼下选中的确实有要检查的时候才有；它排在最左，出没时别的按钮不挪位置。
import { Check, ChevronLeft, ChevronRight, Columns2, Rows2 } from "lucide-preact";
import type { App } from "../../editor/app";
import type { CompareStyle } from "../../editor/omrcompare";
import { t } from "../lang";
import { Button } from "../kit/Button";
import { Segmented, Switch } from "../kit/controls";

export function CompareBar({ app }: { app: App }) {
  void app.visual.tick.value;
  void app.revision.value;
  const { review, sideView: side } = app.omr;
  const left = review.items.value.length;
  if (left === 0 && !side.showing) return null;
  return (
    <div class="sh-check">
      {left > 0 && (
        <div class="sh-review">
          {review.looking() && <Button id="btn-review-confirm" size="small" icon={Check} keepFocus title={`${t("va.review.confirm.help")}（Ctrl/⌘+Enter）`} onClick={() => review.confirm()}>{t("va.review.confirm.label")}</Button>}
          <Button id="btn-review-prev" kind="quiet" size="small" icon={ChevronLeft} keepFocus title={`${t("review.prev")}（Shift+F8）`} onClick={() => review.step(-1)} />
          <Button id="btn-review-next" kind="quiet" size="small" icon={ChevronRight} keepFocus title={`${t("review.next")}（F8）`} onClick={() => review.step(1)} />
        </div>
      )}
      {side.showing && (
        <div class="sh-compare">
          <Segmented<CompareStyle> label={t("ui.compare")} class="small" value={side.style} onChange={(s) => void side.setStyle(s)} items={[
            { value: "side", label: t("ui.compare.side"), id: "compare-side", title: t("ui.compare.side.title") },
            { value: "overlay", label: t("ui.compare.overlay"), id: "compare-overlay", title: t("ui.compare.overlay.title"), disabled: !side.canOverlay },
          ]} />
          {side.style === "side" && <Button id="btn-stack" kind="quiet" size="small" icon={side.stack.value ? Columns2 : Rows2} title={t(side.stack.value ? "ui.compare.columns" : "ui.compare.rows")} onClick={() => side.setStack(!side.stack.value)} />}
          {side.style === "overlay" && <Switch id="chk-source" checked={side.source.value} title={t("ui.compare.source.title")} onChange={(v) => side.setSource(v)}>{t("ui.compare.source")}</Switch>}
        </div>
      )}
    </div>
  );
}
