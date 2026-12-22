// 对照原图时的右栏「待检查」：上面是正在看的那一处——原图放大、能换的读法、确认；下面是还剩哪些。
import { useEffect, useRef } from "preact/hooks";
import { Check, Sparkles } from "lucide-preact";
import type { App } from "../../editor/app";
import type { ReviewBox, ReviewItem } from "../../editor/omrreview";
import { t } from "../lang";
import { watchScore } from "../watch";
import { Button } from "../kit/Button";

/** 原图上那一块的放大图；没有底图就不占地方 */
function Crop({ app, box }: { app: App; box: ReviewBox }) {
  const at = useRef<HTMLDivElement>(null);
  const key = [box.page, box.x, box.y, box.w, box.h].join(",");
  useEffect(() => {
    let live = true;
    void app.omr.sideView.crop(box).then((svg) => {
      if (live) at.current?.replaceChildren(...(svg ? [svg] : []));
    });
    return () => { live = false; };
  }, [key, app.omr.staff.staffResult ?? app.omr.bin]);
  return <div class="p-crop" ref={at} role="img" aria-label={t("review.crop")} />;
}

function Look({ app, item }: { app: App; item: ReviewItem | null }) {
  watchScore(app);
  const { review, ai, staff } = app.omr;
  const picked = review.selectedId();
  // 谱面上选的音没有要检查的：只看它在原图上的样子
  const other = item === null && picked !== null;
  const id = other ? picked : item?.ids[0];
  const box = other ? review.boxOfNote(picked) : item?.box ?? (id === undefined ? null : review.boxOfNote(id));
  const shown = other ? null : item;
  const rid = id === undefined || (shown && shown.kind === "beat") ? undefined : review.ridOf(id);
  const alts = rid === undefined ? [] : staff.altsOf(rid);
  if (!shown && !box) return <p class="k-hint">{t("review.pick")}</p>;
  return (
    <div class="p-look">
      {box && <Crop app={app} box={box} />}
      {shown && <p class="p-look-text">{shown.where && <small>{shown.where}</small>}{shown.text}</p>}
      {other && !box ? <p class="k-hint">{t("review.noBox")}</p> : null}
      {alts.length > 0 && (
        <div class="p-look-alts">
          <span>{t("review.alts")}</span>
          {alts.map((a) => <Button key={a.label} size="small" onClick={a.run}>{a.label}</Button>)}
        </div>
      )}
      {shown && (
        <div class="p-look-acts">
          {shown.ai === undefined
            ? <Button id="btn-review-ok" size="small" icon={Check} title={`${t("va.review.confirm.help")}（Ctrl/⌘+Enter）`} onClick={() => review.confirm(shown)}>{t("va.review.confirm.label")}</Button>
            : <>
                <Button id="btn-ai-accept" size="small" icon={Check} onClick={() => void ai.accept([shown.ai!])}>{t("omr.llm.accept")}</Button>
                <Button id="btn-ai-reject" size="small" kind="quiet" onClick={() => review.confirm(shown)}>{t("omr.llm.reject")}</Button>
              </>}
        </div>
      )}
    </div>
  );
}

export function ReviewPanel({ app }: { app: App }) {
  void app.visual.tick.value;
  void app.revision.value;
  const { review, ai } = app.omr;
  const items = review.items.value;
  const cur = review.looking();
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => { list.current?.querySelector(".active")?.scrollIntoView({ block: "nearest" }); }, [cur?.key]);
  const pending = items.filter((x) => x.ai !== undefined);
  const { busy } = ai.state.value;
  const done = review.confirmed.value.size;
  return (
    <>
      <Look app={app} item={cur} />
      <div class="p-review-list">
      {pending.length > 1 && <Button id="btn-ai-accept-all" size="small" onClick={() => void ai.accept(pending.map((x) => x.ai!))}>{t("omr.llm.acceptAll", { n: pending.length })}</Button>}
      <ul class="p-review" ref={list}>
        {items.map((x) => (
          <li key={x.key}>
            <button type="button" class={x.key === cur?.key ? "active" : ""} aria-current={x.key === cur?.key} data-key={x.key} data-kind={x.kind} onClick={() => review.go(x)}>
              {x.where && <small>{x.where}</small>}
              <span>{x.text}</span>
              {x.kind === "ai" && <em>AI</em>}
            </button>
          </li>
        ))}
      </ul>
      {(ai.usable && ai.state.value.pending === null || busy) && (
        <p class="p-review-ai">
          <Button id="btn-llm" size="small" icon={Sparkles} disabled={busy} title={t("toolbar.llm.title")} onClick={() => void ai.ask()}>{t(busy ? "omr.llm.asking" : "omr.llm.ask")}</Button>
        </p>
      )}
      {done > 0 && (
        <p class="k-hint">{t("review.confirmed", { n: done })}{" "}
          <button id="btn-review-restore" type="button" class="k-link" onClick={() => review.setConfirmed([])}>{t("review.restore")}</button>
        </p>
      )}
      </div>
    </>
  );
}
