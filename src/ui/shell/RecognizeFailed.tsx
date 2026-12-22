// 没识别成：原图留在旁边，这里说明原因、给下一步。
import { ImageOff } from "lucide-preact";
import type { App } from "../../editor/app";
import type { OpenFlow } from "../../editor/openflow";
import { t } from "../lang";
import { Button } from "../kit/Button";

export function RecognizeFailed({ app, flow }: { app: App; flow: OpenFlow }) {
  const failed = app.omr.run.failed.value;
  if (!failed) return null;
  return (
    <div class="sh-failed" role="alert">
      <ImageOff size={28} aria-hidden="true" />
      <h2>{t("failed.title")}</h2>
      <p>{t("failed.reason", { text: failed.text })}</p>
      {failed.text !== t("failed.onlyTab") && <p class="k-hint">{t("failed.hint")}</p>}
      <div>
        {app.task.panel.value !== "pages" && <Button id="btn-failed-pages" onClick={() => app.task.setPanel("pages")}>{t("failed.adjust")}</Button>}
        {flow.canReturn.value && <Button id="btn-failed-back" kind="quiet" onClick={() => flow.backToScore()}>{t("failed.back")}</Button>}
        <Button id="btn-failed-home" kind="quiet" onClick={() => flow.home()}>{t("failed.home")}</Button>
      </div>
    </div>
  );
}
