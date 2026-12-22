// 关于：版本、项目主页；桌面版另有检查更新与意见反馈。
import { useSignal } from "@preact/signals";
import { openDialog } from "../../editor/ask";
import { FEEDBACK_EMAIL, openFeedbackMail } from "../../editor/feedback";
import { isTauriRuntime } from "../../editor/fileio";
import { announceUpdate, APP_VERSION, checkForUpdate, HOMEPAGE, openExternal } from "../../editor/update";
import { Button } from "../kit/Button";
import { t } from "../lang";

export function openAbout(): void {
  openDialog({ title: t("about.name"), size: "confirm", body: () => <About />, buttons: [{ label: t("help.close"), kind: "primary" }] });
}

function About() {
  const said = useSignal("");
  const busy = useSignal(false);
  const check = async (): Promise<void> => {
    busy.value = true;
    said.value = t("about.checking");
    const r = await checkForUpdate();
    busy.value = false;
    if (r !== null && r !== "latest") {
      said.value = "";
      announceUpdate(r);
    } else said.value = t(r === null ? "about.checkFailed" : "about.latest");
  };
  return (
    <div class="p-about">
      <p>{t("about.version", { v: APP_VERSION })}</p>
      <p><button type="button" class="k-link" onClick={() => void openExternal(HOMEPAGE)}>{t("about.home")}</button></p>
      {isTauriRuntime() && (
        <>
          <div class="p-about-do">
            <Button size="small" disabled={busy.value} onClick={() => void check()}>{t("about.check")}</Button>
            <Button size="small" onClick={() => void openFeedbackMail().catch(() => { said.value = t("about.noMail", { email: FEEDBACK_EMAIL }); })}>{t("about.feedback")}</Button>
          </div>
          <p class="k-hint" role="status">{said.value}</p>
        </>
      )}
    </div>
  );
}
