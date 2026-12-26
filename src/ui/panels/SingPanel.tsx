// 左栏「演唱顺序」：贴上实际怎么唱的歌词，谱面当场按它预览（投影里逐遍铺开），差异逐条能点到那一小节；点「应用」才写入。
// 只有 123 存得下演唱顺序：别的格式先请人换成 123，换好了才出歌词框。
import { useEffect, useRef } from "preact/hooks";
import { useSignal } from "@preact/signals";
import { FileText } from "lucide-preact";
import type { App } from "../../editor/app";
import type { SingPreview } from "../../editor/textconv";
import { decodeLyricsFile } from "../../editor/lyricsfile";
import { isPickup } from "../../editor/visual/entries";
import type { SingFitNote } from "../../layout/rustlayout";
import { t } from "../lang";
import { Button } from "../kit/Button";
import { Panel } from "../kit/controls";

/** 生成的报告按小节的次序数（弱起算第 1 个）；谱面上弱起是第 0 小节 */
function noteText(n: SingFitNote, shift: number): string {
  const num = (b: number | undefined): string | number => (b === undefined ? "?" : b - shift);
  const bar = num(n.bar);
  switch (n.kind) {
    case "refExtra": return t("sing.note.refExtra", { bar, ref: n.ref ?? "" });
    case "scoreExtra": return t("sing.note.scoreExtra", { bar, score: n.score ?? "" });
    case "mismatch": return t("sing.note.mismatch", { bar, score: n.score ?? "", ref: n.ref ?? "" });
    case "offScore": return t("sing.note.offScore", { from: num(n.fromBar), bar });
    case "noMatch": return t("sing.note.noMatch");
  }
}

/** 生成时给段落起的代号（`V`、`C2`，见 Rust `singfit`）换成人话；谱上本来就写着的段名照原样。
 *  `only`：整首只有这一段旋律，几段词轮着唱——无所谓主歌副歌（生成器按「唱得最多」记成 `C`），只说第几段词 */
function sectionText(section: string, verse: number | undefined, only: boolean): string {
  const m = /^([VCBX])(\d*)$/.exec(section);
  if (!m) return section;
  const n = m[2] || (m[1] === "V" ? String(verse ?? 1) : "");
  if (verse !== undefined && only) return t("sing.nth", { n: verse });
  return `${t(`sing.role.${m[1] as "V" | "C" | "B" | "X"}`)}${n && ` ${n}`}`;
}

export function SingPanel({ app }: { app: App }) {
  void app.revision.value;
  const words = useSignal("");
  const state = useSignal<{ kind: "idle" | "busy" | "failed" | "unreadable" } | { kind: "done"; r: SingPreview }>({ kind: "idle" });
  const file = useRef<HTMLInputElement>(null);
  /** 丢掉过时的结果 */
  const seq = useRef(0);
  const text = app.getText();
  const ready = app.docFormat === "123";
  const exporting = app.task.board.value === "export";

  // 歌词或谱一改就重新预览（停顿片刻再跑），不另设「生成」按钮
  useEffect(() => {
    const my = ++seq.current;
    if (!ready || !words.value.trim()) {
      state.value = { kind: "idle" };
      return;
    }
    const timer = setTimeout(() => {
      if (state.peek().kind !== "done") state.value = { kind: "busy" };
      app.conv.previewSingFromLyrics(words.peek()).then((r) => {
        if (my === seq.current) state.value = r ? { kind: "done", r } : { kind: "unreadable" };
      }, (e: unknown) => {
        console.error("sing from lyrics failed", e);
        if (my === seq.current) state.value = { kind: "failed" };
      });
    }, 400);
    return () => clearTimeout(timer);
  }, [words.value, text, ready]);

  const s = state.value;
  const r = ready && s.kind === "done" ? s.r : null;
  // 预览只在屏幕上：去导出、关掉面板都先撤下，免得没应用的顺序进了文件
  useEffect(() => { app.conv.showSingPreview(exporting ? null : r?.overlay ?? null); }, [r, exporting]);
  useEffect(() => () => {
    seq.current++;
    app.conv.showSingPreview(null);
  }, []);

  const read = async (f: File | undefined): Promise<void> => {
    if (f) words.value = decodeLyricsFile(new Uint8Array(await f.arrayBuffer()));
  };
  const apply = (): void => {
    const go = r?.apply;
    if (!go) return;
    seq.current++;
    app.conv.showSingPreview(null);
    go();
    app.task.setPanel("none");
  };
  const song = app.currentScoreDoc()?.songs[r?.song ?? 0];
  const shift = song?.parts[0] && isPickup(song, song.parts[0]) ? 1 : 0;
  // 分几遍是照谱面反复切的，人只关心一段接一段怎么唱
  const passes = r?.report.sing ? r.report.order.flatMap((p) => p.items).filter((x) => !x.section.startsWith("_")) : []; // `_` 开头的段没有音
  const only = new Set(passes.map((x) => x.section)).size === 1;
  const frame = { id: "sing-panel", class: "p-sing", title: t("sing.title"), onHelp: () => app.task.openHelp("sing"), onClose: () => app.task.setPanel("none") };
  if (!ready) {
    return (
      <Panel {...frame}>
        <p class="k-hint">{t("sing.need123")}</p>
        <div class="p-sing-actions">
          <Button id="btn-sing-to123" onClick={() => void app.conv.singTo123()}>{t("sing.to123")}</Button>
        </div>
      </Panel>
    );
  }
  return (
    <Panel {...frame}>
      <p class="k-hint">{t("sing.hint")}</p>
      <textarea class="k-input" rows={10} autofocus placeholder={t("sing.placeholder")} aria-label={t("sing.placeholder")} value={words.value}
        onInput={(e) => { words.value = e.currentTarget.value; }}
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          const f = e.dataTransfer?.files?.[0];
          if (!f) return;
          e.preventDefault();
          e.stopPropagation();
          void read(f);
        }} />
      <input ref={file} type="file" hidden accept=".txt,.lrc,text/plain" onChange={(e) => {
        void read(e.currentTarget.files?.[0]);
        e.currentTarget.value = "";
      }} />
      <div class="p-sing-actions">
        <Button size="small" icon={FileText} onClick={() => file.current?.click()}>{t("sing.file")}</Button>
      </div>
      {s.kind === "busy" && <p class="k-hint">{t("sing.busy")}</p>}
      {s.kind === "failed" && <p class="k-error">{t("sing.failed")}</p>}
      {s.kind === "unreadable" && <p class="k-error">{t("sing.notApplicable")}</p>}
      {r && (
        <>
          {passes.length > 0 && (
            <>
              <h3 class="sh-group">{t("sing.order")}</h3>
              <ol class="p-sing-pass">
                {passes.map((x, i) => <li key={i}>{sectionText(x.section, x.verse, only)}</li>)}
              </ol>
              <p class="k-hint">{t("sing.summary", { matched: r.report.matched, total: r.report.refChars })}</p>
            </>
          )}
          {r.report.notes.length > 0 && (
            <>
              <h3 class="sh-group">{t("sing.notes", { n: r.report.notes.length })}</h3>
              <ul class="p-sing-notes">
                {r.report.notes.map((n, i) => (
                  <li key={i}><button type="button" disabled={n.bar === undefined} onClick={() => app.visual.nav.gotoMeasureAt(r.song, n.bar! - 1)}>
                    {noteText(n, shift)}{n.context && <small>{n.context}</small>}
                  </button></li>
                ))}
              </ul>
            </>
          )}
          {passes.length > 0 && (r.apply === null ? <p class="k-error">{t("sing.unplaced")}</p> : (
            <>
              {r.replaces && <p class="k-hint">{t("sing.replaces")}</p>}
              <div class="p-sing-actions">
                <Button id="btn-sing-apply" onClick={apply}>{t("sing.apply")}</Button>
                {app.viewMode !== "expanded" && <Button kind="quiet" onClick={() => void app.setViewMode("expanded")}>{t("sing.look")}</Button>}
              </div>
            </>
          ))}
        </>
      )}
    </Panel>
  );
}
