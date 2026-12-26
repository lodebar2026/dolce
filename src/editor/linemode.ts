// 分行：照原谱、按乐句、每行 N 小节三档的切换，手动断点，把现在的分行写进原文。
import { signal } from "@preact/signals-core";
import type { ElementId, ScoreDoc } from "../model/doc";
import { measureDocument, type ProjHit } from "../layout/painter";
import type { BarsOverflow, FitMeasure } from "../jianpu/phrase";
import { applyLayoutBreaks, layoutOf } from "../jianpu/layoutdoc";
import {
  applyBreakPlan, jianpuAddPlan, jianpuRemovePlan, jianpuWrittenBreaks, projAddPlan, projRemovePlan, projWrittenBreaks,
  type BreakPlan,
} from "../jianpu/layoutbreak";
import { spliceComments } from "../jianpu/docrelayout";
import { emit123, emitAbc } from "../abcfamily/emit";
import { parse123, parseAbc } from "../abcfamily/parse";
import { dolce } from "../common/dolce";
import { singleVoice } from "./paintreq";
import { t, type MsgKey } from "../i18n";
import type { JianpuLayoutMode } from "../jianpu/profile";
import type { App } from "./app";
import type { LayoutBreakMark, LayoutBreakMarks } from "./visual/breakedit";

type BreakOp = "line" | "page" | "back" | "forward";
/** 在哪一首、哪一遍（0 = 每一遍）做什么 */
type BreakAt = { song: number; pass: number; plan: BreakPlan };

const BARS_KEY = "dolce-bars-per-line";
/** 「每行 N 小节」可选的 N */
export const BARS_CHOICES = [2, 3, 4, 5, 6, 7, 8] as const;

function loadBars(): number {
  try {
    const v = Number(localStorage.getItem(BARS_KEY));
    return (BARS_CHOICES as readonly number[]).includes(v) ? v : 4;
  } catch {
    return 4;
  }
}

/** 「分行」三档：照原文 / 按乐句重排 / 每行 N 小节（后两档都重写原文）。 */
export type LineMode = "original" | "phrase" | "bars";

export class LineModeController {
  constructor(private readonly app: App) {}

  // 分行三档：缓存导入时的「原始排版」文本以便无损切回；_lineMode 记当前是哪一档（按乐句 / 每行 N 小节都是重排原文）。
  _origLayoutText: string | null = null;
  /** 现在是哪一档 */
  readonly mode = signal<LineMode>("original");
  private get _lineMode(): LineMode { return this.mode.value; }
  private set _lineMode(v: LineMode) { this.mode.value = v; }
  /** 这种格式能不能重新分行 */
  readonly available = signal(false);
  /** 「每行 N 小节」的 N（记住上次选的） */
  readonly bars = signal(loadBars());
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
      this.available.value = true;
      return;
    }
    if (this._lineMode !== "original" && text !== this._phraseText) {
      this._lineMode = "original";
    }
    if (this._lineMode === "original") this._origLayoutText = text;
    this.available.value = true;
  }

  _disablePhrase(): void {
    this._origLayoutText = null;
    this._lineMode = "original";
    this.available.value = false;
  }

  /** 「把自动断行写进原文」能不能用：123 / ABC 的简谱档写了 `linebreak=` 按乐句或每行 N 小节时 */
  get canBake(): boolean {
    return this.app.layouts.inText && this.app.layoutMode === "original" && this.app.mode !== "mixed" && this._lineMode !== "original";
  }

  /** 切分行档：原始排版 / 按乐句重排 / 每行 `n` 小节。 */
  setLineMode(mode: LineMode, n?: number): void {
    if (!this.app.adapter.caps.phraseRelayout) return;
    if (n !== undefined) {
      this.bars.value = n;
      try {
        localStorage.setItem(BARS_KEY, String(n));
      } catch { /* 记不住就算了 */ }
    }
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
    if (this._barsAt !== null && (BARS_CHOICES as readonly number[]).includes(bars)) this.bars.value = bars;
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
    const bars = n ?? this.bars.peek();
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
   * 没选中音时按插入光标 `caret`：换行、换页断在光标处；光标紧贴行首时退格 / Delete 删那处断点，没有写明的断点就照常删音。
   * 投影档按 `SyncView.spot` 认是第几遍，缺省只管那一遍（`pass=N`），`all` 管每一遍。没接手回 false（照常插 `$`、删音）。
   */
  layoutBreak(op: "line" | "page" | "back" | "forward", all: boolean, ids: readonly ElementId[], caret: number | null): boolean {
    const app = this.app;
    if (!app.layouts.inText || app.mode !== "jp" || (ids.length === 0 && caret === null)) return false;
    const expanded = app.layoutMode === "expanded";
    const doc = app.currentScoreDoc();
    if (!doc || (!expanded && !this._sourceBreaksOff(doc))) return false;
    const remove = op === "back" || op === "forward";
    const at = expanded ? this._projBreak(op, all, ids, caret, doc) : this._jianpuBreak(op, ids, caret, doc);
    if (!at) return false;
    const { song, pass, plan } = at;
    // 光标旁边没有写明的断点：退格 / Delete 照常删音，不拦
    const typing = remove && caret !== null;
    if (plan.kind === "hint") {
      if (typing) return false;
      app.setStatus(t(plan.key as MsgKey));
      return true;
    }
    const layout = app.layouts.nameOf(expanded ? "expanded" : "original");
    const out = applyBreakPlan(app.getText(), song, layout, pass, plan, op === "page", (x) => this._markInsertAt(x));
    if (out === null) {
      if (typing) return false;
      app.setStatus(t(remove ? "status.layoutBreakAuto" : "status.layoutBreakPick"));
      return true;
    }
    this._setTextKeepingSel(out, !remove);
    return true;
  }

  /** 当前档不看原文里的 `$` / 换页（照第一首的版面）：按乐句、每行 N 小节、装满，或投影档照 `%%sing` 逐遍排、没写照源 */
  private _sourceBreaksOff(doc: ScoreDoc): boolean {
    const song = doc.songs[0];
    const lb = layoutOf(song, this.app.layouts.viewLayout)?.linebreak;
    if (lb === "phrase" || lb === "fill" || lb?.startsWith("bars:")) return true;
    return this.app.layoutMode === "expanded" && lb !== "source" && !!song?.singOrder?.length;
  }

  /** VisualHost：当前版面写明的断点各画在哪（投影档每遍各算一处）。不归版面管的档回 null */
  layoutBreakMarks(): LayoutBreakMarks | null {
    const app = this.app;
    const doc = app.layouts.inText && app.mode === "jp" ? app.currentScoreDoc() : null;
    if (!doc) return null;
    const marks: LayoutBreakMark[] = [];
    const expanded = app.layoutMode === "expanded";
    const { painter } = app;
    doc.songs.forEach((s, song) => {
      if (expanded) {
        for (const pp of painter.projPasses?.[song] ?? []) {
          for (const { slot, ...b } of projWrittenBreaks(pp)) {
            const el = painter.spotEl({ song, pass: pp.no, slot });
            if (el) marks.push({ ...b, el, song, pass: pp.no, key: `${song}/${pp.no}/${slot}` });
          }
        }
        return;
      }
      for (const b of jianpuWrittenBreaks(s, layoutOf(s, app.layouts.nameOf("original")))) {
        const el = app.syncView.noteEl(b.after);
        if (el) marks.push({ ...b, el, song, pass: 0, key: `${song}/0/${b.after}` });
      }
    });
    return { marks, sourceOff: this._sourceBreaksOff(doc) };
  }

  /** VisualHost：删掉点中的那处写明的断点 */
  removeLayoutBreak(m: LayoutBreakMark): void {
    const app = this.app;
    const layout = app.layouts.nameOf(app.layoutMode === "expanded" ? "expanded" : "original");
    const out = applyBreakPlan(app.getText(), m.song, layout, m.pass, m.plan, m.page, () => null);
    if (out === null) app.setStatus(t("status.layoutBreakAuto"));
    else this._setTextKeepingSel(out, false);
  }

  /** 投影档：断在哪一遍哪一处。该照常处理（不在断点旁）回 null */
  private _projBreak(op: BreakOp, all: boolean, ids: readonly ElementId[], caret: number | null, doc: ScoreDoc): BreakAt | null {
    const { painter, syncView } = this.app;
    const remove = op === "back" || op === "forward";
    const pick = (key: MsgKey): BreakAt | null => (remove ? null : { song: 0, pass: 0, plan: { kind: "hint", key } });
    let hit: ProjHit | null = null;
    // 断在 `hit` 之前（光标在行首、段首，前面那个音是演唱顺序里的上一个，不是原文里的）
    let before = false;
    let dir: "back" | "forward" = op === "back" ? "back" : "forward";
    if (caret === null) {
      for (const id of op === "back" ? ids : [...ids].reverse()) if ((hit = syncView.hitOf(id))) break;
      if (hit && remove && !(op === "back" ? hit.rowFirst : hit.rowLast)) return null;
    } else if (remove) {
      const side = this._caretBreakSide(caret, op);
      const near = syncView.around(caret);
      if (!side || !near) return null;
      hit = near.hit;
      dir = near.side === "next" ? "back" : "forward";
      if (!(dir === "back" ? hit.rowFirst : hit.rowLast)) return null;
    } else {
      const near = syncView.around(caret);
      hit = near?.hit ?? null;
      before = near?.side === "next";
    }
    if (!hit) return pick("status.layoutBreakPick");
    const passes = painter.projPasses?.[hit.song];
    const pp = passes?.find((p) => p.no === hit!.pass);
    const song = doc.songs[hit.song];
    if (!passes || !pp || !song) return null;
    let slot = hit.slot;
    if (before) {
      do slot--;
      while (slot >= 0 && pp.ids[slot] == null);
      if (slot < 0) return pick("vis.lineStart");
    }
    return {
      song: hit.song,
      // 删：管这一遍的（带 `pass=N` 与不带的）都找；加：只有一遍或要管每一遍时不写 `pass=`
      pass: remove ? hit.pass : all || passes.length <= 1 ? 0 : hit.pass,
      plan: remove ? projRemovePlan(pp, slot, dir) : projAddPlan(pp, slot, song),
    };
  }

  /** 简谱档：断在哪个音之后。该照常处理回 null */
  private _jianpuBreak(op: BreakOp, ids: readonly ElementId[], caret: number | null, doc: ScoreDoc): BreakAt | null {
    const remove = op === "back" || op === "forward";
    let dir: "back" | "forward" = op === "back" ? "back" : "forward";
    let id: ElementId | undefined = op === "back" ? ids[0] : ids[ids.length - 1];
    if (caret !== null) {
      const side = remove ? this._caretBreakSide(caret, op) : "prev";
      if (!side) return null;
      const notes = this.app.syncView.index.ordered().filter((e) => e.kind === "note");
      id = (side === "next" ? notes.find((e) => e.from >= caret) : [...notes].reverse().find((e) => e.to <= caret))?.id;
      dir = side === "next" ? "back" : "forward";
      if (id === undefined) return remove ? null : { song: 0, pass: 0, plan: { kind: "hint", key: "vis.lineStart" } };
    }
    const song = doc.songs.findIndex((s) => s.parts.some((p) => p.measures.some((m) => m.elements.some((e) => e.id === id))));
    if (song < 0 || id === undefined) return null;
    const starts = new Set(this.app.painter.lineStarts ?? []);
    const plan = remove ? jianpuRemovePlan(doc.songs[song]!, id, dir, (x) => starts.has(x)) : jianpuAddPlan(doc.songs[song]!, id);
    return plan && { song, pass: 0, plan };
  }

  /** 插入光标是不是贴着一处可能的断点：后面紧跟着音（`next`），或 Delete 时后面没有东西了（`prev`）。
   *  后面是小节线的不算——那时 Delete 删小节线、退格删前面的音。 */
  private _caretBreakSide(caret: number, op: BreakOp): "prev" | "next" | null {
    const after = this.app.visual.nav.navigable().find((e) => e.from >= caret);
    return after?.kind === "note" ? "next" : !after && op === "forward" ? "prev" : null;
  }

  /**
   * 换掉原文，光标 / 选区留在原来那些元素上：断点只改版面指令与段落标记，元素个数不变，按第几个元素对回去。
   * （`setText` 整份替换，光标映射不过去。）`past`：光标后面是小节线的挪到它后面——换行断在小节线后，光标要跟到新行行首。
   */
  private _setTextKeepingSel(text: string, past: boolean): void {
    const app = this.app;
    const nav = app.visual.nav.navigable();
    const sel = app.view.state.selection.main;
    const hold = (pos: number): ((now: typeof nav) => number) => {
      const inside = nav.findIndex((e) => e.from < pos && e.to >= pos);
      if (!sel.empty && inside >= 0) return (now) => (now[inside]?.from ?? 0) + pos - nav[inside]!.from;
      let k = nav.findIndex((e) => e.from >= pos);
      if (k < 0) return (now) => now[now.length - 1]?.to ?? 0;
      while (sel.empty && past && nav[k]!.kind === "barline" && nav[k + 1]) k++;
      return (now) => now[k]?.from ?? 0;
    };
    const [from, to] = [hold(sel.from), hold(sel.to)];
    app.setText(text);
    const now = app.visual.nav.navigable();
    if (now.length === nav.length) app.visual.select(from(now), to(now));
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
    const bars = n ?? this.bars.peek();
    if (this._lineMode === mode && (mode !== "bars" || bars === this._barsAt)) return;
    const base = this._lineMode === "original" ? this.app.getText() : this._origLayoutText;
    if (base === null) return;
    // 写了 `%%sing` 的投影档逐遍断行跟着档位走、不在原文里：原文没变也要切档重排
    const sing = this.app.conv._hasSing();
    if (mode === "original") {
      this._lineMode = "original";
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
      if (out !== this.app.getText()) this.app.setText(out);
      else if (sing) void this.app.reload(out);
      if (overflow !== null) this.app.setStatus(overflowText(overflow));
    } catch (e) {
      console.error("重排失败", e);
      this.app.setStatus(t("status.phraseFailed", { error: (e instanceof Error ? e.message : String(e)) }));
    }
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
