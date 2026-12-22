// 谱面用哪一档看：投影、简谱、五线谱、混排，以及自定义版面的切换。
import { LayoutPicker } from "./layoutpick";
import type { App } from "./app";
import { type ViewMode } from "./app";

export class ViewModeController {
  constructor(private readonly app: App) {}

  /** 排版模式切换（投影 / 简谱 / 五线谱 / 混排）的四个按钮，见 `ViewMode`。 */
  private _viewBtns = new Map<ViewMode, HTMLButtonElement>();
  private _viewSwitchEl: HTMLElement | null = null;
  /** `.musicxml` 读不出来时五线谱/混排两档置灰；文本格式一律可点（派生失败在点的时候报）。 */
  private _mixedAvailable = false;

  /** 注册「投影 / 简谱 / 五线谱 / 混排」四档排版模式按钮。
   *
   *  这四档是**两组正交状态的组合**，不是四个独立视图：
   *  前两档走简谱/文本谱排版器（`mode = "jp"`），差别只在版面档（`setProfile`）；
   *  后两档走混排排版器（`mode = "mixed"`），差别只在要不要叠简谱层
   *  （`mixedShowJianpuLayer`——「五线谱」= 关，「混排」= 开）。 */
  setViewModeButtons(switchEl: HTMLElement, btns: ReadonlyMap<ViewMode, HTMLButtonElement>): void {
    this._viewSwitchEl = switchEl;
    this._viewBtns = new Map(btns);
    this._syncViewModeButtons();
  }

  /** 当前处于哪一档。识别模式沿用「简谱那一侧」的档（工具条上它不是独立一档）。 */
  get viewMode(): ViewMode {
    if (this.app.mode === "mixed") return this.app.mixedShowJianpuLayer ? "mixed" : "staff";
    return this.app.layoutMode;
  }

  /** 切档。**唯一入口**：两组状态该怎么配由这里说了算。点档位按钮回这一档的内置版面（`keepLayout` 是选自定义版面时自己调的） */
  async setViewMode(mode: ViewMode, keepLayout = false): Promise<void> {
    if (!keepLayout && this.app.layouts.custom !== null) {
      this.app.layouts.select(null);
      if (mode === this.viewMode) {
        await this.app.reload(this.app.getText());
        this._syncViewModeButtons();
        this.app.lines.syncLineModeToView();
        return;
      }
    }
    if (mode === "staff" || mode === "mixed") {
      if (!this.app.mixed._ensureMixedDoc()) return;
      // 先定简谱层再进混排：setStaffJianpuLayer 会作废 painter，进去后只排一遍
      await this.setStaffJianpuLayer(mode === "mixed");
      await this.showStaffPreview();
    } else {
      // 反过来：先换版面档（此时 mode 还是 mixed，reload 直接返回、不白排一遍），再回简谱
      void this.app.setProfile(mode === "expanded");
      await this.showJpPreview();
    }
    await this.app.whenIdle();
    this._syncViewModeButtons();
    this.app.lines.syncLineModeToView();
  }

  _setMixedAvailable(available: boolean): void {
    this._mixedAvailable = available;
    this._syncViewModeButtons();
  }

  /** 档位旁的版面下拉（`layoutpick.ts`） */
  setLayoutSelect(sel: HTMLSelectElement): void {
    this._layoutPicker = new LayoutPicker(this.app, sel);
    this._layoutPicker.sync();
  }
  _layoutPicker: LayoutPicker | null = null;

  _syncViewModeButtons(): void {
    this._layoutPicker?.sync();
    if (this._viewSwitchEl) this._viewSwitchEl.hidden = this._viewBtns.size === 0;
    const active = this.viewMode;
    for (const [mode, btn] of this._viewBtns) {
      const needsXml = mode === "staff" || mode === "mixed";
      // 文本格式由源文派生五线谱，一律可点；`.musicxml` 读不出来才置灰
      btn.disabled = needsXml && this.app.docFormat === "musicxml" && !this._mixedAvailable;
      const on = mode === active;
      btn.classList.toggle("active", on);
      btn.setAttribute("aria-pressed", String(on));
    }
  }

  // ---------------- OmrHost：识别控制器要的那几样能力 ----------------
  /** 识别产物有无变了，重算排版档按钮的显隐。 */
  syncViewModes(): void {
    this._syncViewModeButtons();
  }

  /** 进入/退出识别模式：改 mode，并在进入时先退掉混排布局。 */
  setRecognizeMode(on: boolean): void {
    // 五线谱识别的结果（`.musicxml`）退出对照回混排档，简谱识别的回简谱档
    this.app._setMode(on ? "recognize" : this.app.docFormat === "musicxml" ? "mixed" : "jp");
    this.app.playback.refreshSpeedUi(); // 进度条总长跟着能否试听走
  }

  async showJpPreview(): Promise<void> {
    if (this.app.mode === "jp") return;
    this.app.stopPlayback();
    this.app._setMode("jp");
    await this.app.reload(this.app.getText());
  }

  async showStaffPreview(): Promise<void> {
    if (!this.app.mixed._ensureMixedDoc()) return;
    if (this.app.mode === "mixed") return;
    this.app.stopPlayback();
    this.app._setMode("mixed");
    await this.app._renderMixedPages();
  }

  /** 设置混排是否隐藏小节号，持久化；当前处于混排模式时立即重排。 */
  async setMixedHideBarNumber(on: boolean): Promise<void> {
    if (this.app.mixedHideBarNumber === on) return;
    this.app.mixedHideBarNumber = on;
    this.app.saveSettings();
    if (this.app.mode === "mixed") await this.app._renderMixedPages();
  }

  async setStaffJianpuLayer(on: boolean): Promise<void> {
    if (this.app.mixedShowJianpuLayer === on) return;
    this.app.mixedShowJianpuLayer = on;
    this.app.saveSettings();
    if (this.app.mode === "mixed") await this.app._renderMixedPages();
  }

  /** 进出五线谱/混排的布局。文本格式在这两档仍可编辑源文（`reload` 会重新派生五线谱）；
   *  只读只对没有代码区的格式（`.musicxml`）成立。 */
  _setMixedLayout(on: boolean): void {
    document.getElementById("body")?.classList.toggle("mixed", on);
    this.app._syncMixedReadOnly(on);
  }
}
