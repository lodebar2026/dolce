// 现在在做什么：开始页还是工作台、哪个板块、左栏开着哪一项。界面怎么摆只看这里和 `scorekind.ts`。
//
// 只有状态与切换规则，不碰 DOM；组件（`src/ui/`）读 signal、调这里的方法。
import { signal } from "@preact/signals-core";
import type { HelpId } from "../help";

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

/** 手机：右栏从底部盖上来，缺省都不开 */
function narrow(): boolean {
  try {
    return matchMedia("(max-width: 680px)").matches;
  } catch {
    return false;
  }
}

/** 右栏「属性」缺省开着 */
function loadProps(): boolean {
  try {
    if (narrow()) return false;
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
  /** 开始页上的一句话（文件打不开的原因） */
  readonly startMessage = signal<string | null>(null);
  readonly board = signal<Board>("edit");
  readonly panel = signal<SidePanel>(loadPanel());
  /** 编辑板块的右栏「属性」开着 */
  readonly props = signal(loadProps());
  /** 对照原图时的右栏（待检查、属性）开着：与直接编辑时的 `props` 分开记，识别完总是先开着 */
  readonly review = signal(!narrow());
  /** 对照原图时右栏看哪一页；没有待检查的了就只有属性 */
  readonly reviewTab = signal<"review" | "props">("review");
  /** 帮助栏：关着，开在首页，或开在某一条 */
  readonly help = signal<"home" | HelpId | null>(null);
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

  /** 刚识别完：左栏收起让出地方，右栏先给待检查的 */
  enterReview(): void {
    this.review.value = !narrow();
    this.reviewTab.value = "review";
    this.panel.value = "none"; // 不动记住的那一项
    this.enterWork();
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

  openHelp(at: "home" | HelpId = "home"): void { this.help.value = at; }
  closeHelp(): void { this.help.value = null; }

  /** 点左栏图标：开着就收起 */
  togglePanel(p: SidePanel): void {
    this.setPanel(this.panel.peek() === p ? "none" : p);
  }
}
