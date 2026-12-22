// Minimal modal dialogs (replacing options.fxml / SimpleLayout.fxml).
import type { App } from "./app";
import { CONVERT_TARGETS } from "../convert/targets";
import { getLangPref, setLangPref, t, type LangPref } from "../i18n";
import { targetLabel } from "../i18n/labels";
import { isTauriRuntime } from "./fileio";
import type { DigitKeys } from "./visual/controller";
import type { LlmSettings } from "./omrctl";
import { openDialog } from "./ask";
import { setTheme, themePref, type ThemePref } from "./theme";

/** 正文、页脚都是现成元素的弹窗（外框、Esc、焦点见 `ui/kit/DialogHost.tsx`）。 */
export function openModal(opts: {
  title: string;
  /** 另加的类（定宽、定高之类）。 */
  boxClass?: string;
  body: readonly HTMLElement[];
  footer: readonly HTMLElement[];
  onClose?: () => void;
}): { close: () => void } {
  return openDialog(opts);
}

/** 确定/取消两钮的对话框。`extra`：页脚左侧再放一个按钮（点了执行并关闭，不算取消）。 */
function modal(
  title: string,
  body: HTMLElement,
  onOk: () => void,
  onCancel?: () => void,
  extra?: { label: string; onClick: () => void },
  okLabel?: string,
  size: "confirm" | "form" = "form",
): void {
  // 取消（含 Esc / 点遮罩）也要有回声，否则确认框的调用方永远等不到答复。
  let settled = false;
  openDialog({
    title,
    size,
    body: [body],
    buttons: [
      ...(extra ? [{ label: extra.label, aside: true, run: () => { settled = true; extra.onClick(); } }] : []),
      { label: t("dlg.cancel") },
      { label: okLabel ?? t("dlg.ok"), kind: "primary" as const, run: () => { settled = true; onOk(); } },
    ],
    onClose: () => { if (!settled) onCancel?.(); },
  });
}

/** 一张表单对话框：确定时调 `onOk`（取消什么也不做）。 */
export function showFormDialog(title: string, body: HTMLElement, onOk: () => void, okLabel?: string, onCancel?: () => void): void {
  modal(title, body, onOk, onCancel, undefined, okLabel);
}

/** 是/否确认框。用同一套 modal 样式，别退回 window.confirm——桌面版观感对不上。 */
export function showConfirmDialog(title: string, message: string): Promise<boolean> {
  return new Promise((resolve) => {
    const body = document.createElement("div");
    body.className = "k-dialog-text";
    body.textContent = message;
    modal(title, body, () => resolve(true), () => resolve(false), undefined, undefined, "confirm");
  });
}

/** 单选框：列一组选项，确定返回选中的值；取消（含 Esc / 点遮罩）返回 `null`。
 *  `remember` 给了就在下面加一个「记住选择」勾选框，结果里带回它的勾选状态。 */
export function showChoiceDialog<T extends string>(
  title: string,
  message: string,
  options: readonly { value: T; label: string }[],
  opts: { defaultValue: T; remember?: string },
): Promise<{ value: T; remember: boolean } | null> {
  return new Promise((resolve) => {
    const body = document.createElement("div");
    body.style.cssText = "display:flex;flex-direction:column;gap:6px";
    if (message) {
      const msg = document.createElement("div");
      msg.className = "k-dialog-text";
      msg.textContent = message;
      body.append(msg);
    }
    const name = `choice-${Math.random().toString(36).slice(2)}`;
    const radios: HTMLInputElement[] = [];
    for (const o of options) {
      const row = document.createElement("label");
      row.style.cssText = "display:flex;align-items:center;gap:8px;cursor:pointer";
      const r = document.createElement("input");
      r.type = "radio";
      r.name = name;
      r.value = o.value;
      r.checked = o.value === opts.defaultValue;
      radios.push(r);
      const span = document.createElement("span");
      span.textContent = o.label;
      row.append(r, span);
      body.append(row);
    }
    const remember = document.createElement("input");
    remember.type = "checkbox";
    if (opts.remember) {
      const row = document.createElement("label");
      row.style.cssText = "display:flex;align-items:center;gap:8px;margin-top:6px;opacity:0.85;cursor:pointer";
      const span = document.createElement("span");
      span.textContent = opts.remember;
      row.append(remember, span);
      body.append(row);
    }
    modal(title, body, () => {
      const picked = radios.find((r) => r.checked)?.value as T | undefined;
      resolve({ value: picked ?? opts.defaultValue, remember: remember.checked });
    }, () => resolve(null));
  });
}

export function labeled(label: string, el: HTMLElement): HTMLElement {
  const row = document.createElement("label");
  row.className = "modal-row";
  const span = document.createElement("span");
  span.textContent = label;
  row.append(span, el);
  return row;
}

/** 设置：只有全局的几项。纸张、字号、页眉、颜色在版面板块的右栏（`ui/panels/LayoutSettings.tsx`）。 */
export function showOptionsDialog(app: App): void {
  const pOther = document.createElement("div");
  pOther.className = "settings-form";

  // 可视化编辑：谱面上插入/改音时响一下（只在简谱档、能改谱的格式下摆出来）
  const noteSound = document.createElement("input");
  noteSound.type = "checkbox";
  noteSound.checked = app.visual.noteSound;
  const showNoteSound = app.mode === "jp" && app.editDialect() !== null;
  // 界面语言：确定后即时切换，不重载
  const langSel = document.createElement("select");
  for (const [v, label] of [["auto", t("settings.lang.auto")], ["zh", t("lang.zh")], ["en", t("lang.en")]] as const) {
    const o = document.createElement("option");
    o.value = v;
    o.textContent = label;
    o.selected = v === getLangPref();
    langSel.append(o);
  }
  pOther.append(labeled(t("settings.lang"), langSel));
  const themeSel = document.createElement("select");
  for (const v of ["auto", "light", "dark"] as const) {
    const o = document.createElement("option");
    o.value = v;
    o.textContent = t(`theme.${v}`);
    o.selected = v === themePref.peek();
    themeSel.append(o);
  }
  pOther.append(labeled(t("theme.label"), themeSel));
  if (showNoteSound) pOther.append(labeled(t("settings.noteSound"), noteSound));
  const digitSel = document.createElement("select");
  for (const v of ["auto", "jianpu", "staff"] as const) {
    const o = document.createElement("option");
    o.value = v;
    o.textContent = t(v === "auto" ? "keyset.auto" : `keyset.always.${v}`);
    o.selected = v === app.visual.digitKeys.peek();
    digitSel.append(o);
  }
  pOther.append(labeled(t("keyset.label"), digitSel));

  // MusicXML（打开的、五线谱识别出的）落地后用哪种源码格式编辑（缺省 ABC，装不下自动改用建议的格式）
  const xmlImport = document.createElement("select");
  for (const [v, label] of [
    ["musicxml", t("settings.xml.keep")],
    ...CONVERT_TARGETS.map((c) => [c.id, t("settings.xml.convert", { format: targetLabel(c.id) })] as const),
  ] as const) {
    const o = document.createElement("option");
    o.value = v;
    o.textContent = label;
    o.selected = v === app.musicXmlImport;
    xmlImport.append(o);
  }
  pOther.append(labeled(t("settings.xml.open"), xmlImport));

  // 识别的 LLM 复核（桌面版才有：要起 agent 子进程）。缺省关；开了就提示源图局部会发给所选 agent
  const llm = isTauriRuntime() ? llmGroup(app.omr.ai.llm) : null;
  if (llm) pOther.append(...llm.rows);

  modal(t("settings.title"), pOther, () => {
    if (xmlImport.value !== app.musicXmlImport) {
      app.musicXmlImport = xmlImport.value as typeof app.musicXmlImport;
      app.saveSettings();
    }
    const nextLlm = llm?.read();
    if (nextLlm && JSON.stringify(nextLlm) !== JSON.stringify(app.omr.ai.llm)) {
      app.omr.ai.llm = nextLlm;
      app.saveSettings();
      app.omr.ai.sync();
    }
    if (digitSel.value !== app.visual.digitKeys.peek()) app.visual.setDigitKeys(digitSel.value as DigitKeys);
    if (showNoteSound && noteSound.checked !== app.visual.noteSound) app.visual.setNoteSound(noteSound.checked);
    if (themeSel.value !== themePref.peek()) setTheme(themeSel.value as ThemePref);
    if (langSel.value !== getLangPref()) setLangPref(langSel.value as LangPref);
  });
}

/** 设置里的 LLM 复核一组：agent、自定义命令、模型、努力档，外加发图提示。 */
function llmGroup(cur: LlmSettings): { rows: HTMLElement[]; read(): LlmSettings } {
  const sel = (opts: readonly (readonly [string, string])[], value: string): HTMLSelectElement => {
    const el = document.createElement("select");
    for (const [v, label] of opts) {
      const o = document.createElement("option");
      o.value = v;
      o.textContent = label;
      o.selected = v === value;
      el.append(o);
    }
    return el;
  };
  const text = (value: string, placeholder: string): HTMLInputElement => {
    const el = document.createElement("input");
    el.type = "text";
    el.value = value;
    el.placeholder = placeholder;
    return el;
  };
  const agent = sel([["off", t("settings.llm.off")], ["claude", "Claude"], ["gemini", "Gemini"], ["custom", t("settings.llm.custom")]], cur.agent);
  const command = text(cur.command, t("settings.llm.commandPlaceholder"));
  const model = text(cur.model, t("settings.llm.modelPlaceholder"));
  const effort = sel([["", t("settings.llm.effortDefault")], ["low", "low"], ["medium", "medium"], ["high", "high"]], cur.effort);
  const note = document.createElement("div");
  note.style.cssText = "margin-top:4px;opacity:0.75;font-size:12px;line-height:1.6";
  note.textContent = t("settings.llm.privacy");
  const rows = [labeled(t("settings.llm"), agent), labeled(t("settings.llm.command"), command), labeled(t("settings.llm.model"), model), labeled(t("settings.llm.effort"), effort), note];
  const sync = (): void => {
    const on = agent.value !== "off";
    rows[1]!.hidden = agent.value !== "custom";
    rows[2]!.hidden = !on;
    rows[3]!.hidden = !on;
    note.hidden = !on;
  };
  agent.addEventListener("change", sync);
  sync();
  return {
    rows,
    read: () => ({ agent: agent.value as LlmSettings["agent"], command: command.value.trim(), model: model.value.trim(), effort: effort.value }),
  };
}
