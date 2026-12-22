// 右栏：编辑板块是「属性」，对照原图时还有「待检查」；版面板块是版面设置。
import { CircleHelp, X } from "lucide-preact";
import type { App } from "../../editor/app";
import { Button } from "../kit/Button";
import { Segmented } from "../kit/controls";
import { t } from "../lang";
import { PropsBody, PropsPanel } from "../panels/PropsPanel";
import { ReviewPanel } from "../panels/ReviewPanel";
import { LayoutPanel } from "./LayoutPanel";

/** 对照原图时另记一个开关：刚识别完总是开着，直接编辑时照用户上次的 */
export function rightPane(app: App): { open: boolean; toggle(): void } {
  const { task, omr } = app;
  if (!omr.sideView.showing) return { open: task.props.value, toggle: () => task.setProps(!task.props.peek()) };
  return { open: omr.review.active && task.review.value, toggle: () => { task.review.value = !task.review.peek(); } };
}

export function inspectorOpen(app: App): boolean {
  const board = app.task.board.value;
  return board === "layout" || (board === "edit" && rightPane(app).open);
}

export function Inspector({ app }: { app: App }) {
  if (!inspectorOpen(app)) return null;
  const { task, omr } = app;
  if (task.board.value === "layout") return <LayoutPanel app={app} />;
  const n = omr.review.items.value.length;
  if (!n) return <PropsPanel app={app} />; // 没有待检查的：不留空面板
  const tab = task.reviewTab.value;
  return (
    <section id="review-panel" class="k-panel" aria-label={t("review.title")}>
      <header>
        <Segmented<"review" | "props"> label={t("review.title")} class="small" value={tab} onChange={(v) => { task.reviewTab.value = v; }} items={[
          { value: "review", label: t("review.tab", { n }), id: "tab-review" },
          { value: "props", label: t("review.props"), id: "tab-props" },
        ]} />
        <span class="sh-spacer" />
        <Button kind="quiet" size="small" icon={CircleHelp} title={t("kit.help")} onClick={() => task.openHelp(tab)} />
        <Button kind="quiet" size="small" icon={X} title={t("help.close")} onClick={() => { task.review.value = false; }} />
      </header>
      <div class={`k-panel-body${tab === "review" ? " p-review-body" : ""}`}>{tab === "review" ? <ReviewPanel app={app} /> : <PropsBody app={app} />}</div>
    </section>
  );
}
