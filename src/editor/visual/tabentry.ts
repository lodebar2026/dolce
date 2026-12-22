// 六线谱上输品位：焦点在六线谱还是五线谱、连按两位数字拼成一个品位。
import type { ElementId } from "../../model/doc";
import { TAB_TECHNIQUES, VISUAL_ACTIONS, type VisualAction } from "./keys";
import { locate } from "../../model/edit";
import { t as tr } from "../../i18n";
import type { VisualEditController } from "./controller";

/** 六线谱上的改法（弦乐器声部才有）：`.musicxml` 直接改模型，ABC / 123 借道 */
export const TAB_EDITS = new Set(["tab.fret", "tab.stringUp", "tab.stringDown", ...TAB_TECHNIQUES.map((k) => `tech.${k}`)]);

/** 六线谱输入里连按两个数字拼成两位品位的时限（毫秒）：1 秒内接着按算同一个数，再慢就当新的一位数（打谱软件输品的通行手感） */
export const FRET_JOIN_MS = 1000;

/** 拼两位品位的上限（缺省品数）；超过就按新的一位数算 */
export const FRET_JOIN_MAX = 24;

export class TabEntry {
  constructor(private readonly ctl: VisualEditController) {}

  /** 六线谱输入：数字键输品位、Alt+↑/↓ 换弦（`tabRemap`）。点五线谱引擎六线谱上的品位自动打开、点五线谱上的音关掉，Shift+T 手动切换 */
  tabFocus = false;
  /** 上一次输的品位（连按两个数字拼两位数用）；别的动作一做就作废 */
  lastFret: { v: number; at: number } | null = null;

  /** 这个和弦在弦乐器声部里 */
  stringedId(id: ElementId): boolean {
    const doc = this.ctl.host.syncDoc();
    return !!(doc && locate(doc, id)?.part.strings);
  }

  /** 选中的（或光标前的）音在弦乐器声部里 */
  selectionStringed(): boolean {
    const e = this.ctl.selectedEntries().find((x) => x.kind === "note") ??
      [...this.ctl.nav.navigable()].reverse().find((x) => x.kind === "note" && x.to <= this.ctl.host.view.state.selection.main.head);
    return !!e && this.stringedId(e.id);
  }

  /** 开关六线谱输入（状态栏说一声）。 */
  setTabFocus(on: boolean): boolean {
    if (on && !this.selectionStringed()) {
      this.ctl.host.setStatus(tr("ve.tabOnlyStringed"));
      return true;
    }
    this.tabFocus = on;
    this.lastFret = null;
    this.ctl.host.setStatus(tr(on ? "ve.tabFocusOn" : "ve.tabFocusOff"));
    return true;
  }

  /**
   * 六线谱输入里改键义：数字键 → 输品位（1 秒内连按两个拼成两位数，不超过 24），Alt+↑/↓ → 换弦（往高音弦 / 低音弦）。
   * 只在编辑模式（选中了音）下改；插入模式数字照旧是插音。
   */
  tabRemap(a: VisualAction, key: string): { a: VisualAction; key: string } | null {
    if (!this.tabFocus || this.ctl.mode !== "edit") return null;
    const to = (id: string, k = key): { a: VisualAction; key: string } | null => {
      const x = VISUAL_ACTIONS.find((v) => v.id === id);
      return x ? { a: x, key: k } : null;
    };
    if (a.id === "semi.up") return to("tab.stringUp");
    if (a.id === "semi.down") return to("tab.stringDown");
    if (a.id !== "note.digit" && a.id !== "tab.fret") return null;
    const d = Number(key);
    if (!Number.isInteger(d)) return null;
    const now = Date.now();
    const prev = this.lastFret;
    const joined = prev && now - prev.at < FRET_JOIN_MS && prev.v > 0 && prev.v * 10 + d <= FRET_JOIN_MAX ? prev.v * 10 + d : d;
    this.lastFret = { v: joined, at: now };
    return to("tab.fret", String(joined));
  }
}
