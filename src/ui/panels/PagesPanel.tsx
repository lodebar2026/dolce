// 左栏「原图页」：识别用了哪几张、什么次序，认成了哪种谱；改好整首重新识别。
import { useSignal } from "@preact/signals";
import { useEffect, useRef, useState } from "preact/hooks";
import { ArrowDown, ArrowUp, Crop, Plus, RotateCw, Trash2 } from "lucide-preact";
import type { App } from "../../editor/app";
import { isPdf } from "../../editor/omrpages";
import { RECOG_KINDS, type RecogInput, type RecogKind } from "../../editor/omrrun";
import type { OpenFlow } from "../../editor/openflow";
import { t } from "../lang";
import { Button } from "../kit/Button";
import { Panel, Segmented } from "../kit/controls";

const DRAG = "text/x-omr-page";
/** 按什么认可选哪些：手写简谱要选了 AI 才有（桌面版）；正按它认的那份总留着 */
export const recogKinds = (omr: App["omr"]): RecogKind[] => RECOG_KINDS.filter((k) => k !== "hand" || omr.ai.ready || omr.kind === "hand");

function Thumb({ file }: { file: RecogInput }) {
  const [url, setUrl] = useState("");
  useEffect(() => {
    if (isPdf(file)) return;
    const u = URL.createObjectURL(new Blob([file.bytes as BlobPart], { type: file.mime ?? "image/png" }));
    setUrl(u);
    return () => URL.revokeObjectURL(u);
  }, [file]);
  return isPdf(file) || !url ? <span class="p-page-thumb">{isPdf(file) ? "PDF" : ""}</span> : <img class="p-page-thumb" src={url} alt="" draggable={false} />;
}

export function PagesPanel({ app, flow }: { app: App; flow: OpenFlow }) {
  const { omr } = app;
  const { pages, run } = omr;
  const list = pages.list.value;
  const busy = pages.busy.value;
  const kind = useSignal<RecogKind>(omr.kind);
  const drop = useSignal<{ i: number; after: boolean } | null>(null);
  const file = useRef<HTMLInputElement>(null);
  const failed = run.failed.value !== null;
  useEffect(() => { kind.value = omr.kind; }, [run.inputs, omr.kind]);
  const changed = pages.changed.value || kind.value !== omr.kind;
  const land = (e: DragEvent, i: number): void => {
    const from = Number(e.dataTransfer?.getData(DRAG));
    const to = i + (drop.value?.after ? 1 : 0);
    drop.value = null;
    if (Number.isInteger(from)) pages.move(from, from < to ? to - 1 : to);
  };
  return (
    <Panel id="pages-panel" title={t("pages.title")} onHelp={() => app.task.openHelp("pages")} onClose={() => app.task.setPanel("none")}>
      <div class="p-pages-drop"
        onDragOver={(e) => { if (e.dataTransfer?.types.includes("Files")) e.preventDefault(); }}
        onDrop={(e) => {
          if (!e.dataTransfer?.files.length) return;
          e.preventDefault();
          e.stopPropagation(); // 别当成整窗的「拖进来识别」
          void pages.add([...e.dataTransfer.files]);
        }}>
        <ul class={`p-pages${busy ? " busy" : ""}`}>
          {list.map((f, i) => {
            const at = drop.value?.i === i ? (drop.value.after ? " drop-after" : " drop-before") : "";
            return (
              <li key={i} class={`p-page${at}`} draggable={!busy}
                onDragStart={(e) => e.dataTransfer?.setData(DRAG, String(i))}
                onDragEnd={() => { drop.value = null; }}
                onDragOver={(e) => {
                  if (!e.dataTransfer?.types.includes(DRAG)) return;
                  e.preventDefault();
                  const b = e.currentTarget.getBoundingClientRect();
                  drop.value = { i, after: e.clientY > b.top + b.height / 2 };
                }}
                onDrop={(e) => {
                  if (!e.dataTransfer?.types.includes(DRAG)) return;
                  e.preventDefault();
                  e.stopPropagation();
                  land(e, i);
                }}>
                <Thumb file={f} />
                <div>
                  <span class="p-page-name" title={f.name}>{i + 1}. {f.name?.replace(/^.*[\\/]/, "") ?? t("pages.nth", { n: i + 1 })}</span>
                  <span class="p-page-acts">
                    {list.length > 1 && <>
                      <Button kind="quiet" size="small" icon={ArrowUp} title={t("pages.up")} disabled={busy || i === 0} onClick={() => pages.move(i, i - 1)} />
                      <Button kind="quiet" size="small" icon={ArrowDown} title={t("pages.down")} disabled={busy || i === list.length - 1} onClick={() => pages.move(i, i + 1)} />
                    </>}
                    {!isPdf(f) && <>
                      <Button class="p-page-rotate" kind="quiet" size="small" icon={RotateCw} title={t("pages.rotate.title")} disabled={busy} onClick={() => void pages.rotate(f)} />
                      <Button class="p-page-crop" kind="quiet" size="small" icon={Crop} title={t("pages.crop.title")} disabled={busy} onClick={() => void pages.crop(f)} />
                    </>}
                    {list.length > 1 && <Button class="p-page-remove" kind="quiet" size="small" icon={Trash2} title={t("pages.delete.title")} disabled={busy} onClick={() => pages.remove(i)} />}
                  </span>
                </div>
              </li>
            );
          })}
        </ul>
        <input ref={file} type="file" id="pages-add" hidden multiple accept="image/*,application/pdf" onChange={(e) => {
          const picked = [...(e.currentTarget.files ?? [])];
          e.currentTarget.value = "";
          void pages.add(picked);
        }} />
        <Button size="small" icon={Plus} disabled={busy} onClick={() => file.current?.click()}>{t("pages.add")}</Button>
        {pages.error.value && <p class="k-error" role="alert">{pages.error.value}</p>}
      </div>
      <h3 class="sh-group">{t("pages.kind")}</h3>
      <Segmented<RecogKind> id="pages-kind" label={t("pages.kind")} class="small" value={kind.value} onChange={(k) => { kind.value = k; }}
        items={recogKinds(app.omr).map((k) => ({ value: k, label: t(`recogKind.${k}`) }))} />
      <p class="p-pages-run">
        <Button id="btn-pages-run" disabled={busy || !changed} onClick={() => void flow.recognizeAgain(list, kind.value)}>{t("pages.rerun")}</Button>
      </p>
      <p class="k-hint">{t(failed ? "pages.hint.failed" : changed ? "pages.hint.lose" : "pages.hint")}</p>
    </Panel>
  );
}
