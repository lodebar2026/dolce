// 把文件、识别结果、识别项目变成当前文档，以及在各格式之间转换。
import { sniffDialect } from "../fanqie/dialect";
import type { ScoreDoc } from "../model/doc";
import { applyBreaks } from "../model/breaks";
import { pageMargins, songPageDecl } from "../style/paper";
import { songHeaderFonts, songLyricSize, songStaffSize } from "../model/pagemeta";
import { isPaper } from "../style/themes";
import { isTauriRuntime } from "./fileio";
import { isMidiFile, isProjectFile } from "../common/filetypes";
import { ensureJcx, jcxReady } from "../common/jcx";
import { formatOf, type DocFormatId } from "./formats";
import { planSave } from "../convert/capability";
import { docFormatOfName, isMultiPartXml } from "./paintreq";
import { unpackProject } from "./omrproject";
import { CONVERT_TARGETS, isConvertTarget, targetSpec, type ConvertTarget } from "../convert/targets";
import { t } from "../i18n";
import { targetLabel } from "../i18n/labels";
import { msgText } from "../model/msg";
import { scoreDocToMusicXml } from "../model/toxml";
import { DocFormatSource, type OriginFormat } from "./formatswitch";
import type { PaperChoice } from "./stylestate";
import { openMidi } from "./midi-import";
import { openGp } from "./gp-import";
import type { App } from "./app";

export class Importer {
  constructor(private readonly app: App) {}

  /** 打开 MIDI / Guitar Pro（FileHost / 拖入）：转成谱后按打开 MusicXML 落地（`midi-import.ts` / `gp-import.ts`）。 */
  openConverted(bytes: Uint8Array, path: string): Promise<boolean> {
    return isMidiFile(path) ? openMidi(this.app, bytes, path) : openGp(this.app, bytes, path);
  }

  // ---------------- file I/O ----------------
  /** 按扩展名落地：.abc / .123 / .jcx / 文本谱 / .musicxml（无代码区）各进原生格式；其余按 UTF-16 .jpwabc 读。 */
  /** 打开一个文件的字节；读入后发起重排，Promise 在排好铺好后落定（识别项目在还原完后落定）。 */
  importBytes(bytes: Uint8Array, name: string): Promise<void> {
    // 识别项目：还原整个识别会话（原图、识别结果、在改的原文），不重跑识别
    if (isProjectFile(name)) return this.openProject(bytes, name).then(() => this.app.whenIdle());
    // .jcx 的编解码那份 wasm 按需载：没载好就先等它，再动文档状态
    if (docFormatOfName(name) === "jcx" && !jcxReady()) return ensureJcx().then(() => this.importBytes(bytes, name));
    // 任何新导入都使上一次的识别叠加产物失效（识别结果由 OmrController 在本调用之后重设）。
    this.app.omr.clear();
    this.app._documentLoaded();
    this.app.formats.use(null);
    this._importBytes(bytes, name);
    this.app.setKind();
    this.app.markClean();
    // 原文是真身：代码区标题栏的格式下拉可以换成别的格式看、切回来逐字还原（`DocFormatSource`）
    const origin = this._originFormat();
    if (origin) this._useDocSource(origin);
    return this.app.whenIdle();
  }

  /** 用户**亲手打开** MusicXML 之后调（打开对话框、拖入；重开上次文件与回归脚本不走这里）：按设置转成默认编辑格式
   *  （`openInEditFormat`）；保持 MusicXML 的，单声部进五线谱档。 */
  async promptMusicXmlImport(notes: readonly string[] = []): Promise<void> {
    if (this.app.docFormat !== "musicxml") return;
    const note = this.openInEditFormat();
    if (this.app.docFormat === "musicxml" && this.app.mode !== "mixed") await this.app.views.setViewMode("staff");
    const all = [note, ...notes].filter(Boolean);
    if (all.length) this.app.setStatus(all.join(" "));
  }

  /**
   * MusicXML 落地后（打开的 `.musicxml`、五线谱识别结果）转成设置里的默认编辑格式（缺省 ABC），不弹框：
   * 装不下就改用建议的格式，都装不下留在 MusicXML（`DocFormatSource.autoSwitch`）。MusicXML 原文留在格式下拉里切得回去。
   * 返回给状态栏的说明（保持 MusicXML 的为空串）。
   */
  openInEditFormat(): string {
    const pref = this.app.musicXmlImport;
    const src = this.app.formats.source;
    if (pref === "musicxml" || this.app.docFormat !== "musicxml" || !(src instanceof DocFormatSource)) return "";
    const r = src.autoSwitch(pref);
    this.app.formats.sync();
    const name = (f: string): string => (f === "musicxml" ? "MusicXML" : targetLabel(f as ConvertTarget));
    const items = r.lost.map((l) => l.name).join("、");
    if (r.to === pref) return t("fs.autoConverted", { format: name(pref) });
    if (r.to === "musicxml") return t("fs.autoStay", { format: name(pref), items });
    return t("fs.autoOther", { format: name(pref), to: name(r.to), items });
  }

  /** OmrHost：一份模型过一遍当前源格式（写出再读回）。 */
  viaCurrentFormat(doc: ScoreDoc): ScoreDoc | null {
    const target = this.app.formats.source?.current();
    const spec = CONVERT_TARGETS.find((c) => c.id === target);
    if (!spec || !this.app.adapter.toScoreDoc) return null;
    try {
      return this.app.adapter.toScoreDoc(spec.emit(doc));
    } catch {
      return null;
    }
  }

  /**
   * OmrHost：在没有代码区的 `.musicxml`（打开的、五线谱识别出的）上勾「源码」= 转成默认编辑格式来改
   * （设置里「打开 MusicXML」选的文本格式，没选过用 ABC）。与格式下拉同一条路：装不下的先列出来、给出建议格式，
   * MusicXML 原文留在下拉里切得回去。
   */
  async openSourceView(): Promise<void> {
    if (this.app.adapter.caps.textEditor || this.app.docFormat !== "musicxml") return;
    await this.convertToTextDoc(isConvertTarget(this.app.musicXmlImport) ? this.app.musicXmlImport : "abc");
  }

  /** 装上「真身跟着改动走」的格式来源（打开的文件、五线谱识别结果）。 */
  private _useDocSource(origin: OriginFormat): void {
    const src = new DocFormatSource(this.app, { format: origin, text: this.app.getText() });
    src.onSwitched = () => this.app.formats.sync();
    this.app.formats.use(src);
  }

  /** 当前文档没登记过格式来源（开机示例等）时照现在的原文补一个；认不出格式为 null。 */
  ensureDocSource(): DocFormatSource | null {
    if (!this.app.formats.source) {
      const origin = this._originFormat();
      if (origin) this._useDocSource(origin);
    }
    const src = this.app.formats.source;
    return src instanceof DocFormatSource ? src : null;
  }

  /** 刚打开的原文是哪种格式（下拉里「原文」那一项）。文本谱按嗅探出的方言算。 */
  private _originFormat(): OriginFormat | null {
    switch (this.app.docFormat) {
      case "musicxml": return "musicxml";
      case "fanqie": return this.app._fanqieDialect ?? sniffDialect(this.app.getText()).dialect;
      default: return this.app.docFormat;
    }
  }

  private _importBytes(bytes: Uint8Array, name: string): void {
    // 认格式与无头排版会话同一套（`paintreq.ts::docFormatOfName`）
    const fmt = docFormatOfName(name);
    // ABC 记谱：**原文就是源格式**，原生解析直接进编辑器（`formats.ts` 的 ABC 适配器），不再转 MusicXML。
    if (fmt === "abc") {
      this.app.mixed._dropMixedDoc(); // 原来在五线谱/混排就留在那档：setText → reload 会重新派生
      this.app._setDocFormat("abc");
      this.app.setText(formatOf("abc").decode(bytes));
      return;
    }
    // 123（简谱主格式）：原文就是源格式，直接进编辑器，不做任何转换。
    if (fmt === "123") {
      this.app.mixed._dropMixedDoc();
      this.app._setDocFormat("123");
      this.app.setText(formatOf("123").decode(bytes));
      return;
    }
    // jianpu-ly（`.jly`）：**只看扩展名** —— 上游输入里没有版本行 / 签名 / 必需项，
    // 内容嗅探只能靠猜；`.jly` 是它自己 `--export-jly` 写出来的后缀，拿到它就是这个格式
    // （详见 `jly/fromjly.ts` 文件头）。
    if (fmt === "jly") {
      this.app.mixed._dropMixedDoc();
      this.app._setDocFormat("jly");
      this.app.setText(formatOf("jly").decode(bytes));
      return;
    }
    // Muse 曲谱软件（`.jcx`）：ABC 方言，原生解析。字节编码（GBK / BIG5 / UTF-8）由 `common/jcx.ts`（Rust dolce-model::formats，`importBytes` 已等它载好）判断
    if (fmt === "jcx") {
      this.app.mixed._dropMixedDoc();
      this.app._setDocFormat("jcx");
      this.app.setText(formatOf("jcx").decode(bytes));
      return;
    }
    // 文本谱（番茄 / 诗歌本）：原文就是源格式，直接进编辑器，不做任何转换。
    if (fmt === "fanqie") {
      const fanqieText = formatOf("fanqie").decode(bytes);
      const sniffed = sniffDialect(fanqieText);
      if (sniffed.dialect === null) {
        // `.txt` 太泛，认不出宁可不动——硬解只会得到一首乱谱
        this.app.setStatus(t("status.notFanqie", { reason: msgText(sniffed.reason) }));
        return;
      }
      this.app.mixed._dropMixedDoc();
      this.app._setDocFormat("fanqie");
      this.app.setText(fanqieText);
      return;
    }
    if (fmt === "musicxml") {
      // MusicXML：**没有代码区**，只进谱面视图（五线谱/混排，或由 `ScoreDoc` 排出的简谱）。
      // 编辑器文档里存的就是 XML 原文（不显示）：存回原文件时没改过就是原文，零损耗。
      // 要编辑就「转成文本格式」，那是另一份新文档（`convertToTextDoc`）。
      const xml = formatOf("musicxml").decode(bytes);
      this.app._setDocFormat("musicxml");
      if (!this.app.mixed._setMixedXml(xml)) return;
      this.app.views._setMixedAvailable(true);
      // 多声部（SATB 等）歌谱默认进入混排模式
      const toMixed = this.app.mode === "mixed" || isMultiPartXml(xml);
      if (toMixed) this.app._setMode("mixed");
      else this.app._setMode("jp");
      this.app.setText(xml);
      if (toMixed) void this.app._renderMixedPages();
      return;
    } else {
      this.app._setDocFormat("jpwabc");
      this.app.mixed._dropMixedDoc();
      this.app.lines._disablePhrase();
      this.app.setText(formatOf("jpwabc").decode(bytes));
    }
  }

  /**
   * 简谱识别产物落地（`OmrHost.importOmrDoc`）：识别直出的模型（`omr/todoc.ts`）写成 123 核对文本，
   * 之后就是一份普通的 123 文档（导出 MusicXML 也由这份文本整份写出）。
   */
  importOmrDoc(doc: ScoreDoc, text: string): void {
    this.app.omr.clear();
    this.app._documentLoaded();
    const losses = planSave(doc, "123");
    this.app.mixed._dropMixedDoc();
    this.app._setMode("jp"); // omrctl 接着切简谱档、按用户选过的核对方式进（没选过就并排原图，`enterAfterRecognize`）
    this.app._setDocFormat("123");
    this.app.filePath = null;
    this.app.setText(text);
    if (losses.length) {
      this.app.setStatus(t("status.omrLosses", { n: losses.length }));
    }
  }

  /**
   * 五线谱识别产物落地：与打开 `.musicxml` 同一个模式（无代码区、谱面由 XML 出），默认进混排。
   * 五线谱识别的产物带和弦、多声部、slur，`.jpwabc` 装不下，所以不再转简谱文本。
   * `rebuild`：同一次识别按新关联 / 系统切分重建的那份——只重认弱起，声部静音独奏照旧（此前落地漏了这一步，弱起一直按开机那份示例谱认）。
   */
  adoptStaffXml(xml: string, rebuild = false): boolean {
    if (rebuild) this.app.visual.documentLoaded();
    else this.app._documentLoaded();
    this.app._setDocFormat("musicxml");
    if (!this.app.mixed._setMixedXml(xml)) return false;
    this.app.views._setMixedAvailable(true);
    this.app._setMode("mixed");
    this.app.filePath = null;
    this.app.setText(xml);
    // 识别出的 MusicXML 是真身：格式下拉换成 ABC / 123 / 简谱编辑，不重识别、切回来逐字还原
    this._useDocSource("musicxml");
    void this.app._renderMixedPages();
    return true;
  }

  /**
   * 改动 `.musicxml` 的模型（五线谱编辑的入口）：改完**整份重写**成 XML 放回文档，谱面跟着重排。
   * 存回原文件写的就是这份——`fromxml.ts` 把读不懂的原样挂在 `raw` 上，全量重写不丢东西
   * （`xml-direct-check.mjs`：568 份十类关键元素一个没掉），所以不再走底本 patch。
   */
  editScoreDoc(mutate: (doc: ScoreDoc) => void): boolean {
    if (this.app.docFormat !== "musicxml") return false;
    // 改一份新读的，不动 `currentScoreDoc()` 那份共用对象（行视图、投影按对象身份缓存，原地改了它们不知道）
    const doc = this.app.freshModel();
    if (!doc) return false;
    mutate(doc);
    this.app.setText(scoreDocToMusicXml(doc)); // `reload` 按新原文重读模型、重排（混排档同）
    return true;
  }

  /**
   * 把当前 `.musicxml` **转成文本格式**再编辑：与代码区标题栏的格式下拉同一条路（`FileFormatSource`）——
   * 先列出目标格式装不下的东西，确认后换成该格式、清掉文件路径（原 `.musicxml` 不动），代码区出现；
   * 下拉里「MusicXML（原文）」切得回来。
   */
  async convertToTextDoc(target: ConvertTarget): Promise<void> {
    if (this.app.docFormat !== "musicxml") return;
    const src = this.app.formats.source;
    if (!src) {
      this.app.setStatus(t("status.xmlUnreadable"));
      return;
    }
    // 谱里写的纸：123/ABC 带得过去（`I:meta page …`）；`.jpwabc`、文本谱没有字段，改记进设置里的纸
    const song = this.app.currentScoreDoc()?.songs[0];
    const page = song ? songPageDecl(song) : null;
    const staffMm = song ? songStaffSize(song) : null;
    const lyricPt = song ? songLyricSize(song) : null;
    const headerFonts = song ? songHeaderFonts(song) : {};
    const ok = await src.switchTo(target);
    this.app.formats.sync();
    if (!ok) return;
    // 损失框里可能改用了建议的格式
    const now: DocFormatId = this.app.docFormat as DocFormatId; // switchTo 之后已不是 musicxml（TS 还按上面的判断收窄着）
    if (now !== "jpwabc" && now !== "fanqie") return;
    if (page && isPaper(page.paper)) {
      const choice: PaperChoice = { paper: page.paper!, orientation: page.orientation ?? "portrait", margin: pageMargins(page) ?? null };
      this.app.style.setPaper("jianpu", choice);
      this.app.style.setPaper("staff", choice);
    }
    // 谱表大小与歌词字号也装不下，同样记进五线谱那一档（否则转完五线谱/混排按出厂 7mm，字相对音符小一圈）
    if (staffMm || lyricPt) this.app.style.setStaffSize({ ...(staffMm ? { mm: staffMm } : {}), ...(lyricPt ? { lyricPt } : {}) });
    this.app.style.carryHeaderFonts(headerFonts);
    if (!page && !staffMm && !lyricPt && !Object.keys(headerFonts).length) return;
    this.app.saveSettings();
    void this.app.reload(this.app.getText());
  }

  /** 当前文档 → 目标格式的文本（转换目标表 `convert/targets.ts`）。同格式原文照给；转不了返回 null。
   *  换行照简谱视图实际排出的行（`jianpuLineStarts`，与导出 MusicXML 同一口径：小节中间的只留源文写明的），
   *  写在一份克隆上（`breaks.ts::applyBreaks`）；走原样文档布局、量不出来的照源文的行。 */
  convertTo(target: ConvertTarget): string | null {
    const spec = targetSpec(target);
    if (spec.docFormat === this.app.docFormat && (spec.docFormat !== "fanqie" || this.app.fanqieDialect === target)) return this.app.getText();
    // `.jpwabc` 用排版器那份模型，行首音的 id 才对得上（同 `export.ts::sourceMusicXmlBare`）
    let doc = (this.app.docFormat === "jpwabc" ? this.app.jpwDoc : null) ?? this.app.scoreDoc();
    if (!doc) return null;
    const starts = this.app.jianpuLineStarts();
    if (starts?.size) {
      doc = structuredClone(doc);
      const ls = [...starts].map((id) => ({ id }));
      for (const song of doc.songs) applyBreaks(song, ls, { mid: "source", pages: "keep" });
    }
    try {
      return spec.emit(doc);
    } catch (e) {
      console.error("转换失败", e);
      return null;
    }
  }

  // ---------------- 识别项目 `.dolce`（`omrproject.ts`；存在 `filesession.ts`） ----------------
  /** 打开识别项目：还原识别会话（不重跑识别）。 */
  async openProject(bytes: Uint8Array, name: string, opts: { draft?: boolean } = {}): Promise<boolean> {
    let snap;
    try {
      snap = unpackProject(bytes);
    } catch (e) {
      this.app.setStatus(t("proj.openFailed", { error: e instanceof Error ? e.message : String(e) }));
      return false;
    }
    this.app.formats.use(null);
    this.app._documentLoaded();
    await this.app.omr.restore(snap);
    this.app.filePath = isTauriRuntime() && isProjectFile(name) ? name : null;
    if (opts.draft) return true;
    this.app.markClean();
    this.app.setStatus(t("proj.opened", { kind: t(snap.kind === "jianpu" ? "recogKind.jianpu" : "recogKind.staff"), n: snap.sources.length }));
    return true;
  }
}
