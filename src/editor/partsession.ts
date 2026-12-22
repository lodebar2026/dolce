// 声部的会话状态（哪些显示、歌词跟谁、试听旋律取谁）与改动入口。
import type { ScoreDoc } from "../model/doc";
import { dropEmbeddedLayout } from "../model/xmlsurface";
import { targetSpec } from "../convert/targets";
import { t } from "../i18n";
import { scoreDocToMusicXml } from "../model/toxml";
import type { App } from "./app";

export class PartSession {
  constructor(private readonly app: App) {}

  /** Number of parts in the current score (for the mixer UI). */
  get partCount(): number {
    return this.app.playable()?.parts.length ?? 1;
  }

  // ---------------- 声部（声部面板 `editor/parts.ts`） ----------------
  /** 简谱旋律取自第几个声部：混排的简谱叠层、MusicXML 的简谱档用它（会话内，不写文件） */
  melodyPart = 0;

  /** 声部面板要显示的那份模型（文本格式就是代码区原文读的那份，`.jpwabc` 是排版器那份）。 */
  partsDoc(): ScoreDoc | null {
    return this.app.adapter.caps.layout === "jpwabc" ? this.app._jpwDoc : this.app.currentScoreDoc();
  }

  /** 这种格式在声部面板里能改到哪一步：`structure` = 增删排拆合与改名谱号；`playback` = 只有试听与简谱旋律。 */
  partsEditable(): "structure" | "playback" {
    return this.app.docFormat === "musicxml" || this.app.docFormat === "123" || this.app.docFormat === "abc" ? "structure" : "playback";
  }

  /**
   * 改声部：在按当前原文新读的一份模型上改，`.musicxml` 经唯一写出端整份重写，123 / ABC 经各自的写出器整份重出
   * （声部的增删排拆合在原文里牵涉每个 `V:` 段，局部补丁做不干净；原文里的 `%` 注释会丢，调用方先问过）。
   * 只把前后不同的一段放进代码区，撤销照常。返回 false = 没改或改不了。
   */
  editParts(mutate: (doc: ScoreDoc) => boolean | number | void, structural = true): boolean {
    if (this.partsEditable() !== "structure") return false;
    const text = this.app.getText();
    let doc: ScoreDoc | null;
    try {
      doc = this.app.adapter.toScoreDoc ? this.app.adapter.toScoreDoc(text) : null;
    } catch {
      doc = null;
    }
    if (!doc) return false;
    const r = mutate(doc);
    if (r === false || r === -1) return false;
    // MusicXML 增删排拆合了声部：原谱写死的版面坐标对不上了，整曲改由五线谱引擎自动铺排（同谱面上改结构）
    if (structural && this.app.docFormat === "musicxml") for (const s of doc.songs) dropEmbeddedLayout(s);
    let out: string;
    try {
      out = this.app.docFormat === "musicxml" ? scoreDocToMusicXml(doc) : targetSpec(this.app.docFormat === "abc" ? "abc" : "123").emit(doc);
    } catch (e) {
      this.app.setStatus(t("status.partsFailed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    }
    return this.app.replaceText(out, "input.parts");
  }

  /** 五线谱 / 混排里藏起来的声部（会话内，不写文件；试听照样出声，要不出声用静音） */
  readonly hiddenParts = new Set<number>();
  /** 简谱档的歌词取自哪个声部（MusicXML；null = 跟简谱旋律同一个声部）。会话内 */
  lyricPart: number | null = null;

  /** 声部增删、排序、拆合之后：按声部记的会话设置（隐藏、简谱旋律、歌词来源、静音独奏音量）跟着声部走。
   *  `map` 旧序号 → 新序号，删掉（并走）的为 -1。 */
  remapParts(map: (i: number) => number): void {
    const hidden = [...this.hiddenParts];
    this.hiddenParts.clear();
    for (const i of hidden) if (map(i) >= 0) this.hiddenParts.add(map(i));
    this.melodyPart = Math.max(0, map(this.melodyPart));
    if (this.lyricPart !== null) {
      const j = map(this.lyricPart);
      this.lyricPart = j >= 0 ? j : null;
    }
    this.app.playback.remapParts(map);
    void this.app.reloadNow();
    if (this.app.mode === "mixed") void this.app._renderMixedPages();
  }

  /** 记下按声部的会话设置；调用返回的函数就还原（撤销增删声部时用） */
  sessionSnapshot(): () => void {
    const { playback } = this.app;
    const hidden = [...this.hiddenParts], { melodyPart, lyricPart } = this, mix = playback.mixSnapshot();
    return () => {
      this.hiddenParts.clear();
      for (const i of hidden) this.hiddenParts.add(i);
      this.melodyPart = melodyPart;
      this.lyricPart = lyricPart;
      mix();
      void this.app.reloadNow();
      if (this.app.mode === "mixed") void this.app._renderMixedPages();
    };
  }

  setPartVisible(i: number, on: boolean): void {
    if (on) this.hiddenParts.delete(i);
    else this.hiddenParts.add(i);
    if (this.app.mode === "mixed") void this.app._renderMixedPages();
  }

  setLyricPart(i: number | null): void {
    if (this.lyricPart === i) return;
    this.lyricPart = i;
    void this.app.reloadNow();
  }

  /** 改「简谱旋律取自」：混排与 MusicXML 的简谱档跟着重排。 */
  setMelodyPart(i: number): void {
    if (this.melodyPart === i) return;
    this.melodyPart = i;
    void this.app.reloadNow();
    if (this.app.mode === "mixed") void this.app._renderMixedPages();
  }
}
