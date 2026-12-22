// 谱的种类（简谱 / 五线谱 / 吉他谱）与各种类的界面配置。**界面里要按谱种类变的都查这张表**，组件不自己判断格式。
//
// 种类在打开、识别完、新建时定一次，之后换源码格式不变；给声部加上或去掉调弦（吉他谱）随改随变。
import type { ScoreDoc } from "../model/doc";
import type { DocFormatId } from "./formats";
import type { ViewMode } from "./app";
import type { SymbolGroup } from "./visual/symbols";

export type ScoreKind = "jianpu" | "staff" | "guitar";

/** 导出页按用途分的几组：打印分享、投影、听、给其他软件、存乐谱文件 */
export type ExportUse = "print" | "slides" | "listen" | "apps" | "save";

export interface KindConfig {
  /** 打开后用哪一档看（用户换过就按种类各记一个） */
  readonly defaultView: ViewMode;
  /** 版面切换器的次序 */
  readonly views: readonly ViewMode[];
  /** 工具行：动作 id（`visual/keys.ts`），`id:键` 是带键的那种（唱名 5、音名 C），`|` 隔开一组。做不了的不显示 */
  readonly tools: readonly string[];
  /** 符号库最前面的「常用」：写法同 `tools`，工具行上有的不重复放 */
  readonly common: readonly string[];
  /** 符号库里排在「常用」后面、先展开的几组；其余的跟在后面、收着 */
  readonly symbols: readonly SymbolGroup[];
  /** 导出页各组的次序 */
  readonly exports: readonly ExportUse[];
}

const words = (s: string): readonly string[] => s.trim().split(/\s+/);
const DURATIONS = "dur.set:7 dur.set:6 dur.set:5 dur.set:4 dur.set:3 dur.dot sus.add";
const LINES = "| slur.toggle tie.toggle tuplet.toggle";
const REPEATS = "bar.repeatStart bar.repeatEnd volta.1 volta.2";
const TEXT = "| lyric.entry chord.entry";

export const KIND_CONFIG: Readonly<Record<ScoreKind, KindConfig>> = {
  jianpu: { defaultView: "original", views: ["original", "expanded", "staff", "mixed"], symbols: ["bars", "marks", "text"], exports: ["print", "slides", "listen", "apps", "save"],
    common: words(`${REPEATS} bar.final deco.fermata grace.toggle jump.dc jump.fine brk.line brk.page text.entry`),
    tools: words(`note.digit:1 note.digit:2 note.digit:3 note.digit:4 note.digit:5 note.digit:6 note.digit:7 note.digit:0
      | oct.up oct.down | dur.halve dur.double dur.dot sus.add | acc.sharp acc.flat acc.natural ${LINES} ${TEXT}`) },
  staff: { defaultView: "staff", views: ["staff", "mixed", "original", "expanded"], symbols: ["text", "marks", "meas"], exports: ["print", "apps", "listen", "slides", "save"],
    common: words(`dyn.set:p dyn.set:mf dyn.set:f wedge.cresc wedge.dim deco.fermata deco.staccato deco.accent grace.toggle ${REPEATS} text.entry`),
    tools: words(`${DURATIONS} | note.letter:c note.letter:d note.letter:e note.letter:f note.letter:g note.letter:a note.letter:b note.digit:0
      | acc.sharp acc.flat acc.natural ${LINES} | voice.set:1 voice.set:2 voice.set:3 voice.set:4 ${TEXT}`) },
  guitar: { defaultView: "staff", views: ["staff", "original", "mixed", "expanded"], symbols: ["tab", "text", "bars"], exports: ["print", "apps", "listen", "slides", "save"],
    common: words(`tech.hammer-on tech.pull-off tech.let-ring tech.harmonic deco.fermata ${REPEATS} text.entry`),
    tools: words(`tab.focus tab.stringUp tab.stringDown | ${DURATIONS} ${LINES}
      | tech.legato tech.slide tech.bend tech.vibrato tech.palm-mute tech.dead ${TEXT}`) },
};

/** 工具行用哪一套：选中的音在弦乐器声部里就给吉他谱的，点到人声就换回去；其余跟着眼前的谱面走——
 *  简谱文件切到五线谱视图就换成五线谱的工具 */
export function toolsFor(kind: ScoreKind, surface: "jianpu" | "staff" | "recognize", stringed: boolean): readonly string[] {
  if (stringed) return KIND_CONFIG.guitar.tools;
  return KIND_CONFIG[surface === "recognize" ? (kind === "jianpu" ? "jianpu" : "staff") : surface].tools;
}

/** 有带调弦的声部（六线谱） */
export function hasStrings(doc: ScoreDoc | null): boolean {
  return !!doc?.songs.some((s) => s.parts.some((p) => p.strings));
}

/** 不看六线谱时按原文件格式定：ABC、MusicXML（MIDI、Guitar Pro 也转成它落地）是五线谱，其余是简谱。 */
export function kindOfFormat(format: DocFormatId): "jianpu" | "staff" {
  return format === "abc" || format === "musicxml" ? "staff" : "jianpu";
}

const VIEW_KEY = "dolce-view-by-kind";

function remembered(): Partial<Record<ScoreKind, ViewMode>> {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(VIEW_KEY) ?? "{}");
    return v && typeof v === "object" ? (v as Partial<Record<ScoreKind, ViewMode>>) : {};
  } catch {
    return {};
  }
}

/** 打开这种谱时先看哪一档 */
export function viewFor(kind: ScoreKind): ViewMode {
  const v = remembered()[kind];
  return v && KIND_CONFIG[kind].views.includes(v) ? v : KIND_CONFIG[kind].defaultView;
}

/** 用户亲手换了档：按种类记住 */
export function rememberView(kind: ScoreKind, view: ViewMode): void {
  try {
    localStorage.setItem(VIEW_KEY, JSON.stringify({ ...remembered(), [kind]: view }));
  } catch { /* 记不住就算了 */ }
}
