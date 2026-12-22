// 问用户、告诉用户：弹窗与提示条的**状态**。画出来的是 `ui/kit/DialogHost.tsx`、`ui/kit/Toasts.tsx`，
// 这里不碰 DOM——控制器要问一句「存不存」时调 `askChoice`，不必知道弹窗长什么样，也就不依赖界面层。
//
// 什么用弹窗、什么用提示条见 docs/界面规范.md「交互」：要用户做决定才弹窗，告知类的一律提示条。

import { signal } from "@preact/signals-core";
import { t } from "../i18n";

export type ButtonKind = "primary" | "normal" | "danger";

export interface DialogButton {
  label: string | (() => string);
  kind?: ButtonKind;
  /** 选的是哪一项（写成 `data-value`：无头检查按它点，不随文字与配色变） */
  value?: string;
  /** 点了做什么；缺省只关窗 */
  run?: () => void;
  /** 点了不自动关（由 `run` 自己决定何时关） */
  keepOpen?: boolean;
  /** 靠左放，与其余按钮分开（「更多」「恢复默认」这类） */
  aside?: boolean;
}

/** 一张会丢什么的清单：先列三条，其余展开看 */
export interface DialogList {
  intro: string;
  items: readonly string[];
  after?: string;
}

export interface DialogSpec {
  /** 给函数的，切换界面语言时跟着换字（配 `keepOnLang`） */
  title: string | (() => string);
  /** 切换界面语言时不关（设置：语言就在里面改） */
  keepOnLang?: boolean;
  /** 确认 400px / 表单 520px / 大面板 760px */
  size?: "confirm" | "form" | "panel";
  boxClass?: string;
  /** 正文：文字、现成的元素，或返回 Preact 节点的函数（界面层自己用） */
  body: string | DialogList | readonly HTMLElement[] | (() => unknown);
  /** 现成的页脚元素（老对话框）；给了就不看 `buttons` */
  footer?: readonly HTMLElement[];
  buttons?: readonly DialogButton[];
  /** 不论怎么关的（按钮、Esc、点遮罩）都回一次 */
  onClose?: () => void;
}

export interface OpenDialog extends DialogSpec {
  id: number;
  close: () => void;
}

/** 开着的弹窗，后开的在上。Esc 只关最上面一个。 */
export const dialogs = signal<readonly OpenDialog[]>([]);
let nextId = 1;

/** 开一个弹窗。`close` 可重复调用。 */
export function openDialog(spec: DialogSpec): { close: () => void } {
  const id = nextId++;
  const close = (): void => {
    if (!dialogs.peek().some((d) => d.id === id)) return;
    dialogs.value = dialogs.peek().filter((d) => d.id !== id);
    spec.onClose?.();
  };
  dialogs.value = [...dialogs.peek(), { ...spec, id, close }];
  return { close };
}

/** 换界面语言时：开着的弹窗文字是旧语言的，自己不会换字的都关掉。 */
export function closeStaleDialogs(): void {
  for (const d of [...dialogs.peek()].reverse()) if (!d.keepOnLang) d.close();
}

/** 几个按钮选一个；关掉、Esc 返回 null。`cancel: false` 不给「取消」钮。 */
export function askChoice<T extends string>(opts: {
  title: string;
  message: string | DialogList;
  choices: readonly { value: T; label: string; kind?: ButtonKind }[];
  cancel?: string | false;
}): Promise<T | null> {
  return new Promise((resolve) => {
    let answer: T | null = null;
    openDialog({
      title: opts.title,
      size: "confirm",
      body: opts.message,
      buttons: [
        ...(opts.cancel === false ? [] : [{ label: opts.cancel ?? t("dlg.cancel") }]),
        ...opts.choices.map((c) => ({ label: c.label, kind: c.kind, value: c.value, run: () => { answer = c.value; } })),
      ],
      onClose: () => resolve(answer),
    });
  });
}

/** 做不做这一件事。`ok` 写具体动作（「删除」「丢弃修改」），别写「确定」。 */
export async function askConfirm(opts: { title: string; message: string | DialogList; ok: string; danger?: boolean; cancel?: string }): Promise<boolean> {
  return (await askChoice({
    title: opts.title, message: opts.message, cancel: opts.cancel,
    choices: [{ value: "ok", label: opts.ok, kind: opts.danger ? "danger" : "primary" }],
  })) === "ok";
}

export interface Notice {
  /** 同一个 id 再来就换掉旧的那条（同一件事不叠两条） */
  id: string;
  message: string;
  kind?: "info" | "warn" | "error";
  actions?: readonly { label: string; run: () => void }[];
  /** 毫秒后自己消失；带动作的缺省不消失，其余 5 秒 */
  timeout?: number;
}

/** 提示条，最多同时三条 */
export const notices = signal<readonly Notice[]>([]);
const timers = new Map<string, ReturnType<typeof setTimeout>>();

export function dismiss(id: string): void {
  clearTimeout(timers.get(id));
  timers.delete(id);
  if (notices.peek().some((n) => n.id === id)) notices.value = notices.peek().filter((n) => n.id !== id);
}

export function notify(n: Omit<Notice, "id"> & { id?: string }): () => void {
  const id = n.id ?? `n${nextId++}`;
  dismiss(id);
  const next = [...notices.peek(), { ...n, id }];
  for (const old of next.slice(0, -3)) dismiss(old.id);
  notices.value = next.slice(-3);
  const ms = n.timeout ?? (n.actions?.length ? 0 : 5000);
  if (ms > 0) timers.set(id, setTimeout(() => dismiss(id), ms));
  return () => dismiss(id);
}
