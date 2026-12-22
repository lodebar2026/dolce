// 开始页：识别、打开、新建；下面是没保存的草稿、最近文件、示例。
// 静态文字在 index.html 里另有一份（`/en/` 页与搜索引擎靠它），改了这里的词条两边一起变。
import { ArrowLeft, FileMusic, FolderOpen, Guitar, Music2, Piano, ScanLine, type LucideIcon } from "lucide-preact";
import type { App } from "../../editor/app";
import { notify } from "../../editor/ask";
import type { Draft } from "../../editor/autosave";
import type { OpenFlow } from "../../editor/openflow";
import type { ScoreKind } from "../../editor/scorekind";
import { getLang } from "../../i18n";
import { t } from "../lang";
import { Button } from "../kit/Button";
import { newScoreDialog } from "./NewScore";

const KINDS: readonly [ScoreKind, LucideIcon][] = [["jianpu", Music2], ["staff", Piano], ["guitar", Guitar]];

const baseName = (path: string): string => path.replace(/^.*[\\/]/, "");
/** 草稿叫什么：文件名，没存过的取原文里的标题 */
export function draftName(d: Draft): string {
  if (d.filePath) return baseName(d.filePath);
  const title = /^\s*(?:T:|Title\s*=\s*)\s*(.+?)\s*$/m.exec(d.text)?.[1];
  return title || t(d.project ? "draft.session" : "draft.untitled");
}

export function StartScreen({ app, flow }: { app: App; flow: OpenFlow }) {
  const { task, files } = app;
  const msg = task.startMessage.value;
  const drafts = files.kept.value;
  const recent = files.recent.value;
  const when = new Intl.DateTimeFormat(getLang() === "zh" ? "zh-CN" : "en", { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
  return (
    <div class="sh-start">
      {task.visited.value && (
        <button id="btn-resume" type="button" class="sh-resume" onClick={() => task.enterWork()}>
          <ArrowLeft size={20} aria-hidden="true" />
          <span><strong>{t("start.resume")}</strong><small>{app.documentTitle() || (app.filePath ? baseName(app.filePath) : t("file.untitled"))}</small></span>
        </button>
      )}
      <h1 id="start-title">{t("start.title")}</h1>
      <p class="sh-lead">{t("start.lead")}</p>
      {msg && (
        <div id="start-feedback" role="alert">
          <span>{msg}</span>
        </div>
      )}
      <div class="sh-start-main">
        <button id="btn-start-image" type="button" class="sh-entry primary" onClick={() => void flow.pickImages()}>
          <ScanLine size={28} aria-hidden="true" />
          <strong>{t("start.image")}</strong><span>{t("start.image.sub")}</span><small>PNG · JPG · WEBP · PDF</small>
        </button>
        <button id="btn-start-score" type="button" class="sh-entry" onClick={() => void flow.openScore()}>
          <FolderOpen size={28} aria-hidden="true" />
          <strong>{t("start.score")}</strong><span>{t("start.score.sub")}</span><small>{t("start.score.formats")}</small>
        </button>
      </div>
      <div class="sh-new">
        <h2>{t("new.heading")}</h2>
        {KINDS.map(([k, Icon]) => <Button key={k} id={`btn-new-${k}`} icon={Icon} onClick={() => newScoreDialog(flow, k)}>{t(`new.${k}`)}</Button>)}
        <Button id="btn-start-sample" kind="quiet" onClick={() => void flow.sample()}>{t("start.sample")}</Button>
      </div>
      {drafts.length > 0 && (
        <section class="sh-list" id="start-drafts">
          <h2>{t("start.drafts")}</h2>
          {drafts.map((d, i) => (
            <div class="sh-list-row" key={d.time}>
              <FileMusic size={18} aria-hidden="true" />
              <span class="sh-list-name">{draftName(d)}</span>
              <small>{when.format(d.time)}</small>
              <Button size="small" id={i ? undefined : "btn-restore-draft"} onClick={() => void flow.restoreDraft(d)}>{t("start.draftRestore")}</Button>
              <Button size="small" kind="quiet" onClick={() => void files.discardDraft(d).then(() => notify({ message: t("start.draftDiscarded", { name: draftName(d) }) }))}>{t("start.draftDiscard")}</Button>
            </div>
          ))}
        </section>
      )}
      {recent.length > 0 && (
        <section class="sh-list" id="start-recent">
          <h2>{t("start.recent")}</h2>
          {recent.map((p) => (
            <button type="button" class="sh-list-row" key={p} title={p} onClick={() => void flow.openRecent(p)}>
              <FileMusic size={18} aria-hidden="true" />
              <span class="sh-list-name">{baseName(p)}</span>
              <small>{p.slice(0, -baseName(p).length - 1).replace(/^.*[\\/](?=[^\\/]+$)/, "")}</small>
            </button>
          ))}
        </section>
      )}
      <p class="sh-foot">{t("start.drop")} · {t("start.privacy")}</p>
    </div>
  );
}

/** 识别刚开始、还没有原图可看时盖的一层 */
export function Progress({ app }: { app: App }) {
  const run = app.omr.run;
  return (
    <div class="sh-progress">
      <span class="sh-spinner" aria-hidden="true" />
      <div><strong>{t("start.progress")}</strong><span id="recognition-progress-detail">{run.progressText.value || t("start.progress.sub")}</span></div>
      <Button size="small" onClick={() => run.cancel()}>{t("dlg.cancel")}</Button>
    </div>
  );
}
