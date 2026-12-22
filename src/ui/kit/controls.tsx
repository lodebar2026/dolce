// 分段切换、开关、一行一项的设置行、面板标题。
import type { ComponentChildren } from "preact";
import { CircleHelp, RotateCcw, X } from "lucide-preact";
import { t } from "../lang";
import { Button } from "./Button";

export interface SegItem<T extends string> { value: T; label: string; title?: string; id?: string; disabled?: boolean; hidden?: boolean }

/** 几选一，常驻显示（板块、版面、并排 / 叠加）。选项多于五个用下拉。 */
export function Segmented<T extends string>({ items, value, onChange, label, class: cls = "", id }: {
  items: readonly SegItem<T>[]; value: T | null; onChange: (v: T) => void; label: string; class?: string; id?: string;
}) {
  return (
    <div id={id} class={`k-seg ${cls}`} role="group" aria-label={label}>
      {items.filter((i) => !i.hidden).map((i) => (
        <button key={i.value} id={i.id} type="button" title={i.title} disabled={i.disabled}
          class={i.value === value ? "active" : ""} aria-pressed={i.value === value} onClick={() => onChange(i.value)}>{i.label}</button>
      ))}
    </div>
  );
}

export function Switch({ checked, onChange, children, title, id, disabled }: {
  checked: boolean; onChange: (v: boolean) => void; children: ComponentChildren; title?: string; id?: string; disabled?: boolean;
}) {
  return (
    <label class="k-switch" title={title}>
      <input id={id} type="checkbox" role="switch" checked={checked} disabled={disabled} onChange={(e) => onChange(e.currentTarget.checked)} />
      <span>{children}</span>
    </label>
  );
}

/** 一行一项：左名右控件。`changed` 标出改过默认值，`onReset` 单项恢复。 */
export function Row({ label, hint, changed, onReset, error, children }: {
  label: string; hint?: string; changed?: boolean; onReset?: () => void; error?: string; children: ComponentChildren;
}) {
  return (
    <div class={`k-row${changed ? " changed" : ""}`}>
      <label>
        <span class="k-row-label">{label}</span>
        <span class="k-row-control">{children}</span>
      </label>
      {changed && onReset && <button type="button" class="k-reset" title={t("kit.reset")} aria-label={t("kit.reset")} onClick={onReset}><RotateCcw size={14} aria-hidden="true" /></button>}
      {hint && <p class="k-hint">{hint}</p>}
      {error && <p class="k-error" role="alert">{error}</p>}
    </div>
  );
}

/** 侧栏里的一栏：标题、可选的「?」与关闭钮、正文。 */
export function Panel({ title, onHelp, onClose, actions, children, class: cls = "", id }: {
  title: string; onHelp?: () => void; onClose?: () => void; actions?: ComponentChildren; children: ComponentChildren; class?: string; id?: string;
}) {
  return (
    <section id={id} class={`k-panel ${cls}`} aria-label={title}>
      <header>
        <h2>{title}</h2>
        {actions}
        {onHelp && <Button kind="quiet" size="small" icon={CircleHelp} title={t("kit.help")} onClick={onHelp} />}
        {onClose && <Button kind="quiet" size="small" icon={X} title={t("help.close")} onClick={onClose} />}
      </header>
      <div class="k-panel-body">{children}</div>
    </section>
  );
}

/** 可折叠的一组；开合由浏览器管 */
export function Fold({ title, open, children }: { title: string; open?: boolean; children: ComponentChildren }) {
  return <details class="k-fold" open={open}><summary>{title}</summary><div class="k-fold-body">{children}</div></details>;
}
