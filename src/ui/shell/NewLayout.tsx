// 版面切换器「＋」弹出的小层：新版面叫什么、以哪个为底。
import { useEffect, useRef } from "preact/hooks";
import { useSignal } from "@preact/signals";
import type { App } from "../../editor/app";
import { createLayout } from "../../editor/layoutpick";
import { KIND_CONFIG } from "../../editor/scorekind";
import type { ViewMode } from "../../editor/app";
import { t } from "../lang";
import { Row } from "../kit/controls";

export function NewLayout({ app, left, onClose }: { app: App; left: number; onClose: () => void }) {
  const box = useRef<HTMLFormElement>(null);
  const name = useSignal("");
  const base = useSignal<ViewMode>(app.viewMode);
  const bad = useSignal(false);
  useEffect(() => {
    box.current?.querySelector("input")?.focus();
    const away = (e: Event): void => {
      if (e.target instanceof Node && !box.current?.contains(e.target)) onClose();
    };
    document.addEventListener("pointerdown", away, true);
    return () => document.removeEventListener("pointerdown", away, true);
  }, []);
  return (
    <form ref={box} id="new-layout" class="sh-pop" style={{ left: `${left}px` }} aria-label={t("layout.newTitle")}
      onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onClose(); } }}
      onSubmit={(e) => {
        e.preventDefault();
        if (createLayout(app, name.value.trim(), base.value)) {
          app.task.board.value = "layout";
          onClose();
        } else bad.value = true;
      }}>
      <Row label={t("layout.name")} error={bad.value ? t("layout.badName") : undefined}>
        <input id="new-layout-name" class="k-input" value={name.value} placeholder={t("layout.namePlaceholder")} onInput={(e) => { name.value = e.currentTarget.value; bad.value = false; }} />
      </Row>
      <Row label={t("layout.base")}>
        <select id="new-layout-base" class="k-select" value={base.value} onChange={(e) => { base.value = e.currentTarget.value as ViewMode; }}>
          {KIND_CONFIG[app.scoreKind.value].views.map((v) => <option key={v} value={v}>{t(`view.${v}`)}</option>)}
        </select>
      </Row>
      <p class="k-hint">{t("layout.newHint")}</p>
      <div class="sh-pop-foot"><button type="submit" class="k-btn k-primary k-small">{t("layout.create")}</button></div>
    </form>
  );
}
