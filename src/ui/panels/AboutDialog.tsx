// 关于：版本、项目主页；桌面版另有检查更新与意见反馈。
import { useSignal } from "@preact/signals";
import { ExternalLink, Mail } from "lucide-preact";
import { asset } from "../../common/asset";
import { openDialog } from "../../editor/ask";
import { FEEDBACK_EMAIL, openFeedbackMail } from "../../editor/feedback";
import { isTauriRuntime } from "../../editor/fileio";
import { announceUpdate, APP_VERSION, checkForUpdate, HOMEPAGE, openExternal } from "../../editor/update";
import { Button } from "../kit/Button";
import { t } from "../lang";

export function openAbout(): void {
  openDialog({ title: t("about.name"), size: "confirm", boxClass: "p-about-box", body: () => <About />, buttons: [{ label: t("help.close")}] });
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
  const mail = (): void => void openFeedbackMail().catch(() => { said.value = t("about.noMail", { email: FEEDBACK_EMAIL }); });
  return (
    <div class="p-about">
      <img src={asset("favicon.svg")} alt="" width="64" height="64" />
      <strong class="p-about-name" aria-hidden="true">{t("about.name")}</strong>
      <p>{t("header.subtitle")}</p>
      <div class="p-about-rows">
        <div>
          <span>{t("about.version", { v: APP_VERSION })}</span>
          {isTauriRuntime() && <Button size="small" disabled={busy.value} onClick={() => void check()}>{t("about.check")}</Button>}
        </div>
        <button type="button" class="p-about-link" onClick={() => void openExternal(HOMEPAGE)}><span>{t("about.home")}</span><ExternalLink size={16} aria-hidden="true" /></button>
        {isTauriRuntime() && <button type="button" class="p-about-link" onClick={mail}><span>{t("about.feedback")}</span><Mail size={16} aria-hidden="true" /></button>}
      </div>
      <p class="p-about-said" role="status">{said.value}</p>
    </div>
  );
}
