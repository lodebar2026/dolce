// 帮助条目的目录：id、分组、适用哪种谱、在哪个板块用得上、「带我去」去哪。正文在 zh.ts / en.ts，按 id 对应
// （少写一条 tsc 报错）。这里不碰 DOM；画在 `ui/help/`。
//
// 写法（docs/界面规范.md「用词」）：第一句说能做什么，步骤不超过五步，限制与特例放「更多说明」；用词与界面上的按钮名一致。
import type { ScoreKind } from "../editor/scorekind";
import type { Board } from "../editor/task";
import type { Lang } from "../i18n";
import { ARTICLES_ZH } from "./zh";
import { ARTICLES_EN } from "./en";

export type HelpGroup = "start" | "edit" | "check" | "layout" | "output" | "keys" | "formats";
export const HELP_GROUPS: readonly HelpGroup[] = ["start", "edit", "check", "layout", "output", "keys", "formats"];

/** 「带我去」能去的地方（`ui/help/goto.ts` 逐个实现） */
export type HelpTarget =
  | "symbols" | "parts" | "code" | "sing" | "pages" | "review" | "props"
  | "layout" | "export" | "settings" | "pitch" | "home";

export interface ArticleText {
  title: string;
  /** 一句话：能做什么 */
  lead: string;
  /** 怎么做，不超过五步 */
  steps?: readonly string[];
  /** 「更多说明」里的限制与特例 */
  more?: readonly string[];
  /** 搜索用：正文里没出现、用户却可能这么叫的词，空格隔开 */
  keywords?: string;
}

interface ArticleMeta {
  group: HelpGroup;
  /** 只适用这几种谱；缺省都适用 */
  kinds?: readonly ScoreKind[];
  /** 这几个板块里用得上，排前 */
  boards?: readonly Board[];
  /** 正对照着原图时才用得上 */
  comparing?: boolean;
  desktop?: boolean;
  go?: HelpTarget;
}

const META = {
  open: { group: "start", go: "home" },
  new: { group: "start", go: "home" },
  recognize: { group: "start", go: "home" },
  screen: { group: "start" },
  settings: { group: "start", go: "settings" },

  select: { group: "edit", boards: ["edit"] },
  notes: { group: "edit", boards: ["edit"] },
  "tab-edit": { group: "edit", kinds: ["guitar"], boards: ["edit"] },
  lyrics: { group: "edit", boards: ["edit"] },
  chords: { group: "edit", boards: ["edit"] },
  marks: { group: "edit", go: "symbols", boards: ["edit"] },
  measures: { group: "edit", boards: ["edit"] },
  beats: { group: "edit" },
  copy: { group: "edit" },
  props: { group: "edit", go: "props" },
  voices: { group: "edit", kinds: ["staff", "guitar"] },
  parts: { group: "edit", go: "parts" },
  "tab-setup": { group: "edit", kinds: ["guitar"], go: "parts" },
  transpose: { group: "edit", go: "pitch" },
  source: { group: "edit", go: "code" },
  hanzi: { group: "edit" },

  compare: { group: "check", boards: ["edit"], comparing: true },
  review: { group: "check", go: "review", boards: ["edit"], comparing: true },
  missing: { group: "check", boards: ["edit"], comparing: true },
  systems: { group: "check", kinds: ["staff", "guitar"], go: "parts", comparing: true },
  pages: { group: "check", go: "pages", comparing: true },
  project: { group: "check", comparing: true },

  phrase: { group: "layout", go: "layout", boards: ["layout"] },
  layouts: { group: "layout", go: "layout", boards: ["layout"] },
  breaks: { group: "layout", go: "layout", boards: ["layout"] },
  paper: { group: "layout", go: "layout", boards: ["layout"] },
  sing: { group: "layout", go: "sing", boards: ["layout"] },

  play: { group: "output" },
  export: { group: "output", go: "export", boards: ["export"] },
  save: { group: "output", boards: ["export"] },

  keysets: { group: "keys" },
  keys: { group: "keys" },

  "fmt.123": { group: "formats", kinds: ["jianpu"] },
  "fmt.jpwabc": { group: "formats", kinds: ["jianpu"] },
  "fmt.others": { group: "formats" },
} satisfies Record<string, ArticleMeta>;

export type HelpId = keyof typeof META;
export type Article = ArticleText & ArticleMeta & { id: HelpId };
export const HELP_IDS = Object.keys(META) as HelpId[];

export const isHelpId = (s: string): s is HelpId => s in META;

export function article(id: HelpId, lang: Lang): Article {
  return { ...(lang === "en" ? ARTICLES_EN : ARTICLES_ZH)[id], ...(META[id] as ArticleMeta), id };
}

/** 眼下的情形，决定哪几条排前 */
export interface HelpContext {
  kind: ScoreKind;
  board: Board;
  comparing: boolean;
  /** 还在开始页：没有谱 */
  start: boolean;
}

/** 「现在用得上」：正做的事相关的几条 */
export function suggested(cx: HelpContext, max = 5): HelpId[] {
  if (cx.start) return ["recognize", "open", "new"];
  const score = (id: HelpId): number => {
    const m: ArticleMeta = META[id];
    if (m.kinds && !m.kinds.includes(cx.kind)) return 0;
    if (m.comparing) return cx.comparing && cx.board === "edit" && m.boards ? 3 : 0;
    if (!m.boards?.includes(cx.board)) return 0;
    return m.kinds ? 2 : 1;
  };
  return HELP_IDS.map((id) => ({ id, s: score(id) })).filter((x) => x.s > 0).sort((a, b) => b.s - a.s).slice(0, max).map((x) => x.id);
}

/** 一组里的条目：只适用别种谱的放后面 */
export function inGroup(group: HelpGroup, kind: ScoreKind): HelpId[] {
  const other = (id: HelpId): number => { const k = (META[id] as ArticleMeta).kinds; return k && !k.includes(kind) ? 1 : 0; };
  return HELP_IDS.filter((id) => META[id].group === group).sort((a, b) => other(a) - other(b));
}

const fold = (s: string): string => s.toLowerCase().replace(/[*`…]/g, "");

/** 每个词都要出现；标题里的最靠前，其次关键词，再次正文 */
function rank(words: readonly string[], fields: readonly (readonly [string, number])[]): number {
  let sum = 0;
  for (const w of words) {
    const best = Math.max(0, ...fields.map(([text, weight]) => (fold(text).includes(w) ? weight : 0)));
    if (!best) return 0;
    sum += best;
  }
  return sum;
}

const wordsOf = (query: string): string[] => fold(query).split(/\s+/).filter(Boolean);

/** 搜条目。中英文正文都搜，界面是哪种语言都行 */
export function searchHelp(query: string, kind: ScoreKind): HelpId[] {
  const words = wordsOf(query);
  if (!words.length) return [];
  return HELP_IDS.map((id) => {
    const { kinds } = META[id] as ArticleMeta;
    const s = Math.max(...[ARTICLES_ZH[id], ARTICLES_EN[id]].map((a: ArticleText) => rank(words, [
      [a.title, 10], [a.keywords ?? "", 8], [a.lead, 4], [(a.steps ?? []).join("\n"), 3], [(a.more ?? []).join("\n"), 1],
    ])));
    return { id, s: s && kinds && !kinds.includes(kind) ? s - 0.5 : s };
  }).filter((x) => x.s > 0).sort((a, b) => b.s - a.s).map((x) => x.id);
}

/** 搜快捷键：按名称、说明、键。`list` 每条给出要搜的几段文字 */
export function searchKeys<T>(query: string, list: readonly T[], textOf: (x: T) => { label: string; keys: string; help: string }): T[] {
  const words = wordsOf(query);
  if (!words.length) return [];
  return list.map((x) => {
    const { label, keys, help } = textOf(x);
    return { x, s: rank(words, [[label, 10], [keys, 6], [help, 2]]) };
  }).filter((r) => r.s > 0).sort((a, b) => b.s - a.s).map((r) => r.x);
}
