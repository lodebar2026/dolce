// 渲染设置（应用级，不属于文档）：一律经样式层（`src/style/`）。
//
// 级联：内置主题 → 诗集样式表（歌本 `.ss`）→ 曲内层（谱里自带的纸与页眉字体）→ 用户层（版面右栏）。
// 用户层每个主题一层规则，投影 / 简谱 / 五线谱各记一套，页眉四项各档共用一层。
// 版面（123 `%%layout`）：写明的纸与音符字号是一层（`style/paper.ts::layoutSpecLayer`），排在用户层不限定版面的那半之后；
// 在自定义版面里改纸、字号、配色记成限定这个版面的规则（`when layout=名`），切回基础档不受影响。
// 这里只管「样式表怎么算、面板的值落到哪条规则」；重排、持久化、纸底色这些副作用在 App（`applyRenderSettings` 等）。

import type { LayoutSpec, ScoreDoc } from "../model/doc";
import { songLyricSize, songStaffSize } from "../model/pagemeta";
import { computeStyle, sanitizeLayer, upsertRule, type StyleContext, type StyleRule } from "../style/cascade";
import type { Length } from "../style/units";
import { NOTE_FONTS } from "../style/fonts";
import { docPageLayer, layoutSpecLayer, pageMargins, resolvePaper, songPageDecl } from "../style/paper";
import { headerFontsOf, headerLayerOfSong, type HeaderFonts, type HeaderRole } from "../style/header";
import type { DeepPartial, PageDecl, StyleSheet } from "../style/sheet";
import { jianpuSizes } from "../style/jianpu";
import { LONG_IMAGE_PAGED, LONG_IMAGE_WIDTH, PAGE_RATIOS, STAFF_LONG_IMAGE_WIDTH, THEMES, computeStyleForPaper, isPaper, themeOfMode } from "../style/themes";
import type { JianpuLayoutMode } from "../jianpu/profile";
import { t } from "../i18n";
import { editorRules, findBookSheet, registerFontFaces, type BookSheet } from "./booksheet";
import { isTauriRuntime } from "./fileio";
import type { DocFormatId, FormatAdapter } from "./formats";

/** 有纸张设置的两把尺子：简谱档、五线谱/混排。 */
export type PaperEngine = "jianpu" | "staff";
/** 纸张栏的一次选择：纸名 + 方向 + 边距（`[上, 右, 下, 左]` pt，null = 自动），或跟随文件。 */
export type PaperChoice = "follow" | { paper: string; orientation: "portrait" | "landscape"; margin: number[] | null };

/** 设置面板一次提交的那几项（`App.applyRenderSettings` 的参数，回归脚本也走它）。 */
export interface RenderSettings {
  pageW?: number; pageH?: number; jpPaper?: string; staffPaper?: string;
  /** 纸张栏（纸 + 方向 + 边距，或跟随文件）。给了就盖过上面三个只换纸名的。 */
  paper?: Partial<Record<PaperEngine, PaperChoice>>;
  /** 五线谱/混排的谱表大小（mm）与歌词字号（pt）；null = 跟随文件 / 出厂。 */
  staffSize?: { mm?: number | null; lyricPt?: number | null };
  fontSize?: number; titleSize?: number; creditSize?: number; color?: number; bgColor?: number;
  /** 简谱档的音符字体（`NOTE_FONTS` 的 id，空串 = 默认）、和弦升降号写在前后（空串 = 照原文）。 */
  noteFont?: string; chordAccidental?: "" | "before" | "after"; pairPages?: boolean; noIntro?: boolean;
}

/** StyleState 向 App 要的东西。 */
export interface StyleStateHost {
  readonly adapter: FormatAdapter;
  readonly docFormat: DocFormatId;
  readonly filePath: string | null;
  readonly mode: "jp" | "mixed" | "recognize";
  readonly layoutMode: JianpuLayoutMode;
  currentScoreDoc(): ScoreDoc | null;
  getText(): string;
  setText(text: string): void;
  setStatus(text: string): void;
  saveSettings(): void;
  /** 样式变了：重排并重铺 */
  rerender(): void;
  /** 这一档当前排的版面：名字（内置四档的中文名或自定义名）、谱里写的选项、是不是自定义版面 */
  layoutFor(kind: LayoutKind): { name: string; spec?: LayoutSpec; custom: boolean };
}

/** 三把尺子：投影、简谱、五线谱（混排同五线谱） */
export type LayoutKind = "expanded" | "original" | "staff";

/** 用户层按版面拆两半：不限定版面的规则、限定版面 `name` 的规则（别的版面的不要） */
function splitByLayout(layer: readonly StyleRule[], name: string): [StyleRule[], StyleRule[]] {
  return [layer.filter((r) => r.when?.layout === undefined), layer.filter((r) => r.when?.layout === name)];
}

/** 版面右栏里能单独改、单独恢复的项 */
export type StyleItem =
  | "paper" | "ratio" | "fontSize" | "color" | "bgColor" | "noteFont" | "chordAccidental" | "pairPages" | "noIntro" | "staffSize" | "lyricSize";

/** 每一项写在样式表的哪几个键 */
const ITEM_PATHS: Record<StyleItem, readonly (readonly string[])[]> = {
  paper: [["page", "paper"], ["page", "orientation"], ["page", "margin"]],
  ratio: [["page", "size"]],
  fontSize: [["roles", "note", "size"]],
  color: [["page", "ink"]],
  bgColor: [["page", "background"]],
  noteFont: [["roles", "note", "family"], ["jianpu", "overrides", "note-bold"]],
  chordAccidental: [["jianpu", "overrides", "accidental-side"]],
  pairPages: [["jianpu", "overrides", "pair-pages"]],
  noIntro: [["jianpu", "overrides", "no-intro"]],
  staffSize: [["staff", "size"]],
  lyricSize: [["staff", "lyricSize"]],
};
/** 写的时候不分版面的几项（`_setNoteFont`、`_setPrintOverride`、`setStaffSize`） */
const UNSCOPED: readonly StyleItem[] = ["noteFont", "chordAccidental", "staffSize", "lyricSize"];
/** 哪几项在哪种版面里有 */
const ITEM_ON: Record<StyleItem, (k: LayoutKind) => boolean> = {
  paper: (k) => k !== "expanded",
  ratio: (k) => k === "expanded",
  fontSize: (k) => k !== "staff",
  color: (k) => k !== "staff",
  bgColor: () => true,
  noteFont: (k) => k === "original",
  chordAccidental: (k) => k === "original",
  pairPages: (k) => k === "expanded",
  noIntro: (k) => k === "expanded",
  staffSize: (k) => k === "staff",
  lyricSize: (k) => k === "staff",
};

function getPath(o: unknown, path: readonly string[]): unknown {
  return path.reduce<unknown>((x, k) => (typeof x === "object" && x !== null ? (x as Record<string, unknown>)[k] : undefined), o);
}

/** 去掉一个键（不改原对象），去空了的上级一起去掉：恢复过的项不在存下来的设置里留空壳 */
function dropPath<T>(o: T, path: readonly string[]): T {
  const [k, ...rest] = path;
  if (typeof o !== "object" || o === null || k === undefined || !(k in o)) return o;
  const { [k]: v, ...others } = o as Record<string, unknown>;
  const left = rest.length ? dropPath(v, rest) : undefined;
  const keep = typeof left === "object" && left !== null && Object.keys(left).length > 0;
  return (keep ? { ...others, [k]: left } : others) as T;
}

/** 从命中的规则里去掉一项，去空了的规则一起去掉 */
const dropItem = (layer: StyleRule[], item: StyleItem, hit: (r: StyleRule) => boolean): StyleRule[] =>
  layer.map((r) => (hit(r) ? { ...r, set: ITEM_PATHS[item].reduce<StyleRule["set"]>(dropPath, r.set) } : r)).filter((r) => Object.keys(r.set).length > 0);

export class StyleState {
  constructor(private readonly host: StyleStateHost) {}

  /** 用户层：每个主题一层规则，**两档各记一套**（用户口径：「区分 投影/简谱的字号设置」）。
   *  同一档里各格式共用一套（字号、纸、配色），规则不带限定。 */
  layers: Record<"projection" | "print" | "staff" | "header", StyleRule[]> = { projection: [], print: [], staff: [], header: [] };
  // `header`：页眉四项（标题/副标题/经文/词曲作者）的字体字号，**各档共用一份**，叠在各档用户层之上（`style/header.ts`）

  /** 某一档、某把尺子看到的 computed 样式表（内置主题 → 曲内层 → 用户层）。
   *  曲内层（谱里自带的纸，`style/paper.ts`）只垫在简谱档下面：投影档是投影片，不认纸。
   *  `paged`：选的是长图也照同宽的纸分页（导出 PDF）。 */
  styleOf(mode: JianpuLayoutMode, paged = false): StyleSheet {
    const theme = themeOfMode(mode);
    const page = theme === "print" && !this.userSetsPaper("jianpu") ? this._docLayer() : [];
    const lay = this.host.layoutFor(mode);
    const [plain, scoped] = splitByLayout(this.layers[theme], lay.name);
    return computeStyleForPaper(
      [THEMES[theme], this._bookLayer, page, this._docHeaderLayer(theme === "print", theme !== "print"), plain, layoutSpecLayer(lay.spec, theme), scoped, this.layers.header, ...(paged ? [[{ set: { page: { paper: LONG_IMAGE_PAGED } } }]] : [])],
      { mode, engine: "jianpu", layout: lay.name },
    );
  }

  /** 面板改动写进哪条规则的限定：自定义版面里限定这个版面，其余不限定 */
  private _scope(kind: LayoutKind): StyleContext | undefined {
    const lay = this.host.layoutFor(kind);
    return lay.custom ? { layout: lay.name } : undefined;
  }

  private static _sameScope(r: StyleRule, scope: StyleContext | undefined): boolean {
    return scope ? r.when?.layout === scope.layout && Object.keys(r.when ?? {}).length === 1 : !r.when;
  }

  /** 五线谱/混排看到的 computed 样式表（主题 staff → 曲内层 → 它自己那层用户规则）。
   *  **纸不借简谱档的**：那边出厂是长图，五线谱排成长图就是一张 1000pt 宽的扁图。 */
  /** 五线谱/混排档的纸：设置里五线谱那张（谱里写了纸就是谱里那张，见曲内层）；长图按出厂纸宽、`heightPt = null`。
   *  `override`：用户明确选过纸——谱里的 `<page-layout>` 连同版面坐标都不用了，按这张纸重新铺排。 */
  get staffPage(): { widthPt: number; heightPt: number | null; marginsPt?: number[]; override: boolean } {
    const pg = this.staffStyle().page;
    const paper = resolvePaper(pg);
    const marginsPt = pageMargins(pg);
    const override = this.userSetsPaper("staff");
    return paper
      ? { widthPt: paper.w, heightPt: paper.h, marginsPt, override }
      : { widthPt: STAFF_LONG_IMAGE_WIDTH, heightPt: null, marginsPt, override };
  }

  staffStyle(): StyleSheet {
    const page = this.userSetsPaper("staff") ? [] : this._docLayer();
    const lay = this.host.layoutFor("staff");
    const [plain, scoped] = splitByLayout(this.layers.staff, lay.name);
    return computeStyleForPaper(
      [THEMES.staff, this._bookLayer, page, this._docHeaderLayer(), plain, layoutSpecLayer(lay.spec, "staff"), scoped, this.layers.header],
      { mode: "staff", engine: "staff", layout: lay.name },
    );
  }

  /** 曲内层：当前文档自带的纸（MusicXML `<page-layout>`、123/ABC `I:meta page …`）。`.jpwabc` 与文本谱没有。
   *  **用户在这一档明确选过纸就整层不用**（`styleOf` / `staffStyle` 判）：选了 A4、边距留空是要排版器自己的边距，
   *  不是「A4 + 文件里那组边距」。目前曲内层只有纸，将来放别的东西要改成按键剔。 */
  private _docLayer(): StyleRule[] {
    if (!this.host.adapter.toScoreDoc) return [];
    return docPageLayer(this.host.currentScoreDoc()?.songs[0]);
  }

  // ---- 诗集样式表（歌本 `.ss`，`editor/booksheet.ts`）：级联里在内置主题之后、曲内层之前 ----
  /** 当前生效的诗集样式表（null = 没有）。 */
  bookSheet: BookSheet | null = null;
  private _bookLayer: StyleRule[] = [];

  /** 按当前文件找诗集样式表并装上（见 `booksheet.ts` 的查找顺序），装完重排。网页版读不了目录，没有。 */
  async loadBookSheet(): Promise<void> {
    const ref = this.host.docFormat === "123" || this.host.docFormat === "abc" ? this.host.currentScoreDoc()?.songs[0]?.style?.sheetRef : undefined;
    const found = isTauriRuntime() && this.host.filePath ? await findBookSheet(this.host.filePath, ref) : null;
    const before = this.bookSheet?.path ?? null;
    this._useBookSheet(found);
    if (!found && !before) return; // 本来就没有，现在也没有：不必重排
    if (this.bookSheet) await registerFontFaces(this._bookLayer, this.bookSheet.path);
    if (found && this.bookSheet && found.path !== before) {
      const where = t(found.source === "ref" ? "status.bookSheet.ref" : "status.bookSheet.auto");
      this.host.setStatus(t("status.bookSheet.using", { where, name: found.path.split(/[\\/]/).pop() ?? "" }) + (found.others ? t("status.bookSheet.others", { n: found.others }) : ""));
    }
    this.host.rerender();
  }

  private _useBookSheet(found: BookSheet | null): void {
    this.bookSheet = null;
    this._bookLayer = [];
    if (!found) return;
    try {
      this._bookLayer = editorRules(found.text);
      this.bookSheet = found;
    } catch (e) {
      this.host.setStatus(t("status.bookSheet.bad", { name: found.path.split(/[\\/]/).pop() ?? "", error: e instanceof Error ? e.message : String(e) }));
    }
  }

  /** 曲内层的页眉字体：MusicXML `<credit-words>` 自带的、123/ABC 的 `I:meta font-*`（打开自动跟随）。 */
  private _docHeaderLayer(sizes = true, titleFamily = true): StyleRule[] {
    if (!this.host.adapter.toScoreDoc) return [];
    return headerLayerOfSong(this.host.currentScoreDoc()?.songs[0], { sizes, titleFamily });
  }

  /** 页眉四项现在的字体：谱里自带的（「跟随文件」显示用）、用户设的、算出来实际用的（当前档）。 */
  headerState(): { doc: HeaderFonts; user: HeaderFonts } {
    // 按当前档看：转换带来的字号只记在原样与五线谱两档（见 `carryHeaderFonts`），投影档看不到
    const mode = this.host.mode === "mixed" ? "staff" : this.host.layoutMode;
    const doc = this._docHeaderLayer(mode !== "expanded");
    return {
      doc: headerFontsOf(computeStyle([doc], {})),
      user: headerFontsOf(computeStyle([this.layers.header], { mode })),
    };
  }

  /** 转成 `.jpwabc` / 文本谱（没有页眉字体字段）时把谱里的页眉字体记进设置：族各档共用；
   *  字号只记简谱与五线谱两档——印刷纸上的字号搬到投影档的投影片上太小（与「跟随文件」同一口径）。 */
  carryHeaderFonts(fonts: Partial<Record<HeaderRole, { family?: string; size?: number; bold?: boolean }>>): void {
    const roles = Object.entries(fonts) as [HeaderRole, { family?: string; size?: number; bold?: boolean }][];
    if (!roles.length) return;
    let layer: StyleRule[] = this.layers.header;
    const fam: Record<string, { family?: string; weight?: string }> = {};
    const size: Record<string, { size: number }> = {};
    for (const [role, f] of roles) {
      if (f.family || f.bold) fam[role] = { ...(f.family ? { family: f.family } : {}), ...(f.bold ? { weight: "bold" } : {}) };
      if (f.size) size[role] = { size: f.size };
    }
    if (Object.keys(fam).length) layer = upsertRule(layer, undefined, { roles: fam });
    if (Object.keys(size).length) {
      layer = upsertRule(layer, { mode: "original" }, { roles: size });
      layer = upsertRule(layer, { mode: "staff" }, { roles: size });
    }
    this.layers.header = layer;
  }

  /** 设页眉一项：`null` 的字段清掉（回到跟随文件 / 出厂）。 */
  setHeaderFont(role: HeaderRole, f: { family: string | null; size: number | null }): void {
    const rules = this.layers.header.map((r) => ({ ...r, set: { ...r.set, roles: { ...(r.set.roles ?? {}) } } }));
    let rule = rules.find((r) => !r.when);
    if (!rule) rules.push((rule = { set: { roles: {} } }));
    const decl = { ...(rule.set.roles?.[role] ?? {}) };
    if (f.family) decl.family = f.family;
    else delete decl.family;
    if (f.size) decl.size = f.size;
    else delete decl.size;
    rule.set.roles![role] = decl;
    // 面板改的是各档共用那条；转换时按档记的字号（`carryHeaderFonts`）一并清掉，免得它在原样/五线谱档盖过面板
    for (const r of rules) {
      if (r === rule || !r.set.roles?.[role]) continue;
      const { size: _s, ...rest } = r.set.roles[role]!;
      r.set.roles[role] = rest;
    }
    this.layers.header = rules;
  }

  /** 五线谱/混排的谱表大小（mm）与歌词字号（pt）：谱里的（「跟随文件」显示用）与用户设的。 */
  staffSizeState(): { doc: { mm: number | null; lyricPt: number | null }; user: { mm: number | null; lyricPt: number | null } } {
    const song = this.host.adapter.toScoreDoc ? this.host.currentScoreDoc()?.songs[0] : undefined;
    const u = computeStyle([this.layers.staff], { mode: "staff", engine: "staff" }).staff;
    return {
      doc: { mm: song ? songStaffSize(song) : null, lyricPt: song ? songLyricSize(song) : null },
      user: { mm: u.size ?? null, lyricPt: u.lyricSize ?? null },
    };
  }

  /** 设谱表大小 / 歌词字号：`null` = 清掉（跟随文件或出厂）。 */
  setStaffSize(v: { mm?: number | null; lyricPt?: number | null }): void {
    const rules = this.layers.staff.map((r) => ({ ...r, set: { ...r.set, staff: { ...(r.set.staff ?? {}) } } }));
    let rule = rules.find((r) => !r.when);
    if (!rule) rules.push((rule = { set: { staff: {} } }));
    const st = rule.set.staff!;
    if (v.mm !== undefined) {
      if (v.mm) st.size = v.mm;
      else delete st.size;
    }
    if (v.lyricPt !== undefined) {
      if (v.lyricPt) st.lyricSize = v.lyricPt;
      else delete st.lyricSize;
    }
    this.layers.staff = rules;
  }

  /** 设置面板的纸张那一栏：谱里自带的纸（「跟随文件」显示用）、用户层有没有明确选过纸、算出来实际用的那张。 */
  paperState(engine: PaperEngine): { doc: PageDecl | null; userSet: boolean; page: PageDecl } {
    const song = this.host.adapter.toScoreDoc ? this.host.currentScoreDoc()?.songs[0] : undefined;
    const doc = song ? songPageDecl(song) : null;
    const page = engine === "staff" ? this.staffStyle().page : this.styleOf("original").page;
    return { doc, userSet: this.userSetsPaper(engine), page };
  }

  /** 用户层有没有明确选过纸/方向/边距（五线谱/混排据此决定要不要盖过谱里的 `<page-layout>`）。 */
  userSetsPaper(engine: PaperEngine): boolean {
    const layer = engine === "staff" ? this.layers.staff : this.layers.print;
    const pg = computeStyle([layer], { mode: engine === "staff" ? "staff" : "original", engine }).page;
    return pg.paper !== undefined || pg.orientation !== undefined || pg.margin !== undefined;
  }

  /** 设纸：`follow` = 跟随文件（清掉用户层里的纸、方向、边距；谱里没写纸就回到出厂那张）。 */
  setPaper(engine: PaperEngine, choice: PaperChoice): void {
    const key = engine === "staff" ? "staff" : "print";
    const scope = this._scope(engine === "staff" ? "staff" : "original");
    if (choice === "follow") {
      this.layers[key] = dropItem(this.layers[key], "paper", (r) => StyleState._sameScope(r, scope));
      return;
    }
    if (!isPaper(choice.paper)) return;
    const page: DeepPartial<PageDecl> = { paper: choice.paper, orientation: choice.orientation };
    this.layers[key] = upsertRule(this.layers[key], scope, { page });
    // 边距整组替换（深合并会把数组整体换掉）；null = 清掉，回到各排版器自己的缺省
    const hit = this.layers[key].find((r) => StyleState._sameScope(r, scope));
    if (hit?.set.page) {
      if (choice.margin) hit.set.page.margin = [...choice.margin];
      else delete hit.set.page.margin;
    }
  }

  /** 简谱档用户层里的音符字体（`NOTE_FONTS` 的 id；空串 = 没设、按主题默认）。 */
  get noteFont(): string {
    const fam = computeStyle([this.layers.print], { mode: "original", engine: "jianpu" }).roles.note?.family;
    return NOTE_FONTS.find((f) => f.family === fam)?.id ?? "";
  }

  /** 简谱档用户层里和弦升降号的写法（空串 = 没设、照原文）。 */
  get chordAccidental(): "" | "before" | "after" {
    const v: unknown = computeStyle([this.layers.print], { mode: "original", engine: "jianpu" }).jianpu.overrides?.["accidental-side"];
    return v === "before" || v === "after" ? v : "";
  }

  /** 投影档多段两两并页（样式键 `pair-pages`）。 */
  get pairPages(): boolean {
    return computeStyle([this.layers[themeOfMode("expanded")]], { mode: "expanded", engine: "jianpu" }).jianpu.overrides?.["pair-pages"] === true;
  }

  /** 投影档不排前奏（样式键 `no-intro`）。 */
  get noIntro(): boolean {
    return computeStyle([this.layers[themeOfMode("expanded")]], { mode: "expanded", engine: "jianpu" }).jianpu.overrides?.["no-intro"] === true;
  }

  /** 设音符字体：字体族写在 `note` 角色上，加不加粗写 `note-bold`；空串 = 两样都清掉。 */
  private _setNoteFont(id: string): void {
    const f = NOTE_FONTS.find((x) => x.id === id);
    const rules = this.layers.print.map((r) => ({ ...r, set: { ...r.set, roles: { ...(r.set.roles ?? {}) } } }));
    for (const r of rules) {
      if (!r.set.roles!.note) continue;
      const { family: _f, ...rest } = r.set.roles!.note;
      r.set.roles!.note = rest;
    }
    this.layers.print = rules;
    this._setPrintOverride("note-bold", f ? f.bold : undefined);
    if (f) this._setStyle("original", { roles: { note: { family: f.family } } });
  }

  /** 简谱档用户层的一个 `@jianpu` 键：给值就写，`undefined` 就从各条规则里删掉。 */
  private _setPrintOverride(key: string, v: string | boolean | undefined): void {
    this.layers.print = this.layers.print.map((r) => {
      const ov = r.set.jianpu?.overrides;
      if (!ov || !(key in ov)) return r;
      const { [key]: _drop, ...rest } = ov;
      return { ...r, set: { ...r.set, jianpu: { ...r.set.jianpu, overrides: rest } } };
    });
    // 词类键（`accidental-side` 等）在样式表里和长度同存一个字段（同 `themes.ts` 的 `lrc-punct-compress`）
    if (v !== undefined) this._setStyle("original", { jianpu: { overrides: { [key]: v as Length | boolean } } });
  }

  /** 往某一档的用户层写一条规则（限定相同的就地合并）。 */
  private _setStyle(mode: JianpuLayoutMode, set: DeepPartial<StyleSheet>): void {
    const theme = themeOfMode(mode);
    this.layers[theme] = upsertRule(this.layers[theme], this._scope(mode), set);
  }

  /** 投影档的投影片尺寸（`PAGE_RATIOS` 那几张）。 */
  get pageW(): number {
    return this.styleOf("expanded").page.size?.[0] ?? PAGE_RATIOS["16:9"][0];
  }
  get pageH(): number {
    return this.styleOf("expanded").page.size?.[1] ?? PAGE_RATIOS["16:9"][1];
  }
  /** 当前档的简谱字号（投影档三个都能调；简谱档**只调基础字号**，标题与词曲按出厂比例派生，见 `style/jianpu.ts`）。
   *  排版器、设置面板、帮助示例都只认「当前档」。 */
  get fontSize(): number {
    return jianpuSizes(this.styleOf(this.host.layoutMode)).fontSize;
  }
  get titleSize(): number {
    return jianpuSizes(this.styleOf(this.host.layoutMode)).titleSize;
  }
  get creditSize(): number {
    return jianpuSizes(this.styleOf(this.host.layoutMode)).creditSize;
  }
  /** 当前档实际排版用的那张纸。投影档就是 `pageW`/`pageH` 那张投影片；简谱档宽度锁定、
   *  简谱档取 `PAPER_SIZES` 里那张实际纸（长图那一档不分页，返回的高度只是个占位）。
   *  排版、分行度量（`_phraseFit`）都认它——两处若各用各的纸，行长会按 A 张纸算、
   *  按 B 张纸排。 */
  get layoutPage(): { w: number; h: number } {
    if (this.host.layoutMode === "expanded") return { w: this.pageW, h: this.pageH };
    const paper = resolvePaper(this.styleOf("original").page);
    // 长图：宽固定，高度由内容说了算（传进去的只是个不参与分页的占位）
    if (!paper) return { w: LONG_IMAGE_WIDTH, h: LONG_IMAGE_WIDTH };
    return paper;
  }

  /** 前景色（谱面笔画/文字）与背景色（纸张）。档指的是「投影 / 简谱」那一对排版方式，
   *  跨文档格式——`.jpwabc` 与文本谱在同一档下共用同一份色。
   *  背景色只作用于「纸」（预览页的底、导出 PNG 的底、PPTX 的幻灯片底），排版器不认识它。 */
  get color(): number {
    return this.colorsOf(this.host.layoutMode).fg;
  }
  get bgColor(): number {
    return this.colorsOf(this.host.layoutMode).bg;
  }
  /** 某一档的配色。导出 PPTX 要按 **投影档**另排一遍，用的就得是那一档的色。 */
  colorsOf(mode: JianpuLayoutMode): { fg: number; bg: number } {
    const page = this.styleOf(mode).page;
    return { fg: page.ink ?? 0xff000000, bg: page.background ?? 0xffffffff };
  }
  /** 简谱档的纸（键取自 `PAPER_SIZES`，「长图」是其中一档）。 */
  get jpPaper(): string {
    return this.styleOf("original").page.paper ?? "长图";
  }
  /** 字号落到**当前档**那一套里。简谱档只收基础字号——那一档的标题/词曲是派生的，
   *  面板上根本不显示（见 editor/dialogs.ts），收了也只会被下一次派生覆盖掉。 */
  private _applySizes(mode: JianpuLayoutMode, opts: { fontSize?: number; titleSize?: number; creditSize?: number }): void {
    if (mode === "original") {
      if (opts.fontSize) this._setStyle("original", { roles: { note: { size: opts.fontSize } } });
      return;
    }
    const roles: DeepPartial<StyleSheet["roles"]> = {};
    if (opts.fontSize) roles.note = { size: opts.fontSize };
    if (opts.titleSize !== undefined) roles.title = { size: opts.titleSize };
    if (opts.creditSize !== undefined) roles.credit = { size: opts.creditSize };
    if (Object.keys(roles).length) this._setStyle("expanded", { roles });
  }

  /** 面板那几项设置落进**样式层的用户层**（重排、持久化由 `App.applyRenderSettings` 接着做）。
   *  纸与字号按档、按格式分开记；配色按档记；投影片比例只归投影档。 */
  apply(opts: RenderSettings): void {
    const mode = this.host.layoutMode;
    if (opts.pageW || opts.pageH) {
      this._setStyle("expanded", { page: { size: [opts.pageW || this.pageW, opts.pageH || this.pageH] } });
    }
    // 简谱档的纸要在重排之前定好——排版时按长图灌 continuousPage
    if (opts.jpPaper && isPaper(opts.jpPaper)) this._setStyle("original", { page: { paper: opts.jpPaper } });
    if (opts.staffPaper && isPaper(opts.staffPaper)) this.layers.staff = upsertRule(this.layers.staff, undefined, { page: { paper: opts.staffPaper } });
    for (const [engine, choice] of Object.entries(opts.paper ?? {}) as [PaperEngine, PaperChoice][]) this.setPaper(engine, choice);
    if (opts.staffSize) this.setStaffSize(opts.staffSize);
    if (opts.noteFont !== undefined) this._setNoteFont(opts.noteFont);
    if (opts.pairPages !== undefined) this._setStyle("expanded", { jianpu: { overrides: { "pair-pages": opts.pairPages } } });
    if (opts.noIntro !== undefined) this._setStyle("expanded", { jianpu: { overrides: { "no-intro": opts.noIntro } } });
    if (opts.chordAccidental !== undefined) this._setPrintOverride("accidental-side", opts.chordAccidental || undefined);
    if (opts.color !== undefined) this._setStyle(mode, { page: { ink: opts.color } });
    if (opts.bgColor !== undefined) this._setStyle(mode, { page: { background: opts.bgColor } });
    this._applySizes(mode, opts);
  }

  // ---- 版面右栏：哪几项改过、单项恢复 ----
  /** 这一项记在哪一层、限定哪个版面（`all`：写的时候就不分版面，哪条规则里有都算改过） */
  private _itemRules(item: StyleItem): { key: "projection" | "print" | "staff"; hit: (r: StyleRule) => boolean } {
    const staff = this.host.mode === "mixed";
    const { all, staffPaper } = { all: (UNSCOPED as readonly string[]).includes(item), staffPaper: item === "paper" && staff };
    const key = item === "staffSize" || item === "lyricSize" || staffPaper ? "staff" : themeOfMode(this.host.layoutMode);
    const scope = this._scope(staffPaper ? "staff" : this.host.layoutMode);
    return { key, hit: (r) => all || StyleState._sameScope(r, scope) };
  }

  /** 用户在当前版面里改过这一项 */
  changed(item: StyleItem): boolean {
    const { key, hit } = this._itemRules(item);
    return this.layers[key].some((r) => hit(r) && ITEM_PATHS[item].some((p) => getPath(r.set, p) !== undefined));
  }

  /** 单项恢复：从用户层里去掉，回到谱里写的或出厂的 */
  clearItem(item: StyleItem): void {
    const { key, hit } = this._itemRules(item);
    this.layers[key] = dropItem(this.layers[key], item, hit);
  }

  /** 当前版面有没有改过的项（页眉各版面共用，不算） */
  anyChanged(): boolean {
    return (Object.keys(ITEM_PATHS) as StyleItem[]).some((i) => ITEM_ON[i](this.host.mode === "mixed" ? "staff" : this.host.layoutMode) && this.changed(i));
  }

  /** 清掉当前版面改过的各项。自定义版面里只清限定这个版面的那几条；内置版面清不限定版面的，别的版面的留着 */
  resetCurrent(): void {
    const staff = this.host.mode === "mixed";
    for (const i of Object.keys(ITEM_PATHS) as StyleItem[]) if (ITEM_ON[i](staff ? "staff" : this.host.layoutMode)) this.clearItem(i);
  }

  /** 从持久化设置读回用户层（旧版散存的字号/纸/配色字段不读——不做存量迁移）。 */
  load(s: { styleLayers?: unknown }): void {
    const layers = (s.styleLayers ?? {}) as Record<string, unknown>;
    this.layers = {
      projection: sanitizeLayer(layers.projection),
      print: sanitizeLayer(layers.print),
      staff: sanitizeLayer(layers.staff),
      header: sanitizeLayer(layers.header),
    };
  }

  /** 要持久化的那几项（`App.saveSettings` 合进总设置）。 */
  persisted(): { styleLayers: StyleState["layers"] } {
    return { styleLayers: this.layers };
  }
}
