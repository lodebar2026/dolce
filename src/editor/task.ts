// 现在在做什么：开始页还是工作台、哪个板块、左栏开着哪一项。界面怎么摆只看这里和 `scorekind.ts`。
//
// 只有状态与切换规则，不碰 DOM；组件（`src/ui/`）读 signal、调这里的方法。
import { signal } from "@preact/signals-core";

/** 三个板块：改谱、调版面、导出 */
export type Board = "edit" | "layout" | "export";
/** 左栏一次只开一项 */
export type SidePanel = "none" | "symbols" | "parts" | "code" | "pages" | "sing";

const PANEL_KEY = "dolce-side-panel";
const PROPS_KEY = "dolce-props";
/** 开过就记住的那几项；声部、原图页、演唱顺序是临时打开的，不记 */
const KEPT: readonly SidePanel[] = ["symbols", "code"];

function loadPanel(): SidePanel {
  try {
    const v = localStorage.getItem(PANEL_KEY);
    return KEPT.find((p) => p === v) ?? "none";
  } catch {
    return "none";
  }
}

/** 右栏「属性」缺省开着；手机上从底部盖上来，缺省不开 */
function loadProps(): boolean {
  try {
    if (matchMedia("(max-width: 680px)").matches) return false;
    return localStorage.getItem(PROPS_KEY) !== "0";
  } catch {
    return true;
  }
}

export class TaskState {
  /** 开始页开着 */
  readonly atStart = signal(true);
  /** 识别刚开始、还没有东西可看：盖一层进度 */
  readonly covering = signal(false);
  /** 开始页上的一句话（识别失败的原因）；`retry` = 给「旋转 / 裁剪后重试」 */
  readonly startMessage = signal<{ text: string; retry: boolean } | null>(null);
  readonly board = signal<Board>("edit");
  readonly panel = signal<SidePanel>(loadPanel());
  /** 编辑板块的右栏「属性」开着 */
  readonly props = signal(loadProps());
  /** 进过工作台：开始页给「回到正在编辑的谱」 */
  readonly visited = signal(false);

  enterWork(): void {
    this.atStart.value = false;
    this.visited.value = true;
    this.covering.value = false;
    this.startMessage.value = null;
  }

  enterStart(): void {
    this.atStart.value = true;
    this.board.value = "edit";
  }

  setPanel(p: SidePanel): void {
    this.panel.value = p;
    if (p !== "none" && !KEPT.includes(p)) return;
    try {
      localStorage.setItem(PANEL_KEY, p);
    } catch { /* 记不住就算了 */ }
  }

  setProps(on: boolean): void {
    this.props.value = on;
    try {
      localStorage.setItem(PROPS_KEY, on ? "1" : "0");
    } catch { /* 记不住就算了 */ }
  }

  /** 点左栏图标：开着就收起 */
  togglePanel(p: SidePanel): void {
    this.setPanel(this.panel.peek() === p ? "none" : p);
  }
}
