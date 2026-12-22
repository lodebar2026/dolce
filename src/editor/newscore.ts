// 新建空谱的原文：简谱写 123，五线谱、吉他谱写 ABC。只拼文本，不碰界面。
//
// 空小节写成一拍一个休止，与「插入小节」同一个写法（`visual/measureops.ts::restsFor`）：逐拍改成音就行，
// 写整小节休止（ABC 的 `Z`）的话谱面上只有一处可点，填第一个音就得先拆它。
import type { ScoreKind } from "./scorekind";
import type { DocFormatId } from "./formats";

export interface NewScoreSpec {
  kind: ScoreKind;
  title: string;
  /** 大调主音，写成 `C`、`Bb`、`F#` */
  key: string;
  /** `4/4` */
  time: string;
  bars: number;
  /** 变调夹（吉他谱） */
  capo?: number;
}

export const NEW_KEYS = ["C", "G", "D", "A", "E", "B", "F", "Bb", "Eb", "Ab", "Db", "Gb"] as const;
export const NEW_TIMES = ["4/4", "3/4", "2/4", "6/8", "2/2", "3/8", "9/8", "12/8"] as const;
export const MAX_NEW_BARS = 200;
const BARS_PER_LINE = 4;

export function newScoreText(spec: NewScoreSpec): { format: DocFormatId; text: string } {
  const [beats, beatType] = spec.time.split("/").map(Number) as [number, number];
  const small = beatType >= 8;
  const count = small ? beats : Math.max(1, Math.round((beats * 4) / beatType));
  const bars = Math.min(MAX_NEW_BARS, Math.max(1, Math.round(spec.bars) || 1));
  const title = spec.title.replace(/[\r\n]+/g, " ").trim();
  const jianpu = spec.kind === "jianpu";
  const rest = Array.from({ length: count }, () => (jianpu ? (small ? "0_" : "0") : "z")).join(" ");
  const lines: string[] = [];
  for (let i = 0; i < bars; i += BARS_PER_LINE) {
    const n = Math.min(BARS_PER_LINE, bars - i);
    const last = i + n >= bars;
    lines.push(`${Array.from({ length: n }, () => rest).join(" | ")} ${last ? "|]" : jianpu ? "| $" : "|"}`);
  }
  if (jianpu) {
    // 简谱的升降号写在音名前面：Bb → bB
    const key = spec.key.length > 1 ? spec.key[1]! + spec.key[0]! : spec.key;
    return { format: "123", text: ["%123-1.0", "X:1", `T:${title}`, `K:1=${key}`, `M:${spec.time}`, ...lines, ""].join("\n") };
  }
  const voice = spec.kind === "guitar" ? [`V:1 tab=guitar${spec.capo ? ` capo=${spec.capo}` : ""} clef=treble-8`] : [];
  return {
    format: "abc",
    text: ["%abc-2.1", "X:1", `T:${title}`, `M:${spec.time}`, `L:${small ? "1/8" : "1/4"}`, `K:${spec.key}`, ...voice, ...lines, ""].join("\n"),
  };
}
