// 设置：只有全局的几项，改了立即生效，没有「确定」。纸张、字号、页眉、颜色在版面板块的右栏（LayoutSettings.tsx）。
import { useSignal } from "@preact/signals";
import type { ComponentChildren } from "preact";
import type { App } from "../../editor/app";
import { openDialog } from "../../editor/ask";
import { isTauriRuntime } from "../../editor/fileio";
import type { LlmSettings } from "../../editor/omrllm";
import { setTheme, themePref, type ThemePref } from "../../editor/theme";
import { isAutoCheckEnabled, setAutoCheckEnabled } from "../../editor/update";
import type { DigitKeys } from "../../editor/visual/controller";
import { CONVERT_TARGETS } from "../../convert/targets";
import { getLangPref, setLangPref, type LangPref } from "../../i18n";
import { targetLabel } from "../../i18n/labels";
import { t } from "../lang";
import { Row, Switch } from "../kit/controls";

export function openSettings(app: App): void {
  // 语言就在这里改：换了不关窗，标题与正文自己换字
  openDialog({
    title: () => t("settings.title"), keepOnLang: true, size: "form", boxClass: "settings-dialog",
    body: () => <Settings app={app} />, buttons: [{ label: () => t("help.close"), kind: "primary" }],
  });
}

function Settings({ app }: { app: App }) {
  // 这几项不是 signal：改一次重画一次
  const rev = useSignal(0);
  void rev.value;
  const { visual, omr } = app;
  const pick = <T extends string>(id: string, value: T, options: readonly (readonly [T, string])[], set: (v: T) => void) => (
    <select id={id} class="k-select" value={value} onChange={(e) => { set(e.currentTarget.value as T); rev.value++; }}>
      {options.map(([v, label]) => <option key={v} value={v}>{label}</option>)}
    </select>
  );
  const llm = omr.ai.llm;
  const setLlm = (p: Partial<LlmSettings>): void => {
    omr.ai.llm = { ...omr.ai.llm, ...p };
    app.saveSettings();
    omr.ai.sync();
    rev.value++;
  };
  const text = (id: string, value: string, placeholder: string, set: (v: string) => void) => (
    <input id={id} class="k-input" type="text" value={value} placeholder={placeholder} onChange={(e) => set(e.currentTarget.value.trim())} />
  );
  const group = (title: string, children: ComponentChildren) => <><h3 class="sh-group">{title}</h3>{children}</>;
  return (
    <div class="settings-form">
      {group(t("settings.general"), <>
        <Row label={t("settings.lang")}>{pick<LangPref>("set-lang", getLangPref(), [["auto", t("settings.lang.auto")], ["zh", t("lang.zh")], ["en", t("lang.en")]], setLangPref)}</Row>
        <Row label={t("theme.label")}>{pick<ThemePref>("set-theme", themePref.value, (["auto", "light", "dark"] as const).map((v) => [v, t(`theme.${v}`)] as const), setTheme)}</Row>
        {isTauriRuntime() && <Switch id="set-autocheck" checked={isAutoCheckEnabled()} onChange={(v) => { setAutoCheckEnabled(v); rev.value++; }}>{t("about.autoCheck")}</Switch>}
      </>)}
      {group(t("settings.editing"), <>
        <Row label={t("keyset.label")} hint={t("settings.keyset.hint")}>{pick<DigitKeys>("set-digits", visual.digitKeys.value, (["auto", "jianpu", "staff"] as const).map((v) => [v, t(v === "auto" ? "keyset.auto" : `keyset.always.${v}`)] as const), (v) => visual.setDigitKeys(v))}</Row>
        <Row label={t("settings.xml.open")} hint={t("settings.xml.hint")}>{pick("set-xml", app.musicXmlImport, [
          ["musicxml", t("settings.xml.keep")] as const,
          ...CONVERT_TARGETS.map((c) => [c.id, targetLabel(c.id)] as const),
        ], (v) => { app.musicXmlImport = v; app.saveSettings(); })}</Row>
        <Switch id="set-sound" checked={visual.noteSound} onChange={(v) => { visual.setNoteSound(v); rev.value++; }}>{t("settings.noteSound")}</Switch>
      </>)}
      {/* 识别的 AI 复核要起子进程，桌面版才有。缺省关 */}
      {isTauriRuntime() && group(t("settings.llm"), <>
        <Row label={t("settings.llm.agent")}>{pick<LlmSettings["agent"]>("set-llm", llm.agent, [["off", t("settings.llm.off")], ["claude", "Claude"], ["gemini", "Gemini"], ["custom", t("settings.llm.custom")]], (agent) => setLlm({ agent }))}</Row>
        {llm.agent === "custom" && <Row label={t("settings.llm.command")}>{text("set-llm-cmd", llm.command, t("settings.llm.commandPlaceholder"), (command) => setLlm({ command }))}</Row>}
        {llm.agent !== "off" && <>
          <Row label={t("settings.llm.model")}>{text("set-llm-model", llm.model, t("settings.llm.modelPlaceholder"), (model) => setLlm({ model }))}</Row>
          <Row label={t("settings.llm.effort")}>{pick("set-llm-effort", llm.effort, [["", t("settings.llm.effortDefault")], ["low", t("settings.llm.effort.low")], ["medium", t("settings.llm.effort.medium")], ["high", t("settings.llm.effort.high")]], (effort) => setLlm({ effort }))}</Row>
          <Switch id="set-llm-hand" checked={llm.handAuto} onChange={(handAuto) => setLlm({ handAuto })}>{t("settings.llm.handAuto")}</Switch>
          <p class="k-hint">{t("settings.llm.privacy")}</p>
        </>}
      </>)}
    </div>
  );
}
