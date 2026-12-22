// 简谱 OMR 的编辑器侧控制器：识别 → 出文本 → 叠加核对视图 → 点选定位。
//
// 从 App 里整体切出来的一块。它自己拿着识别产物（二值图 / RecognizedScore / 代码区间映射 /
// 输出格式）与那几个工具条控件，只通过下面的 OmrHost 向 App 要能力——**故意把这个接口
// 列全**：它就是「识别这摊事到底依赖编辑器多少东西」的清单，越短越好，加东西前先想想。
//
// 识别产物的关键性质：`RecognizedScore` 与输出格式无关，留在内存里；换格式只重走
// omr/emit.ts 的 emitter，绝不重跑识别。输出格式的下拉与打开文件后切格式是同一个
// （`formatswitch.ts`），这里作为它的一种来源（`FormatSource`）。
import { recognizedBeatIssues } from "../omr/beats";
import { beatTag } from "../model/beatcheck";
import { EditorView } from "@codemirror/view";
import { renderRecognitionSvg, OMR_EMITTERS, DEFAULT_OMR_FORMAT, isOmrFormat, omrEmitter, type OmrFormat, type RecogView } from "../omr";
import type { Binary, JpwMeta, RecognizedScore } from "../omr";
import type { ElementId, ScoreDoc } from "../model/doc";
import type { PlayPoint } from "./player";
import type { SyncEntry } from "./sync";
import type { DocFormatId } from "./formats";
import { confirmDiscardEdits, type FormatOption, type FormatSource, type FormatSwitch } from "./formatswitch";
import { reprojectRecognized, type Reprojected } from "../omr/reproject";
import { doubtItems } from "../omr/overlay";
import type { ProjectKind, ProjectSnapshot } from "./omrproject";
import { t } from "../i18n";
import { COMPARE_VALUES, type CompareValue } from "./comparemode";
import type { StaffReviewResult } from "../omr/review";
import { carryIds, StaffLinks, xmlShape, type StaffView } from "./omrlinks";
import { type OmrDocHandle, type PageBinary } from "../omrrust/engine";
import { OmrRun, type RecogInput } from "./omrrun";
import { OmrSide } from "./omrcompare";
import { OmrDoubts } from "./omrdoubts";
import { OmrLlm, llmSettingsOf } from "./omrllm";
import { OmrStaff } from "./omrstaff";
import { OmrHits } from "./omrhits";


/** OmrController 向编辑器要的全部能力。 */
export interface OmrHost {
  /** 当前预览模式。识别模式期间为 "recognize"。 */
  readonly mode: "jp" | "mixed" | "recognize";
  /** 编辑器里的 CodeMirror 视图（点选定位要用）。 */
  readonly view: EditorView;

  getText(): string;
  setText(text: string): void;
  setStatus(text: string): void;
  /** 当前状态栏文本 */
  readonly status: string;
  /** 当前文档的源格式（识别项目存它） */
  readonly docFormat: DocFormatId;
  saveSettings(): void;
  stopPlayback(): void;
  /** 点中识别框：停止中记为起播点，播放中跳过去。 */
  seekPlayback(point: PlayPoint): void;
  /** 正在试听（播放或暂停中）：点音符让给跳播 */
  playbackActive(): boolean;
  /** 当前文本解析出的模型（试听播的就是它；播放高亮按它的元素 id 找识别框）。 */
  currentScoreDoc(): ScoreDoc | null;
  /** 重新解析并排版（退出识别模式时回到排版稿）。 */
  reload(text: string): Promise<boolean>;
  /**
   * 五线谱识别产物落地：与打开 `.musicxml` 同一个模式（无代码区），默认进**混排视图**。
   * 不走 `importOmrDoc`：五线谱的和弦、多声部、slur 在 `.jpwabc` 与旧简谱引擎里装不下。
   * 返回 false 表示简谱那一侧转不出来（不影响混排预览）。
   */
  adoptStaffXml(xml: string, rebuild?: boolean): boolean;
  /** 把一份模型过一遍当前源格式（写出再读回）：五线谱对照在文本格式下按同一口径比「改过」。读不出返回 null */
  viaCurrentFormat(doc: ScoreDoc): ScoreDoc | null;
  /** 现在有没有代码区（`.musicxml` 没有）：「源码」复选框按它显示勾没勾。 */
  hasCodePane(): boolean;
  /** 没有代码区时勾「源码」：转成默认编辑格式（`App.openSourceView`）。 */
  openSourceView(): Promise<void>;
  /** MusicXML 落地后转成设置里的默认编辑格式（缺省 ABC，装不下改用建议的；`App.openInEditFormat`）。返回状态栏的说明 */
  openInEditFormat(): string;
  /** 简谱识别产物落地：识别直出的模型与它写成的 123 核对文本。 */
  importOmrDoc(doc: ScoreDoc, text: string): void;
  /** 识别产物有无变了：同步排版档按钮（简谱识别期间不露「五线谱」「混排」两档）。 */
  syncViewModes(): void;
  /** 切排版档（投影 / 简谱 / 五线谱 / 混排），`App.setViewMode` */
  setViewMode(mode: "expanded" | "original" | "staff" | "mixed"): Promise<void>;

  /** 清空 #score-pane 与翻页状态（各预览铺页前都要做）。 */
  clearPages(): void;
  /** 铺页（见 App._renderPagesWith）。 */
  renderPagesWith(
    count: number,
    svgOf: (i: number) => SVGSVGElement,
    opts?: {
      aspectRatio?: (i: number) => string;
      position?: string;
      onPage?: (svg: SVGSVGElement, wrap: HTMLDivElement, i: number) => void;
      resetPageIndex?: boolean;
    },
  ): void;

  /** 进入/退出识别模式（改 mode、退混排布局、停播放）。 */
  setRecognizeMode(on: boolean): void;
  /** 123 以外的产物落地：丢掉混排底本、切 docFormat、设文件路径，再设文本。 */
  adoptText(format: DocFormatId, text: string, filePath: string | null): void;
  /** 代码区标题栏的格式下拉（识别结果是它的一种来源） */
  readonly formats: FormatSwitch;
  /** 上下文相关控件的显隐（工具条）。 */
  setContextControl(el: Element | null, on: boolean): void;
  syncContextGroup(el: Element | null | undefined): void;
  /** 核对视图里能不能可视化编辑（有代码区、有点选映射）。能就把点击交给它 */
  visualEnabled(): boolean;
  /** 核对视图上的单击 / 双击交给可视化编辑（选中、落光标、改字） */
  visualClick(ev: MouseEvent): void;
  visualDblClick(ev: MouseEvent): void;
  /** 核对视图重画完了：App 按新的命中框重绑索引条目、重画光标 */
  recognizeRendered(): void;
  /** 排版稿里选中这个音（并排原图上点了它） */
  selectNote(id: ElementId): void;
}

export class OmrController implements FormatSource {
  /** 识别与落地（omrrun.ts） */
  readonly run = new OmrRun(this);
  /** 对照原图：并排与跟随（omrcompare.ts） */
  readonly sideView = new OmrSide(this);
  /** 可疑项：计数与逐处跳转（omrdoubts.ts） */
  readonly doubts = new OmrDoubts(this);
  /** AI 复核（omrllm.ts） */
  readonly ai = new OmrLlm(this);
  /** 五线谱核对：叠加、补漏、手改回放（omrstaff.ts） */
  readonly staff = new OmrStaff(this);
  /** 简谱核对：命中、叠加与浮窗（omrhits.ts） */
  readonly hits = new OmrHits(this);

  /** 识别模式：二值图 + 带源图坐标的识别结果，供叠加核对。 */
  bin: Binary | null = null;
  score: RecognizedScore | null = null;
  btnEl: HTMLButtonElement | null = null;
  /** 叠加视图样式（原位叠加 / 附近浮窗 / 仅原图）。 */
  view: RecogView = "floating";
  private viewSelectEl: HTMLSelectElement | null = null;
  /** 「音符/歌词/标题/著作者 → 编辑器代码区间」映射，点选定位用。 */
  meta: JpwMeta | null = null;
  /** 识别结果的输出格式。产物本身与格式无关，切换只是重出文本，不重跑识别。 */
  format: OmrFormat = DEFAULT_OMR_FORMAT;
  /** 上次由识别产出的文本；与当前文本不同即说明用户手改过。 */
  emitted: string | null = null;
  /** 最近一次画的重投影（核对时改过的值，见 `omr/reproject.ts`）；浮窗用同一份 */
  shown: Reprojected | null = null;
  /** 第几次重画（浮窗按它判断要不要重建） */
  renderSeq = 0;

  constructor(readonly host: OmrHost) {}

  /** 是否有可核对的识别产物。 */
  get hasResult(): boolean {
    return (this.score !== null && this.bin !== null) || this.staff.staffResult !== null;
  }

  // ---------------- 持久化 ----------------
  loadSettings(s: { omrFormat?: unknown; recogView?: unknown; omrFollow?: unknown; omrKind?: unknown; omrSide?: unknown; omrAdjust?: unknown; sideHideCode?: unknown; omrCompare?: unknown; omrLlm?: unknown }): void {
    this.ai.llm = llmSettingsOf(s.omrLlm);
    if (isOmrFormat(s.omrFormat)) this.format = s.omrFormat;
    if ((COMPARE_VALUES as readonly unknown[]).includes(s.omrCompare)) this.sideView.compare = s.omrCompare as CompareValue;
    if (typeof s.omrFollow === "boolean") this.sideView.follow = s.omrFollow;
    if (typeof s.omrSide === "boolean") this.sideView.side = s.omrSide;
    if (typeof s.sideHideCode === "boolean") this.sideView.hideCode = s.sideHideCode;
    this.sideView.applyCodePane();
    if (typeof s.omrAdjust === "boolean") this.run.adjustFirst = s.omrAdjust;
    if (s.omrKind === "auto" || s.omrKind === "jianpu" || s.omrKind === "staff") this.kind = s.omrKind;
    this.sideView.syncFollowBtn();
    this.run.syncKindSelects();
  }

  // ---------------- 识别类型（分流） ----------------
  /** 识别为：自动判断（按有没有五线谱表，Rust 判路）/ 简谱 / 五线谱。持久化 */
  kind: "auto" | "jianpu" | "staff" = "auto";
  /** 正在识别的那份文档（Esc 叫它停） */
  recDoc: OmrDocHandle | null = null;
  /** Rust 五线谱结果各页：对应文档的第几页、底图在页上的位置（并排原图按它摆整页图） */
  rustPages: number[] = [];
  rustPlace: PageBinary["place"][] = [];

  /** 这次识别走的哪条路（识别项目按它存与还原）；没有识别会话为 null */
  sessionKind: ProjectKind | null = null;

  /** 识别会话的快照（存 `.dolce` 与自动保存用）；没有会话为 null。 */
  snapshot(): ProjectSnapshot | null {
    if (!this.sessionKind || !this.run.lastInputs.length) return null;
    const docFormat = this.host.docFormat;
    const base: ProjectSnapshot = {
      kind: this.sessionKind, docFormat, text: this.host.getText(),
      emitted: this.sessionKind === "jianpu" ? this.emitted : this.staff.staffEmitted,
      omrFormat: this.format, recogKind: this.kind, recogView: this.view,
      sources: this.run.lastInputs.map((f, k) => ({ name: f.name ?? `source-${k + 1}`, ...(f.mime ? { mime: f.mime } : {}), bytes: f.bytes })),
    };
    if (this.sessionKind === "jianpu" && this.score && this.bin) base.jianpu = { score: this.score, bin: this.bin, meta: this.meta };
    const cur = this.host.formats.source?.current();
    if (this.staff.staffSession && docFormat !== "musicxml" && cur) base.staffText = { format: cur, links: this.staff.staffLinks?.entries() ?? [] };
    return base;
  }

  /**
   * 还原一个识别会话（打开 `.dolce`、恢复自动保存）：**不重跑识别**。简谱：识别结果、二值图、点选映射照存的还原，
   * 原文换成存的那份（手改过的）。五线谱：原文落地同打开 `.musicxml`，对照数据等第一次进原图对照时从原图补（`ensureStaffResult`）。
   */
  async restore(s: ProjectSnapshot): Promise<void> {
    this.clear();
    if (s.omrFormat && isOmrFormat(s.omrFormat)) this.format = s.omrFormat;
    if (s.recogKind === "auto" || s.recogKind === "jianpu" || s.recogKind === "staff") this.kind = s.recogKind;
    if (s.recogView === "inplace" || s.recogView === "floating" || s.recogView === "original") this.setRecogView(s.recogView);
    this.run.syncKindSelects();
    this.run.lastInputs = s.sources.map((x) => ({ bytes: x.bytes, ...(x.mime ? { mime: x.mime } : {}), name: x.name }));
    if (s.kind === "jianpu" && s.jianpu) {
      this.emit(s.jianpu.score, s.jianpu.bin);
      if (this.host.getText() !== s.text) this.host.setText(s.text);
      this.meta = s.jianpu.meta;
      this.hits.idMap = null;
      this.emitted = s.emitted;
      this.sessionKind = "jianpu";
      this.host.setContextControl(this.kindField(), true);
      this.run.syncPagesBtn();
      await this.sideView.enterAfterRecognize("original"); // 同刚识别完
      return;
    }
    // 五线谱会话：识别原文（`emitted`，MusicXML）是格式下拉的原稿；存的时候换成了文本格式的，接着在那种格式里改、旁表照存的还原
    if (s.docFormat === "musicxml") this.host.adoptStaffXml(s.text);
    else if (s.emitted !== null && s.staffText && this.host.adoptStaffXml(s.emitted) && this.host.formats.source?.resume) {
      this.sessionKind = s.kind; // 换格式时按识别会话带识别 id
      this.host.formats.source.resume(s.staffText.format, s.text);
      this.staff.staffLinks = new StaffLinks(new Map(s.staffText.links));
      this.host.formats.sync();
    } else this.host.adoptText(s.docFormat, s.text, null);
    this.staff.staffEmitted = s.emitted;
    this.sessionKind = s.kind;
    this.fromProject = true;
    this.staff.staleIds = !!s.staleIds;
    this.host.setContextControl(this.kindField(), true);
    this.run.syncPagesBtn();
    if ((s.kind === "staff" || s.kind === "vector") && this.run.lastInputs.length) {
      if (this.btnEl) this.btnEl.textContent = t("omr.compare");
      this.host.setContextControl(this.btnEl, true);
      if (s.kind === "staff") this.sideView.originals.of(this.run.lastInputs); // 并排原图的原样底图先画起来，不等补对照数据
      // 对照方式同刚识别完；档位不动（还没补回对照数据，不知道是不是简线混排谱）。对照数据由并排 / 叠加视图自己从原图补
      await this.sideView.enterAfterRecognize(null);
    }
  }

  /** 这个会话是重开的项目（`restore`），对照数据要从原图补；识别出来的会话为 false */
  fromProject = false;

  kindField(): Element | null {
    return this.run.kindSelects[1]?.closest(".toolbar-select-field") ?? null;
  }

  /** App 换原文格式之前（`adoptText`）：记下现在各音的识别 id，换完照拍点、音高带过去（`afterAdoptText`）。 */
  beforeAdoptText(): StaffView | null {
    if (!this.staff.staffSession) return null;
    const view = this.staff.staffViewOf(this.host.currentScoreDoc());
    // 投影出来的是新对象，原文模型（MusicXML 那份）换掉之后也还在：直接留着用
    return view;
  }

  /** App 换完原文格式：文本格式按换之前的谱建旁表。 */
  afterAdoptText(from: StaffView | null): void {
    this.staff.staffLinks = null;
    if (!from || this.host.docFormat === "musicxml") return;
    const doc = this.host.currentScoreDoc();
    const song = doc ? xmlShape(doc) : null;
    if (!doc || !song) return;
    this.staff.staffLinks = StaffLinks.of(doc, carryIds(from, song));
    this.staff.staffBase = null;
  }

  /** 编辑器改动时同步代码区间映射（CodeMirror 的 changes 映射）。 */
  remapMeta(map: (m: JpwMeta) => JpwMeta): void {
    if (this.meta) this.meta = map(this.meta);
  }

  // ---------------- 工具条绑定 ----------------
  /** Register the #btn-recognize element so App can enable/disable it. */
  setRecognizeBtn(el: HTMLButtonElement): void {
    this.btnEl = el;
    this.host.setContextControl(el, false);
  }

  /** Register the #sel-recog-view dropdown (识别视图切换)。 */
  setRecogViewSelect(el: HTMLSelectElement): void {
    this.viewSelectEl = el;
    el.value = this.view;
  }

  // ---------------- 输出格式（代码区标题栏的格式下拉） ----------------
  options(): readonly FormatOption[] {
    return OMR_EMITTERS.map(({ id, label }) => ({ value: id, label }));
  }

  current(): string {
    return this.format;
  }

  switchTo(value: string): Promise<boolean> {
    return isOmrFormat(value) ? this.setFormat(value) : Promise.resolve(false);
  }

  /** 切换识别视图（原位叠加/附近浮窗/仅原图）。识别模式下即时重渲。 */
  setRecogView(v: RecogView): void {
    this.view = v;
    if (this.viewSelectEl) this.viewSelectEl.value = v;
    if (this.host.mode === "recognize") this.renderPages();
  }

  /** 切换识别输出格式：有识别结果就地重出文本（不重跑识别），并持久化选择。
   *  @returns 是否切了（用户取消手改确认时为 false） */
  async setFormat(format: OmrFormat): Promise<boolean> {
    if (this.format === format) return true;
    const rec = this.score;
    const bin = this.bin;
    if (rec && bin && this.emitted !== null && this.host.getText() !== this.emitted) {
      if (!(await confirmDiscardEdits())) return false;
    }
    this.format = format;
    this.host.saveSettings();
    if (rec && bin) {
      // 保持当前预览模式（对照 / 简谱），只换文本——切格式不该把用户踢出正在看的视图。
      const wasRecognize = this.host.mode === "recognize";
      this.emit(rec, bin);
      if (wasRecognize && this.host.mode !== "recognize") await this.toggle();
      this.host.setStatus(t("omr.formatSwitched", { format: omrEmitter(format).label }));
    }
    return true;
  }

  /**
   * 把一份识别结果按当前输出格式出成编辑器文本。格式清单与各自的产出在 omr/emit.ts 的
   * 注册表里，这里只管把产物落到编辑器（123 按 123 文档落地，文本谱直接设文本）。
   * **不重跑识别。**
   *
   * 各 emitter 的 meta 都按同一套音符序（flatten(rows[].nums)）编号，
   * 所以「原图对照」的点选定位对所有格式通用（见 rangeOfHit）。
   */
  emit(rec: RecognizedScore, bin: Binary): void {
    const out = omrEmitter(this.format).emit(rec);
    // importOmrDoc 开头会 clear()，故必须先落地、后回填本次产物。
    if (out.kind === "123") {
      this.host.importOmrDoc(out.doc, out.text);
    } else {
      this.clear();
      this.host.adoptText(out.kind, out.text, null);
    }
    this.hits.beatMarks = recognizedBeatIssues(rec);
    this.sessionKind = "jianpu";
    this.meta = out.meta; // 点选映射按写出文本的源区间生成（`omr/meta.ts`）；.jpwabc / ABC 没有
    this.bin = bin;
    this.score = rec;
    this.emitted = this.host.getText();
    if (this.btnEl) this.btnEl.textContent = t("omr.compare");
    this.host.setContextControl(this.btnEl, true);
    this.host.setContextControl(this.sideView.followBtn, true);
    this.host.formats.use(this);
    this.host.syncViewModes();
  }

  /** 界面语言变了：对照按钮文字跟着换。 */
  relabel(): void {
    if (this.btnEl) this.btnEl.textContent = t(this.host.mode === "recognize" ? "omr.back" : "omr.compare");
  }

  // ---------------- 核对视图 ----------------
  /** 在「简谱模式」与「识别模式」（二值图+半透明识别叠加）之间切换。需先有 OMR 识别结果。 */
  async toggle(): Promise<void> {
    if (this.host.mode !== "recognize" && !this.staff.staffResult && (this.sessionKind === "staff" || this.sessionKind === "vector")) {
      // 补数据期间连点：只进一次（前一下已经进了核对视图）
      if (!(await this.staff.ensureStaffResult()) || (this.host.mode as string) === "recognize") return;
    }
    if (!this.hasResult) return;
    this.host.stopPlayback();
    if (this.host.mode === "recognize") {
      this.host.setRecognizeMode(false);
      this.setLayout(false);
      if (this.btnEl) this.btnEl.textContent = t("omr.compare");
      await this.host.reload(this.host.getText());
      this.sideView.syncSide(null); // 回到排版稿：并排原图（开着的话）铺回来（等谱面铺好再铺）
      this.doubts.syncDoubtEl(0);
    } else {
      this.sideView.followSelection(null); // 核对视图本身就是原图，小窗收起
      this.host.setRecognizeMode(true);
      this.setLayout(true);
      if (this.btnEl) this.btnEl.textContent = t("omr.back");
      this.renderPages();
      this.sideView.syncSide(null); // 核对视图本身就是原图：并排面板收起
    }
  }

  /** 识别模式布局钩子：打 body.recognize 类 + 显示/隐藏视图下拉。 */
  private setLayout(on: boolean): void {
    document.getElementById("body")?.classList.toggle("recognize", on);
    const field = this.viewSelectEl?.closest<HTMLElement>("label"); // 状态栏里那个（`status-select-field`）
    if (field) field.hidden = !on;
    else if (this.viewSelectEl) this.viewSelectEl.hidden = !on;
    this.host.syncContextGroup(this.btnEl ?? field ?? this.viewSelectEl);
    if (!on) this.hits.hidePopup();
  }

  /** 退出识别模式时的布局收尾（App 从别的入口切走预览模式时调用）。 */
  leaveLayout(): void {
    this.setLayout(false);
  }

  /** 渲染识别视图：二值图 + 识别结果 → 一张 SVG，沿用 score-page-wrap + zoom 容器。 */
  renderPages(): void {
    // 核对时改一下就整张重画：保住滚动位置（清空谱面会把它归零）
    const pane = document.getElementById("score-pane");
    const scroll = pane ? { top: pane.scrollTop, left: pane.scrollLeft } : null;
    this.host.clearPages();
    if (this.staff.staffResult) {
      void this.staff.renderStaffPages().then(() => {
        if (pane && scroll) {
          pane.scrollTop = scroll.top;
          pane.scrollLeft = scroll.left;
        }
        this.host.recognizeRendered();
      });
      return;
    }
    this.hits.popupEl = null;
    this.hits.playingEl = null;
    if (!this.bin || !this.score) return;
    const bin = this.bin;
    // 代码区改过：把当前模型投回原识别框（改过的标蓝、删掉的划灰、新插的插值定位）
    const doc = this.host.currentScoreDoc();
    const map = this.hits.idMapOf(doc);
    this.shown = doc && map ? reprojectRecognized(this.score, doc, map.toI) : null;
    this.renderSeq++;
    const score = this.shown?.score ?? this.score;
    // 可视化编辑开着时拍数红框由它按当前模型画（随改随变）；识别完那一份只在不能编辑时画
    const marks = this.host.visualEnabled() ? [] : this.hits.beatMarks.map((m) => ({ ...m, tag: beatTag(m.issue) }));
    this.host.renderPagesWith(1, () => {
      const svg = renderRecognitionSvg(bin, score, this.view, marks, this.shown ?? undefined);
      this.ai.drawLlmBoxes(svg, 0, 1);
      return svg;
    }, {
      aspectRatio: () => `${bin.w} / ${bin.h}`,
      position: "relative", // 浮窗绝对定位相对此容器
      onPage: (svg, wrap) => this.hits.wireInteraction(svg, wrap),
      resetPageIndex: false,
    });
    if (pane && scroll) {
      pane.scrollTop = scroll.top;
      pane.scrollLeft = scroll.left;
    }
    this.doubts.syncDoubtEl(doubtItems(score, this.shown?.lyricFixes ?? []).length);
    this.host.recognizeRendered();
  }

  /** 清掉本次 OMR 的识别叠加产物并禁用识别按钮；若正处识别模式则退回简谱模式。 */
  clear(): void {
    this.run.gen++;
    this.fromProject = false;
    this.staff.staleIds = false;
    this.bin = null;
    this.score = null;
    this.hits.beatMarks = [];
    this.meta = null;
    this.hits.idMap = null;
    this.hits.playingEl = null;
    this.emitted = null;
    this.staff.staffEmitted = null;
    this.staff.staffLinks = null;
    this.staff.staffLoadFailed = false;
    if (this.host.formats.source === this) this.host.formats.use(null);
    this.hits.hidePopup();
    if (this.btnEl) this.btnEl.textContent = t("omr.compare");
    this.host.setContextControl(this.btnEl, false);
    this.host.setContextControl(this.sideView.followBtn, false);
    this.host.setContextControl(this.run.pagesBtn, false);
    this.host.setContextControl(this.sideView.sideBtn, false);
    this.sideView.sideKey = null;
    this.doubts.doubtAt = -1;
    this.doubts.syncDoubtEl(0);
    this.ai.llmReset();
    this.host.setContextControl(this.kindField(), false);
    this.staff.staffResult = null;
    this.sessionKind = null;
    this.sideView.followSelection(null);
    if (this.host.mode === "recognize") {
      this.host.setRecognizeMode(false);
      this.setLayout(false);
    }
    this.host.syncViewModes();
    this.sideView.syncSide(null);
  }

  // 识别与落地
  get busy(): boolean { return this.run.busy; }
  set busy(v: boolean) { this.run.busy = v; }
  get gen(): number { return this.run.gen; }
  set gen(v: number) { this.run.gen = v; }
  get adjustFirst(): boolean { return this.run.adjustFirst; }
  set adjustFirst(v: boolean) { this.run.adjustFirst = v; }
  prepareInputs(files: RecogInput[]): Promise<RecogInput[] | null> { return this.run.prepareInputs(files); }
  recognizeFiles(files: readonly RecogInput[]): Promise<boolean> { return this.run.recognizeFiles(files); }
  recognizeBytes(picked: { bytes: Uint8Array; mime?: string }, jianpuOnly?: boolean): Promise<boolean> { return this.run.recognizeBytes(picked, jianpuOnly); }

  // 对照原图：并排与跟随
  get follow(): boolean { return this.sideView.follow; }
  set follow(v: boolean) { this.sideView.follow = v; }
  setComparePreference(value: string): void { this.sideView.setComparePreference(value); }
  get side(): boolean { return this.sideView.side; }
  set side(v: boolean) { this.sideView.side = v; }
  get hideCode(): boolean { return this.sideView.hideCode; }
  set hideCode(v: boolean) { this.sideView.hideCode = v; }

  // 五线谱核对：叠加、补漏、手改回放
  get staffResult(): StaffReviewResult | null { return this.staff.staffResult; }
  set staffResult(v: StaffReviewResult | null) { this.staff.staffResult = v; }
  get staffIdOf(): Map<number, string> { return this.staff.staffIdOf; }
  set staffIdOf(v: Map<number, string>) { this.staff.staffIdOf = v; }
  get staffNoteOfOmr(): Map<string, { chord: number; k: number; }> { return this.staff.staffNoteOfOmr; }
  set staffNoteOfOmr(v: Map<string, { chord: number; k: number; }>) { this.staff.staffNoteOfOmr = v; }
  staffAssignment(): { systems: { page: number }[]; slots: number[][] } | null { return this.staff.staffAssignment(); }
  staffMarkHit(entry: SyncEntry): SVGGraphicsElement | null { return this.staff.staffMarkHit(entry); }

  // 简谱核对：命中、叠加与浮窗
  sourcePoint(ev: MouseEvent): { after: ElementId | null; before: ElementId | null; pitch?: { step: "A" | "B" | "C" | "D" | "E" | "F" | "G"; octave: number } } | null { return this.hits.sourcePoint(ev); }
  highlightPlaying(id: ElementId | null): void { this.hits.highlightPlaying(id); }
}

export { type RecogInput } from "./omrrun";
export { type LlmSettings, LLM_OFF, llmSettingsOf } from "./omrllm";
