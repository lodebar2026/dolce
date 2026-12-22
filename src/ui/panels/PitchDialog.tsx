// 「移调与转记」：移动实际音高，或音高不变只换记谱的调号。动作在 editor/visual/controller.ts。
import { effect, signal } from "@preact/signals";
import type { App } from "../../editor/app";
import { openDialog } from "../../editor/ask";
import { allPresets, FIXED_C_PRESET_ID, sanitizeTranscriptionPresetId, TRANSCRIPTION_FIFTHS, type TranscriptionPreset } from "../../editor/transcription";
import type { PitchRequest } from "../../editor/visual/controller";
import { intervalText } from "../../editor/visual/transpose";
import { keySpelling } from "../../model/jianpu";
import type { TranscriptionSpelling } from "../../model/transcribe";
import { t } from "../lang";
import { Button } from "../kit/Button";
import { Fold, Row, Segmented, Switch } from "../kit/controls";

const STEPS = Array.from({ length: 12 }, (_, i) => i + 1);
const SPELLINGS: readonly TranscriptionSpelling[] = ["keep", "key", "sharp", "flat"];

/** 菜单、快捷键、右键要开它时控制器改 `pitchRequest`；这里看到就弹 */
export function mountPitchDialog(app: App): void {
  effect(() => {
    const req = app.visual.pitchRequest.value;
    if (!req) return;
    app.visual.pitchRequest.value = null;
    open(app, req);
  });
}

function open(app: App, req: PitchRequest): void {
  const { visual } = app;
  const tab = signal(req.tab);
  const whole = signal(!req.hasSelection), by = signal(2);
  const custom = signal(visual.transcriptionPresets);
  const chosen = signal(sanitizeTranscriptionPresetId(visual.transcriptionPreset, custom.peek()));
  const preset = signal<TranscriptionPreset>({ ...allPresets(custom.peek()).find((p) => p.id === chosen.peek())! });
  const set = (p: Partial<TranscriptionPreset>): void => { preset.value = { ...preset.peek(), ...p }; };
  const pick = (id: string): void => {
    chosen.value = id;
    preset.value = { ...allPresets(custom.peek()).find((p) => p.id === id)! };
  };
  const persist = (): void => visual.saveTranscriptionPresets({ transcriptionPresets: custom.peek(), transcriptionPreset: chosen.peek() });
  const save = (): void => {
    const name = preset.peek().name.trim();
    if (!name) return;
    const id = chosen.peek().startsWith("user.") ? chosen.peek() : `user.${Date.now().toString(36)}.${Math.random().toString(36).slice(2, 8)}`;
    custom.value = [...custom.peek().filter((p) => p.id !== id), { ...preset.peek(), id, name }];
    pick(id);
    persist();
  };
  const remove = (): void => {
    custom.value = custom.peek().filter((p) => p.id !== chosen.peek());
    pick(FIXED_C_PRESET_ID);
    persist();
  };
  const run = (): void => {
    if (tab.peek() === "transpose") return visual.applyTranspose(whole.peek(), by.peek());
    persist();
    const { fifths, spelling, repeatAccidentals } = preset.peek();
    visual.applyTranscription({ fifths, spelling, repeatAccidentals });
  };

  function Transpose() {
    const fifths = whole.value ? req.fifths : undefined;
    return (
      <>
        {req.hasSelection && (
          <Row label={t("tp.scope")}>
            <select id="tp-scope" class="k-select" value={whole.value ? "all" : "sel"} onChange={(e) => { whole.value = e.currentTarget.value === "all"; }}>
              <option value="all">{t("tp.all")}</option><option value="sel">{t("tp.sel")}</option>
            </select>
          </Row>
        )}
        <Row label={t("tp.by")}>
          <select id="tp-by" class="k-select" value={String(by.value)} onChange={(e) => { by.value = Number(e.currentTarget.value); }}>
            {[...STEPS, ...STEPS.map((k) => -k)].map((n) => <option key={n} value={String(n)}>{intervalText(n, fifths)}</option>)}
          </select>
        </Row>
        <p class="k-hint">{t("tp.hint", { key: keySpelling({ fifths: req.fifths }) })}</p>
      </>
    );
  }
  function Transcribe() {
    const p = preset.value;
    return (
      <>
        <Row label={t("tx.key")}>
          <select id="tx-key" class="k-select" value={String(p.fifths)} onChange={(e) => set({ fifths: Number(e.currentTarget.value) })}>
            {TRANSCRIPTION_FIFTHS.map((f) => <option key={f} value={String(f)}>{`1=${keySpelling({ fifths: f })}`}</option>)}
          </select>
        </Row>
        <p class="k-hint">{t("tx.hint")}</p>
        <Fold title={t("menu.more")}>
          <Row label={t("tx.spelling")}>
            <select id="tx-spelling" class="k-select" value={p.spelling} onChange={(e) => set({ spelling: e.currentTarget.value as TranscriptionSpelling })}>
              {SPELLINGS.map((s) => <option key={s} value={s}>{t(`tx.spelling.${s}`)}</option>)}
            </select>
          </Row>
          <Switch checked={p.repeatAccidentals === true} onChange={(v) => set({ repeatAccidentals: v })}>{t("tx.repeatAccidentals")}</Switch>
          <Row label={t("tx.preset")}>
            <select id="tx-preset" class="k-select" value={chosen.value} onChange={(e) => pick(e.currentTarget.value)}>
              {allPresets(custom.value).map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
            </select>
          </Row>
          <Row label={t("tx.preset.name")}>
            <input class="k-input" maxLength={80} value={p.name} onInput={(e) => set({ name: e.currentTarget.value })} />
            <Button size="small" disabled={!p.name.trim()} onClick={save}>{t("tx.preset.save")}</Button>
            {chosen.value.startsWith("user.") && <Button size="small" onClick={remove}>{t("tx.preset.delete")}</Button>}
          </Row>
        </Fold>
      </>
    );
  }
  function Form() {
    return (
      <div id="pitch-dialog">
        <Segmented label={t("pitch.title")} value={tab.value} onChange={(v) => { tab.value = v; }}
          items={[{ value: "transpose", label: t("pitch.move"), id: "pitch-move" }, { value: "transcribe", label: t("pitch.rewrite"), id: "pitch-rewrite" }]} />
        {tab.value === "transpose" ? <Transpose /> : <Transcribe />}
      </div>
    );
  }
  openDialog({ title: t("pitch.title"), size: "form", body: () => <Form />, buttons: [{ label: t("dlg.cancel") }, { label: t("pitch.apply"), kind: "primary", run }] });
}
