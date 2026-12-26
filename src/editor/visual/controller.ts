// 可视化编辑控制器：谱面上的选中、光标、键盘与点击。
//
// **源码仍是真身**：选中、移动都只是改代码区的选区；改谱的动作落成对原文的局部补丁
// （`view.dispatch({ changes })`），撤销重做直接用代码区那份 history。
// 光标状态只有一份——代码区选区（非空 = 编辑模式，空 = 插入模式），谱面光标由它推出（`overlay.ts`）。
//
// 与 omr / playback 两个控制器同一个做法：通过一个**列全了的**宿主接口 `VisualHost` 向 App 要能力。

import type { BeatIssue } from "../../model/beatcheck";
import { batch, signal } from "@preact/signals-core";
import { redo, undo } from "@codemirror/commands";
import { type ChangeSpec, ChangeSet } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import type { ElementId, ScoreDoc } from "../../model/doc";
import { midiOf as pitchOf } from "../../model/edit";
import type { SyncEntry, SyncIndex } from "../sync";
import { deleteBreak } from "./breaks";
import { setBeatSpans, setBreakSpans, setScoreFocus } from "./cursor";
import { type MenuRunner, showMenu } from "./menu";
import type { MenuTarget } from "./menuplan";
import { midiOf, NotePreview } from "./preview";
import type { DecoKind, EditDialect, NoteDuration } from "./dialect";
import {
  addSustain, clearBeams, deleteEntries, double, dropInlineSustain, type EditCtx, type EditOutcome, graceBraces, groupEnd, halve,
  insertNote, insertToken, insertLetter, isError, noNote, noteCtx, shiftSemitones, toggleTupletText, noteSpans, notesIn,
  setAccidental, setDegree, setLetter, shiftOctave, stepDegree, stepSemitone, toggleDeco, toggleDot, toggleSlur, toggleTie, setDuration,
} from "./ops";
import { halvingsOfKey, keyHit, type KeySet, VISUAL_ACTIONS, type VisualAction, type VisualMode } from "./keys";
import { type Clip, clipFor } from "./clipboard";
import { askConfirm } from "../ask";
import { moveAttachedText, moveSlurText, shiftLyricText } from "./moves";
import { transposeText } from "./transpose";
import { selectionInfo } from "./selinfo";
import { readSongProps, songFieldModel, songFieldsOf, songFieldText, xmlTitleText, type SongField, type SongProps } from "./songprops";
import { inlineEditing, openInlineEditor } from "./inline";
import { measureEdit } from "./measureops";
import { runModelAction, transposeModel, type ModelActionCtx } from "./modelops";
import { clearOverlay, hitThroughOverlay } from "./overlay";
import { t as tr } from "../../i18n";
import type { TranscriptionOptions } from "../../model/transcribe";
import { FIXED_C_PRESET_ID, loadTranscriptionSettings, runTranscription, type TranscriptionPreset, type TranscriptionSettings } from "../transcription";
import type { DocFormatId } from "../formats";
import { diffRegion } from "../../common/lines";
import { CaretGeom } from "./caretgeom";
import { BeatNav } from "./beatnav";
import { PointerInput } from "./pointer";
import { EditOverlay } from "./marksdraw";
import { BreakEditor, type LayoutBreakMark, type LayoutBreakMarks } from "./breakedit";
import { TextEntry } from "./entry";
import { ClipboardInput, CLIPBOARD_ACTIONS } from "./clips";
import { Navigator } from "./navigate";
import { TabEntry, TAB_EDITS } from "./tabentry";
import { durName, isText, markLabel } from "./entries";

export interface VisualHost {
  readonly docFormat: DocFormatId;
  readonly view: EditorView;
  /** 当前的双向定位索引（每次重排后重建） */
  readonly sync: SyncIndex;
  readonly scorePane: HTMLElement;
  /** 此刻能不能可视化编辑：有代码区、在简谱档或五线谱/混排档、不在识别核对 */
  visualEnabled(): boolean;
  /** 谱面是哪一路画的。减时线、附点、token 里的增时线靠简谱字形的几何命中，只有 `jianpu` 那一路有 */
  surfaceKind(): "jianpu" | "staff" | "recognize";
  /** 光标竖线的纵向范围（页面 SVG 用户坐标）：五线谱取这个音所在系统的谱表带；null = 按元素框（简谱） */
  caretBand(entry: SyncEntry): { svg: SVGSVGElement; y: number; h: number } | null;
  /** 条目在谱面上的 `<g>`（增时线、记号借宿主音符的） */
  entryEl(entry: SyncEntry): SVGGraphicsElement | null;
  /** 音符在谱面上的 `<g>` */
  noteEl(id: ElementId): SVGGraphicsElement | null;
  /** 和弦里每个音各自的图元（五线谱对照视图一个音一个框）；缺省只有 `noteEl` 那一个 */
  chordEls?(id: ElementId): SVGGraphicsElement[];
  /** 文字条目（歌词、页眉字段）在谱面上的 `<g>`：页眉的多行署名、调号拍号一组不止一个 */
  textEls(entry: SyncEntry): SVGGraphicsElement[];
  /** 音符的附点在谱面上的 `<g>`（每个点一个；可单独点选） */
  augDotEls(id: ElementId): SVGGraphicsElement[];
  /** 小节线自己的 `<g>`（它没有 id，按「相邻音符 + 侧」认）；没画出来为 null */
  barlineEl(entry: SyncEntry): SVGGraphicsElement | null;
  /** 一条增时线自己的 `<g>`；没画出来为 null */
  sustainEl(entry: SyncEntry): SVGGraphicsElement | null;
  /** 一条圆滑线/延音线的弧本身的 `<g>`；没画出来（跨行时另一端不在本行）为 null */
  slurEl(entry: SyncEntry): SVGGraphicsElement | null;
  /** 写在音符 token 里的增时线（`.jpwabc` 的 `5---`）画出来的那几个格，按序 */
  inlineSustainEls(id: ElementId): SVGGraphicsElement[];
  /** 谱面上点中的 `<g>` 对应哪个条目（从事件目标往上找） */
  entryAtTarget(target: EventTarget | null): SyncEntry | null;
  /** 当前格式怎么改原文；null = 这种格式在谱面上只能选中、不能改（`.musicxml` 走模型那一路，见 `modelEditing`） */
  editDialect(): EditDialect | null;
  /** 这种格式改的是模型（`.musicxml`：没有原文 token 可补丁，动作经 `modelops.ts` 改 `ScoreDoc` 再整份重写） */
  modelEditing(): boolean;
  /** 按代码区当前原文新读一份模型（模型那一路在它上面改） */
  freshModel(): ScoreDoc | null;
  /** ABC / 123 借道改模型：当前原文读成 MusicXML 形状的模型（元素 id 与索引的相同）；别的格式为 null */
  bridgeModel?(): ScoreDoc | null;
  /** 借道改完的模型整份写回当前格式；写不出为 null */
  bridgeWrite?(doc: ScoreDoc): string | null;
  /** 模型 → 原文（唯一写出端） */
  writeModel(doc: ScoreDoc): string;
  /** 建索引用的那份模型（与 `sync` 同一版） */
  syncDoc(): ScoreDoc | null;
  /** 改完原文马上重排（不等输入防抖） */
  /** 马上按当前原文重排：索引在返回前已跟上原文；Promise 在谱面铺好、元素绑好后落定 */
  reloadNow(): Promise<void>;
  /** 等在途的异步排版（五线谱 / 混排）落定、谱面元素绑好 */
  whenIdle(): Promise<void>;
  /** 谱的种类：按哪套键组走（`scorekind.ts`） */
  scoreKindNow(): "jianpu" | "staff" | "guitar";
  /** 播放 / 暂停 */
  togglePlay(): void;
  /** 正在试听：按键发声让路 */
  playbackBusy(): boolean;
  /** 索引是不是按代码区当前的原文建的（代码区刚改过、重排还在防抖里时为 false） */
  syncFresh(): boolean;
  setStatus(text: string): void;
  /** 123 / ABC 的投影档（与简谱档非照源断行时）在谱面上增删版面断点（`jianpu/layoutbreak.ts`）；`ids` 是选中的音，没选中音时按插入光标 `caret`。没接手回 false */
  layoutBreak?(op: "line" | "page" | "back" | "forward", all: boolean, ids: readonly ElementId[], caret: number | null): boolean;
  /** 当前版面写明的断点（`%%layout` 的 `break=` / `newpage=`）；版面不在原文里、或不是简谱类的档回 null */
  layoutBreakMarks?(): LayoutBreakMarks | null;
  /** 删掉点中的那处写明的断点 */
  removeLayoutBreak?(m: LayoutBreakMark): void;
  /** 投影档：条目每遍各画一份，这里全给（按几何找点中的是哪一份）；别的档为空 */
  entryCopies?(entry: SyncEntry): SVGGraphicsElement[];
  /** 点在空处、按几何认出了是哪一份：记下它是演唱顺序的哪一处（`SyncView.spot`） */
  pickSpot?(el: Element): void;
  saveSettings(): void;
  /** 识别核对：Alt+点原图的那一处落在哪两个音之间（五线谱另给按位置推出的音高）；不在核对视图为 null */
  /** Alt+点原图补音交给识别会话（五线谱 Rust 识别）；处理了回 true（`OmrController.staffInsertAt`） */
  /** 代码区此刻看得见：双击文字去代码区改；看不见就在谱面上就地改 */
  codeVisible(): boolean;
  staffInsertAt?(ev: MouseEvent, fallback: () => void): boolean;
  sourcePoint?(ev: MouseEvent): { after: ElementId | null; before: ElementId | null; pitch?: { step: "A" | "B" | "C" | "D" | "E" | "F" | "G"; octave: number } } | null;
  /** 正对照着原图：待检查清单（F8 逐处走、确认、切换并排与叠加）；没在对照为 null */
  review?(): { step(dir: 1 | -1): void; confirm(): void; flipStyle(): void } | null;
  /** 这一小节的拍数用户确认过就是这样，不再报 */
  beatConfirmed?(i: BeatIssue): boolean;
}

/** 改模型那一路的动作（谱号、渐强渐弱、八度线、倚音、奏法装饰、和弦加音）：`.musicxml` 直接改；
 *  ABC / 123 借道（`BRIDGED`）——原文读成 MusicXML 形状的模型、照样改、再整份写回这种格式（`VisualHost.bridgeModel`），
 *  八度线两种格式都没有写法，只给 `.musicxml` */
const XML_ONLY = new Set(["meas.clef", "meas.clefReread", "wedge.cresc", "wedge.dim", "ottava.up", "ottava.down", "grace.toggle",
  "deco.staccato", "deco.tenuto", "deco.marcato", "deco.staccatissimo", "deco.fermataInv", "deco.trill", "deco.mordent", "deco.turn"]);
const BRIDGED = new Set([...XML_ONLY, ...TAB_EDITS, "chord.add"].filter((id) => !id.startsWith("ottava.")));
/** 简谱上印出来与别的记号一样的（`model/deconames.ts` 归到同一个短名）：短顿音就是顿音 ▼，强重音就是重音，倒延长号就是延长号，
 *  列出来点了只是重复，所以简谱上不给；已经有的（从五线谱来的）属性栏里照样亮着、能去掉 */
const NOT_ON_JIANPU = new Set(["deco.staccatissimo", "deco.marcato", "deco.fermataInv",
  // 简谱不印谱号，换了看不出来；「重读音高」还会把音整体挪走
  "meas.clef", "meas.clefReread"]);
/** 123 / ABC 的大谱表（`V:2 part=1`，两条谱表各写一个 `V:`）：小节的增删、拆并、换调号拍号要两条谱表一起改，也借道
 *  （文本那一路只改选区所在的那个 `V:`，`measureops.ts`） */
const STAFF_BRIDGED = new Set(["meas.append", "meas.insert", "meas.delete", "meas.key", "meas.keyReread", "meas.time", "bar.insert"]);

/** 数字键固定成哪一种；`auto` = 按谱种类 */
export type DigitKeys = "auto" | "jianpu" | "staff";

/** 要开「移调与转记」表单时的情形 */
export interface PitchRequest {
  tab: "transpose" | "transcribe";
  /** 现在的主调号（写出移过去是几调） */
  fifths: number;
  /** 选中了音：可以只移选中的 */
  hasSelection: boolean;
}

export class VisualEditController {
  /** 鼠标与触摸：点选、框选、拖动（pointer.ts） */
  readonly pointer = new PointerInput(this);
  /** 画在谱面上的编辑标记（marksdraw.ts） */
  readonly overlay: EditOverlay;
  /** 换行与换页（breakedit.ts） */
  readonly breaks = new BreakEditor(this);
  /** 歌词、和弦、文字、力度的录入（entry.ts） */
  readonly entry = new TextEntry(this);
  /** 复制、剪切、粘贴、重复（clips.ts） */
  readonly clips = new ClipboardInput(this);
  /** 在谱面上移动、跳转与检查拍数（navigate.ts） */
  readonly nav: Navigator;
  /** 六线谱输入（tabentry.ts） */
  readonly tab = new TabEntry(this);

  /** 谱面上显示换行/换页符号。持久化。 */
  get showFormatMarks(): boolean { return this._showFormatMarks.value; }
  set showFormatMarks(v: boolean) { this._showFormatMarks.value = v; }
  private readonly _showFormatMarks = signal(true);
  /** 插入或改音后响一下（按键即发声）。持久化。 */
  noteSound = true;
  /** 数字键当什么用：按谱种类，或固定成唱名 / 时值。持久化。 */
  readonly digitKeys = signal<DigitKeys>("auto");
  /** 发声用的音源；回归脚本可换成假的，断言它收到的音高 */
  preview: { play(midi: number): unknown } = new NotePreview();
  /** 小节时值自检：拍数对不上的小节标红。持久化。 */
  get beatCheck(): boolean { return this._beatCheck.value; }
  set beatCheck(v: boolean) { this._beatCheck.value = v; }
  private readonly _beatCheck = signal(true);
  /** “转记…”里的用户预设与上次使用项。 */
  transcriptionPresets: TranscriptionPreset[] = [];
  transcriptionPreset = FIXED_C_PRESET_ID;
  /** 选中元素的读数（声部、小节、拍、音高、时值，见 `selinfo.ts`）；没选中音为空 */
  readonly selInfo = signal("");
  /** 插入 / 编辑模式的那句话；不能可视化编辑时为 null */
  readonly modeInfo = signal<{ mode: VisualMode; text: string } | null>(null);
  /** 拍数不对的小节有几处 */
  readonly beatIssues = signal(0);
  /** 每次重画叠加层（选区、模式、原文变了）加一：工具行、符号库据此重算哪些能用 */
  readonly tick = signal(0);
  /** 每次重排、索引重建之后加一（拍数已重查） */
  readonly rebuilt = signal(0);
  /** 插入模式的「当前时值」：新插的音符用它 */
  curDur: NoteDuration = { halvings: 0, dots: 0 };
  /** 声部输入：插入模式新插的音落在光标所在谱表的第几声线（`.musicxml` 用；Ctrl+Alt+1–4）。
   *  null = 没指定过，跟光标前那个音的声线；换文档回到 null */
  curVoice: number | null = null;

  constructor(readonly host: VisualHost) {
    // 这两个一建就要用 `host`，字段初始化时它还没赋上
    this.nav = new Navigator(this);
    this.overlay = new EditOverlay(this);
  }

  // ---------------- 装配 ----------------

  /** 界面语言变了：模式标签与拍数提示重画。 */
  relabel(): void {
    this.refresh();
    this.rebuilt.value = this.rebuilt.peek() + 1;
  }

  /** 谱面可聚焦、接键盘与鼠标。 */
  attach(): void {
    const pane = this.host.scorePane;
    pane.addEventListener("contextmenu", (ev) => this.onContextMenu(ev));
    pane.tabIndex = 0;
    pane.addEventListener("keydown", (ev) => this.onKeyDown(ev));
    // 复制剪切粘贴走浏览器的剪贴板事件（不用要剪贴板权限，桌面外壳里一样）；键盘那一下在 onKeyDown 里放过去
    pane.addEventListener("copy", (ev) => this.clips.onClipboardEvent(ev, "copy"));
    pane.addEventListener("cut", (ev) => this.clips.onClipboardEvent(ev, "cut"));
    pane.addEventListener("paste", (ev) => this.clips.onClipboardEvent(ev, "paste"));
    // WebKit（Safari、macOS 桌面版的 WKWebView）：焦点不在可编辑区、又没有文字选区时，复制粘贴菜单项是灰的、事件不发；
    // `before*` 里 preventDefault 就是告诉它「这里能复制 / 粘贴」
    for (const t of ["beforecopy", "beforecut", "beforepaste"]) {
      pane.addEventListener(t, (ev) => {
        if (this.host.visualEnabled() && !inlineEditing()) ev.preventDefault();
      });
    }
    pane.addEventListener("focus", () => this.setFocus(true));
    pane.addEventListener("blur", () => this.setFocus(false));
    // 点谱面就把焦点给谱面（SVG 里的点击不会自己聚焦到容器上）
    pane.addEventListener("pointerdown", () => {
      if (this.host.visualEnabled()) pane.focus({ preventScroll: true });
    });
    // 拖动挂件先挂：按住选中的挂件时由它接走（`stopImmediatePropagation`），框选就不开
    this.pointer.attachDrag(pane);
    this.pointer.attachMarquee(pane);
  }

  loadSettings(s: { showFormatMarks?: unknown; beatCheck?: unknown; noteSound?: unknown; digitKeys?: unknown }): void {
    if (s.digitKeys === "jianpu" || s.digitKeys === "staff") this.digitKeys.value = s.digitKeys;
    if (typeof s.showFormatMarks === "boolean") this.showFormatMarks = s.showFormatMarks;
    if (typeof s.noteSound === "boolean") this.noteSound = s.noteSound;
    if (typeof s.beatCheck === "boolean") this.beatCheck = s.beatCheck;
    Object.assign(this, loadTranscriptionSettings(s));
  }

  private setFocus(on: boolean): void {
    this.host.view.dispatch({ effects: setScoreFocus.of(on && this.host.visualEnabled()) });
    this.refresh(true);
  }

  setNoteSound(on: boolean): void {
    this.noteSound = on;
    this.host.saveSettings();
  }

  setDigitKeys(v: DigitKeys): void {
    this.digitKeys.value = v;
    this.host.saveSettings();
    this.refresh();
  }

  /** 吉他谱一打开就当焦点在六线谱上；用户固定了数字键的意思就不替他切 */
  guitarByDefault(): boolean {
    return this.digitKeys.peek() === "auto" && this.host.scoreKindNow() === "guitar";
  }

  /** 现在用哪套键：焦点在六线谱上、选中的音又在弦乐器声部里 → 六线谱；否则看用户固定的，再看谱种类。
   *  **不看当前视图**：简谱文件切到五线谱视图数字仍是唱名，来回切不会按错。 */
  keySet(): KeySet {
    if (this.tab.tabFocus && this.tab.selectionStringed()) return "tab";
    const fixed = this.digitKeys.peek();
    if (fixed !== "auto") return fixed;
    return this.host.scoreKindNow() === "jianpu" ? "jianpu" : "staff";
  }

  /** 响一下光标处的音：编辑模式是选中的第一个音，插入模式是光标前那个。 */
  private sound(): void {
    if (!this.noteSound || this.host.playbackBusy()) return;
    const c = this.editCtx(true);
    if (!c) return;
    const sel = c.state.selection.main;
    const e = sel.empty
      ? [...this.nav.navigable()].reverse().find((x) => x.kind === "note" && x.to <= sel.head)
      : notesIn(c, sel.from, sel.to, true)[0];
    if (!e) return;
    const nc = noteCtx(c, e.from);
    const t = c.dialect.parseNote(c.state.doc.sliceString(e.from, e.to), nc);
    if (!t || t.degree === 0) return;
    void this.preview.play(midiOf(t.degree, t.octave, t.acc, nc.fifths));
  }

  /** 响一下点中的音（已经选中；和弦里从低到高第 `index` 个）：休止、正在试听时不响。 */
  soundNote(id: ElementId, index?: number): void {
    const doc = this.host.syncDoc();
    if (!this.noteSound || this.host.playbackBusy() || !doc) return;
    const midi = pitchOf(doc, id, index);
    if (midi !== null) void this.preview.play(midi);
    else this.sound(); // 简谱源的模型只有唱名：照改音那样按原文与调号推
  }

  toggleBeatCheck(): void {
    this.beatCheck = !this.beatCheck;
    this.host.saveSettings();
    this.afterRebuild();
  }

  toggleFormatMarks(): void {
    this.showFormatMarks = !this.showFormatMarks;
    this.host.saveSettings();
    this.refresh();
  }

  // ---------------- 状态 ----------------

  get mode(): VisualMode {
    return this.host.view.state.selection.main.empty ? "insert" : "edit";
  }

  private get pages(): SVGSVGElement[] {
    // 排版稿是 `svg.score-page`，识别核对视图是 `svg.omr-recognize`
    return [...this.host.scorePane.querySelectorAll<SVGSVGElement>("svg.score-page, svg.omr-recognize")];
  }

  /** 换了一份文档（打开、导入、识别落地）：弱起重新认。 */
  documentLoaded(): void {
    this.nav.beat.reset();
    this.curVoice = null;
    this.tab.documentLoaded();
    this.bridgeAsked = false;
  }

  /** 重排之后（索引重建了）：把换行符号的原文位置交给代码区，再重画谱面叠加层。 */
  afterRebuild(): void {
    const spans = this.host.sync.breaks().flatMap((b) => (b.span ? [b.span] : []));
    const beatSpans = this.nav.beat.recompute(this.host.syncDoc(), this.beatCheck && this.host.visualEnabled());
    this.host.view.dispatch({
      effects: [setBreakSpans.of(this.showFormatMarks ? spans : []), setBeatSpans.of(beatSpans)],
    });
    this.refresh();
    this.rebuilt.value = this.rebuilt.peek() + 1;
  }

  /** 重画谱面叠加层与模式标签。选区一动、重排之后、焦点进出都要调。
   *  `focusOnly`：只是焦点进出，换行符留着原来的节点——焦点在 `pointerdown` 里才给谱面，这时把按住的符号换掉，
   *  浏览器随后的 `click` 就不落在它上面，头一次点换行符点不中。 */
  refresh(focusOnly = false): void {
    const pages = this.pages;
    const on = this.host.visualEnabled();
    const keepBreaks = focusOnly && on;
    clearOverlay(pages, undefined, keepBreaks ? ["vis-beat", "vis-break"] : ["vis-beat"]);
    if (!keepBreaks) this.overlay.breakEls.clear();
    const picked = on && !this.host.view.state.selection.main.empty ? this.selectedEntries().find((e) => e.kind === "note" || e.kind === "grace") : undefined;
    batch(() => {
      this.selInfo.value = (picked && selectionInfo(this.host.syncDoc(), picked.id)) ?? "";
      this.modeInfo.value = on
        ? {
          mode: this.mode,
          text: this.mode === "edit" ? tr("vis.modeEdit") : tr("vis.modeInsert", { dur: durName(this.curDur) }) + (this.curVoice !== null ? tr("vis.modeVoice", { n: this.curVoice }) : ""),
        }
        : null;
      this.beatIssues.value = on ? this.nav.beat.count : 0;
      this.tick.value = this.tick.peek() + 1;
    });
    this.nav.beat.draw(this.pages, this.overlay.geom, on);
    if (!on) return;
    const sel = this.host.view.state.selection.main;
    if (this.breaks.pickedBreak && (!sel.empty || sel.head !== this.breaks.pickedBreak.sel)) this.breaks.pickedBreak = null;
    if (this.showFormatMarks && !keepBreaks) this.overlay.drawBreaks(sel.from, sel.to);
    // 光标与方块都只在谱面有焦点时画（没点过谱面不亮光标）
    const focused = document.activeElement === this.host.scorePane;
    if (sel.empty) {
      if (focused) this.overlay.drawInsertCaret(sel.head);
    } else if (focused) this.overlay.drawEditBlock(sel.from, sel.to);
  }

  /** 当前格式能不能做这个动作（菜单不列、面板灰掉）。 */
  available(a: VisualAction): boolean {
    if (NOT_ON_JIANPU.has(a.id) && this.onJianpu()) return false;
    const model = this.host.modelEditing();
    // 文本格式的多声部各写各的 `V:`，新插的音跟着光标所在的那一行走，没有「当前声部」可换
    if (a.id === "voice.set") return model;
    // 文本格式的音按调号读，「调号…」本来就是重读，不列两个一样的
    if (a.id === "meas.keyReread") return model;
    if (this.textDeco(a.id)) return true;
    if (a.id === "chord.add" || XML_ONLY.has(a.id)) return model || (BRIDGED.has(a.id) && !!this.host.bridgeModel);
    // 「每遍换行 / 换页」写的是 123 投影分遍的断点，MusicXML 存不下
    if (model && (a.id === "brk.lineAll" || a.id === "brk.pageAll")) return false;
    // Muse 简谱没有换页的写法（别的文本格式要么有符号，要么能整行重切）
    if (a.id === "brk.page" || a.id === "brk.pageAll") {
      const d = this.host.editDialect();
      return model || !d || d.pageBreak !== null || !!d.relayoutBreaks;
    }
    if (a.id === "review.confirm" || a.id === "compare.style") return !!this.host.review?.();
    if (a.group === "meas") return model || !!this.host.editDialect()?.measure;
    if (a.group === "tab") return (model || !!this.host.bridgeModel) && this.tab.selectionStringed();
    return true;
  }

  /** 这种格式在原文里就能写的装饰（`EditDialect.deco`）：直接在音符旁边加减，不借道整份重写。改模型的格式、写不出的为 null */
  private textDeco(id: string): DecoKind | null {
    if (!id.startsWith("deco.") || this.host.modelEditing()) return null;
    const kind = id.slice(5) as DecoKind;
    return this.host.editDialect()?.deco?.names[kind] ? kind : null;
  }

  /** 眼前画的是简谱（简谱、投影，或简谱的叠加核对） */
  private onJianpu(): boolean {
    const s = this.host.surfaceKind();
    return s === "jianpu" || (s === "recognize" && this.host.scoreKindNow() === "jianpu");
  }

  /** 文本格式的小节操作（`measureops.ts`）。 */
  private measureText(id: string, value: string | null): boolean {
    const c = this.editCtx();
    if (!c) return true;
    return this.apply(measureEdit(c, id, value));
  }

  status(text: string): true {
    this.host.setStatus(text);
    return true;
  }

  // ---------------- 键盘 ----------------

  private onKeyDown(ev: KeyboardEvent): void {
    if (!this.host.visualEnabled() || inlineEditing()) return;
    const hit = keyHit(ev, this.keySet());
    if (!hit) return;
    if (CLIPBOARD_ACTIONS.has(hit.action.id)) return; // 交给随后的 copy / cut / paste 事件
    if (this.runChecked(hit.action, hit.key)) {
      ev.preventDefault();
      ev.stopPropagation();
    }
  }

  /** 键盘、面板、菜单共用的入口：模式不对不做；索引落后于原文（刚撤销、刚在代码区打过字）先重排，免得按旧偏移改错地方。 */
  private runChecked(a: VisualAction, key = ""): boolean {
    if (a.modes && !a.modes.includes(this.mode)) return false;
    if (!this.host.syncFresh()) void this.host.reloadNow();
    return this.run(a, key);
  }

  /** 给面板与菜单用的那一面 */
  readonly runner: MenuRunner = this.makeRunner();

  /** 模型那一路（`.musicxml`）向控制器要的东西 */
  readonly modelCtx: ModelActionCtx = this.makeModelCtx();
  /** ABC / 123 借道改模型用的上下文：读写换成 `bridgeModel` / `bridgeWrite` */
  private readonly bridgeCtx: ModelActionCtx = this.makeModelCtx({
    freshModel: () => this.host.bridgeModel?.() ?? null,
    writeModel: (doc) => this.host.bridgeWrite?.(doc) ?? this.host.view.state.doc.toString(),
    // 改完按模型位置认回选区：同一种 MusicXML 形状里认（元素 id 与索引的相同）
    syncDoc: () => this.host.bridgeModel?.() ?? null,
  });
  /** 这份文档借道整份重写已经问过（原文不是标准写法时问一次：注释、手排的换行空格会按标准写法重排） */
  private bridgeAsked = false;

  /** 文本格式里有大谱表（某个声部是另一个声部的下一条谱表） */
  private grandStaffText(): boolean {
    return !!this.host.syncDoc()?.songs.some((s) => s.parts.some((p) => p.staffOf));
  }

  private async runBridged(a: VisualAction, key: string): Promise<void> {
    if (!this.bridgeAsked) {
      const doc = this.host.bridgeModel?.();
      const same = doc ? this.host.bridgeWrite?.(doc) === this.host.view.state.doc.toString() : false;
      if (!same && !(await askConfirm({ title: tr("ve.bridgeTitle"), message: tr("ve.bridgeBody"), ok: tr("ve.bridgeOk") }))) return;
      this.bridgeAsked = true;
    }
    runModelAction(this.bridgeCtx, a, key);
  }

  private makeModelCtx(over: Partial<Pick<ModelActionCtx, "freshModel" | "writeModel" | "syncDoc">> = {}): ModelActionCtx {
    const ctl = this;
    return {
      get view() {
        return ctl.host.view;
      },
      get sync() {
        return ctl.host.sync;
      },
      get curDur() {
        return ctl.curDur;
      },
      get curVoice() {
        return ctl.curVoice;
      },
      get pickedChordNote() {
        return ctl.pointer.pickedChordNote();
      },
      get fretInput() {
        return { string: ctl.tab.string, join: ctl.tab.joined };
      },
      prompt: (hint, initial) => new Promise((resolve) => {
        const first = ctl.selectedEntries()[0] ?? [...ctl.nav.navigable()].reverse().find((e) => e.to <= ctl.host.view.state.selection.main.head);
        const anchor = (first && ctl.overlay.elOfEntry(first)) ?? ctl.host.scorePane;
        openInlineEditor(anchor, initial, ({ value }) => {
          ctl.host.scorePane.focus({ preventScroll: true });
          resolve(value);
        }, hint);
      }),
      freshModel: over.freshModel ?? (() => ctl.host.freshModel()),
      writeModel: over.writeModel ?? ((doc) => ctl.host.writeModel(doc)),
      syncDoc: over.syncDoc ?? (() => ctl.host.syncDoc()),
      reloadNow: () => ctl.host.reloadNow(),
      setStatus: (t) => ctl.host.setStatus(t),
      select: (f, t) => ctl.select(f, t),
      navigable: () => ctl.nav.navigable(),
      selectedEntries: () => ctl.selectedEntries(),
      play: (midi) => {
        if (ctl.noteSound && !ctl.host.playbackBusy()) void ctl.preview.play(midi);
      },
    };
  }

  private makeRunner(): MenuRunner {
    const ctl = this;
    return {
      get mode(): VisualMode {
        return ctl.mode;
      },
      get surface() {
        return ctl.host.surfaceKind();
      },
      get keySet() {
        return ctl.keySet();
      },
      run: (a, key) => ctl.runChecked(a, key),
      available: (a) => ctl.available(a),
      // 动作刚打开了就地输入框（调号、文字、跳到小节…）：焦点归它，抢回来它当场就收了
      refocus: () => {
        if (!inlineEditing()) ctl.host.scorePane.focus({ preventScroll: true });
      },
    };
  }

  /** 右键：先按点击的规则选中（音符 / 记号 / 换行符 / 空白处落插入光标），再按选中的是什么弹菜单。 */
  private onContextMenu(ev: MouseEvent): void {
    if (!this.host.visualEnabled()) return;
    ev.preventDefault();
    this.host.scorePane.focus({ preventScroll: true });
    if (!this.host.syncFresh()) void this.host.reloadNow();
    const entry = this.host.entryAtTarget(hitThroughOverlay(ev));
    const sel = this.host.view.state.selection.main;
    let target: MenuTarget = "other";
    const onBreak = ev.target instanceof Element && ev.target.closest(".vis-break");
    if (onBreak) {
      this.pointer.handleClick(ev, null);
      target = "break";
    } else if (entry && isText(entry)) {
      this.pointer.handleClick(ev, entry);
      // 歌词字：菜单上有挪格（识别字整串错开时用）
      if (entry.kind === "lyric") target = "mark";
    } else if (entry) {
      // 点在已选中的范围里就不动选区（右键一段选区整体操作）
      const inside = entry.from < sel.to && entry.to > sel.from && !sel.empty;
      if (!inside) {
        const span = this.noteSel(entry);
        this.select(span.from, span.to);
      }
      // 小节线、增时线与换行符一样：菜单上只有删除与撤销/重做
      target = entry.kind === "mark" ? "mark"
        : entry.kind === "break" || entry.kind === "barline" || entry.kind === "sustain" ? "break"
        : "note";
    } else if (this.pointer.handleClick(ev, null)) {
      target = this.mode === "insert" ? "caret" : "note";
    }
    showMenu(ev.clientX, ev.clientY, target, this.runner);
  }

  /** 按动作 id 执行（没有键位的动作，脚本与外部入口用）。 */
  runById(id: string, key = ""): boolean {
    const a = VISUAL_ACTIONS.find((x) => x.id === id);
    return a ? this.run(a, key) : false;
  }

  /** 执行一个动作（键盘、菜单、面板共用）。做了返回 true。`key` 是按下的键（唱名动作要知道是几）。 */
  run(a: VisualAction, key = ""): boolean {
    if (a.id === "tab.focus") return this.tab.setTabFocus(!this.tab.tabFocus);
    if (a.id === "tab.fret") {
      // 8、9 两个键只在六线谱上有用（1–7、0 平时是唱名）
      if (this.keySet() !== "tab") return this.status(tr("ve.tabFocusHint"));
      key = String(this.tab.typeFret(Number(key)));
    } else this.tab.lastFret = null;
    if (a.id === "tab.noteUp") return this.tab.moveString(-1);
    if (a.id === "tab.noteDown") return this.tab.moveString(1);
    if (a.id === "play.toggle") {
      this.host.togglePlay();
      return true;
    }
    if (TAB_EDITS.has(a.id) && !this.tab.selectionStringed()) {
      this.host.setStatus(tr("ve.tabOnlyStringed"));
      return true;
    }
    const deco = this.textDeco(a.id);
    if (deco) return this.editNotes((c, f, t) => toggleDeco(c, f, t, deco));
    if (this.host.modelEditing()) {
      const r = runModelAction(this.modelCtx, a, key);
      if (r !== null) return r;
    } else if (this.host.bridgeModel && (BRIDGED.has(a.id) || (this.grandStaffText() && (STAFF_BRIDGED.has(a.id)
      || (a.id.startsWith("del.") && this.selectedEntries().some((e) => e.kind === "barline")))))) {
      void this.runBridged(a, key);
      return true;
    }
    switch (a.id) {
      case "note.digit": return this.digit(Number(key));
      case "note.letter": return this.letter(key);
      case "oct.up": return this.pitchEdit((c, f, t) => shiftOctave(c, f, t, 1));
      case "oct.down": return this.pitchEdit((c, f, t) => shiftOctave(c, f, t, -1));
      case "step.up": return this.pitchEdit((c, f, t) => stepDegree(c, f, t, 1));
      case "step.down": return this.pitchEdit((c, f, t) => stepDegree(c, f, t, -1));
      case "semi.up": return this.pitchEdit((c, f, t) => stepSemitone(c, f, t, 1));
      case "semi.down": return this.pitchEdit((c, f, t) => stepSemitone(c, f, t, -1));
      case "acc.sharp": return this.editNotes((c, f, t) => setAccidental(c, f, t, "sharp"), true);
      case "acc.flat": return this.editNotes((c, f, t) => setAccidental(c, f, t, "flat"), true);
      case "acc.natural": return this.editNotes((c, f, t) => setAccidental(c, f, t, "natural"), true);
      case "dur.dot": return this.editNotes(toggleDot);
      case "dur.set": return this.durationTo(halvingsOfKey(key));
      case "dur.halve": return this.duration(-1);
      case "dur.double": return this.duration(1);
      case "sus.add": return this.sustain();
      case "slur.toggle": return this.editNotes(toggleSlur);
      case "tie.toggle": return this.editNotes(toggleTie);
      case "tuplet.toggle": return this.editNotes(toggleTupletText);
      case "deco.fermata": case "deco.accent": return this.status(tr("vis.noDeco"));
      case "bar.insert": return this.insertAtCursor((c, pos) => insertToken(c, pos, c.dialect.barline));
      case "brk.line": case "brk.lineAll": return this.breaks.layoutBreak("line", a.id === "brk.lineAll") || this.breaks.insertBreakAt(false);
      case "brk.page": case "brk.pageAll": return this.breaks.layoutBreak("page", a.id === "brk.pageAll") || this.breaks.insertBreakAt(true);
      case "del.forward": return this.breaks.layoutBreak("forward", false) || this.remove(1);
      case "del.back": return this.breaks.layoutBreak("back", false) || this.remove(-1);
      case "mode.insert": return this.toInsert();
      case "mode.edit": return this.toEdit();
      case "nav.prev": return this.nav.move(-1, false);
      case "nav.next": return this.nav.move(1, false);
      case "nav.extendPrev": return this.nav.move(-1, true);
      case "nav.extendNext": return this.nav.move(1, true);
      case "sel.all": return this.nav.selectAll();
      case "chord.add":
        this.host.setStatus(tr("ve.chordOnlyXml"));
        return true;
      case "meas.append": case "meas.insert": case "meas.delete":
      case "bar.single": case "bar.double": case "bar.final": case "bar.repeatStart": case "bar.repeatEnd":
      case "volta.1": case "volta.2":
      case "jump.segno": case "jump.coda": case "jump.dc": case "jump.ds": case "jump.fine":
        return this.measureText(a.id, null);
      case "meas.key": case "meas.time": case "meas.tempo": {
        const hint = a.id === "meas.key" ? tr("ve.hint.key") : a.id === "meas.time" ? tr("ve.hint.time") : tr("ve.hint.tempo");
        void this.modelCtx.prompt(hint, "").then((v) => {
          if (v !== null) this.measureText(a.id, v);
        });
        return true;
      }
      case "voice.set": {
        this.curVoice = Number(key) || 1;
        this.host.setStatus(this.host.modelEditing()
          ? tr("ve.voiceNow", { n: this.curVoice })
          : tr("ve.voiceOnlyXml"));
        this.refresh();
        return true;
      }
      case "nav.measPrev": return this.nav.measureJump(-1, false);
      case "nav.measNext": return this.nav.measureJump(1, false);
      case "nav.extendMeasPrev": return this.nav.measureJump(-1, true);
      case "nav.extendMeasNext": return this.nav.measureJump(1, true);
      case "nav.gotoMeasure":
        void this.modelCtx.prompt(tr("ve.gotoPrompt"), "").then((v) => {
          this.host.scorePane.focus({ preventScroll: true });
          if (v !== null && v.trim()) this.nav.gotoMeasure(Number(v.trim()));
        });
        return true;
      case "edit.copy": this.clips.copy(); return true;
      case "edit.cut": return this.clips.cut();
      case "edit.paste": return this.clips.paste(clipFor(null), null);
      case "edit.repeat": return this.clips.repeat();
      case "edit.transpose": return this.openPitch("transpose");
      case "edit.transcribe": return this.openPitch("transcribe");
      case "lyric.entry": return this.entry.startLyrics();
      case "chord.entry": return this.entry.startChords();
      case "text.entry": return this.entry.startAttached("annotation");
      case "dyn.set": return this.entry.toggleDynamic(key);
      case "dyn.entry": return this.entry.startAttached("dynamic");
      case "nav.home": return this.nav.rowEdge(-1);
      case "nav.end": return this.nav.rowEdge(1);
      case "move.prev": return this.moveText(-1, false, "both");
      case "move.next": return this.moveText(1, false, "both");
      case "move.measPrev": case "move.measNext":
        this.host.setStatus(tr("ve.moveLyricOneNote"));
        return true;
      case "span.endPrev": return this.moveText(-1, false, "end");
      case "span.endNext": return this.moveText(1, false, "end");
      case "sel.beamGroup": return this.nav.selectBeamGroup();
      case "issue.next": return this.nav.nextIssue(1);
      case "issue.prev": return this.nav.nextIssue(-1);
      case "review.confirm": case "compare.style": {
        const review = this.host.review?.();
        if (!review) return false;
        if (a.id === "review.confirm") review.confirm();
        else review.flipStyle();
        return true;
      }
      case "meas.keyReread":
        // 文本格式的音按调号读（简谱数字、ABC 音名），只改调号字段本来就是重读
        void this.modelCtx.prompt(tr("ve.hint.keyReread"), "").then((v) => {
          if (v !== null) this.measureText("meas.key", v);
        });
        return true;
      case "meas.clef": case "meas.clefReread": case "wedge.cresc": case "wedge.dim": case "ottava.up": case "ottava.down": case "grace.toggle":
      case "deco.staccato": case "deco.tenuto": case "deco.marcato": case "deco.staccatissimo": case "deco.fermataInv":
      case "deco.trill": case "deco.mordent": case "deco.turn":
        this.host.setStatus(tr("ve.onlyXml"));
        return true;
      case "mark.next": return this.cycleMark(1);
      case "mark.prev": return this.cycleMark(-1);
      case "view.formatMarks": this.toggleFormatMarks(); return true;
      case "edit.undo": return this.afterHistory(undo(this.host.view));
      case "edit.redo": return this.afterHistory(redo(this.host.view));
    }
    return false;
  }

  /** 改代码区选区（谱面高亮、叠加层由 App 的选区监听刷新）。 */
  select(from: number, to: number): void {
    this.host.view.dispatch({ selection: { anchor: from, head: to }, scrollIntoView: true });
  }

  /** 一个条目在原文里的区间。音符按它自己的 token（不含增时线）。 */
  spanOfEntry(e: SyncEntry): { from: number; to: number } {
    return { from: e.from, to: e.to };
  }

  /** 选中一个条目时的区间：音符只罩音头（不带减时线、附点、括号），其余整个条目。 */
  noteSel(e: SyncEntry): { from: number; to: number } {
    if (e.kind !== "note" && e.kind !== "grace") return this.spanOfEntry(e);
    const c = this.editCtx(true);
    return c ? noteSpans(c, e).head : this.spanOfEntry(e);
  }

  /** 一个元素「连同它的增时线」的结尾：插入光标落在音符后面时，要落到它最后一条增时线后面。 */
  groupEnd(e: SyncEntry): number {
    if (e.kind === "grace") return graceBraces(this.host.view.state, e).to;
    if (e.kind !== "note") return e.to;
    let end = e.to;
    for (const s of this.nav.navigable()) {
      if (s.from < e.to) continue;
      if (s.kind === "sustain" && s.id === e.id) end = s.to;
      else break;
    }
    return end;
  }

  /** 选区碰到的条目（编辑模式；选中音头时整个音符也算选中）。 */
  selectedEntries(): SyncEntry[] {
    const sel = this.host.view.state.selection.main;
    return this.nav.selectable().filter((e) => e.from < sel.to && e.to > sel.from);
  }

  private toInsert(): boolean {
    const sel = this.host.view.state.selection.main;
    const last = this.selectedEntries().pop();
    const at = last ? this.groupEnd(last) : sel.to;
    this.select(at, at);
    return true;
  }

  private toEdit(): boolean {
    const head = this.host.view.state.selection.main.head;
    const nav = this.nav.navigable();
    const before = [...nav].reverse().find((e) => e.to <= head);
    const pick = before ?? nav.find((e) => e.from >= head);
    if (!pick) return false;
    const span = this.noteSel(pick);
    this.select(span.from, span.to);
    return true;
  }

  /** 选区里的音（按原文顺序；试听的循环段用）。插入模式为空。 */
  selectedNoteIds(): number[] {
    if (this.host.view.state.selection.main.empty) return [];
    return [...new Set(this.selectedEntries().filter((e) => e.kind === "note").map((e) => e.id))];
  }

  /** 要开「移调与转记」：界面层看到就弹表单（`ui/panels/PitchDialog.tsx`） */
  readonly pitchRequest = signal<PitchRequest | null>(null);

  private openPitch(tab: PitchRequest["tab"]): boolean {
    const song = this.host.syncDoc()?.songs[0];
    this.pitchRequest.value = {
      tab,
      fifths: song?.key?.fifths ?? song?.parts[0]?.measures[0]?.attrs?.key?.fifths ?? 0,
      hasSelection: !this.host.view.state.selection.main.empty && this.selectedEntries().some((e) => e.kind === "note" || e.kind === "grace"),
    };
    return true;
  }

  /** 全曲换调，或选中的音移几个半音（`transpose.ts`） */
  applyTranspose(whole: boolean, n: number): void {
    this.host.scorePane.focus({ preventScroll: true });
    if (!this.host.syncFresh()) void this.host.reloadNow();
    if (this.host.modelEditing()) {
      transposeModel(this.modelCtx, whole, n);
      return;
    }
    const c = this.editCtx();
    if (!c) return;
    if (whole) this.apply(transposeText(c, n));
    else this.editNotes((cc, f, t) => shiftSemitones(cc, f, t, n), true);
  }

  /** 只换记谱的调号，音高不变（`transcription.ts`） */
  applyTranscription(options: TranscriptionOptions): void {
    this.host.scorePane.focus({ preventScroll: true });
    runTranscription(this.host, options, () => this.editCtx(true));
  }

  saveTranscriptionPresets(s: TranscriptionSettings): void {
    this.transcriptionPresets = s.transcriptionPresets;
    this.transcriptionPreset = s.transcriptionPreset;
    this.host.saveSettings();
  }

  /** 全曲属性现在是什么、这种格式改得了哪几样（右栏「属性」） */
  songProps(): { now: SongProps; can: ReadonlySet<SongField> } | null {
    const now = readSongProps(this.host.syncDoc());
    if (!now) return null;
    if (this.host.modelEditing()) return { now, can: new Set<SongField>(["title", "key", "time", "tempo"]) };
    const c = this.editCtx(true);
    return { now, can: c ? songFieldsOf(c) : new Set() };
  }

  /** 改全曲属性：光标、选区不动 */
  setSongProp(field: SongField, value: string | number): void {
    if (!this.host.syncFresh()) void this.host.reloadNow();
    const now = readSongProps(this.host.syncDoc());
    if (!now) return;
    const text = this.host.view.state.doc.toString();
    let changes: ChangeSpec[] | null;
    if (!this.host.modelEditing()) {
      const c = this.editCtx();
      changes = c && songFieldText(c, field, value, now);
    } else if (field === "title") {
      changes = xmlTitleText(text, now.title, String(value));
    } else {
      const doc = this.host.freshModel();
      if (doc) songFieldModel(doc, field, value);
      const next = doc ? this.host.writeModel(doc) : text;
      changes = next === text ? null : [diffRegion(text, next)];
    }
    if (!changes?.length) return;
    this.host.view.dispatch({ changes, userEvent: "input.visual" });
    void this.host.reloadNow();
  }

  /** 撤销/重做之后马上重排（谱面与索引跟上）。 */
  private afterHistory(done: boolean): boolean {
    if (done) void this.host.reloadNow();
    return done;
  }

  // ---------------- 改谱 ----------------

  /** 能改谱时给出动作上下文；不能改（格式没有 dialect、没有模型）时在状态栏说明并返回 null。 */
  editCtx(quiet = false): EditCtx | null {
    const dialect = this.host.editDialect();
    if (!dialect || !this.host.syncDoc()) {
      if (!quiet) this.host.setStatus(tr("vis.unsupported"));
      return null;
    }
    return { state: this.host.view.state, sync: this.host.sync, dialect, doc: this.host.syncDoc() };
  }

  /** 把一次动作的结果落进代码区（进撤销记录），马上重排。出错就在状态栏说明。 */
  apply(out: EditOutcome, sound = false): boolean {
    if (isError(out)) {
      this.host.setStatus(out.error);
      return true; // 键已经被认下了，只是这回做不了
    }
    const { state } = this.host.view;
    let changes: ChangeSpec = out.changes;
    let anchor = out.anchor;
    let head = out.head;
    const post = this.host.editDialect()?.postEdit;
    if (post) {
      // 连带修正（`.jpwabc` 的歌词锚点）与这次改动并成一步，撤销时一起撤
      const cs = state.changes(out.changes);
      const newText = cs.apply(state.doc).toString();
      const fixed = post(state.doc.toString(), newText, (p) => cs.mapPos(p, 1));
      if (fixed !== newText) {
        const cs2 = ChangeSet.of([diffRegion(newText, fixed)], newText.length);
        changes = cs.compose(cs2);
        anchor = cs2.mapPos(anchor, -1);
        head = cs2.mapPos(head, 1);
      }
    }
    this.host.view.dispatch({
      changes,
      selection: { anchor, head },
      userEvent: "input.visual",
      scrollIntoView: true,
    });
    void this.host.reloadNow();
    if (sound) this.sound();
    return true;
  }

  private editNotes(fn: (c: EditCtx, from: number, to: number) => EditOutcome, sound = false): boolean {
    const c = this.editCtx();
    if (!c) return true;
    const sel = c.state.selection.main;
    return this.apply(fn(c, sel.from, sel.to), sound);
  }

  /** 插入模式：光标处；编辑模式：选中那段（连同最后一个音符的增时线）之后。 */
  insertPos(c: EditCtx): number {
    const sel = c.state.selection.main;
    if (sel.empty) return sel.head;
    const last = this.selectedEntries().pop();
    return last ? groupEnd(c, last) : sel.to;
  }

  private insertAtCursor(fn: (c: EditCtx, pos: number) => EditOutcome): boolean {
    const c = this.editCtx();
    if (!c) return true;
    return this.apply(fn(c, this.insertPos(c)));
  }

  /** 改音高（音级、半音、八度）：编辑模式改选中的；插入模式改光标前刚插的那个音，光标留在它后面。 */
  private pitchEdit(fn: (c: EditCtx, from: number, to: number) => EditOutcome): boolean {
    const c = this.editCtx();
    if (!c) return true;
    const sel = c.state.selection.main;
    if (!sel.empty) return this.apply(fn(c, sel.from, sel.to), true);
    const prev = [...this.nav.navigable()].reverse().find((e) => e.to <= sel.head);
    if (prev?.kind !== "note") {
      this.host.setStatus(tr("ve.selectNote"));
      return true;
    }
    const out = fn(c, prev.from, prev.to);
    if (isError(out)) return this.apply(out);
    const caret = c.state.changes(out.changes).mapPos(sel.head, 1);
    return this.apply({ ...out, anchor: caret, head: caret }, true);
  }

  private letter(key: string): boolean {
    const c = this.editCtx();
    if (!c) return true;
    const sel = c.state.selection.main;
    if (!sel.empty) return this.apply(setLetter(c, sel.from, sel.to, key), true);
    return this.apply(insertLetter(c, sel.head, key, this.curDur), true);
  }

  private digit(d: number): boolean {
    const c = this.editCtx();
    if (!c) return true;
    const sel = c.state.selection.main;
    if (!sel.empty) return this.apply(setDegree(c, sel.from, sel.to, d), true);
    return this.apply(insertNote(c, sel.head, d, this.curDur), true);
  }

  /** `_` / `=`：编辑模式改选中音符，插入模式改「当前时值」。 */
  private duration(dir: -1 | 1): boolean {
    const sel = this.host.view.state.selection.main;
    if (sel.empty) {
      const h = this.curDur.halvings - dir;
      // 唱名键组里比四分音符长的用增时线写；别的键组能直接选二分、全音符
      const min = this.keySet() === "jianpu" ? 0 : -2;
      if (h < min || h > 4) {
        this.host.setStatus(tr(h < min ? "vis.durMax" : "vis.durMin"));
        return true;
      }
      this.curDur = { ...this.curDur, halvings: h };
      this.refresh();
      return true;
    }
    return this.editNotes(dir < 0 ? halve : double);
  }

  /** 直接设时值：编辑模式改选中的音，插入模式改「当前时值」。 */
  private durationTo(halvings: number): boolean {
    if (!this.host.view.state.selection.main.empty) return this.editNotes((c, f, t) => setDuration(c, f, t, halvings));
    this.curDur = { halvings, dots: 0 };
    this.refresh();
    return true;
  }

  /** `-`：编辑模式给选中的（最后一个）音符加增时线；插入模式在光标处插一条。 */
  private sustain(): boolean {
    const c = this.editCtx();
    if (!c) return true;
    const sel = c.state.selection.main;
    if (!sel.empty) {
      const note = notesIn(c, sel.from, sel.to).pop();
      return this.apply(note ? addSustain(c, note) : noNote(c, sel.from, sel.to));
    }
    if (c.dialect.sustain === "inline") {
      // 增时线写在音符 token 里的格式：加到光标前那个音符上
      const prev = [...this.nav.navigable()].reverse().find((e) => e.to <= sel.head && e.kind === "note");
      if (!prev) return true;
      const out = addSustain(c, prev);
      if (!isError(out)) out.anchor = out.head; // 仍是插入模式，光标落在音符后
      return this.apply(out);
    }
    return this.apply(insertToken(c, sel.head, "-"));
  }

  /** Delete / Backspace。编辑模式删选中的；插入模式删光标后面 / 前面那个元素。 */
  private remove(dir: -1 | 1): boolean {
    const c = this.editCtx();
    if (!c) return true;
    const sel = c.state.selection.main;
    // 点中的文本谱换行（原文里没有符号）：与下一行合并
    if (this.breaks.pickedBreak && sel.empty && sel.head === this.breaks.pickedBreak.sel) {
      const after = this.breaks.pickedBreak.after;
      this.breaks.pickedBreak = null;
      return this.breaks.relayoutBreak(c, after, false, false);
    }
    // 选中的是代码行末的换行符（ABC 的换行）
    if (!sel.empty && c.dialect.lyricBlockByCodeLine && c.state.doc.sliceString(sel.from, sel.to) === "\n") {
      return this.apply(deleteBreak(c, { kind: "break", from: sel.from, to: sel.to, id: -1, verse: null }));
    }
    // 插入光标贴着一处虚拟换行（行首退格、行末 Delete）：删的是换行，不是隔壁的元素
    const vb = sel.empty ? this.breaks.virtualBreakBeside(sel.head, dir) : null;
    if (vb) return this.breaks.deleteVirtualBreak(c, vb);
    // 选中的是附点：只去掉附点
    if (this.pointer.pickedDot()) return this.apply(toggleDot(c, sel.from, sel.to));
    // 选中的是减时线：只去掉减时线（时值回到四分音符）
    if (this.pointer.pickedBeams()) return this.apply(clearBeams(c, sel.from, sel.to));
    // 选中的是 token 里的一条增时线：只短一拍（`5---` → `5--`）
    if (this.pointer.pickedInlineSustain()) return this.apply(dropInlineSustain(c, sel.from, sel.to));
    let targets: SyncEntry[];
    if (sel.empty) {
      const nav = this.nav.selectable();
      const t = dir > 0 ? nav.find((e) => e.from >= sel.head) : [...nav].reverse().find((e) => e.to <= sel.head);
      if (!t) return true;
      // 退格退到增时线：只删这一条增时线（不连带音符）
      targets = [t];
    } else {
      const exact = this.host.sync.ordered().find((e) => e.from === sel.from && e.to === sel.to);
      // 选区恰好是某个条目：记号、换行、文字（单击选中的歌词字/页眉字段）整体删掉，其余按选区碰到的音符算
      targets = exact && (exact.kind === "mark" || exact.kind === "break" || isText(exact)) ? [exact] : this.selectedEntries();
    }
    if (targets.length === 0) {
      this.host.setStatus(tr("vis.nothingToDelete"));
      return true;
    }
    const brk = targets.find((e) => e.kind === "break");
    if (brk) {
      if (targets.length > 1) {
        this.host.setStatus(tr("vis.breakAlone"));
        return true;
      }
      return this.apply(deleteBreak(c, brk));
    }
    return this.apply(deleteEntries(c, targets));
  }

  /**
   * 挪选中的记号 / 歌词字（文本那一路，`moves.ts`）：歌词字整串挪一格、力度注记和弦名搬到相邻的音、圆滑线挪终点或整条。
   * 模型那一路（`.musicxml`）在 `modelops.ts::moveSelected`，不走这里。
   */
  moveText(delta: number, byMeasure: boolean, which: "both" | "start" | "end"): boolean {
    const endOnly = which !== "both";
    const c = this.editCtx();
    if (!c) return true;
    const sel = this.host.view.state.selection.main;
    if (sel.empty) {
      this.host.setStatus(tr("ve.selectToMoveMark"));
      return true;
    }
    const exact = this.host.sync.ordered().find((e) => e.from === sel.from && e.to === sel.to && (e.kind === "mark" || e.kind === "lyric"));
    const lyrics = this.host.sync.range(sel.from, sel.to).filter((e) => e.kind === "lyric");
    const ly = exact?.kind === "lyric" ? exact : lyrics[0];
    if (ly && !byMeasure && !endOnly) {
      // 选中几个字就只挪这几个（打谱软件的方向键都只动选中的东西），选一个字往回挪也只收它自己，与往后挪互逆
      const count = Math.max(1, lyrics.filter((e) => e.verseNo === ly.verseNo).length);
      return this.apply(shiftLyricText(c, ly, delta, count));
    }
    if (exact?.kind === "mark" && exact.markKind === "slur" && !byMeasure) return this.apply(moveSlurText(c, exact, which, delta));
    if (exact?.kind === "mark" && exact.markKind !== "slur" && !endOnly && !byMeasure) return this.apply(moveAttachedText(c, exact, delta));
    this.host.setStatus(tr(ly || exact ? "ve.moveLyricOneNote" : "ve.selectToMoveMark"));
    return true;
  }

  /** Tab：在选中音符挂的记号之间轮换（选中的已经是记号时从它往下接着轮）。 */
  private cycleMark(dir: -1 | 1): boolean {
    const sel = this.host.view.state.selection.main;
    const sync = this.host.sync;
    const at = sync.at(sel.from);
    if (!at) return false;
    const owner = at.kind === "mark" ? at.id : at.kind === "note" || at.kind === "sustain" ? at.id : null;
    if (owner === null) return false;
    const marks = sync.marksOf(owner);
    if (marks.length === 0) {
      this.host.setStatus(tr("vis.noMarks"));
      return true;
    }
    const cur = marks.findIndex((m) => m.from === at.from || m.pair?.from === at.from);
    const next = cur < 0
      ? (dir > 0 ? 0 : marks.length - 1)
      : (cur + dir + marks.length) % marks.length;
    const m = marks[next]!;
    // 第一次 Tab 之后再轮回到音符本身：多一格「音符」，轮完一圈回来
    if (cur >= 0 && ((dir > 0 && cur === marks.length - 1) || (dir < 0 && cur === 0))) {
      const note = sync.ordered().find((e) => e.kind === "note" && e.id === owner);
      if (note) {
        const span = this.noteSel(note);
        this.select(span.from, span.to);
        return true;
      }
    }
    this.select(m.from, m.to);
    this.host.setStatus(tr("vis.markSelected", { mark: markLabel(m) }));
    return true;
  }

  // 画在谱面上的编辑标记
  get geom(): CaretGeom { return this.overlay.geom; }

  // 复制、剪切、粘贴、重复
  copy(system?: boolean): Clip | null { return this.clips.copy(system); }
  repeat(): boolean { return this.clips.repeat(); }

  // 在谱面上移动、跳转与检查拍数
  get beat(): BeatNav { return this.nav.beat; }
  move(dir: -1 | 1, extend: boolean): boolean { return this.nav.move(dir, extend); }

}
