// 弹窗的外框（状态在 editor/ask.ts）。规则（docs/界面规范.md「交互」）：
// Esc 只关最上面一层；填过内容的表单点遮罩不关，免得误点丢掉；焦点不出框，关了回到原处。
import type { ComponentChildren } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";
import type { DialogList, OpenDialog } from "../../editor/ask";
import { t } from "../lang";
import { Dom } from "./Dom";

const FOCUSABLE = "button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), a[href], [tabindex]:not([tabindex='-1'])";

const text = (s: string | (() => string)): string => (typeof s === "function" ? s() : s);

const SHOWN = 3;
function List({ list }: { list: DialogList }) {
  const line = (s: string) => <li key={s}>{s}</li>;
  const rest = list.items.slice(SHOWN);
  return (
    <div class="k-dialog-body k-dialog-text k-dialog-list">
      <p>{list.intro}</p>
      <ul>{list.items.slice(0, SHOWN).map(line)}</ul>
      {rest.length > 0 && <details><summary>{t("dlg.moreItems", { n: rest.length })}</summary><ul>{rest.map(line)}</ul></details>}
      {list.after && <p>{list.after}</p>}
    </div>
  );
}

function DialogView({ d, top }: { d: OpenDialog; top: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  const edited = useRef(false);

  useLayoutEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    const el = box.current!;
    const first = el.querySelector<HTMLElement>("[autofocus], .k-dialog-body :is(input, select, textarea):not(:disabled)")
      ?? el.querySelector<HTMLElement>(".modal-button-primary") ?? el.querySelector<HTMLElement>(".modal-footer button") ?? el;
    first.focus();
    return () => {
      if (before?.isConnected) before.focus({ preventScroll: true });
      else document.getElementById("score-pane")?.focus({ preventScroll: true });
    };
  }, []);

  useLayoutEffect(() => {
    if (!top) return;
    const onKey = (e: KeyboardEvent): void => {
      if (e.isComposing) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        d.close();
      } else if (e.key === "Tab") {
        const all = [...box.current!.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((x) => x.offsetParent !== null);
        if (!all.length) return;
        const at = all.indexOf(document.activeElement as HTMLElement);
        if (e.shiftKey ? at <= 0 : at === all.length - 1 || at < 0) {
          e.preventDefault();
          all[e.shiftKey ? all.length - 1 : 0]!.focus();
        }
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [top, d]);

  const titleId = `dialog-title-${d.id}`;
  const body = d.body;
  return (
    <div class="modal-overlay" onMouseDown={(e) => {
      if (e.target !== e.currentTarget) return;
      e.preventDefault(); // 不拦的话浏览器接着把焦点挪到 body，盖掉关闭时还回去的焦点；没关的也别让正在填的那格失焦
      if (!edited.current) d.close();
    }}>
      <div ref={box} class={`modal-box k-dialog-${d.size ?? "form"} ${d.boxClass ?? ""}`} role="dialog" aria-modal="true"
        aria-labelledby={titleId} tabIndex={-1} onInput={() => { edited.current = true; }}>
        <h2 id={titleId} class="modal-title">{text(d.title)}</h2>
        {typeof body === "string" ? <div class="k-dialog-body k-dialog-text">{body}</div>
          : typeof body === "function" ? <div class="k-dialog-body">{body() as ComponentChildren}</div>
          : "intro" in body ? <List list={body} />
          : <Dom nodes={body} class="k-dialog-body" />}
        {d.footer ? <Dom nodes={d.footer} class="modal-footer" /> : (
          <div class="modal-footer">
            {(d.buttons ?? []).map((b, i) => (
              <button key={i} type="button" data-value={b.value}
                class={`${b.kind === "primary" ? "modal-button-primary" : b.kind === "danger" ? "modal-button-danger" : ""}${b.aside ? " aside" : ""}`}
                onClick={() => { b.run?.(); if (!b.keepOpen) d.close(); }}>{text(b.label)}</button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

export function DialogHost({ list }: { list: readonly OpenDialog[] }) {
  return <>{list.map((d, i) => <DialogView key={d.id} d={d} top={i === list.length - 1} />)}</>;
}
