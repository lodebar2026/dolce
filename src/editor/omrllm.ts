// 把可疑处交给用户自己装的 AI 命令行复核，逐条给建议；建议列在待检查清单里（`omrreview.ts`），由用户采纳或不采纳。
import { signal } from "@preact/signals-core";
import { t } from "../i18n";
import { type LlmSuggestion } from "../omrrust/engine";
import { isTauriRuntime } from "./fileio";
import { type RustReviewResult, type RustSessionOp } from "../omrrust/adapter";
import type { OmrController } from "./omrctl";

/** LLM 复核设置（`OmrController.llm`）。 */
export interface LlmSettings {
  agent: "off" | "claude" | "gemini" | "custom";
  /** `custom` 时的 ACP agent 命令 */
  command: string;
  /** 空 = agent 缺省 */
  model: string;
  /** low / medium / high（Claude 才认；空 = agent 缺省） */
  effort: string;
  /** 自动判断出是手写简谱时直接转写，不先问（整页图会外发，缺省关） */
  handAuto: boolean;
  /** 已经告诉过用户：转写手写谱要把整页图发出去 */
  handTold: boolean;
}

export const LLM_OFF: LlmSettings = { agent: "off", command: "", model: "", effort: "medium", handAuto: false, handTold: false };

/** 存量设置 → LLM 复核设置（坏的、缺的取缺省）。 */
export function llmSettingsOf(v: unknown): LlmSettings {
  if (!v || typeof v !== "object") return { ...LLM_OFF };
  const o = v as Record<string, unknown>;
  const str = (x: unknown, d: string): string => (typeof x === "string" ? x : d);
  const agent = (["off", "claude", "gemini", "custom"] as const).find((a) => a === o.agent) ?? "off";
  return { agent, command: str(o.command, ""), model: str(o.model, ""), effort: str(o.effort, "medium"), handAuto: o.handAuto === true, handTold: o.handTold === true };
}

/** 一条建议给人看的说法（各类问题的答案见 `crates/omr/src/llm` 各模块的日志）。 */
export function llmDesc(s: LlmSuggestion): string {
  const list = (v: unknown): string => (Array.isArray(v) ? v.map(String).join(" ") : "");
  switch (s.kind) {
    case "s1":
      return t("omr.llm.s1", { sys: (s.system ?? 0) + 1, what: list(s.answer) });
    case "s2":
      return t("omr.llm.s2", { sys: (s.systems?.[0] ?? 0) + 1, what: Array.isArray(s.answer) ? s.answer.map((v) => Number(v) + 1).join(", ") : "" });
    case "s3":
      return t("omr.llm.s3", { sys: (s.system ?? 0) + 1, m: s.measure ?? 0, n: s.ops.length });
    case "s4":
      return t("omr.llm.s4", { sys: (s.system ?? 0) + 1, m: s.measure ?? 0, n: s.ops.length });
    case "s5":
      return t("omr.llm.s5", { line: s.text ?? "", to: s.ops.map((o) => (o as { text?: string; ch?: string }).text ?? (o as { ch?: string }).ch ?? "").join(t("omr.doubt.sep")) });
  }
}

/** 汉字（同 Rust `omr-core::text::chars::is_han`；换字约束的字号按它数）。 */
export const HAN = /[\u3400-\u9fff]/;

/** 第 `idx` 个汉字在 `s` 里的下标；没有回 -1。 */
export function nthHanAt(s: string, idx: number): number {
  let k = -1;
  for (let p = 0; p < s.length; p++) if (HAN.test(s[p]!) && ++k === idx) return p;
  return -1;
}

export function nthHan(s: string, idx: number): { ch: string } | null {
  const p = nthHanAt(s, idx);
  return p < 0 ? null : { ch: s[p]! };
}

/** 发给 Rust 的 agent 设置。 */
export const agentOf = (a: LlmSettings): { agent: string; model: string; effort: string } => ({ agent: a.agent === "custom" ? a.command : a.agent, model: a.model, effort: a.effort });

export class OmrLlm {
  constructor(private readonly omr: OmrController) {}

  /** 选了 agent（桌面版才有）：手写简谱靠它转写 */
  get ready(): boolean {
    void this.state.value;
    return isTauriRuntime() && (this.llm.agent === "custom" ? !!this.llm.command : this.llm.agent !== "off");
  }

  /** LLM 复核（桌面版，设置「其他」页；持久化）：`off` 不用；`custom` 用 `command`（一条 ACP agent 命令）。缺省努力档 medium */
  llm: LlmSettings = { ...LLM_OFF };

  // ---------------- LLM 复核建议（桌面版；Rust `Handle::llm_suggest`） ----------------
  /** 这次识别问到的建议；null = 还没问。`state`：待定 / 接受了 / 不要（或发不出去） */
  private llmList: { s: LlmSuggestion; state: "pending" | "done" | "dropped" }[] | null = null;
  private llmBusy = false;
  /** 正在问、问到几条待定（null = 还没问） */
  readonly state = signal<{ busy: boolean; pending: number | null }>({ busy: false, pending: null });
  /** 问的时候是第几次识别（问回来识别换了就丢掉） */
  private llmGen = -1;

  /** 能不能问：桌面版、设置里选了 agent，有五线谱会话，或有简谱识别结果且源码有点选映射（换字按它改到源码；.jpwabc / ABC 没有） */
  private get llmUsable(): boolean {
    if (!isTauriRuntime() || this.llm.agent === "off") return false;
    if (this.omr.staff.staffResult) return !!(this.omr.staff.staffResult as RustReviewResult).apply;
    return this.omr.sessionKind === "jianpu" && !!this.omr.score && !this.omr.score.transcript && !!this.omr.bin && !!this.omr.meta;
  }

  llmPending(): { s: LlmSuggestion; k: number }[] {
    return (this.llmList ?? []).map((x, k) => ({ s: x.s, k, state: x.state })).filter((x) => x.state === "pending");
  }

  llmReset(): void {
    this.llmList = null;
    this.sync();
  }

  /** 给不给「AI 复核」：能问、正对照着原图、还没问过（问过的建议都在清单里） */
  get usable(): boolean {
    void this.state.value;
    return this.omr.review.active && this.llmUsable;
  }

  /** 状态变了（问完、收了几条、换了识别结果、改了设置） */
  sync(): void {
    this.state.value = {
      busy: this.llmBusy,
      pending: this.llmList === null ? null : this.llmPending().length,
    };
  }

  /** 问一遍：整首交 Rust 在会话副本上复核，回做成了的那几问。 */
  async ask(): Promise<void> {
    if (this.llmBusy || !this.llmUsable || !this.omr.run.lastInputs.length) return;
    const doc = await this.omr.sideView.originals.of(this.omr.run.lastInputs).doc.catch(() => null);
    if (!doc?.llmSuggest) return;
    const g = this.omr.run.gen;
    const a = this.llm;
    this.llmBusy = true;
    this.sync();
    this.omr.host.setStatus(t("omr.llm.asking"));
    try {
      // 简谱：识别结果在这边，交回识别时的那份（手改在源码上，接受时再对）
      const jp = !this.omr.staff.staffResult && this.omr.score && this.omr.bin ? { score: this.omr.score, size: [this.omr.bin.w, this.omr.bin.h] as [number, number] } : undefined;
      const r = await doc.llmSuggest(agentOf(a), jp);
      if (g !== this.omr.run.gen) return;
      this.llmList = r.suggestions.map((s) => ({ s, state: "pending" }));
      this.llmGen = g;
      this.omr.host.setStatus(t("omr.llm.got", { n: r.suggestions.length }));
    } catch (e) {
      if (g === this.omr.run.gen) this.omr.host.setStatus(t("omr.llm.failed", { error: e instanceof Error ? e.message : String(e) }));
    } finally {
      this.llmBusy = false;
      this.sync();
    }
  }

  /** 接受：几条建议的操作按次序发给会话，一次重拼落地（手改照常回放）。简谱见 `acceptJianpu`。 */
  async accept(ks: readonly number[]): Promise<void> {
    if (!this.omr.staff.staffResult) return this.acceptJianpu(ks);
    const res = this.omr.staff.staffResult as RustReviewResult | null;
    const list = this.llmList;
    if (!res?.apply || !list || this.llmGen !== this.omr.run.gen) return;
    let sent = 0;
    let lost = 0;
    const ok = await this.omr.staff.rebuildStaffWith(async () => {
      let last: Awaited<ReturnType<NonNullable<RustReviewResult["apply"]>>> | null = null;
      for (const k of ks) {
        const it = list[k];
        if (!it || it.state !== "pending") continue;
        try {
          for (const op of it.s.ops) last = await res.apply!(op as RustSessionOp);
          it.state = "done";
          sent++;
        } catch (e) {
          // 前面的建议没收、这条对不上了（或会话不认）：丢掉，别的照发
          console.warn("LLM 建议发不出去", it.s, e);
          it.state = "dropped";
          lost++;
        }
      }
      if (!last) throw new Error(t("omr.llm.noneSent"));
      return last;
    });
    if (ok) this.omr.host.setStatus(t("omr.llm.accepted", { n: sent }) + (lost ? t("omr.llm.lost", { n: lost }) : ""));
    this.sync();
  }

  /**
   * 简谱接受换字：按点选映射（`meta.lyricRanges`，随编辑挪）找到那个音那一段歌词在源码里的区间，把第 idx 个汉字换掉，一次提交。
   * 源码里那个字已经不是识别时的字（手改过）就不动，算对不上丢掉。
   */
  private acceptJianpu(ks: readonly number[]): void {
    const list = this.llmList;
    const score = this.omr.score;
    const meta = this.omr.meta;
    if (!list || !score || !meta || this.llmGen !== this.omr.run.gen) return;
    const state = this.omr.host.view.state;
    const starts: number[] = [];
    score.rows.reduce((n, r) => (starts.push(n), n + r.nums.length), 0);
    const changes = new Map<number, { from: number; to: number; insert: string }>();
    let sent = 0;
    let lost = 0;
    for (const k of ks) {
      const it = list[k];
      if (!it || it.state !== "pending") continue;
      const mine: { from: number; to: number; insert: string }[] = [];
      const fits = it.s.ops.every((o) => {
        const f = o as { row: number; num: number; verse: number; idx: number; ch: string };
        const was = nthHan(score.rows[f.row]?.nums[f.num]?.lyrics?.[f.verse] ?? "", f.idx);
        const range = meta.lyricRanges[this.omr.hits.metaIndex((starts[f.row] ?? 0) + f.num)]?.get(f.verse);
        if (!was || !range) return false;
        const src = state.sliceDoc(range.from, range.to);
        const at = nthHanAt(src, f.idx);
        if (at < 0 || src[at] !== was.ch) return false;
        mine.push({ from: range.from + at, to: range.from + at + 1, insert: f.ch });
        return true;
      });
      if (!fits) {
        it.state = "dropped";
        lost++;
        continue;
      }
      for (const c of mine) changes.set(c.from, c);
      it.state = "done";
      sent++;
    }
    if (changes.size) this.omr.host.view.dispatch({ changes: [...changes.values()].sort((a, b) => a.from - b.from) });
    this.omr.host.setStatus(sent ? t("omr.llm.accepted", { n: sent }) + (lost ? t("omr.llm.lost", { n: lost }) : "") : t("omr.llm.noneSent"));
    this.sync();
  }

  reject(k: number): void {
    const it = this.llmList?.[k];
    if (!it) return;
    it.state = "dropped";
    this.sync();
    this.omr.host.setStatus(t("omr.llm.rejected"));
  }
}
