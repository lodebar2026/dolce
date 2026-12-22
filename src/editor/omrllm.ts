// 把可疑处交给用户自己装的 AI 命令行复核，逐条给建议、由用户采纳或不采纳。
import { signal } from "@preact/signals-core";
import { doubtBox } from "../omr/overlay";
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
}

export const LLM_OFF: LlmSettings = { agent: "off", command: "", model: "", effort: "medium" };

/** 存量设置 → LLM 复核设置（坏的、缺的取缺省）。 */
export function llmSettingsOf(v: unknown): LlmSettings {
  if (!v || typeof v !== "object") return { ...LLM_OFF };
  const o = v as Record<string, unknown>;
  const str = (x: unknown, d: string): string => (typeof x === "string" ? x : d);
  const agent = (["off", "claude", "gemini", "custom"] as const).find((a) => a === o.agent) ?? "off";
  return { agent, command: str(o.command, ""), model: str(o.model, ""), effort: str(o.effort, "medium") };
}

export function overlaps(a: { x: number; y: number; w: number; h: number }, b: { x: number; y: number; w: number; h: number }): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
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

export class OmrLlm {
  constructor(private readonly omr: OmrController) {}

  /** LLM 复核（桌面版，设置「其他」页；持久化）：`off` 不用；`custom` 用 `command`（一条 ACP agent 命令）。缺省努力档 medium */
  llm: LlmSettings = { ...LLM_OFF };

  // ---------------- LLM 复核建议（桌面版；Rust `Handle::llm_suggest`） ----------------
  /** 这次识别问到的建议；null = 还没问。`state`：待定 / 接受了 / 不要（或发不出去） */
  private llmList: { s: LlmSuggestion; state: "pending" | "done" | "dropped" }[] | null = null;
  private llmBusy = false;
  /** 给按钮看的：能不能问、正在问、问到几条待定（null = 还没问） */
  readonly state = signal<{ usable: boolean; busy: boolean; pending: number | null }>({ usable: false, busy: false, pending: null });
  /** 建议没有框可贴时，菜单弹在这个按钮下面 */
  private anchor: Element | null = null;
  /** 问的时候是第几次识别（问回来识别换了就丢掉） */
  private llmGen = -1;

  /** 能不能问：桌面版、设置里选了 agent，有五线谱会话，或有简谱识别结果且源码有点选映射（换字按它改到源码；.jpwabc / ABC 没有） */
  private get llmUsable(): boolean {
    if (!isTauriRuntime() || this.llm.agent === "off") return false;
    if (this.omr.staff.staffResult) return !!(this.omr.staff.staffResult as RustReviewResult).apply;
    return this.omr.sessionKind === "jianpu" && !!this.omr.score && !!this.omr.bin && !!this.omr.meta;
  }

  llmPending(): { s: LlmSuggestion; k: number }[] {
    return (this.llmList ?? []).map((x, k) => ({ s: x.s, k, state: x.state })).filter((x) => x.state === "pending");
  }

  llmReset(): void {
    this.llmList = null;
    this.llmAt = -1;
    this.sync();
  }

  /** 状态变了（问完、收了几条、进出核对视图、换了识别结果、改了设置） */
  sync(): void {
    this.state.value = {
      usable: this.llmUsable && this.omr.host.mode === "recognize",
      busy: this.llmBusy,
      pending: this.llmList === null ? null : this.llmPending().length,
    };
  }

  /** 点了按钮：没问过就问，问过跳到下一条 */
  async click(anchor: Element | null): Promise<void> {
    this.anchor = anchor;
    if (this.llmBusy) return;
    if (this.llmList === null) await this.llmAsk();
    else this.llmNext();
  }

  /** 问一遍：整首交 Rust 在会话副本上复核，回做成了的那几问。 */
  private async llmAsk(): Promise<void> {
    if (!this.llmUsable || !this.omr.run.lastInputs.length) return;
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
      const r = await doc.llmSuggest({ agent: a.agent === "custom" ? a.command : a.agent, model: a.model, effort: a.effort }, jp);
      if (g !== this.omr.run.gen) return;
      this.llmList = r.suggestions.map((s) => ({ s, state: "pending" }));
      this.llmGen = g;
      this.omr.host.setStatus(t("omr.llm.got", { n: r.suggestions.length }));
      if (this.omr.host.mode === "recognize") {
        if (this.omr.staff.staffResult) await this.omr.staff.renderStaffPages();
        else this.omr.renderPages();
      }
      if (r.suggestions.length) this.llmNext();
    } catch (e) {
      if (g === this.omr.run.gen) this.omr.host.setStatus(t("omr.llm.failed", { error: e instanceof Error ? e.message : String(e) }));
    } finally {
      this.llmBusy = false;
      this.sync();
    }
  }

  /** 「下一条」上次跳到第几条（`llmList` 下标） */
  private llmAt = -1;

  /** 跳到下一条待定的建议：滚到它的框，框旁弹「接受 / 不要 / 全部接受」。 */
  private llmNext(): void {
    const pend = this.llmPending();
    if (!pend.length) {
      this.omr.host.setStatus(t("omr.llm.none"));
      return;
    }
    const next = pend.find((x) => x.k > this.llmAt) ?? pend[0]!;
    this.llmAt = next.k;
    const box = document.querySelector<SVGRectElement>(`#score-pane .omr-llm-box[data-llm="${next.k}"]`);
    box?.scrollIntoView({ block: "center", inline: "nearest" });
    const desc = llmDesc(next.s);
    this.omr.host.setStatus(t("omr.llm.at", { i: pend.indexOf(next) + 1, n: pend.length, desc }));
    const r = (box ?? this.anchor)?.getBoundingClientRect();
    if (!r) return;
    this.omr.staff.popMenu(r.left, r.bottom + 4, "omr-llm-menu", [
      { label: desc, enabled: false, run: () => undefined },
      { label: t("omr.llm.accept"), run: () => void this.llmAccept([next.k]) },
      { label: t("omr.llm.reject"), run: () => this.llmReject(next.k) },
      { label: t("omr.llm.acceptAll", { n: pend.length }), run: () => void this.llmAccept(pend.map((x) => x.k)) },
    ]);
  }

  /** 接受：几条建议的操作按次序发给会话，一次重拼落地（手改照常回放）。简谱见 `llmAcceptJianpu`。 */
  private async llmAccept(ks: readonly number[]): Promise<void> {
    if (!this.omr.staff.staffResult) return this.llmAcceptJianpu(ks);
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
  private llmAcceptJianpu(ks: readonly number[]): void {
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
    // 改了源码：识别视图随之重画（`App._reload`），蓝框按剩下的待定建议重画
    if (changes.size) this.omr.host.view.dispatch({ changes: [...changes.values()].sort((a, b) => a.from - b.from) });
    else this.omr.renderPages();
    this.omr.host.setStatus(sent ? t("omr.llm.accepted", { n: sent }) + (lost ? t("omr.llm.lost", { n: lost }) : "") : t("omr.llm.noneSent"));
    this.sync();
  }

  /** 简谱第 `i` 个音（框序）第 `verse` 段有没有待定的换字建议（可疑导航顺带提示）。 */
  llmHintAt(i: number, verse: number | null): string {
    if (verse === null || this.omr.staff.staffResult || !this.omr.score) return "";
    const starts: number[] = [];
    this.omr.score.rows.reduce((n, r) => (starts.push(n), n + r.nums.length), 0);
    const hit = this.llmPending().find((x) => x.s.ops.some((o) => {
      const f = o as { row: number; num: number; verse: number };
      return (starts[f.row] ?? -1) + f.num === i && f.verse === verse;
    }));
    return hit ? t("omr.llm.atDoubt", { desc: llmDesc(hit.s) }) : "";
  }

  private llmReject(k: number): void {
    const it = this.llmList?.[k];
    if (!it) return;
    it.state = "dropped";
    document.querySelectorAll(`#score-pane .omr-llm-box[data-llm="${k}"]`).forEach((b) => b.remove());
    this.sync();
    this.omr.host.setStatus(t("omr.llm.rejected"));
  }

  /** 第 `i` 页上待定建议的框（虚线蓝框，画在命中层下面，不挡点击）。 */
  drawLlmBoxes(svg: SVGSVGElement, i: number, k: number): void {
    const mine = this.llmPending().filter((x) => x.s.at?.page === i + 1);
    if (!mine.length) return;
    const g = document.createElementNS("http://www.w3.org/2000/svg", "g");
    g.setAttribute("class", "omr-llm");
    for (const { s, k: n } of mine) {
      const r = s.at!.rect;
      const b = { x: r.x * k, y: r.y * k, w: r.w * k, h: r.h * k };
      const box = doubtBox(b, Math.max(3, Math.min(b.w, b.h) * 0.08), llmDesc(s));
      box.setAttribute("class", "omr-llm-box");
      box.dataset.llm = String(n);
      g.appendChild(box);
    }
    const hits = svg.querySelector(".omr-hits");
    if (hits) svg.insertBefore(g, hits);
    else svg.appendChild(g);
  }
}
