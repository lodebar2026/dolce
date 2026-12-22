// 分行：照原谱、按乐句、每行 N 小节三档的切换，手动断点，把现在的分行写进原文。
import type { ElementId } from "../model/doc";
import { measureDocument } from "../layout/painter";
import type { BarsOverflow, FitMeasure } from "../jianpu/phrase";
import { applyLayoutBreaks, layoutOf } from "../jianpu/layoutdoc";
import { applyBreakPlan, jianpuAddPlan, jianpuRemovePlan, projAddPlan, projRemovePlan, type BreakPlan } from "../jianpu/layoutbreak";
import { spliceComments } from "../jianpu/docrelayout";
import { emit123, emitAbc } from "../abcfamily/emit";
import { parse123, parseAbc } from "../abcfamily/parse";
import { dolce } from "../common/dolce";
import { singleVoice } from "./paintreq";
import { t, type MsgKey } from "../i18n";
import type { JianpuLayoutMode } from "../jianpu/profile";
import type { App } from "./app";

/** 工具栏「分行」三档：照原文 / 按乐句重排 / 每行 N 小节（后两档都重写原文）。 */
export type LineMode = "original" | "phrase" | "bars";

export class LineModeController {
  constructor(private readonly app: App) {}

  // 分行三档：缓存导入时的「原始排版」文本以便无损切回；_lineMode 记当前是哪一档（按乐句 / 每行 N 小节都是重排原文）。
  private _originalLayoutBtnEl: HTMLButtonElement | null = null;
  private _phraseBtnEl: HTMLButtonElement | null = null;
  private _barsBtnEl: HTMLButtonElement | null = null;
  private _barsSelEl: HTMLSelectElement | null = null;
  _origLayoutText: string | null = null;
  private _lineMode: LineMode = "original";
  /** 文本谱：上一次重排**产出的**那份原文。文本与它不同了就说明用户自己动过手。 */
  _phraseText: string | null = null;
  /** 当前「每行 N 小节」排的是几小节（不在这一档时 null）。 */
  private _barsAt: number | null = null;

  /** 「按乐句重排」开着没有。开着时五线谱另按乐句断（`staffPhraseLineStarts`），不跟简谱视图的行。
   *  123 / ABC 看当前档那个版面写的 `linebreak=phrase`（`%%layout`）；别的格式看工具栏档位，写了 `%%sing` 的投影档逐遍按乐句断行
   *  （在副本上挂投影版面，不进原文、不存文件，用户定 2026-11-24）。 */
  get phraseOn(): boolean {
    return this._lineMode === "phrase";
  }

  /** 每次重排/重渲染后同步乐句重排的基准文本与按钮可用性。
   *
   *  **用户手改过的文本就是新的「原始排版」基准**（切回按钮要还原到它）。重排后又手改的，
   *  也按「这就是新的原始排版」算——否则一按「原始排版」就把用户后来的编辑抹了。 */
  _syncPhraseBase(text: string): void {
    if (!this.app.adapter.caps.phraseRelayout) {
      this._disablePhrase();
      return;
    }
    if (this.app.layouts.inText) {
      this._syncLineModeFromText();
      this._setPhraseAvailable(true);
      return;
    }
    if (this._lineMode !== "original" && text !== this._phraseText) {
      this._lineMode = "original";
      this._setPhraseActive();
    }
    if (this._lineMode === "original") this._origLayoutText = text;
    this._setPhraseAvailable(true);
  }

  _disablePhrase(): void {
    this._origLayoutText = null;
    this._lineMode = "original";
    this._setPhraseActive();
    this._setPhraseAvailable(false);
  }

  setPhraseButtons(original: HTMLButtonElement, phrase: HTMLButtonElement, bars: HTMLButtonElement, barsSel: HTMLSelectElement): void {
    this._originalLayoutBtnEl = original;
    this._phraseBtnEl = phrase;
    this._barsBtnEl = bars;
    this._barsSelEl = barsSel;
    this._setPhraseActive();
    this._setPhraseAvailable(false);
  }

  private _setPhraseAvailable(available: boolean): void {
    const switchEl = this._phraseBtnEl?.closest<HTMLElement>(".layout-mode-switch");
    if (!switchEl) return;
    switchEl.hidden = !available;
    for (const el of [this._originalLayoutBtnEl, this._phraseBtnEl, this._barsBtnEl, this._barsSelEl]) {
      if (el) el.disabled = !available;
    }
    this.app._syncContextGroup(switchEl);
  }

  private _bakeBtnEl: HTMLButtonElement | null = null;

  /** 「固化断行」按钮：123 / ABC 的简谱档写了 `linebreak=` 按乐句或每行 N 小节时才露出 */
  setBakeButton(el: HTMLButtonElement): void {
    this._bakeBtnEl = el;
    this._setPhraseActive();
  }

  private _setPhraseActive(): void {
    if (this._bakeBtnEl) this._bakeBtnEl.hidden = !(this.app.layouts.inText && this.app.layoutMode === "original" && this.app.mode !== "mixed" && this._lineMode !== "original");
    const pairs: Array<[HTMLElement | null, LineMode]> = [
      [this._originalLayoutBtnEl, "original"], [this._phraseBtnEl, "phrase"], [this._barsBtnEl, "bars"],
    ];
    for (const [el, mode] of pairs) {
      el?.classList.toggle("active", this._lineMode === mode);
      el?.setAttribute("aria-pressed", String(this._lineMode === mode));
    }
    this._barsSelEl?.closest(".bars-per-line")?.classList.toggle("active", this._lineMode === "bars");
  }

  /** 切分行档：原始排版 / 按乐句重排 / 每行 `n` 小节。 */
  setLineMode(mode: LineMode, n?: number): void {
    if (!this.app.adapter.caps.phraseRelayout) return;
    if (this.app.layouts.inText) this._setLayoutLinebreak(mode, n);
    else this._setLineMode(mode, n);
  }

  /** 123 / ABC：档位按钮照当前档那个版面写的 `linebreak=`（第一首）亮 */
  private _syncLineModeFromText(): void {
    const doc = this.app.currentScoreDoc();
    const lb = layoutOf(doc?.songs[0], this.app.layouts.viewLayout)?.linebreak;
    const bars = lb?.startsWith("bars:") ? Number(lb.slice(5)) : NaN;
    this._lineMode = lb === "phrase" ? "phrase" : Number.isInteger(bars) ? "bars" : "original";
    this._barsAt = this._lineMode === "bars" ? bars : null;
    if (this._barsAt !== null && this._barsSelEl && [...this._barsSelEl.options].some((o) => o.value === String(bars))) this._barsSelEl.value = String(bars);
    this._setPhraseActive();
  }

  /** 切档（视图）后按钮跟着这一档的版面亮 */
  syncLineModeToView(): void {
    if (this.app.layouts.inText && this.app.adapter.caps.phraseRelayout) this._syncLineModeFromText();
  }

  /**
   * 123 / ABC 的分行三档：写当前档那个版面的 `linebreak=`（`%%layout`，规范 §9.1），每一首都写，`$` 不动；排版时在副本上落断行
   * （简谱档 `jianpu/layoutdoc.ts`，投影档 Rust 展开时）。「原始排版」= 去掉 `linebreak=`（简谱照 `$`，投影回缺省推断）。一次改动一步撤销。
   */
  private _setLayoutLinebreak(mode: LineMode, n?: number): void {
    const bars = n ?? this._barsN;
    const value = mode === "phrase" ? "phrase" : mode === "bars" ? `bars:${bars}` : "";
    const text = this.app.getText();
    const songs = Math.max(1, this.app.currentScoreDoc()?.songs.length ?? 1);
    let out = text;
    for (let i = 0; i < songs; i++) out = dolce().abcSetLayoutOption(out, i, this.app.layouts.viewLayout, "linebreak", value);
    if (out !== text) this.app.setText(out);
  }

  /**
   * VisualHost：谱面上增删版面断点（规范 123格式 §9.1）。123 / ABC 的投影档，与简谱档非照源断行（按乐句、每行 N 小节、装满）时接手：
   * 换行 / 换页写 `%%layout` 的 `break=` / `newpage=`（段中先切段），选中行首 / 行尾的音按退格 / Delete 删掉它前 / 后的断点。
   * 投影档缺省只管点中的那一遍（`pass=N`），`all` 管每一遍。没接手回 false（照常插 `$`、删音）。
   */
  layoutBreak(op: "line" | "page" | "back" | "forward", all: boolean, ids: readonly ElementId[]): boolean {
    if (!this.app.layouts.inText || this.app.mode !== "jp" || ids.length === 0) return false;
    const expanded = this.app.layoutMode === "expanded";
    if (!expanded && this._lineMode === "original") return false;
    const doc = this.app.currentScoreDoc();
    if (!doc) return false;
    const remove = op === "back" || op === "forward";
    let plan: BreakPlan | null;
    let song: number;
    let pass = 0;
    if (expanded) {
      const hit = this.app._projHit;
      if (!hit || !ids.includes(hit.id)) {
        if (remove) return false;
        this.app.setStatus(t("status.layoutBreakPick"));
        return true;
      }
      if (remove && !(op === "back" ? hit.rowFirst : hit.rowLast)) return false;
      const passes = this.app.painter.projPasses?.[hit.song];
      const pp = passes?.find((p) => p.no === hit.pass);
      if (!passes || !pp || !doc.songs[hit.song]) return false;
      song = hit.song;
      // 删：管这一遍的（带 `pass=N` 与不带的）都找；加：只有一遍或要管每一遍时不写 `pass=`
      pass = remove ? hit.pass : all || passes.length <= 1 ? 0 : hit.pass;
      plan = remove ? projRemovePlan(pp, hit.slot, op) : projAddPlan(pp, hit.slot, doc.songs[song]!);
    } else {
      const id = op === "back" ? ids[0]! : ids[ids.length - 1]!;
      song = doc.songs.findIndex((s) => s.parts.some((p) => p.measures.some((m) => m.elements.some((e) => e.id === id))));
      if (song < 0) return false;
      const starts = new Set(this.app.painter.lineStarts ?? []);
      plan = remove ? jianpuRemovePlan(doc.songs[song]!, id, op, (x) => starts.has(x)) : jianpuAddPlan(doc.songs[song]!, id);
      if (!plan) return false;
    }
    if (plan.kind === "hint") {
      this.app.setStatus(t(plan.key as MsgKey));
      return true;
    }
    const layout = this.app.layouts.nameOf(expanded ? "expanded" : "original");
    const out = applyBreakPlan(this.app.getText(), song, layout, pass, plan, op === "page", (x) => this._markInsertAt(x));
    if (out === null) {
      this.app.setStatus(t(remove ? "status.layoutBreakAuto" : "status.layoutBreakPick"));
      return true;
    }
    this.app.setText(out);
    return true;
  }

  /** 段落标记插在这个音前的原文偏移：连同写在它前面的和弦名、装饰、起弧一起让到后面 */
  private _markInsertAt(id: ElementId): number | null {
    const span = this.app.sync.spanOfNote(id);
    if (!span) return null;
    let at = span.from;
    for (const m of this.app.sync.marksOf(id)) if (m.id === id && m.from < at) at = m.from;
    return at;
  }

  /** 123 / ABC 的简谱档：把当前按版面排出的行写成 `$`（转给只认 `$` 的程序时用），简谱版面的 `linebreak=` 去掉 */
  bakeLineBreaks(): void {
    if (!this.app.layouts.inText || this.app.layoutMode !== "original") return;
    const doc = this.app.currentScoreDoc();
    const name = this.app.layouts.nameOf("original");
    const laid = doc && applyLayoutBreaks(doc, name, this.phraseMeasureFor("original"));
    if (!doc || !laid) {
      this.app.setStatus(t("status.bakeNothing"));
      return;
    }
    const emit = this.app.docFormat === "123" ? emit123 : emitAbc;
    let out = spliceComments(this.app.getText(), doc, emit(laid), (this.app.docFormat === "123" ? parse123 : parseAbc)(emit(laid)));
    for (let i = 0; i < laid.songs.length; i++) {
      out = dolce().abcSetLayoutOption(out, i, name, "linebreak", "");
    }
    this.app.setText(out);
  }

  /**
   * 「按乐句重排」「每行 N 小节」：**重排的是原文本身**，两档因此同时就位——文本谱一行 `Q:`（123 一个 `$`）
   * 就是谱面一行，投影档的行边界由 `jianpu/jianpuinput.ts` 转成换行条目。怎么写回原文由各格式
   * 的适配器给（`editor/formats.ts::relayoutText`）。
   * 两种重排都从**重排前那份原文**起算（互切、改 N 都不在重排结果上再排）；
   * 切回「原始排版」= 把那份原文放回去（逐字相同，Ctrl+Z 也能整体撤销）。
   */
  private _setLineMode(mode: LineMode, n?: number): void {
    const bars = n ?? this._barsN;
    if (this._lineMode === mode && (mode !== "bars" || bars === this._barsAt)) return;
    const base = this._lineMode === "original" ? this.app.getText() : this._origLayoutText;
    if (base === null) return;
    // 写了 `%%sing` 的投影档逐遍断行跟着档位走、不在原文里：原文没变也要切档重排
    const sing = this.app.conv._hasSing();
    if (mode === "original") {
      this._lineMode = "original";
      this._setPhraseActive();
      if (base !== this.app.getText()) this.app.setText(base);
      else if (sing) void this.app.reload(base);
      return;
    }
    const relayout = this.app.adapter.relayoutText;
    if (!relayout) return;
    try {
      let overflow: BarsOverflow | null = null;
      let kept = false;
      const measure = this._fanqiePhraseMeasure();
      const out = relayout(base, mode === "phrase"
        ? { kind: "phrase", measure, onKeep: () => { kept = true; } }
        : { kind: "bars", n: bars, measure, onOverflow: (at) => { overflow ??= at; } });
      // 放不下比「没变」要紧：原文本来就是每行 N 小节、纸却放不下时也得说
      const overflowText = (at: BarsOverflow): string => at.songs > 1
        ? t("status.barsOverflowSong", { n: bars, song: at.song + 1, line: at.line })
        : t("status.barsOverflow", { n: bars, line: at.line });
      if (out === base && this._lineMode === "original" && !(mode === "phrase" && sing)) {
        this.app.setStatus(overflow !== null ? overflowText(overflow)
          : kept ? t("status.phraseKeep")
          : t(mode === "phrase" ? "status.phraseSame" : "status.barsSame", { n: bars }));
        return;
      }
      this._origLayoutText = base;
      this._phraseText = out;
      this._lineMode = mode;
      this._barsAt = mode === "bars" ? bars : null;
      this._setPhraseActive();
      if (out !== this.app.getText()) this.app.setText(out);
      else if (sing) void this.app.reload(out);
      if (overflow !== null) this.app.setStatus(overflowText(overflow));
    } catch (e) {
      console.error("重排失败", e);
      this.app.setStatus(t("status.phraseFailed", { error: (e instanceof Error ? e.message : String(e)) }));
    }
  }

  /** 「每行 N 小节」的 N（工具栏下拉，记住上次选的）。 */
  private get _barsN(): number {
    const v = Number(this._barsSelEl?.value);
    return Number.isInteger(v) && v > 0 ? v : 4;
  }

  /**
   * 乐句重排的行长尺子：按当前档的纸、字号与样式量自然宽（`painter.ts::measureDocument`，与真正排版同一个引擎）。
   * 各格式同一把（`.jpwabc`、文本谱也量）——不量的那份乐句行在简谱档放不下，排版器整首按宽度重断，乐句全丢，
   * 几种格式就排得不一样了（「脚步」）。
   *
   * 尺子只在断句之后用：决定两两合并还是保持断句结果，有行放不下就整个放弃、保持原排版或均匀排版（两档都许合并，见 `jianpu/phrase.ts::contentBreaks`）。
   * 多声部的简谱档不给尺子（文本谱多声部不重断）。
   */
  private _fanqiePhraseMeasure(): FitMeasure | null {
    return this.phraseMeasureFor(this.app.layoutMode);
  }

  /** 某一档的乐句重排尺子（见上） */
  phraseMeasureFor(view: JianpuLayoutMode): FitMeasure | null {
    if (view === "original") {
      const doc = this.app.docFormat === "jpwabc" ? this.app._jpwDoc : this.app.currentScoreDoc();
      if (!doc || !singleVoice(doc)) return null;
    }
    const sheet = this.app.style.styleOf(view);
    const width = this.app.style.layoutPage.w;
    return (doc, song) => measureDocument(doc, sheet, width, view === "expanded", song);
  }
}
