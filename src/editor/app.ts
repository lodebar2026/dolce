// App controller: CodeMirror editor <-> live relayout/render <-> paging <-> file I/O.
// Mirrors EditorController in CodeEditor.kt (doBind/tryLoad/updateLayout/paint/load/doSave).

import { dismiss } from "./ask";
import type { BeatIssue } from "../model/beatcheck";
import { batch, computed, signal } from "@preact/signals-core";
import { EditorView, keymap, lineNumbers } from "@codemirror/view";
import { Compartment, EditorState, MapMode } from "@codemirror/state";
import { defaultKeymap, history, historyKeymap, insertTab } from "@codemirror/commands";
import { type Dialect } from "../fanqie/dialect";
import type { Diagnostic, ElementId, LayoutSpec, ScoreDoc } from "../model/doc";
import { JpwFile, LayoutSection } from "../jpword/jpwfile";
import { PaintResources, ScorePainter, type StaffPaintRequest, type SyncPaintRequest } from "../layout/painter";
import { resolvePaper } from "../style/paper";
import { PAPER_SIZES, STAFF_PAPER_DEFAULT } from "../style/themes";
import { colorToCss } from "../common/geom";
import { MetaData } from "../smufl/smufl";
import type { FitMeasure } from "../jianpu/phrase";
import type { LayoutKind } from "./stylestate";
import { LayoutState } from "./layoutstate";
import type { JpwMeta, JpwRange } from "../omr/types";
import { diffRegion } from "../common/lines";
import { formatOf, musicXmlFormat, type DocFormatId, type FormatAdapter, type FormatHost, type ScoreDocAdapter } from "./formats";
import type { SyncIndex, SyncEntry } from "./sync";
import { SyncView } from "./syncview";
import { StyleState, type RenderSettings, type StyleItem } from "./stylestate";
import type { HeaderRole } from "../style/header";
import { VisualEditController, type VisualHost } from "./visual/controller";
import type { LayoutBreakMark, LayoutBreakMarks } from "./visual/breakedit";
import { visualCursorExtension } from "./visual/cursor";
import { hitThroughOverlay } from "./visual/overlay";
import type { EditDialect } from "./visual/dialect";
import {
  hasLines, jianpuLineStarts, jianpuPaintRequest, lineStartsRequest, staffPaintRequest, visibleStaffDoc, type JianpuSource,
} from "./paintreq";
import { type ConvertTarget } from "../convert/targets";
import { t } from "../i18n";
import { diagText } from "../i18n/labels";
import { buildMusicXml, sourceMusicXmlBare } from "./export";
import { scoreDocToMusicXml } from "../model/toxml";
import { isBridgeFormat, readBridgeModel, writeBridgeModel } from "./modelbridge";
import { jpwToScoreDoc } from "../model/fromjpw";
import { PlaybackController, type PlaybackHost } from "./playback";
import type { PlayPoint } from "./player";
import type { PlaySource } from "../score/playtypes";
import { playSourceOf, unplayedMeasures } from "../score/play";
import { OmrController, type OmrHost } from "./omrctl";
import { FileSession } from "./filesession";
import { MixedSession } from "./mixedsession";
import { FormatSwitch, type FileSwitchHost } from "./formatswitch";
import type { JianpuLayoutMode, JpProfileName } from "../jianpu/profile";
import { loadPersistedSettings, savePersistedSettings } from "./settings";
import { type GpTarget } from "./gp-import";
import { LineModeController, type LineMode } from "./linemode";
import { ViewModeController } from "./viewmodes";
import { Importer } from "./importer";
import { PageView } from "./pageview";
import { PartSession } from "./partsession";
import { TextConverter } from "./textconv";
import { TaskState } from "./task";
import { hasStrings, kindOfFormat, type ScoreKind, viewFor } from "./scorekind";
export type { OmrFormat } from "../omr";

export type { PaperEngine, PaperChoice } from "./stylestate";

/** 谱面区的四档排版模式。见 `App.setViewModeButtons` 的注释：这是两组正交状态的组合。 */
export type ViewMode = JianpuLayoutMode | "staff" | "mixed";

/** 文本谱的扩展名。`.txt` 太泛，靠 sniffDialect 兜底，认不出就不动。 */

export class App implements OmrHost, PlaybackHost, FormatHost, FileSwitchHost, VisualHost {
  /** 分行：照原谱 / 按乐句 / 每行 N 小节（linemode.ts） */
  readonly lines = new LineModeController(this);
  /** 档位：投影 / 简谱 / 五线谱 / 混排与自定义版面（viewmodes.ts） */
  readonly views = new ViewModeController(this);
  /** 打开、导入与格式转换（importer.ts） */
  readonly importer = new Importer(this);
  /** 铺页、翻页与点选（pageview.ts） */
  readonly pages = new PageView(this);
  /** 声部：显示、歌词归属、试听旋律、增删改（partsession.ts） */
  readonly parts = new PartSession(this);
  /** 简繁转换与演唱顺序（textconv.ts） */
  readonly conv = new TextConverter(this);

  /** 开始页还是工作台、哪个板块、左栏开着哪项（task.ts） */
  readonly task = new TaskState();

  /** 随文档变的派生量（声部、拍数、自定义版面……）没有各自的 signal：重排、换格式之后这里加一，组件读它就跟着重算 */
  readonly revision = signal(0);
  touch(): void {
    this.revision.value = this.revision.peek() + 1;
  }

  /** 打开、识别完、新建时定下的种类（吉他谱另看有没有六线谱，见 `scoreKind`） */
  private readonly _baseKind = signal<"jianpu" | "staff">("jianpu");
  /** 用户在界面里改判的种类；只影响界面，不进文件 */
  readonly kindOverride = signal<ScoreKind | null>(null);
  /** 这份谱是简谱、五线谱还是吉他谱：界面按它摆（`scorekind.ts`） */
  readonly scoreKind = computed<ScoreKind>(() => {
    void this.revision.value;
    return this.kindOverride.value ?? (this._hasStrings.value ? "guitar" : this._baseKind.value);
  });
  private readonly _hasStrings = signal(false);
  /** 换了一份谱：按原文件格式（识别来的按识别结果）定种类 */
  setKind(kind: "jianpu" | "staff" = kindOfFormat(this.docFormat)): void {
    this.kindOverride.value = null;
    this._baseKind.value = kind;
  }

  /** 预览排版器（唯一的 `ScorePainter`）：简谱 / 投影档、原样文档（文本谱与多声部）、五线谱 / 混排档
   *  都由它排、铺页、高亮。 */
  painter: ScorePainter;
  view!: EditorView;
  scorePane: HTMLElement;
  private readonly _filePath = signal<string | null>(null);
  get filePath(): string | null { return this._filePath.value; }
  set filePath(v: string | null) { this._filePath.value = v; }
  private readonly _mode = signal<"jp" | "mixed" | "recognize">("jp");
  get mode(): "jp" | "mixed" | "recognize" { return this._mode.value; }
  set mode(v: "jp" | "mixed" | "recognize") { this._mode.value = v; }
  /** 当前编辑的是哪种源格式。每种格式的差异全在 `editor/formats.ts` 的适配器表里，
   *  **不要在这里再长出 `docFormat === …` 的三目式**。 */
  get docFormat(): DocFormatId { return this._docFormat.value; }
  set docFormat(v: DocFormatId) { this._docFormat.value = v; }
  private readonly _docFormat = signal<DocFormatId>("jpwabc");
  /** 文本谱当前的排版输出：`slide` = 展开、`print` = 原样（名字沿用存量设置）。 */
  get originalProfile(): "print" | "slide" { return this._originalProfile.value; }
  set originalProfile(v: "print" | "slide") { this._originalProfile.value = v; }
  private readonly _originalProfile = signal<"print" | "slide">("slide");
  /** 简谱版面档：`normal` = 当前观感；`pptx` = 排版重构之前的笔画（导出 PPTX 用的那一档）。 */
  get jpProfile(): JpProfileName { return this._jpProfile.value; }
  set jpProfile(v: JpProfileName) { this._jpProfile.value = v; }
  private readonly _jpProfile = signal<JpProfileName>("pptx");
  /** 最近一次排版用的 `.Layout` 分页描述（导出 PPTX 按投影档另排一遍时要用同一份）。 */
  private _breakDesc: string | null = null;
  /** 已解析出的文本谱方言，用于代码区标签（解析前未知）。 */
  _fanqieDialect: Dialect | null = null;
  /** 上次解析结果的缓存（同一份文本不重复解析）。文本谱的乐句重排也读它（原文区间在模型上，`fanqie/relayout.ts`）。 */
  _scoreDoc: { text: string; doc: ScoreDoc } | null = null;
  private _highlightCompartment = new Compartment();

  /** 双向定位的谱面一侧（代码区光标 ↔ 谱面元素，`syncview.ts`；索引本身在 `sync.ts`）。 */
  readonly syncView: SyncView = new SyncView(this);
  /** `.jpwabc`：`jpwToScoreDoc` 的结果（试听读它；转不出来为 null） */
  _jpwDoc: ScoreDoc | null = null;
  /** 试听输入的缓存：同一份模型、同一档只拼一次（`refreshSpeedUi` 每次重排都要取速度） */
  private _playCache: { doc: ScoreDoc; src: PlaySource | null } | null = null;
  /** 状态栏上那句 `_playHint`：改好了要撤掉，别的文字不动 */
  private _shownPlayHint: string | null = null;

  /** 五线谱/混排档的模型与它的派生（`mixedsession.ts`）。 */
  readonly mixed: MixedSession = new MixedSession(this);
  /** 五线谱/混排档读的模型（`MixedSession.mixedDoc`）；null = 还没有（或读不出）五线谱视图。 */
  get mixedDoc(): ScoreDoc | null {
    return this.mixed.mixedDoc;
  }
  /** 乐句档的五线谱行首（`MixedSession.staffPhraseLineStarts`）。 */
  staffPhraseLineStarts(doc: ScoreDoc): ReadonlySet<ElementId> | null {
    return this.mixed.staffPhraseLineStarts(doc);
  }
  /** MixedHost：当前源文投成不带版面坐标的 MusicXML（`export.ts::sourceMusicXmlBare`），带源元素 id。 */
  mixedSourceXml(): string {
    return sourceMusicXmlBare(this, { sourceIds: true });
  }
  /** MixedHost：投成 MusicXML 的那份源模型（`.jpwabc` 用排版器那份，与 `sourceMusicXmlBare` 同一份，元素 id 才对得上）。 */
  mixedSourceDoc(): ScoreDoc | null {
    return this.docFormat === "jpwabc" ? this.jpwDoc : this.currentScoreDoc();
  }
  /** 在途的排版（简谱、五线谱 / 混排都是异步排、排完铺页），`whenIdle` 等它。只记最近一份，旧的已被排版器的版本号作废。 */
  private _pendingLayout: Promise<unknown> | null = null;
  /** 代码区标题栏的格式下拉：识别结果与打开的文件共用（见 editor/formatswitch.ts）。 */
  readonly formats: FormatSwitch = new FormatSwitch();
  /** 简谱 OMR 的那一摊（识别、叠加核对、点选定位、输出格式）——见 editor/omrctl.ts。 */
  readonly omr: OmrController = new OmrController(this);
  /** 投影档最近点中的那一处音（`Painter.slotAt`） */
  private _readOnlyCompartment = new Compartment();
  /** 渲染设置（样式层的用户层、诗集样式表、面板读写的字号/纸/配色）：`stylestate.ts`。 */
  readonly style: StyleState = new StyleState(this);

  /** 样式变了：简谱重排，五线谱/混排重铺（`.musicxml` 不经 reload）。 */
  rerender(): void {
    this._applyPageBg();
    void this.reload(this.getText());
    if (this.mode === "mixed" && this.docFormat === "musicxml") void this._renderMixedPages();
  }

  /** 用户打开文件之后（打开对话框、拖入）：找诗集样式，单声部 MusicXML 再问要不要转简谱。
   *  `notes`：导入时另有的提示（MIDI 量化），与格式转换的说明一起上状态栏。 */
  async onDocumentOpened(notes: readonly string[] = []): Promise<void> {
    await this.style.loadBookSheet();
    await this.importer.promptMusicXmlImport(notes);
    await this.showKindView();
  }

  /** 按谱种类进这种谱的默认档（用户换过就进上次那一档）。 */
  async showKindView(): Promise<void> {
    const v = viewFor(this.scoreKind.value);
    if (v !== this.viewMode && !this.views.viewDisabled(v)) await this.setViewMode(v);
  }

  /** OmrHost：打开「声部」 */
  showParts(): void {
    this.task.board.value = "edit";
    this.task.setPanel("parts");
  }

  /** 简谱档换纸（「长图」也是其中一档）。 */
  setJpPaper(paper: string): void {
    this.applyRenderSettings({ jpPaper: paper });
  }

  mixedHideBarNumber = false; // 混排：隐藏小节号
  /** 用户打开单声部 MusicXML 时怎么办：`ask` 每次问；`musicxml` 保持原文进五线谱；其余是转成哪种源格式编辑。 */
  /** MusicXML（打开的 `.musicxml`、五线谱识别结果）落地后用哪种源码格式编辑；`musicxml` = 保持原样（没有代码区） */
  musicXmlImport: "musicxml" | ConvertTarget = "abc";
  private readonly _mixedShowJianpuLayer = signal(true);
  get mixedShowJianpuLayer(): boolean { return this._mixedShowJianpuLayer.value; }
  set mixedShowJianpuLayer(v: boolean) { this._mixedShowJianpuLayer.value = v; }
  /** 谱面显示缩放（应用到 #score-pane 的 --score-zoom） */
  private readonly _zoom = signal(1);
  get zoom(): number { return this._zoom.value; }
  set zoom(v: number) { this._zoom.value = v; }
  /** SMuFL 字体元数据。help.ts 渲染记谱法示例时也要用同一份。 */
  readonly meta: MetaData;
  private debounceTimer: ReturnType<typeof setTimeout> | undefined;
  private zoomSaveTimer: ReturnType<typeof setTimeout> | undefined;
  /** 状态栏那句话 */
  readonly statusText = signal("");
  /** 试听播放的那一摊（播放器、速度倍率、分声部音量）——见 editor/playback.ts。 */
  readonly playback: PlaybackController = new PlaybackController(this);
  /** 可视化编辑（谱面上选中、光标、快捷键），入口 `app.visual.*` */
  readonly visual: VisualEditController = new VisualEditController(this);

  constructor(meta: MetaData, scorePane: HTMLElement) {
    this.meta = meta;
    this.painter = new ScorePainter(PaintResources.fixed(meta));
    this.scorePane = scorePane;
  }

  /** 简谱版面切换（原版 / PPT）。投影档 = 2026-08 排版重构之前的笔画观感，
   *  也是「导出 PPTX」用的那一档，见 style/jianpu.ts 的 `pptx` 预设。 */
  setJpProfile(profile: JpProfileName): Promise<void> {
    if (this.jpProfile === profile) return this.whenIdle();
    this.jpProfile = profile;
    // 换档连字号与配色也换了一套（两档各记各的，排版时按档取样式）；
    // 纸底那层是 CSS 变量、不经排版器，得单独刷一次
    this._applyPageBg();
    this.saveSettings();
    if (this.adapter.profileKnob === "jp") void this.reload(this.getText());
    return this.whenIdle();
  }

  /** 面板那几项设置落进**样式层的用户层**（`StyleState.apply`）并重排；排好落定。签名沿用（回归脚本也走它）。 */
  applyRenderSettings(opts: RenderSettings): Promise<void> {
    this.style.apply(opts);
    return this._styleChanged();
  }

  /** 样式的用户层改过了：刷纸底、存盘、重排 */
  private _styleChanged(): Promise<void> {
    this._applyPageBg();
    this.saveSettings();
    void this.reload(this.getText());
    // `.musicxml` 的五线谱/混排不经 reload 重排；谱里没写纸的要跟设置里的纸走
    if (this.mode === "mixed" && this.docFormat === "musicxml") void this._renderMixedPages();
    return this.whenIdle();
  }

  /** 版面右栏：单项恢复 */
  resetStyleItem(item: StyleItem): void {
    this.style.clearItem(item);
    void this._styleChanged();
  }

  /** 版面右栏：页眉一项的字体字号 */
  setHeaderFont(role: HeaderRole, f: { family: string | null; size: number | null }): void {
    this.style.setHeaderFont(role, f);
    void this._styleChanged();
  }

  /** 恢复当前版面的默认（清掉它的用户层）。返回「放回去」：给提示条的撤销用。 */
  resetRenderSettings(): () => void {
    const before = this.style.layers;
    this.style.layers = { ...before };
    this.style.resetCurrent();
    void this._styleChanged();
    return () => {
      this.style.layers = before;
      void this._styleChanged();
    };
  }

  /** Restore persisted render settings; call before mountEditor() so first render uses them.
   *  存取机制在 editor/settings.ts；这里只管「哪个值落到哪个属性」。 */
  loadSettings(): void {
    const s = loadPersistedSettings();
    if (!s) return;
    this.omr.loadSettings(s);
    this.playback.loadSettings(s);
    this.visual.loadSettings(s);
    if (s.mixedHideBarNumber !== undefined) this.mixedHideBarNumber = s.mixedHideBarNumber;
    if (s.mixedShowJianpuLayer !== undefined) this.mixedShowJianpuLayer = s.mixedShowJianpuLayer;
    this.style.load(s);
    if (s.zoom) this.zoom = s.zoom;
    if (s.jpProfile === "normal" || s.jpProfile === "pptx") this.jpProfile = s.jpProfile;
    if (s.originalProfile === "print" || s.originalProfile === "slide") this.originalProfile = s.originalProfile;
    this._applyZoom();
    this._applyPageBg();
  }

  /** 两个控制器也要用（切输出格式 / 改速度后持久化）。 */
  saveSettings(): void {
    savePersistedSettings({
      ...this.style.persisted(),
      zoom: this.zoom,
      mixedHideBarNumber: this.mixedHideBarNumber,
      mixedShowJianpuLayer: this.mixedShowJianpuLayer,
      musicXmlImport: this.musicXmlImport,
      playSpeed: this.playback.speed,
      playMetronome: this.playback.metronome,
      omrFormat: this.omr.format,
      omrCompare: this.omr.sideView.style,
      omrLlm: this.omr.ai.llm,
      jpProfile: this.jpProfile,
      originalProfile: this.originalProfile,
      showFormatMarks: this.visual.showFormatMarks,
      beatCheck: this.visual.beatCheck,
      noteSound: this.visual.noteSound,
      digitKeys: this.visual.digitKeys.peek(),
      transcriptionPresets: this.visual.transcriptionPresets,
      transcriptionPreset: this.visual.transcriptionPreset,
    });
  }

  // ---------------- zoom ----------------
  /** 设置谱面缩放（夹在 [0.25, 4]），持久化。 */
  setZoom(z: number): void {
    this.zoom = Math.min(4, Math.max(0.25, z));
    this._applyZoom();
    // 连续缩放（滚轮/捏合）期间不每帧写盘，停止后再持久化一次。
    clearTimeout(this.zoomSaveTimer);
    this.zoomSaveTimer = setTimeout(() => this.saveSettings(), 400);
  }
  zoomBy(factor: number): void {
    this.setZoom(this.zoom * factor);
  }
  resetZoom(): void {
    this.setZoom(1);
  }
  private _applyZoom(): void {
    this.scorePane.style.setProperty("--score-zoom", String(this.zoom));
  }

  /** 背景色灌进 #score-pane 的自定义属性，由 .score-page-wrap 继承。
   *  写在容器上而不是逐页写：页元素每次重排都重建（_renderPagesWith），
   *  写在容器上就不必在每条铺页路径里各记一次。 */
  private _applyPageBg(): void {
    this.scorePane.style.setProperty("--score-page-bg", colorToCss(this.style.bgColor));
  }

  mountEditor(parent: HTMLElement, initialText: string): void {
    const updateListener = EditorView.updateListener.of((u) => {
      if (u.docChanged) {
        // 识别映射随用户编辑迁移偏移，保持点选仍落在正确 token。
        this.omr.remapMeta((m) => mapMeta(m, u.changes));
        this.omr.staff.remapStaffLinks((pos) => u.changes.mapPos(pos, 1, MapMode.TrackDel));
        this.scheduleReload();
        this.files._scheduleDraft();
        this.files.syncDirty();
      }
      // 光标/选区一动就同步到谱面。文档改了不在这里同步——索引还是旧偏移，
      // 等 reload 重建完索引再由 SyncView.build 刷一次。
      if (u.selectionSet && !u.docChanged) {
        this.syncView.cursorToScore();
        this.visual.refresh();
      }
    });
    this.view = new EditorView({
      parent,
      state: EditorState.create({
        doc: initialText,
        extensions: [
          lineNumbers(),
          history(),
          keymap.of([...defaultKeymap, ...historyKeymap]),
          // Tab 插真制表符（`%%footer` 分左中右栏要用）；要移出焦点先按 Esc 再按 Tab（CodeMirror 自带），Shift+Tab 照旧往回移
          keymap.of([{ key: "Tab", run: insertTab }]),
          this._highlightCompartment.of(this.adapter.highlighter),
          updateListener,
          visualCursorExtension,
          this._readOnlyCompartment.of(EditorState.readOnly.of(false)),
          EditorView.lineWrapping,
          EditorView.theme({
            "&": { height: "100%", fontSize: "13px" },
            ".cm-content": { fontFamily: "ui-monospace, Menlo, Consolas, monospace" },
          }),
        ],
      }),
    });
    this.files.adoptClean(initialText); // 启动时的示例不算没存的内容
    void this.reload(initialText);
  }

  getText(): string {
    return this.view.state.doc.toString();
  }

  setText(text: string): void {
    this.view.dispatch({
      changes: { from: 0, to: this.view.state.doc.length, insert: text },
    });
    // CodeMirror 会把 CRLF 规范成 LF；源位置索引必须按编辑器实际保存的文本建立，
    // 否则每过一行就多偏一位，末行条目会越过文档结尾并中断整个导入流程。
    const editorText = this.getText();
    // dispatch triggers updateListener -> scheduleReload, but reload now for snappiness
    // （防抖那一遍撤掉：同一份文本不必 200ms 后再排一次）
    clearTimeout(this.debounceTimer);
    this.debounceTimer = undefined;
    void this.reload(editorText);
  }

  private scheduleReload(): void {
    clearTimeout(this.debounceTimer);
    this.debounceTimer = setTimeout(() => {
      this.debounceTimer = undefined;
      void this.reload(this.getText());
    }, 200);
  }

  /** 解析 → 建索引 → 排版 → 铺页。**解析、源码同步索引与诊断在返回前同步做完**（可视化编辑按索引改原文，不能落后一拍）；
   *  排版异步，Promise 在铺好页、绑好元素后落定。读不出、排不了、被更新的重排取代时为 false（原文照留）。 */
  reload(text: string): Promise<boolean> {
    const done = this._reload(text);
    // 索引与模型在 `_reload` 返回前已跟上原文
    batch(() => {
      this._hasStrings.value = hasStrings(this.syncView.doc);
      this.touch();
    });
    this.playback.sourceChanged(); // 识别核对视图不重排、不停试听：旧谱的会话在这里作废
    return done.then((ok) => {
      if (ok) this._reportPlayHint();
      return ok;
    });
  }

  /** 状态栏说一声：谱面有、试听和导出没有的小节，或按漏写 `:|` 处理的房。解析告警优先；识别核对视图不报解析告警，只报这个。 */
  private _reportPlayHint(): void {
    const hint = this._playHint();
    const doc = this._playDoc();
    if (hint) {
      if (this.mode === "recognize" || !doc?.diagnostics.length) this.setStatus(hint);
    } else if (this._shownPlayHint && this.status === this._shownPlayHint) {
      this.setStatus("");
    }
    this._shownPlayHint = hint;
  }

  private _playHint(): string | null {
    if (this.mode === "mixed") return null; // 混排的 `mixedDoc` 异步排，这时还是上一份
    const src = this.playable();
    if (!src || this._playDoc()?.songs[0]?.playOrder?.length) return null; // 写明了演唱顺序：不唱哪几小节是作者定的
    // `P:` 没排进去的段落也是作者定的
    const gaps = src.playData.fromSections ? [] : unplayedMeasures(src.playData.measures, src.parts[0]?.measureCount ?? 0);
    if (gaps.length) {
      let last = gaps[0]!;
      while (gaps.includes(last + 1)) last++;
      return t("status.playUnplayed", { from: gaps[0]! + 1, to: last + 1 });
    }
    return src.playData.impliedRepeat >= 0 ? t("status.playImpliedRepeat", { n: src.playData.impliedRepeat + 1 }) : null;
  }

  private async _reload(text: string): Promise<boolean> {
    // 识别模式：谱面区是核对视图，不重排成排版稿；但索引跟着原文重建、叠加层按当前模型重画（改过的标出来）
    if (this.mode === "recognize") {
      if (this.adapter.caps.layout === "jpwabc") this._refreshJpwDoc(text);
      const doc = this.adapter.caps.layout === "jpwabc" ? this._jpwDoc : this.currentScoreDoc();
      if (doc && this.visualSource()) this.syncView.buildIndex(doc); // `.musicxml` 没有代码区也要建：在谱面上照样能改
      this.omr.renderPages();
      return true;
    }
    if (this.mode === "mixed") {
      // `.musicxml`：原文（模型那一路改的、撤销回来的）变了就重读；索引同步建，谱面异步排
      if (this.docFormat === "musicxml") {
        if (this.mixed._mixedXmlText !== text && !this.mixed._setMixedXml(text)) return false;
        if (this.mixedDoc) this.syncView.buildIndex(this.mixedDoc);
        await this._renderMixedPages();
        return true;
      }
      if (this.adapter.caps.layout === "jpwabc") this._refreshJpwDoc(text); // 导出 MIDI 读它
      // 要在派生五线谱之前：按不按乐句断行（`phraseOn`）从原文读，派生时就要用
      this.lines._syncPhraseBase(text);
      if (!this.mixed._ensureMixedDoc()) return false;
      // 索引跟原文同步建（可视化编辑按它改原文），谱面元素等五线谱排完再绑（`_layoutStaff`）
      const src = this.adapter.caps.layout === "jpwabc" ? this._jpwDoc : this.currentScoreDoc();
      if (src && this.adapter.caps.textEditor) this.syncView.buildIndex(src);
      await this._renderMixedPages();
      return true;
    }
    const a = this.adapter;
    return a.reload ? a.reload(this, text) : this._reloadScoreDoc(a as ScoreDocAdapter, text);
  }

  /** 混排档下 `.jpwabc` 不走 `reloadJpwabc`，`_jpwDoc` 在这里跟上源文。 */
  private _refreshJpwDoc(text: string): void {
    try {
      const f = JpwFile.fromString(text);
      this._jpwDoc = f ? jpwToScoreDoc(f) : null;
    } catch {
      this._jpwDoc = null;
    }
  }

  /** 简谱视图此刻会排出的各行首音（和弦 id），五线谱自动铺排拿它当优选断点（`ProjectOptions.lineStarts`）。
   *  另造一个排版器按当前档与纸排一遍，不动屏幕上那个（混排档里屏幕上那个可能还是旧文本排的）。
   *  文本谱、MusicXML 与多声部的简谱档返回 null：那一路一行就是 `ScoreDoc` 里的一行，不用另给。 */
  jianpuLineStarts(): ReadonlySet<number> | null {
    try {
      let src: JianpuSource | null;
      if (this.adapter.caps.layout === "jpwabc") {
        const f = JpwFile.fromString(this.getText());
        src = f && this.jpwDoc ? { format: "jpwabc", doc: this.jpwDoc, breakDesc: f.getSection(LayoutSection)?.desc ?? null } : null;
      } else {
        src = this._jianpuSource();
      }
      const req = src && lineStartsRequest(src, this.layoutMode, (m) => this.style.styleOf(m));
      // 另一个排版器实例按当前档与纸排一遍，不动屏幕上那个
      return req ? jianpuLineStarts(this.painter.resources, req) : null;
    } catch (e) {
      console.warn("量简谱断行失败，按源文换行", e);
      return null;
    }
  }

  /** 版面状态：选中的自定义版面、各档当前排的版面名与实际排的那份（`layoutstate.ts`） */
  readonly layouts: LayoutState = new LayoutState(this);

  get customLayout(): string | null {
    return this.layouts.custom;
  }

  /** 选自定义版面（null = 回内置）：先切到它照的那一档，再重排 */
  async setCustomLayout(name: string | null): Promise<void> {
    const view = this.layouts.select(name);
    if (view && view !== this.views.viewMode) await this.views.setViewMode(view, true);
    else {
      await this.reload(this.getText());
      this.lines.syncLineModeToView();
    }
  }

  /** StyleStateHost：某一类档当前排的版面（名、选项、是不是自定义），样式按它分层 */
  layoutFor(kind: LayoutKind): { name: string; spec?: LayoutSpec; custom: boolean } {
    return this.layouts.layoutFor(kind);
  }

  /** MixedHost：五线谱 / 混排档当前排的版面名 */
  get staffLayoutName(): string {
    return this.layouts.staffName;
  }

  /** 五线谱 / 混排档按版面当硬断点排 */
  get staffLayoutHard(): boolean {
    return this.layouts.staffHard;
  }

  /** `.jpwabc` 当前源文的模型（与简谱排版器、导出同一份，元素 id 对得上）。 */
  get jpwDoc(): ScoreDoc | null {
    return this._jpwDoc;
  }

  /** 五线谱/混排档的纸（键取自 `PAPER_SIZES`），出厂 `STAFF_PAPER_DEFAULT`。 */
  get staffPaper(): string {
    return this.style.staffStyle().page.paper ?? STAFF_PAPER_DEFAULT;
  }

  /** 五线谱/混排档的纸，见 `StyleState.staffPage`。 */
  get staffPage(): { widthPt: number; heightPt: number | null; marginsPt?: number[]; override: boolean } {
    return this.style.staffPage;
  }

  /** `.jpwabc` 的重排：读入与索引同步做，排版异步（同 `_reloadScoreDoc`）。 */
  reloadJpwabc(text: string): Promise<boolean> {
    let f: JpwFile | null;
    try {
      f = JpwFile.fromString(text);
    } catch {
      return Promise.resolve(false);
    }
    if (!f) return Promise.resolve(false);
    let doc: ScoreDoc;
    try {
      doc = jpwToScoreDoc(f);
    } catch (e) {
      console.error("import failed", e);
      this._jpwDoc = null;
      return Promise.resolve(false);
    }
    this._jpwDoc = doc;
    if (!doc.songs[0]?.parts[0]) return Promise.resolve(false);
    this.lines._syncPhraseBase(text);

    const breakDesc = f.getSection(LayoutSection)?.desc ?? null;
    this._breakDesc = breakDesc; // 导出 PPTX 时另排一遍要用同一份分页描述
    this.syncView.buildIndex(doc);
    this.playback.refreshSpeedUi(); // 谱面 ♩= 随文本走，速度提示要跟着换（读 `_jpwDoc`）
    const req = jianpuPaintRequest({ format: "jpwabc", doc, breakDesc, docFor: this.layouts.docsFor(doc) }, this.layoutMode, this.style.styleOf(this.layoutMode))!;
    return this._layoutJianpu(req, (e) => console.error("layout failed", e));
  }

  /** 简谱两档排版并铺页、绑元素（索引已由调用方按这份文档建好）。被更新的请求取代或排版失败时为 false，失败交给 `onError`。 */
  private _layoutJianpu(req: SyncPaintRequest, onError: (e: unknown) => void): Promise<boolean> {
    return this._trackLayout((async () => {
      try {
        if ((await this.painter.load(req)) === "superseded") return false;
      } catch (e) {
        onError(e);
        return false;
      }
      this.pages.renderPages();
      this.syncView.bindEls();
      return true;
    })());
  }

  /** `scoredoc` 那一路（文本谱、123、ABC、jcx、jianpu-ly、MusicXML）的重排：解析 → 闸门 → 排版 → 报诊断。
   *  各格式的差异在适配器的 `reloadSpec`（`formats.ts`），排版都交给同一个旧简谱引擎。 */
  private async _reloadScoreDoc(adapter: ScoreDocAdapter, text: string): Promise<boolean> {
    const spec = adapter.reloadSpec;
    const what = spec.what();
    spec.before?.(this, text);
    let doc: ScoreDoc;
    try {
      doc = this.conv.withSingPreview(adapter.toScoreDoc(text));
    } catch (e) {
      console.error(`${what} 解析失败`, e);
      const error = e instanceof Error ? e.message : String(e);
      this.setStatus(spec.parseFailed?.(error) ?? t("status.parseFailed", { what, error }));
      return false;
    }
    const diagLabel = spec.diagLabel?.(doc) ?? what;
    const rejected = spec.reject(doc);
    if (rejected !== null) {
      if (spec.reportOnReject) this._reportDiagnostics(diagLabel, doc.diagnostics);
      this.setStatus(rejected);
      return false;
    }
    this._scoreDoc = { text, doc };
    this.lines._syncPhraseBase(text);
    // 只有文本谱的解析带方言（代码区标签要它），别的格式归 null
    this._fanqieDialect = (doc.fanqieDialect ?? (adapter.id === "fanqie" ? "tomato" : null)) as Dialect | null;
    const req = jianpuPaintRequest(this._jianpuSource(doc)!, this.layoutMode, this.style.styleOf(this.layoutMode));
    if (!req) {
      this.setStatus(t("status.noLines", { what }));
      return false;
    }
    this.syncView.buildIndex(doc);
    // 解析告警不拦排版，但要让用户看得见（谱面往往仍然是对的）；排版失败的话由失败提示盖过
    this._reportDiagnostics(diagLabel, doc.diagnostics);
    return this._layoutJianpu(req, (e) => {
      console.error(`${what}排版失败`, e);
      this.setStatus(t("status.layoutFailed", { what, error: (e instanceof Error ? e.message : String(e)) }));
    });
  }

  /** 简谱两档排的那份源（`.jpwabc` 是排版器那份模型）。没有文档时返回 null。 */
  _jianpuSource(doc = this.docFormat === "jpwabc" ? this._jpwDoc : this.currentScoreDoc()): JianpuSource | null {
    return doc ? { format: this.docFormat, doc, breakDesc: this._breakDesc, melodyPart: this.parts.melodyPart, lyricPart: this.parts.lyricPart, docFor: this.layouts.docsFor(doc), layoutName: { expanded: this.layouts.nameOf("expanded"), original: this.layouts.nameOf("original") } } : null;
  }

  /** 投影档的排版请求（导出 PPTX 在别的档另排一份用，`export.ts::pptxPainter`）。没有曲行时返回 null。 */
  expandedRequest(): SyncPaintRequest | null {
    const src = this._jianpuSource();
    if (!src || !hasLines(src.doc)) return null;
    return jianpuPaintRequest(src, "expanded", this.style.styleOf("expanded"));
  }

  /** 简谱档的排版请求（导出 PNG/PDF 在别的档——识别模式、混排——另排一份用，`export.ts::originalPainter`）。没有文档时返回 null。 */
  originalRequest(paged = false): SyncPaintRequest | null {
    const src = this._jianpuSource();
    return src ? jianpuPaintRequest(src, "original", this.style.styleOf("original", paged)) : null;
  }

  /** 简谱档的纸是不是长图（导出多给一张 PNG，PDF 另分页）。 */
  get jpLongImage(): boolean {
    return resolvePaper(this.style.styleOf("original").page) === null;
  }

  // ---- VisualHost（可视化编辑向 App 要的能力，见 `visual/controller.ts`）----
  get sync(): SyncIndex {
    return this.syncView.index;
  }

  visualEnabled(): boolean {
    // 识别核对：要有点选映射（123 / 文本谱产物）才认得出框对着哪个元素
    if (this.mode === "recognize") {
      // 五线谱识别的对照按识别 id 认框，原文是哪种格式都行（文本格式按旁表，`omrlinks.ts`）
      return ((this.adapter.caps.textEditor && this.omr.hits.hasMeta) || (this.visualSource() && this.omr.staff.staffResult !== null)) && this.syncView.index.size > 0;
    }
    return (this.mode === "jp" || this.mode === "mixed") && this.visualSource() && this.syncView.index.size > 0;
  }

  /** 这种格式能不能在谱面上改：有代码区的文本格式改原文，`.musicxml` 改模型（`modelops.ts`）。 */
  visualSource(): boolean {
    return this.adapter.caps.textEditor || this.docFormat === "musicxml";
  }

  modelEditing(): boolean {
    return this.docFormat === "musicxml";
  }

  freshModel(): ScoreDoc | null {
    try {
      return musicXmlFormat.toScoreDoc(this.getText());
    } catch (e) {
      console.error("MusicXML 读取失败", e);
      return null;
    }
  }

  writeModel(doc: ScoreDoc): string {
    return scoreDocToMusicXml(doc);
  }

  /** VisualHost：ABC / 123 借道改模型——原文读成 MusicXML 形状（`modelbridge.ts`）。 */
  get bridgeModel(): (() => ScoreDoc | null) | undefined {
    const fmt = this.docFormat;
    return isBridgeFormat(fmt) ? () => readBridgeModel(fmt, this.getText()) : undefined;
  }

  /** VisualHost：借道改完整份写回当前格式（123 / ABC 的写出端） */
  bridgeWrite(doc: ScoreDoc): string | null {
    return writeBridgeModel(this.docFormat === "abc" ? "abc" : "123", doc);
  }

  /** 谱面是哪一路画的：简谱（旧简谱引擎 / 原样文档）还是五线谱 / 混排。几何命中（减时线、附点）只有简谱那一路有。 */
  surfaceKind(): "jianpu" | "staff" | "recognize" {
    return this.mode === "mixed" ? "staff" : this.mode === "recognize" ? "recognize" : "jianpu";
  }

  /** 五线谱 / 混排：光标竖线的高度取这个音所在系统的谱表带；简谱那一路为 null（按元素框）。 */
  caretBand(entry: SyncEntry): { svg: SVGSVGElement; y: number; h: number } | null {
    if (this.mode === "recognize") return this.omr.hits.rowBand(entry.id);
    if (this.mode !== "mixed") return null;
    const m = this.syncView.mixedIds(entry.id)[0];
    return m === undefined ? null : this.painter.staffBand(m);
  }

  editDialect(): EditDialect | null {
    return this.adapter.editDialect ?? null;
  }

  syncDoc(): ScoreDoc | null {
    return this.syncView.doc;
  }

  scoreKindNow(): ScoreKind {
    return this.scoreKind.peek();
  }

  togglePlay(): void {
    void this.playback.toggle();
  }

  playbackBusy(): boolean {
    return this.playback.busy;
  }

  syncFresh(): boolean {
    return this.syncView.fresh();
  }

  /** 马上按当前原文重排（撤掉防抖）。索引在返回前已跟上；Promise 在谱面铺好后落定。 */
  async reloadNow(): Promise<void> {
    clearTimeout(this.debounceTimer);
    this.debounceTimer = undefined;
    await this.reload(this.getText());
  }

  entryAtTarget(target: EventTarget | null): SyncEntry | null {
    return this.syncView.entryAt(target);
  }

  /** Alt+点原图补音交给识别会话（`OmrController.staffInsertAt`） */
  staffInsertAt(ev: MouseEvent, fallback: () => void): boolean {
    return this.omr.staff.staffInsertAt(ev, fallback);
  }

  /** Alt+点原图补漏识：点的位置落在哪两个音之间（`OmrController.sourcePoint`） */
  sourcePoint(ev: MouseEvent): ReturnType<OmrController["sourcePoint"]> {
    return this.omr.hits.sourcePoint(ev);
  }

  /** 对照原图时的待检查清单（`OmrReview`） */
  review(): { step(dir: 1 | -1): void; confirm(): void; flipStyle(): void } | null {
    const { review, sideView } = this.omr;
    if (!review.active) return null;
    return { step: (d) => review.step(d), confirm: () => review.confirm(), flipStyle: () => sideView.flipStyle() };
  }

  beatConfirmed(i: BeatIssue): boolean {
    return this.omr.review.beatConfirmed(i);
  }

  reviewChanged(): void {
    this.files.syncDirty();
    this.files._scheduleDraft();
  }

  // ---- OmrHost：核对视图里的可视化编辑 ----
  playbackActive(): boolean {
    return this.playback.active;
  }

  visualClick(ev: MouseEvent): void {
    const target = hitThroughOverlay(ev);
    const entry = this.syncView.entryAt(target);
    if (this.syncView.clicking(() => this.visual.pointer.handleClick(ev, entry))) return;
    if (entry) this.syncView.scoreToCursor(entry);
  }

  visualDblClick(ev: MouseEvent): void {
    this.visual.pointer.handleDoubleClick(ev, this.syncView.entryAt(hitThroughOverlay(ev)));
  }

  recognizeRendered(): void {
    // 五线谱的核对视图是异步画的：画的途中原文又改过，索引已经落后，等跟上来的那次重画再绑
    if (this.mode === "recognize" && this.visualSource() && this.syncView.doc && this.syncView.fresh()) this.syncView.bindEls();
  }

  // 「这个元素画在哪」：SyncView 按当前谱面（简谱 / 五线谱 / 识别核对）取
  entryEl(entry: SyncEntry): SVGGraphicsElement | null {
    return this.syncView.entryEl(entry);
  }
  entryCopies(entry: SyncEntry): SVGGraphicsElement[] {
    return this.syncView.copies(entry);
  }
  pickSpot(el: Element): void {
    this.syncView.pickSpot(el);
  }
  noteEl(id: ElementId): SVGGraphicsElement | null {
    return this.syncView.noteEl(id);
  }
  chordEls(id: ElementId): SVGGraphicsElement[] {
    return this.syncView.chordEls(id);
  }
  augDotEls(id: ElementId): SVGGraphicsElement[] {
    return this.syncView.augDotEls(id);
  }
  barlineEl(entry: SyncEntry): SVGGraphicsElement | null {
    return this.syncView.barlineEl(entry);
  }
  sustainEl(entry: SyncEntry): SVGGraphicsElement | null {
    return this.syncView.sustainEl(entry);
  }
  slurEl(entry: SyncEntry): SVGGraphicsElement | null {
    return this.syncView.slurEl(entry);
  }
  inlineSustainEls(id: ElementId): SVGGraphicsElement[] {
    return this.syncView.inlineSustainEls(id);
  }
  textEls(entry: SyncEntry): SVGGraphicsElement[] {
    return this.syncView.textEls(entry);
  }

  // ---- 下面三个供脚本化测试（`window.__app`，见 scripts/sync-check.mjs）----
  syncEntries(): Array<{ from: number; to: number; verse: number | null }> {
    return this.syncView.entries();
  }
  syncElAt(from: number, verse: number | null): SVGGraphicsElement | null {
    return this.syncView.elAt(from, verse);
  }
  syncEntryOfEl(el: Element): { from: number; to: number; verse: number | null } | null {
    return this.syncView.entryOfEl(el);
  }

  /** 解析诊断 → 状态栏。不拦排版：谱面往往仍然是对的，但要让用户看得见。 */
  private _reportDiagnostics(
    what: string,
    diags: readonly Diagnostic[],
  ): void {
    this.setStatus(
      diags.length === 0
        ? ""
        : t("status.diagnostics", { what, n: diags.length, line: diags[0]!.source.line + 1, message: diagText(diags[0]!) }),
    );
  }

  /** 文本谱版面切换（原版 / PPT）。 */
  setOriginalProfile(profile: "print" | "slide"): Promise<void> {
    if (this.originalProfile === profile) return this.whenIdle();
    this.originalProfile = profile;
    this._applyPageBg(); // 同 setJpProfile：配色两档各记各的，纸底那层不经排版器
    this.saveSettings();
    if (this.adapter.profileKnob === "original") void this.reload(this.getText());
    return this.whenIdle();
  }

  /** 当前档下切「投影」/「简谱」该做什么——按文档格式分派：文本谱换整套 metrics
   *  （print/slide），简谱只换笔画常量（normal/pptx）。 */
  setProfile(slide: boolean): Promise<void> {
    if (this.adapter.profileKnob === "original") return this.setOriginalProfile(slide ? "slide" : "print");
    return this.setJpProfile(slide ? "pptx" : "normal");
  }

  /** 当前是哪一种排版输出（原样文档布局那几种格式看 originalProfile，简谱看 jpProfile——那两个只是引擎内部的尺寸档名）。 */
  get layoutMode(): JianpuLayoutMode {
    const slide =
      this.adapter.profileKnob === "original" ? this.originalProfile === "slide" : this.jpProfile === "pptx";
    return slide ? "expanded" : "original";
  }

  /** 当前文档的 `ScoreDoc`（文本谱/123/ABC；排版器、引擎输入、同步索引共用同一份对象）。 */
  currentScoreDoc(): ScoreDoc | null {
    const toScoreDoc = this.adapter.toScoreDoc;
    if (!toScoreDoc) return null;
    const text = this.getText();
    if (this._scoreDoc?.text === text) return this._scoreDoc.doc;
    try {
      const doc = this.conv.withSingPreview(toScoreDoc(text));
      this._scoreDoc = { text, doc };
      return doc;
    } catch {
      return null;
    }
  }

  /** 当前文本谱的排版器（播放高亮 / 导出用）。 */
  /** 见 `_breakDesc`。 */
  get breakDesc(): string | null {
    return this._breakDesc;
  }

  /** 当前源格式的适配器（高亮 / 编解码 / 标签 / 档位旋钮 / 能力位全走它）。 */
  get adapter(): FormatAdapter {
    return formatOf(this.docFormat);
  }

  // ---------------- FormatHost ----------------
  /** FormatHost：文本谱方言短名，供代码区标签用。 */
  get fanqieDialectName(): string | null {
    return this._fanqieDialect === null ? null : t(`fmt.short.${this._fanqieDialect}`);
  }

  /** 当前文本谱的方言（非文本谱为 null）。 */
  get fanqieDialect(): Dialect | null {
    return this.docFormat === "fanqie" ? this._fanqieDialect : null;
  }

  /** FormatHost：谱面排版器认得的标题。 */
  get painterTitle(): string {
    return this.painter.title;
  }

  /** 切换编辑的源格式：换高亮、清掉另一路的状态。 */
  _setDocFormat(format: DocFormatId): void {
    if (this.docFormat === format) return;
    this.docFormat = format;
    this.conv.dropSingPreview(); // 演唱顺序只在 123 里预览，没应用的不带到别的格式
    this.view.dispatch({
      effects: this._highlightCompartment.reconfigure(this.adapter.highlighter),
    });
    this.mixed._dropMixedDoc(); // 换了格式，五线谱/混排的模型由新格式重新派生（`.musicxml` 由调用方随后读入）
    if (this.adapter.caps.layout === "scoredoc" && this.adapter.caps.textEditor) {
      // 乐句重排各格式各有写回原文的办法（`formats.ts::relayoutText`），可用性由各自的 reload 定。
      this.lines._disablePhrase();
    } else {
      this._fanqieDialect = null;
      this._scoreDoc = null;
      }
    if (this.mode === "mixed") this._syncMixedReadOnly(); // 混排档里换格式：只读随格式走
  }

  setStatus(s: string): void {
    this.statusText.value = s;
  }

  /** 当前状态栏文本。 */
  get status(): string {
    return this.statusText.peek();
  }
  // ---------------- playback（控制器在 editor/playback.ts，这里只留与谱面相关的部分） ----------------
  /** PlaybackHost：三个预览模式都能试听（识别核对播的也是代码区那份，高亮落在识别框上）。 */
  get canPlay(): boolean {
    return this.mode === "jp" || this.mode === "mixed" || this.mode === "recognize";
  }

  /** PlaybackHost：当前该播的谱，由 ScoreDoc 拼。试听与导出 MIDI 都读它。
   *  MusicXML 形状（`.musicxml`、ABC 回落）带全部声部、voice 与力度；简谱形状（文本谱/123/ABC/`.jpwabc`）
   *  **不论屏幕在哪一档都按投影档的口径**（`forExpanded`：带歌词的声部当主旋律、同号歌词顺延）——
   *  唱几遍、每遍唱哪段词不随视图变，导出的 MIDI 在哪一档导都一样。 */
  playable(): PlaySource | null {
    const staff = this.mode === "mixed";
    const jpw = !staff && this.adapter.caps.layout === "jpwabc";
    const doc = this._playDoc();
    if (!doc) return null;
    const c = this._playCache;
    if (c && c.doc === doc) return c.src;
    let src: PlaySource | null = null;
    try {
      src = playSourceOf(doc, 0, staff || jpw ? {} : { forExpanded: true });
    } catch (e) {
      console.error("试听输入拼不出", e);
    }
    this._playCache = { doc, src };
    return src;
  }

  /** 试听读的那份模型。五线谱 / 混排播画出来的那份（`mixedDoc`），元素 id 与五线谱上的和弦组对得上 */
  private _playDoc(): ScoreDoc | null {
    if (this.mode === "mixed") return this.mixedDoc;
    return this.adapter.caps.layout === "jpwabc" ? this._jpwDoc : this.currentScoreDoc();
  }

  /** PlaybackHost：循环段——谱面上选中的第一个到最后一个音（可视化编辑的选区；五线谱 / 混排换成画出来那份的 id）。没有选区为 null。 */
  loopPoints(): { first: PlayPoint; last: PlayPoint } | null {
    const ids = this.visual.selectedNoteIds();
    if (!ids.length) return null;
    return { first: { id: this._playIdOf(ids[0]!), pass: 1 }, last: { id: this._playIdOf(ids[ids.length - 1]!), pass: 1 } };
  }

  /** 索引里的音 id → 试听那份谱里的 id（五线谱 / 混排播的是画出来那份 `mixedDoc`）。 */
  _playIdOf(id: ElementId): ElementId {
    return this.mode === "mixed" ? this.mixed._srcToMixed.get(id)?.[0] ?? id : id;
  }

  /** PlaybackHost：用户在谱面上点了某个音就从那儿起播；没点过就从可视化编辑选区的第一个音起播
   *  （键盘选的、切档后留下的选区也算——选区在代码区，跨档本来就在）。 */
  startPoint(): PlayPoint | undefined {
    const id = this.pages._selectedId;
    if (id !== null) return { id, pass: this.pages._selectedVerse };
    const sel = this.visual.selectedNoteIds()[0];
    return sel === undefined ? undefined : { id: this._playIdOf(sel), pass: 1 };
  }

  /** 换了一份文档（打开、导入、识别落地、转格式）：弱起重新认、简谱旋律回到第一声部、静音独奏作废。 */
  _documentLoaded(): void {
    dismiss("doc"); // 说的是上一份文档的提示条
    this.conv.dropSingPreview();
    this.syncView.spot = null; // 上一份文档里的那一处
    this.visual.documentLoaded();
    this.parts.melodyPart = 0;
    this.parts.lyricPart = null;
    this.parts.hiddenParts.clear();
    this.playback.resetMix();
  }

  /** 整份原文换成 `next`（只放前后不同的那一段进代码区，撤销照常），马上重排。没变返回 false。 */
  replaceText(next: string, userEvent = "input"): boolean {
    const text = this.getText();
    if (next === text) return false;
    this.view.dispatch({ changes: diffRegion(text, next), userEvent });
    void this.reloadNow();
    return true;
  }

  /** 停止试听。四处铺页前都要调，故留一个短名字在 App 上。 */
  stopPlayback(): void {
    this.playback.stop();
  }

  /** 代码区现在看得见（左栏开着「源码」，且这种格式有代码区）。左栏按钮与外壳布局按它 */
  codeVisible(): boolean {
    return this.task.panel.value === "code" && this.task.board.value === "edit" && this.hasCodePane() && this.omr.run.failed.value === null;
  }

  /** OmrHost：现在有没有代码区（`.musicxml` 没有）。 */
  hasCodePane(): boolean {
    return this.adapter.caps.textEditor;
  }

  /** FormatHost：五线谱/混排那份跟上 MusicXML 原文。打开/落地时已按这份原文读过，原文没变就不再读。 */
  syncMixedXml(text: string): void {
    if (!this.mixed.mixedDoc || this.mixed._mixedXmlText !== text) this.mixed._setMixedXml(text);
  }

  /** 简繁转换用的解析：`.jpwabc` 走 `jpwToScoreDoc`，其余用格式自己的 `toScoreDoc`。 */
  _hanParser(): ((text: string) => ScoreDoc) | null {
    if (this.docFormat !== "jpwabc") return this.adapter.toScoreDoc ?? null;
    return (text) => {
      const f = JpwFile.fromString(text);
      if (!f) throw new Error("jpwabc 解析失败");
      return jpwToScoreDoc(f);
    };
  }

  _tryParse(parse: (text: string) => ScoreDoc, text: string): ScoreDoc | null {
    try {
      return parse(text);
    } catch {
      return null;
    }
  }

  /** 混排排版器（导出 PDF/PNG 要）。没进过混排预览就是 null。
   *  以前导出侧靠 `app["_mixedPainter"]` 索引签名绕过 private——字段一改名，编译期静默
   *  通过、运行期直接 return，「导出 PDF 点了没反应」且无报错。 */
  get mixedPainter(): ScorePainter | null {
    return this.mode === "mixed" && this.painter.renderer === "staff" ? this.painter : null;
  }

  /** OmrHost：点中识别框 → 起播点 / 播放中跳过去。 */
  seekPlayback(point: PlayPoint): void {
    this.playback.seekTo(point);
  }

  /**
   * 换成某种源格式的文本（`OmrHost` / `FileSwitchHost`）：识别产物落地、代码区格式下拉切格式都走这里。
   * 丢掉混排底本、切 docFormat、设文件路径，再设文本（在五线谱/混排档就留在那档）。
   * 切回 `.musicxml` 原文时照打开 `.musicxml` 那样落地（无代码区）；从 `.musicxml` 转出来的回简谱档看代码区对应的谱面。
   */
  adoptText(format: DocFormatId, text: string, filePath: string | null): void {
    // 五线谱识别会话：识别 id 从换之前那份按拍点、音高带过去（原图对照在任何格式下都认得框，`omrlinks.ts`）
    const carry = this.omr.beforeAdoptText();
    this._adoptText(format, format === "musicxml" ? this.omr.staff.stampStaffXml(text, carry, (x) => musicXmlFormat.toScoreDoc(x)) : text, filePath);
    this.omr.afterAdoptText(carry);
  }

  private _adoptText(format: DocFormatId, text: string, filePath: string | null): void {
    this._documentLoaded();
    if (format === "musicxml") {
      this._setDocFormat("musicxml");
      this.filePath = filePath;
      if (!this.mixed._setMixedXml(text)) return;
      this.views._setMixedAvailable(true);
      this.setText(text);
      if (this.mode === "mixed") void this._renderMixedPages();
      return;
    }
    this.mixed._dropMixedDoc();
    // 五线谱/混排档、原图对照里换成文本格式就留在那档（钢琴谱、合唱谱转到简谱档没法看）
    if (format === "jpwabc") this.lines._disablePhrase();
    this._setDocFormat(format);
    this.filePath = filePath;
    this.setText(text);
  }

  /** 预览模式切换的**唯一**入口：退出当前模式的副作用 + 进入新模式的副作用。
   *
   *  以前这三连（`mode = …` / `_setMixedLayout` / 按钮同步）在五处各写一遍，
   *  漏一处就出「按钮亮着但布局是另一个模式」。识别模式的那套布局由 OmrController 自己接管
   *  （omrctl.ts::setLayout），这里只管 mode 与混排布局。 */
  _setMode(next: "jp" | "mixed" | "recognize"): void {
    if (this.mode === next) return;
    if (this.mode === "recognize") this.omr.leaveLayout();
    if (this.mode === "mixed") this.views._setMixedLayout(false);
    // 两边的元素 id 各编各的（五线谱那份是读回来的 `mixedDoc`），选中的音不能带过去当起播点
    this.pages.deselectStaff();
    this.pages.deselect();
    this.mode = next;
    if (next === "mixed") this.views._setMixedLayout(true);
  }

  _syncMixedReadOnly(mixed = this.mode === "mixed"): void {
    // `.musicxml` 的代码区本来就收起（`no-code`），不设只读：模型那一路的撤销重做要经它的 history（只读时 `undo` 直接拒绝）
    const ro = mixed && !this.adapter.caps.textEditor && this.docFormat !== "musicxml";
    this.view.dispatch({
      effects: this._readOnlyCompartment.reconfigure(EditorState.readOnly.of(ro)),
    });
  }

  /** 界面语言变了：各控件里由代码写的文字重出（静态 DOM 由 `applyI18n` 刷）。 */
  relabel(): void {
    this.visual.relabel();
    this.setStatus("");
  }

  /** 源码栏上的格式名（没有可切的格式时显示它）。 */
  formatLabel(): string {
    void this.revision.value;
    return this.adapter.label(this);
  }

  _renderMixedPages(): Promise<void> {
    return this._trackLayout(this._layoutStaff());
  }

  /** 记下在途的排版（`whenIdle` 等它），原样返回。 */
  private _trackLayout<T>(job: Promise<T>): Promise<T> {
    this._pendingLayout = job;
    void job.finally(() => {
      if (this._pendingLayout === job) this._pendingLayout = null;
    }).catch(() => undefined);
    return job;
  }

  /** 五线谱/混排档的排版请求（屏幕铺页与识别模式下导出 PNG/PDF 共用）。不给 `doc` 就取混排底本、剔掉藏起来的声部；没有底本返回 null。 */
  /** 五线谱 / 混排的排版请求。`paged`：选的是长图也照出厂纸（同宽）分页（导出 PDF）。 */
  staffRequest(paged = false): StaffPaintRequest | null {
    const doc = this.mixedDoc && visibleStaffDoc(this.mixedDoc, this.parts.hiddenParts);
    if (!doc) return null;
    return staffPaintRequest(doc, {
      jianpuLayer: this.mixedShowJianpuLayer,
      style: this.style.staffStyle(),
      page: paged && this.staffPage.heightPt === null ? { ...this.staffPage, heightPt: PAPER_SIZES[STAFF_PAPER_DEFAULT]![1] } : this.staffPage,
      hideBarNumber: this.mixedHideBarNumber,
      hiddenParts: this.parts.hiddenParts,
      melodyPart: this.parts.melodyPart,
      sourceBreaks: (this.docFormat === "abc" && !this.lines.phraseOn) || this.staffLayoutHard,
    });
  }

  private async _layoutStaff(): Promise<void> {
    const req = this.staffRequest();
    if (!req) {
      this.pages._renderPagesWith(0, () => { throw new Error("没有五线谱页"); }, { resetPageIndex: true });
      return;
    }
    const outcome = await this.painter.load(req);
    // 排的时候又来了新请求（快速切档、改设置）：这份作废，由新的那份铺页
    if (outcome === "superseded" || this.mode !== "mixed") return;
    const painter = this.painter;
    this.playback.stop(); // 重排作废了和弦组与播放线；进度条总长跟着新谱
    this.pages._renderPagesWith(painter.pageCount, (i) => painter.renderPage(i), {
      // Portrait paper sized from the MusicXML page dimensions.
      // **纸宽不在这里给**：简谱/五线谱/混排共用 `--score-page-max`（styles.css）。
      // 这里原先单独写 620px，切到混排纸就窄了三分之一。
      aspectRatio: (i) => {
        const { w, h } = painter.pageSize(i);
        return `${w} / ${h}`;
      },
      onPage: (svg) => {
        svg.style.width = "100%";
        svg.style.display = "block";
        svg.addEventListener("click", (ev) => this.pages._onStaffClick(ev));
        svg.addEventListener("dblclick", (ev) => this.pages._onSyncDblClick(ev));
      },
      resetPageIndex: true,
    });
    // 代码区光标所在的音在新画的五线谱上描出来；可视化编辑的叠加层跟着重画
    if (this.visualSource() && this.syncView.doc) this.syncView.bindEls();
    else this.syncView.cursorToScore();
  }

  /** 等在途的排版落定、谱面铺好、元素绑好（索引在 `reload` 返回前就已跟上原文）。无头校验脚本与要读谱面元素的动作用。
   *  打字后还在防抖的那一遍不等 200 ms，当即排。 */
  async whenIdle(): Promise<void> {
    if (this.debounceTimer !== undefined) {
      clearTimeout(this.debounceTimer);
      this.debounceTimer = undefined;
      void this.reload(this.getText());
    }
    while (this._pendingLayout) await this._pendingLayout.catch(() => undefined);
  }

  // ---------------- 文件会话（`filesession.ts`）：打开 / 保存 / 草稿 / 未保存保护，这里只留转发 ----------------
  readonly files: FileSession = new FileSession(this);
  rememberLastFile(path: string): void { this.files.rememberLastFile(path); }
  tryRestoreLastFile(): Promise<boolean> { return this.files.tryRestoreLastFile(); }
  openFile(): Promise<boolean> { return this.files.openFile(); }
  saveFile(): Promise<boolean> { return this.files.saveFile(); }
  saveFileAs(): Promise<boolean> { return this.files.saveFileAs(); }
  saveAsFormat(target: ConvertTarget): Promise<void> { return this.files.saveAsFormat(target); }
  saveAsGp(target: GpTarget): Promise<void> { return this.files.saveAsGp(target); }
  isDirty(): boolean { return this.files.isDirty(); }
  confirmReplace(closing = false): Promise<boolean> { return this.files.confirmReplace(closing); }
  markClean(): void { this.files.markClean(); }
  saveProject(asNew: boolean): Promise<boolean> { return this.files.saveProject(asNew); }
  /** FileHost：存到 XML 路径上时写的那份 MusicXML。 */
  musicXmlForSave(): Promise<string> { return buildMusicXml(this); }

  /** 当前文档的 `ScoreDoc`（存盘、转格式、能力表与丢失清单要用；不带没应用的演唱顺序预览）。拿不到就返回 null。 */
  scoreDoc(): ScoreDoc | null {
    const plain = this.conv.docWithoutPreview();
    if (plain !== undefined) return plain;
    const text = this.getText();
    try {
      if (this.adapter.caps.layout === "scoredoc") return this.currentScoreDoc();
      const f = JpwFile.fromString(text);
      return f ? jpwToScoreDoc(f) : null;
    } catch {
      return null;
    }
  }

  /** 当前文档的标题（取法因格式而异，见适配器的 `title`）。 */
  documentTitle(): string {
    return this.adapter.title(this);
  }

  /** Load dropped file content (already decoded). */
  loadText(text: string, path: string | null): void {
    this._documentLoaded();
    this.formats.use(null);
    this.filePath = path;
    this.setText(text);
  }

  /** Set LinesPerPage in the document's .Layout section (empty string clears it). */
  setLinesPerPage(value: string): void {
    this.setText(upsertLayoutLines(this.getText(), value));
  }

  /** Current LinesPerPage value from the document, if any. */
  getLinesPerPage(): string {
    const f = JpwFile.fromString(this.getText());
    return f?.getSection(LayoutSection)?.linesPerPage?.trim() ?? "";
  }

  // 分行：照原谱 / 按乐句 / 每行 N 小节
  get phraseOn(): boolean { return this.lines.phraseOn; }
  setLineMode(mode: LineMode, n?: number): void { this.lines.setLineMode(mode, n); }
  layoutBreak(op: "line" | "page" | "back" | "forward", all: boolean, ids: readonly ElementId[], caret: number | null): boolean { return this.lines.layoutBreak(op, all, ids, caret); }
  layoutBreakMarks(): LayoutBreakMarks | null { return this.lines.layoutBreakMarks(); }
  removeLayoutBreak(m: LayoutBreakMark): void { this.lines.removeLayoutBreak(m); }
  phraseMeasureFor(view: JianpuLayoutMode): FitMeasure | null { return this.lines.phraseMeasureFor(view); }

  // 档位：投影 / 简谱 / 五线谱 / 混排与自定义版面
  get viewMode(): ViewMode { return this.views.viewMode; }
  setViewMode(mode: ViewMode, keepLayout?: boolean): Promise<void> { return this.views.setViewMode(mode, keepLayout); }
  _setMixedAvailable(available: boolean): void { this.views._setMixedAvailable(available); }
  setRecognizeMode(on: boolean): void { this.views.setRecognizeMode(on); }

  // 打开、导入与格式转换
  importBytes(bytes: Uint8Array, name: string): Promise<void> { return this.importer.importBytes(bytes, name); }
  openInEditFormat(): string { return this.importer.openInEditFormat(); }
  viaCurrentFormat(doc: ScoreDoc): ScoreDoc | null { return this.importer.viaCurrentFormat(doc); }
  openSourceView(): Promise<void> { return this.importer.openSourceView(); }
  importOmrDoc(doc: ScoreDoc, text: string): void { this.importer.importOmrDoc(doc, text); }
  adoptStaffXml(xml: string, rebuild?: boolean): boolean { return this.importer.adoptStaffXml(xml, rebuild); }
  editScoreDoc(mutate: (doc: ScoreDoc) => void): boolean { return this.importer.editScoreDoc(mutate); }
  convertToTextDoc(target: ConvertTarget): Promise<void> { return this.importer.convertToTextDoc(target); }
  convertTo(target: ConvertTarget): string | null { return this.importer.convertTo(target); }
  openProject(bytes: Uint8Array, name: string, opts?: { draft?: boolean }): Promise<boolean> { return this.importer.openProject(bytes, name, opts); }
  openConverted(bytes: Uint8Array, path: string): Promise<boolean> { return this.importer.openConverted(bytes, path); }

  // 铺页、翻页与点选
  get pageEls(): HTMLElement[] { return this.pages.pageEls; }
  set pageEls(v: HTMLElement[]) { this.pages.pageEls = v; }
  get pageIndex(): number { return this.pages.pageIndex; }
  set pageIndex(v: number) { this.pages.pageIndex = v; }
  renderPagesWith(count: number, svgOf: (i: number) => SVGSVGElement, opts?: Parameters<PageView["_renderPagesWith"]>[2]): void { this.pages.renderPagesWith(count, svgOf, opts); }
  clearPages(): void { this.pages.clearPages(); }
  selectNote(id: ElementId): void { this.pages.selectNote(id); }
  highlightPlaying(id: ElementId | null, pass: number, occ?: number): void { this.pages.highlightPlaying(id, pass, occ); }

  // 声部：显示、歌词归属、试听旋律、增删改
  get partCount(): number { return this.parts.partCount; }
  get melodyPart(): number { return this.parts.melodyPart; }
  set melodyPart(v: number) { this.parts.melodyPart = v; }
  partsDoc(): ScoreDoc | null { return this.parts.partsDoc(); }
}

/** Insert/update/remove `LinesPerPage = N` within a `.Layout` section. */
function upsertLayoutLines(doc: string, value: string): string {
  const lines = doc.split("\n");
  const isSection = (l: string) => l.startsWith(".");
  let layoutAt = lines.findIndex((l) => l.trim().toLowerCase() === ".layout");

  if (layoutAt < 0) {
    if (!value) return doc;
    const block = lines[lines.length - 1] === "" ? "" : "\n";
    return doc + `${block}.Layout\nLinesPerPage = ${value}\n`;
  }
  // find section body bounds
  let end = layoutAt + 1;
  while (end < lines.length && !isSection(lines[end])) end++;
  let lpIdx = -1;
  for (let i = layoutAt + 1; i < end; i++) {
    if (lines[i].toLowerCase().includes("linesperpage")) lpIdx = i;
  }
  if (!value) {
    if (lpIdx >= 0) lines.splice(lpIdx, 1);
    return lines.join("\n");
  }
  if (lpIdx >= 0) lines[lpIdx] = `LinesPerPage = ${value}`;
  else lines.splice(layoutAt + 1, 0, `LinesPerPage = ${value}`);
  return lines.join("\n");
}

/** 把识别映射的所有代码区间经 CodeMirror 变更集迁移到新文档位置（保持编辑后点选仍准）。 */
function mapMeta(meta: JpwMeta, ch: { mapPos(pos: number, assoc?: number): number }): JpwMeta {
  const mr = (r: JpwRange): JpwRange => ({ from: ch.mapPos(r.from, 1), to: ch.mapPos(r.to, -1) });
  return {
    noteRanges: meta.noteRanges.map(mr),
    lyricRanges: meta.lyricRanges.map((m) => {
      const nm = new Map<number, JpwRange>();
      for (const [k, v] of m) nm.set(k, mr(v));
      return nm;
    }),
    titleRange: meta.titleRange ? mr(meta.titleRange) : undefined,
    authorRanges: meta.authorRanges.map((a) => ({ text: a.text, range: mr(a.range) })),
  };
}

export { type LineMode } from "./linemode";
export { type SingPreview } from "./textconv";
