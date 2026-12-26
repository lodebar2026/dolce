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
  /** 不写入、先叠在模型上看效果用的那份（`showSingPreview`） */
  overlay: SingOverlay | null;
  /** 写入；生成不出或原文定不了位为 null */
  apply: (() => void) | null;
  /** 这一首原来有段落 / 演唱顺序（写入会换掉） */
  replaces: boolean;
}

export class TextConverter {
  constructor(private readonly app: App) {}

  /** 演唱顺序面板正在预览的那份（叠在模型上，见 `withSingPreview`）；关面板、换文档、换格式就撤 */
  private _previewed: SingOverlay | null = null;
  private _hanBusy = false;

  /** 当前文档有没有逐遍演唱顺序 `%%sing`（含正在预览的） */
  _hasSing(): boolean {
    return !!this.app._jianpuSource()?.doc.songs.some((s) => s.singOrder?.length);
  }

  /**
   * 把当前文档换成 123：演唱顺序只有 123 存得下，用之前先换（用户定 2026-12-26；早先别的格式临时挂在模型上，
   * 谱面上改断行、换页都被它盖住，存盘又带不走）。与代码区的格式下拉同一条路：装不下的先列出来，原文留在下拉里切得回去。
   * 取消、换不成或在丢失清单里改选了别的格式，返回 false。
   */
  async singTo123(): Promise<boolean> {
    if (this.app.docFormat === "123") return true;
    const src = this.app.formats.source ?? this.app.importer.ensureDocSource();
    await src?.switchTo("123");
    this.app.formats.sync();
    return (this.app.docFormat as string) === "123"; // switchTo 会换格式，TS 还按上面的判断收窄着
  }

  /**
   * 按参照歌词生成段落标记与逐遍演唱顺序（`[P:x]` + `%%sing`，只 123，别的格式先走 `singTo123`）。
   * 生成在 Rust（`layout/rustlayout.ts::singFromLyrics`），分遍按当前投影档样式试排；写进原文（`singapply.ts`，一次改动可撤销，光标所在那一首）。
   * 回报告、写入动作（生成失败或定不了位为 null）与这一首原来有没有段落 / 演唱顺序；不是 123、读不了原文时为 null。
   */
  async previewSingFromLyrics(lyrics: string): Promise<SingPreview | null> {
    if (this.app.mode === "recognize" || this.app.docFormat !== "123") return null;
    const text = this.app.getText();
    const doc = this._plainDoc();
    if (!doc || doc.songs.length === 0) return null;
    const song = songAtOffset(text, doc, this.app.view.state.selection.main.head);
    const report = await singFromLyrics(doc, song, lyrics, this.app.style.styleOf("expanded"), this.app.lines.phraseOn && !this.app.layouts.inText);
    const s = doc.songs[song];
    const replaces = !!(s?.singOrder?.length || s?.sectionMarks?.length || s?.sectionOrder);
    if (!report.sing) return { report, song, overlay: null, apply: null, replaces };
    const next = applySingFit(text, doc, song, report);
    // 开着「按乐句重排」写入的：写入后的原文就是两档的基准（档位不掉回原始排版，切回原始排版也不丢刚写进的 `%%sing`）
    const apply = (next: string) => {
      if (this.app.lines.phraseOn && !this.app.layouts.inText) this.app.lines._origLayoutText = this.app.lines._phraseText = next;
      this.app.setText(next);
      undoNotice(this.app, t("sing.applied"));
    };
    return { report, song, overlay: overlayOf(doc, song, report), apply: next === null ? null : () => apply(next), replaces };
  }

  /** 拿原文新读一份，不带正在预览的演唱顺序；读不出为 null。 */
  private _plainDoc(): ScoreDoc | null {
    const parse = this.app._hanParser();
    return parse ? this.app._tryParse(parse, this.app.getText()) : null;
  }

  /** 存盘、转格式要的模型：正在预览时另读一份干净的（没应用的预览不进文件）；没在预览为 undefined，用平时那份。 */
  docWithoutPreview(): ScoreDoc | null | undefined {
    return this._previewed ? this._plainDoc() : undefined;
  }

  /** 谱面先照 `ov` 排给人看，原文不动；null = 撤掉。 */
  showSingPreview(ov: SingOverlay | null): void {
    if (this._previewed === ov) return;
    this._previewed = ov;
    // 读出的模型都要重读一遍才跟上（源模型的缓存、五线谱档派生的那份）
    this.app._scoreDoc = null;
    this.app.mixed._mixedDerivedText = null;
    void this.app.reload(this.app.getText());
  }

  /** 换了文档、换了格式：正在预览的作废 */
  dropSingPreview(): void {
    this._previewed = null;
  }

  /** 正在预览的演唱顺序（`singoverlay.ts`）补进刚读出的模型；对不上（刚改了谱）就先不画，面板会重新生成。 */
  withSingPreview(doc: ScoreDoc): ScoreDoc {
    if (this._previewed) applyOverlay(doc, this._previewed);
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
