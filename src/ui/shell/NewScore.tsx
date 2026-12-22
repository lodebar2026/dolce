// 新建空谱的表单
import { signal } from "@preact/signals";
import { openDialog } from "../../editor/ask";
import { MAX_NEW_BARS, NEW_KEYS, NEW_TIMES, type NewScoreSpec } from "../../editor/newscore";
import type { OpenFlow } from "../../editor/openflow";
import type { ScoreKind } from "../../editor/scorekind";
import { t } from "../lang";

/** `Bb` → `B♭` */
const keyName = (k: string): string => k.replace("b", "♭").replace("#", "♯");

export function newScoreDialog(flow: OpenFlow, kind: ScoreKind): void {
  const spec = signal<NewScoreSpec>({ kind, title: "", key: "C", time: "4/4", bars: 16 });
  const set = (p: Partial<NewScoreSpec>): void => { spec.value = { ...spec.peek(), ...p }; };
  const create = (): void => void flow.create(spec.peek());

  function Form() {
    const s = spec.value;
    return (
      <form id="new-score" class="settings-form" onSubmit={(e) => { e.preventDefault(); dlg.close(); create(); }}>
        <label class="modal-row"><span>{t("new.name")}</span>
          <input autofocus name="title" value={s.title} placeholder={t("new.untitled")} onInput={(e) => set({ title: e.currentTarget.value })} /></label>
        <label class="modal-row"><span>{t("new.key")}</span>
          <select name="key" value={s.key} onChange={(e) => set({ key: e.currentTarget.value })}>
            {NEW_KEYS.map((k) => <option key={k} value={k}>{kind === "jianpu" ? `1=${keyName(k)}` : keyName(k)}</option>)}
          </select></label>
        <label class="modal-row"><span>{t("new.time")}</span>
          <select name="time" value={s.time} onChange={(e) => set({ time: e.currentTarget.value })}>{NEW_TIMES.map((x) => <option key={x}>{x}</option>)}</select></label>
        <label class="modal-row"><span>{t("new.bars")}</span>
          <input name="bars" type="number" min="1" max={MAX_NEW_BARS} value={s.bars} onInput={(e) => set({ bars: Number(e.currentTarget.value) })} /></label>
        {kind === "guitar" && (
          <label class="modal-row"><span>{t("new.capo")}</span>
            <select name="capo" value={String(s.capo ?? 0)} onChange={(e) => set({ capo: Number(e.currentTarget.value) || undefined })}>
              {Array.from({ length: 10 }, (_, i) => <option key={i} value={String(i)}>{i === 0 ? t("new.capoNone") : i}</option>)}
            </select></label>
        )}
        {/* 回车提交要有一个提交钮 */}
        <button type="submit" hidden />
      </form>
    );
  }
  const dlg = openDialog({
    title: t("new.title", { kind: t(`new.${kind}`) }), size: "form", body: () => <Form />,
    buttons: [{ label: t("dlg.cancel") }, { label: t("new.create"), kind: "primary", run: create }],
  });
}
