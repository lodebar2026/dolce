// 弹出菜单（右键菜单、按钮下拉共用一份）：贴着指针或按钮弹出，子菜单从旁边展开、一次只开一个。
//
// 菜单不抢焦点：谱面还握着键盘，关掉就能接着输入。所以方向键、回车由这里在捕获阶段接走，
// 不靠浏览器的焦点移动。同一时刻只有一个菜单开着。

export type PopItem =
  | { kind: "item"; label: string; key?: string; title?: string; enabled?: boolean; danger?: boolean; checked?: boolean; run: () => void }
  | { kind: "sub"; label: string; items: readonly PopItem[] }
  /** 一排小按钮（复制、剪切、粘贴、删除这类人人都认得的） */
  | { kind: "bar"; items: readonly { label: string; key?: string; title?: string; run: () => void }[] }
  | { kind: "sep" };

let closeOpen: (() => void) | null = null;

export function closePopMenu(): void {
  closeOpen?.();
}

/** 在视口坐标 `(x, y)` 弹出。`cls`：另加的类名。 */
export function popMenu(x: number, y: number, items: readonly PopItem[], cls = ""): void {
  closePopMenu();
  const root = build(items, cls);
  /** 开着的各层（根、子菜单……）与每层当前停在哪一行 */
  const levels: { el: HTMLElement; from: HTMLElement | null }[] = [{ el: root, from: null }];

  const close = (): void => {
    if (closeOpen !== close) return;
    closeOpen = null;
    for (const l of levels) l.el.remove();
    document.removeEventListener("pointerdown", away, true);
    document.removeEventListener("mousedown", away, true);
    document.removeEventListener("keydown", onKey, true);
    window.removeEventListener("blur", close);
    window.removeEventListener("resize", close);
  };

  function build(list: readonly PopItem[], extra: string): HTMLElement {
    const menu = document.createElement("div");
    menu.className = `visual-menu ${extra}`.trim();
    menu.setAttribute("role", "menu");
    for (const it of list) {
      if (it.kind === "sep") {
        const hr = document.createElement("div");
        hr.className = "visual-menu-sep";
        hr.setAttribute("role", "separator");
        menu.append(hr);
        continue;
      }
      if (it.kind === "bar") {
        const bar = document.createElement("div");
        bar.className = "visual-menu-bar";
        for (const b of it.items) {
          const el = button("visual-menu-item");
          el.append(span(b.label));
          el.title = b.key ? `${b.title ?? b.label}（${b.key}）` : b.title ?? b.label;
          el.addEventListener("click", () => { close(); b.run(); });
          bar.append(el);
        }
        menu.append(bar);
        continue;
      }
      const el = button("visual-menu-item");
      el.append(span(it.label));
      if (it.kind === "sub") {
        el.classList.add("visual-menu-sub");
        el.setAttribute("aria-haspopup", "menu");
        el.setAttribute("aria-expanded", "false");
        const arrow = document.createElement("kbd");
        arrow.textContent = "›";
        el.append(arrow);
        subs.set(el, it.items);
        el.addEventListener("click", () => openSub(el));
        el.addEventListener("pointerenter", (e) => { if (e.pointerType === "mouse") openSub(el); });
      } else {
        if (it.key) {
          const key = document.createElement("kbd");
          key.textContent = it.key;
          el.append(key);
        }
        if (it.title) el.title = it.title;
        if (it.danger) el.classList.add("danger");
        if (it.checked !== undefined) {
          el.setAttribute("role", "menuitemradio");
          el.setAttribute("aria-checked", String(it.checked));
        }
        el.disabled = it.enabled === false;
        el.addEventListener("click", () => { close(); it.run(); });
        el.addEventListener("pointerenter", (e) => { if (e.pointerType === "mouse") closeBelow(menu); });
      }
      menu.append(el);
    }
    return menu;
  }

  function closeBelow(menu: HTMLElement): void {
    const at = levels.findIndex((l) => l.el === menu);
    for (const l of levels.splice(at + 1)) {
      l.el.remove();
      l.from?.setAttribute("aria-expanded", "false");
    }
  }

  function openSub(el: HTMLButtonElement): HTMLElement {
    const menu = el.closest<HTMLElement>(".visual-menu")!;
    const at = levels.findIndex((l) => l.el === menu);
    const shown = levels[at + 1];
    if (shown?.from === el) return shown.el;
    closeBelow(menu);
    const sub = build(subs.get(el)!, "visual-menu-subbox");
    document.body.append(sub);
    levels.push({ el: sub, from: el });
    el.setAttribute("aria-expanded", "true");
    // 右边放不下就开到左边；两边都放不下（手机）盖在上面，露出一条边好退回去
    const m = menu.getBoundingClientRect(), r = el.getBoundingClientRect(), w = sub.offsetWidth;
    const left = m.right + w <= innerWidth - 8 ? m.right - 2 : m.left - w >= 8 ? m.left - w + 2 : innerWidth - w - 8;
    place(sub, left, r.top - 4);
    return sub;
  }

  function onKey(e: KeyboardEvent): void {
    const top = levels[levels.length - 1]!;
    const rows = [...top.el.querySelectorAll<HTMLButtonElement>(".visual-menu-item:not(:disabled)")];
    const cur = rows.findIndex((r) => r.classList.contains("active"));
    const to = (i: number): void => {
      rows[cur]?.classList.remove("active");
      const r = rows[(i + rows.length) % rows.length];
      r?.classList.add("active");
      r?.scrollIntoView({ block: "nearest" });
    };
    switch (e.key) {
      case "Escape": close(); break;
      case "ArrowDown": to(cur + 1); break;
      case "ArrowUp": to(cur < 0 ? -1 : cur - 1); break;
      case "ArrowRight": {
        const r = rows[cur];
        if (r && subs.has(r)) openSub(r).querySelector(".visual-menu-item")?.classList.add("active");
        break;
      }
      case "ArrowLeft":
        if (levels.length > 1) closeBelow(levels[levels.length - 2]!.el);
        break;
      case "Enter": case " ": rows[cur]?.click(); break;
      default:
        // 别的键照常交给谱面，菜单让开
        if (!["Shift", "Control", "Alt", "Meta"].includes(e.key)) close();
        return;
    }
    e.preventDefault();
    e.stopPropagation();
  }
  function away(e: Event): void {
    if (e.target instanceof Node && levels.some((l) => l.el.contains(e.target as Node))) return;
    close();
  }

  closeOpen = close;
  document.body.append(root);
  place(root, x, y);
  document.addEventListener("pointerdown", away, true);
  document.addEventListener("mousedown", away, true);
  document.addEventListener("keydown", onKey, true);
  window.addEventListener("blur", close);
  window.addEventListener("resize", close);
}

/** 子菜单行 → 它的各项 */
const subs = new WeakMap<HTMLElement, readonly PopItem[]>();

function button(cls: string): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = cls;
  b.setAttribute("role", "menuitem");
  // 按下时不抢谱面的焦点
  b.addEventListener("mousedown", (e) => e.preventDefault());
  return b;
}

function span(text: string): HTMLSpanElement {
  const s = document.createElement("span");
  s.textContent = text;
  return s;
}

/** 摆到 `(x, y)`，出不了视口（比视口还高时由 CSS 的 max-height 滚动） */
function place(el: HTMLElement, x: number, y: number): void {
  el.style.left = `${Math.max(8, Math.min(x, innerWidth - el.offsetWidth - 8))}px`;
  el.style.top = `${Math.max(8, Math.min(y, innerHeight - el.offsetHeight - 8))}px`;
}
