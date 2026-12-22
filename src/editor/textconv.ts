// 整篇文字的两种加工：简繁互转、按参照歌词生成演唱顺序。
import type { ScoreDoc } from "../model/doc";
import { loadConverter, type HanDirection } from "../common/hanconv";
import { convertScoreDoc, convertSourceText } from "../model/hanconv";
import { t } from "../i18n";
import { singFromLyrics, type SingFitReport } from "../layout/rustlayout";
import { applySingFit, songAtOffset } from "./singapply";
import { applyOverlay, overlayOf, type SingOverlay } from "./singoverlay";
import type { App } from "./app";
import { notify } from "./ask";
import { undoNotice } from "./undonotice";

/** 按歌词生成演唱顺序的预览（`App.previewSingFromLyrics`）。 */
export interface SingPreview {
  report: SingFitReport;
  /** 第几首（多曲文件里是光标所在的那首） */
  song: number;
  /** 不写入、先挂在模型上看效果用的那份（`showSingPreview`） */
  overlay: SingOverlay | null;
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
  /** 演唱顺序面板正在预览的那份：盖过 `_singOverlay`，关面板就撤 */
  private _previewed: SingOverlay | null = null;
  private _hanBusy = false;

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
    if (!report.sing) return { report, song, overlay: null, apply: null, replaces, inSource };
    const ov = overlayOf(doc, song, report);
    if (inSource) {
      const next = applySingFit(text, doc, song, report);
      // 开着「按乐句重排」写入的：写入后的原文就是两档的基准（档位不掉回原始排版，切回原始排版也不丢刚写进的 `%%sing`）
      const apply = (next: string) => {
        if (this.app.lines.phraseOn && !this.app.layouts.inText) this.app.lines._origLayoutText = this.app.lines._phraseText = next;
        this.app.setText(next);
        undoNotice(this.app, t("sing.applied"));
      };
      return { report, song, overlay: ov, apply: next === null ? null : () => apply(next), replaces, inSource };
    }
    return {
      report,
      song,
      overlay: ov,
      apply: ov === null ? null : () => {
        this._singOverlay = ov;
        this._reread();
        this.app.setStatus(t("sing.appliedModel"));
      },
      replaces,
      inSource,
    };
  }

  /** 挂着的演唱顺序变了：读出的模型都要重读一遍才跟上（源模型的缓存、五线谱档派生 / 读入的那份） */
  private _reread(): void {
    this.app._scoreDoc = null;
    this.app.mixed._mixedDerivedText = null;
    this.app.mixed._mixedXmlText = null;
    void this.app.reload(this.app.getText());
  }

  /** 谱面先照 `ov` 排给人看，原文不动；null = 撤掉。 */
  showSingPreview(ov: SingOverlay | null): void {
    if (this._previewed === ov) return;
    this._previewed = ov;
    this._reread();
  }

  /** 换了文档、换成写得下的格式：挂着的都作废 */
  dropOverlays(): void {
    this._singOverlay = null;
    this._previewed = null;
  }

  /** 挂在模型上的演唱顺序（非 123 按歌词生成的，`singoverlay.ts`）补进刚读出的模型；改了原文对不上了就作废。 */
  withSing(doc: ScoreDoc): ScoreDoc {
    // 预览的对不上（刚改了谱）就先不画，面板会重新生成
    if (this._previewed && applyOverlay(doc, this._previewed)) return doc;
    const ov = this._singOverlay;
    if (ov && !applyOverlay(doc, ov)) {
      this._singOverlay = null;
      this.app.setStatus(t("sing.overlayLost"));
    }
    return doc;
  }

  /**
   * 整篇简繁转换（`model/hanconv.ts`，以 ScoreDoc 为准，五种格式通用）。
   * 文本格式只改原文里文字所在的位置（单个 CodeMirror transaction，Ctrl+Z 可整体撤销）；
   * `.musicxml` 没有代码区，改模型后整份重写（`editScoreDoc`）。做完出提示条，可从那里撤销。
   */
  async convertHanzi(d: HanDirection): Promise<void> {
    if (this.app.mode === "recognize" || this._hanBusy) return;
    const parse = this.app._hanParser();
    const doc = parse ? this.app._tryParse(parse, this.app.getText()) : null;
    if (!parse || !doc) {
      this.app.setStatus(t("status.hanUnparsable"));
      return;
    }
    this._hanBusy = true;
    this.app.setStatus(t("status.loading")); // 字表头一次用才下载
    try {
      const conv = await loadConverter(d);
      const done = t(d === "s2t" ? "status.toTraditional" : "status.toSimplified");
      if (this.app.docFormat === "musicxml") {
        this.app.importer.editScoreDoc((doc) => convertScoreDoc(doc, conv));
        undoNotice(this.app, done);
        return;
      }
      const text = this.app.getText();
      const res = convertSourceText(text, parse, conv);
      // 乐句重排前的原文（切回原样时用）同样转，解析不出来就留着
      if (this.app.lines._origLayoutText && this.app._tryParse(parse, this.app.lines._origLayoutText)) {
        this.app.lines._origLayoutText = convertSourceText(this.app.lines._origLayoutText, parse, conv).text;
      }
      this.app.setStatus("");
      if (res.text === text) {
        notify({ message: t("status.hanNone") });
        return;
      }
      this.app.setText(res.text);
      undoNotice(this.app, res.missed > 0 ? t("status.hanMissed", { done, n: res.missed }) : done);
    } catch (e) {
      console.error("hanzi conversion failed", e);
      this.app.setStatus(t("status.hanFailed"));
    } finally {
      this._hanBusy = false;
    }
  }
}
