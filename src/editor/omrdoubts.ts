// 识别拿不准的地方（拍数不对、候选接近）：计数、标黄、逐处跳转。
import { doubtItems, doubtTitle } from "../omr/overlay";
import { t } from "../i18n";
import { type RustReviewResult } from "../omrrust/adapter";
import type { OmrController } from "./omrctl";
import { overlaps, llmDesc } from "./omrllm";

export class OmrDoubts {
  constructor(private readonly omr: OmrController) {}

  // ---------------- 可疑项（复核标黄，`JpNum.doubt` / `lyricDoubt`） ----------------
  private doubtEl: HTMLButtonElement | null = null;
  /** 「下一处」上次跳到第几个 */
  doubtAt = -1;

  setDoubtEl(el: HTMLButtonElement): void {
    this.doubtEl = el;
    el.addEventListener("click", () => this.nextDoubt());
    this.syncDoubtEl(0);
  }

  syncDoubtEl(n: number): void {
    const el = this.doubtEl;
    if (!el) return this.omr.ai.syncLlmEl();
    el.hidden = n === 0 || this.omr.host.mode !== "recognize";
    el.textContent = t("omr.doubts", { n });
    this.omr.ai.syncLlmEl(); // AI 建议按钮与可疑按钮同显隐时机（进出核对视图、识别落地）
  }

  /** F8 导航用：各处可疑项在原文的位置（按点选映射）与跳过去的办法（同点命中框）。不在核对视图、没有映射时为空 */
  doubtStops(): { at: number; go(): void }[] {
    // 五线谱没有点选映射（F8 按原文位置排序），可疑只走「N 处可疑」按钮（`nextDoubt`）
    if (this.omr.staff.staffResult) return [];
    const score = this.omr.shown?.score ?? this.omr.score;
    if (!score || this.omr.host.mode !== "recognize" || !this.omr.meta) return [];
    const items = doubtItems(score, this.omr.shown?.lyricFixes ?? []);
    const pane = document.getElementById("score-pane");
    const out: { at: number; go(): void }[] = [];
    items.forEach((it, k) => {
      const sel = it.verse === null
        ? `.omr-hits rect[data-kind="note"][data-i="${it.i}"]`
        : `.omr-hits rect[data-kind="lyric"][data-i="${it.i}"][data-verse="${it.verse}"]`;
      const hit = pane?.querySelector<SVGRectElement>(sel);
      const range = hit ? this.omr.hits.rangeOfHit(hit) : null;
      if (!hit || !range) return;
      out.push({ at: range.from, go: () => this.jumpDoubt(hit, k, items.length, it) });
    });
    return out;
  }

  private jumpDoubt(hit: SVGRectElement, k: number, n: number, it: { i: number; verse: number | null }): void {
    hit.scrollIntoView({ block: "center", inline: "nearest" });
    const r = hit.getBoundingClientRect();
    hit.dispatchEvent(new MouseEvent("click", { bubbles: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }));
    this.omr.host.setStatus(t("omr.doubtAt", { i: k + 1, n }) + `${hit.closest("svg")?.querySelector(`.omr-doubt-box[data-i="${it.i}"]${it.verse === null ? ":not([data-verse])" : `[data-verse="${it.verse}"]`} title`)?.textContent ?? ""}` + this.omr.ai.llmHintAt(it.i, it.verse));
  }

  /** 五线谱的可疑清单（Rust 识别交来的；TS 各路没有） */
  staffDoubts(): RustReviewResult["doubts"] {
    return (this.omr.staff.staffResult as RustReviewResult | null)?.doubts ?? [];
  }

  /** 五线谱：跳到第 `k` 处可疑——滚到它的黄框，有识别 id 的选中那个音（同点命中框）。 */
  private jumpStaffDoubt(k: number): void {
    const ds = this.staffDoubts();
    const d = ds[k];
    if (!d) return;
    this.doubtAt = k;
    const pane = document.getElementById("score-pane");
    const box = pane?.querySelector<SVGRectElement>(`.omr-doubt-box[data-doubt="${k}"]`);
    const hit = d.rid ? pane?.querySelector<SVGRectElement>(`.omr-hits rect[data-omr="${d.rid}"]`) : null;
    (hit ?? box)?.scrollIntoView({ block: "center", inline: "nearest" });
    if (hit) {
      const r = hit.getBoundingClientRect();
      hit.dispatchEvent(new MouseEvent("click", { bubbles: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }));
    }
    const near = this.omr.ai.llmPending().find((x) => x.s.at && x.s.at.page === d.at.page && overlaps(x.s.at.rect, d.rect));
    this.omr.host.setStatus(t("omr.doubtAt", { i: k + 1, n: ds.length }) + doubtTitle([d.code]) + (near ? t("omr.llm.atDoubt", { desc: llmDesc(near.s) }) : ""));
  }

  /** 跳到下一处标黄的音 / 字：选中它（同点命中框）并滚到眼前。 */
  nextDoubt(): void {
    if (this.omr.staff.staffResult) {
      const n = this.staffDoubts().length;
      if (n) this.jumpStaffDoubt((this.doubtAt + 1) % n);
      return;
    }
    const score = this.omr.shown?.score ?? this.omr.score;
    if (!score) return;
    const items = doubtItems(score, this.omr.shown?.lyricFixes ?? []);
    if (!items.length) return;
    this.doubtAt = (this.doubtAt + 1) % items.length;
    const it = items[this.doubtAt]!;
    const sel = it.verse === null
      ? `.omr-hits rect[data-kind="note"][data-i="${it.i}"]`
      : `.omr-hits rect[data-kind="lyric"][data-i="${it.i}"][data-verse="${it.verse}"]`;
    const hit = document.querySelector<SVGRectElement>(`#score-pane ${sel}`);
    if (!hit) return;
    hit.scrollIntoView({ block: "center", inline: "nearest" });
    const r = hit.getBoundingClientRect();
    hit.dispatchEvent(new MouseEvent("click", { bubbles: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }));
    this.omr.host.setStatus(t("omr.doubtAt", { i: this.doubtAt + 1, n: items.length }) + `${hit.closest("svg")?.querySelector(`.omr-doubt-box[data-i="${it.i}"]${it.verse === null ? ":not([data-verse])" : `[data-verse="${it.verse}"]`} title`)?.textContent ?? ""}` + this.omr.ai.llmHintAt(it.i, it.verse));
  }
}
