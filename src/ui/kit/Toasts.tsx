// 提示条：做完了什么、可以撤销、有新版本……不挡操作（状态在 editor/ask.ts）。
import { X } from "lucide-preact";
import { dismiss, notices } from "../../editor/ask";
import { t } from "../lang";
import { Button } from "./Button";

export function Toasts() {
  return (
    <div class="k-toasts" role="status" aria-live="polite">
      {notices.value.map((n) => (
        <div key={n.id} class={`k-toast ${n.kind ?? "info"}`}>
          <span>{n.message}</span>
          {n.actions?.map((a) => <Button key={a.label} kind="quiet" size="small" onClick={() => { dismiss(n.id); a.run(); }}>{a.label}</Button>)}
          <Button kind="quiet" size="small" icon={X} title={t("help.close")} onClick={() => dismiss(n.id)} />
        </div>
      ))}
    </div>
  );
}
