// 整篇文字的两种加工：简繁互转、按参照歌词生成演唱顺序。
import type { ScoreDoc } from "../model/doc";
import { loadConverter, type HanDirection } from "../common/hanconv";
import { convertScoreDoc, convertSourceText, detectHanDirection } from "../model/hanconv";
import { t } from "../i18n";
import { singFromLyrics, type SingFitReport } from "../layout/rustlayout";
import { applySingFit, songAtOffset } from "./singapply";
import { applyOverlay, overlayOf, type SingOverlay } from "./singoverlay";
import type { App } from "./app";

/** 按歌词生成演唱顺序的预览（`App.previewSingFromLyrics`）。 */
export interface SingPreview {
  report: SingFitReport;
  /** 写入；生成不出或原文定不了位为 null */
  apply: (() => void) | null;
  /** 这一首原来有段落 / 演唱顺序（写入会换掉） */
  replaces: boolean;
  /** 写进原文（123）还是挂在模型上 */
  inSource: boolean;
}

export class TextConverter {
  constructor(private readonly app: App) {}

  /** 非 123 按歌词生成的演唱顺序（挂在模型上，见 `withSing`）；换文档时清掉 */
  _singOverlay: SingOverlay | null = null;
  private _hanziBtnEl: HTMLButtonElement | null = null;

  /** 当前文档有没有逐遍演唱顺序 `%%sing`（含挂在模型上的） */
  _hasSing(): boolean {
    return !!this.app._jianpuSource()?.doc.songs.some((s) => s.singOrder?.length);
  }

  /**
   * 按参照歌词生成段落标记与逐遍演唱顺序（只 123：`[P:x]` + `%%sing`，`singapply.ts`）。生成在 Rust（`layout/rustlayout.ts::singFromLyrics`），
   * 分遍按当前投影档样式试排。123 写进原文（`singapply.ts`，一次改动可撤销，光标所在那一首）；别的格式写不下 `%%sing`，
   * 挂在模型上（`singoverlay.ts`，第一首；投影、试听、导出照它，存原格式走丢失提示，用户定 2026-11-24）。
   * 回报告、写入动作（生成失败或定不了位为 null）与这一首原来有没有段落 / 演唱顺序；读不了原文时为 null。
   */
  async previewSingFromLyrics(lyrics: string): Promise<SingPreview | null> {
    if (this.app.mode === "recognize") return null;
    const parse = this.app._hanParser();
    const text = this.app.getText();
    // 拿原文新读一份（不带挂着的演唱顺序：重新生成就是要换掉它）
    const doc = parse ? this.app._tryParse(parse, text) : null;
    if (!doc || doc.songs.length === 0) return null;
    const inSource = this.app.docFormat === "123";
    const song = inSource ? songAtOffset(text, doc, this.app.view.state.selection.main.head) : 0;
    const report = await singFromLyrics(doc, song, lyrics, this.app.style.styleOf("expanded"), this.app.lines.phraseOn && !this.app.layouts.inText);
    const s = doc.songs[song];
    const replaces = !!(s?.singOrder?.length || s?.sectionMarks?.length || s?.sectionOrder || (!inSource && this._singOverlay));
    if (!report.sing) return { report, apply: null, replaces, inSource };
    if (inSource) {
      const next = applySingFit(text, doc, song, report);
      // 开着「按乐句重排」写入的：写入后的原文就是两档的基准（档位不掉回原始排版，切回原始排版也不丢刚写进的 `%%sing`）
      const apply = (next: string) => {
        if (this.app.lines.phraseOn && !this.app.layouts.inText) this.app.lines._origLayoutText = this.app.lines._phraseText = next;
        this.app.setText(next);
      };
      return { report, apply: next === null ? null : () => apply(next), replaces, inSource };
    }
    const ov = overlayOf(doc, song, report);
    return {
      report,
      apply: ov === null ? null : () => {
        this._singOverlay = ov;
        // 读出的模型都要重读一遍才带上它：源模型的缓存、五线谱档派生 / 读入的那份
        this.app._scoreDoc = null;
        this.app.mixed._mixedDerivedText = null;
        this.app.mixed._mixedXmlText = null;
        void this.app.reload(this.app.getText());
      },
      replaces,
      inSource,
    };
  }

  /** 挂在模型上的演唱顺序（非 123 按歌词生成的，`singoverlay.ts`）补进刚读出的模型；改了原文对不上了就作废。 */
  withSing(doc: ScoreDoc): ScoreDoc {
    const ov = this._singOverlay;
    if (ov && !applyOverlay(doc, ov)) {
      this._singOverlay = null;
      this.app.setStatus(t("sing.overlayLost"));
    }
    return doc;
  }

  /** 注册工具栏「简繁」按钮，供转换期间切换加载中状态。 */
  setHanziButton(el: HTMLButtonElement): void {
    this._hanziBtnEl = el;
  }

  /**
   * 整篇简繁转换（`model/hanconv.ts`，以 ScoreDoc 为准，五种格式通用）。
   * 文本格式只改原文里文字所在的位置（单个 CodeMirror transaction，Ctrl+Z 可整体撤销）；
   * `.musicxml` 没有代码区，改模型后整份重写（`editScoreDoc`）。dir = "auto" 时按文字字形自动判定方向。
   */
  async convertHanzi(dir: "auto" | HanDirection): Promise<void> {
    if (this.app.mode === "recognize") return;
    const parse = this.app._hanParser();
    const doc = parse ? this.app._tryParse(parse, this.app.getText()) : null;
    if (!parse || !doc) {
      this.app.setStatus(t("status.hanUnparsable"));
      return;
    }
    const btn = this._hanziBtnEl;
    const label = btn?.textContent ?? t("toolbar.hanzi");
    if (btn) {
      btn.disabled = true;
      btn.textContent = t("status.loading");
    }
    try {
      const d = dir === "auto" ? detectHanDirection(doc, await loadConverter("t2s")) : dir;
      const conv = await loadConverter(d);
      const done = t(d === "s2t" ? "status.toTraditional" : "status.toSimplified");
      if (this.app.docFormat === "musicxml") {
        this.app.importer.editScoreDoc((doc) => convertScoreDoc(doc, conv));
        this.app.setStatus(done);
        return;
      }
      const text = this.app.getText();
      const res = convertSourceText(text, parse, conv);
      // 乐句重排前的原文（切回原样时用）同样转，解析不出来就留着
      if (this.app.lines._origLayoutText && this.app._tryParse(parse, this.app.lines._origLayoutText)) {
        this.app.lines._origLayoutText = convertSourceText(this.app.lines._origLayoutText, parse, conv).text;
      }
      if (res.text !== text) this.app.setText(res.text);
      this.app.setStatus(res.missed > 0 ? t("status.hanMissed", { done, n: res.missed }) : done);
    } catch (e) {
      console.error("hanzi conversion failed", e);
      this.app.setStatus(t("status.hanFailed"));
    } finally {
      if (btn) {
        btn.disabled = false;
        btn.textContent = label;
      }
    }
  }
}
