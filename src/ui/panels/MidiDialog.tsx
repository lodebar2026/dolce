// 「调整导入选项」：MIDI 先按自动设置打开，不对再在这里改量化网格、调号、拍号，重新导入。
import { effect, signal } from "@preact/signals";
import { openDialog } from "../../editor/ask";
import { midiAdjust } from "../../editor/midi-import";
import type { MidiGrid } from "../../midi/import";
import { t } from "../lang";
import { Row } from "../kit/controls";

const KEY_NAMES = ["Cb", "Gb", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#"];
const METERS = ["2/4", "3/4", "4/4", "6/8", "9/8", "12/8"];

export function mountMidiDialog(): void {
  effect(() => {
    const req = midiAdjust.value;
    if (!req) return;
    midiAdjust.value = null;
    const { options: o } = req;
    const grid = signal<string>(o.grid);
    const key = signal(o.fifths === undefined ? "auto" : String(o.fifths));
    const meter = signal(o.beats ? `${o.beats}/${o.beatType}` : "auto");
    const Form = () => (
      <div id="midi-dialog">
        {req.edited && <p class="k-error" role="alert">{t("midi.overwrite")}</p>}
        <Row label={t("midi.grid")}>
          <select id="midi-grid" class="k-select" value={grid.value} onChange={(e) => { grid.value = e.currentTarget.value; }}>
            <option value="16t">{t("midi.gridMixed")}</option><option value="16">{t("midi.grid16")}</option><option value="32">{t("midi.grid32")}</option>
          </select>
        </Row>
        <Row label={t("midi.key")}>
          <select id="midi-key" class="k-select" value={key.value} onChange={(e) => { key.value = e.currentTarget.value; }}>
            <option value="auto">{t("midi.autoKey")}</option>
            {KEY_NAMES.map((n, i) => <option key={n} value={String(i - 7)}>{`1=${n}`}</option>)}
          </select>
        </Row>
        <Row label={t("midi.meter")}>
          <select id="midi-meter" class="k-select" value={meter.value} onChange={(e) => { meter.value = e.currentTarget.value; }}>
            <option value="auto">{t("midi.autoMeter")}</option>
            {METERS.map((m) => <option key={m} value={m}>{m}</option>)}
          </select>
        </Row>
        <p class="k-hint">{t("midi.help")}</p>
      </div>
    );
    openDialog({
      title: t("midi.adjust"), size: "form", body: () => <Form />,
      buttons: [{ label: t("dlg.cancel") }, {
        label: t("midi.again"), kind: req.edited ? "danger" : "primary",
        run: () => {
          const [beats, beatType] = meter.peek() === "auto" ? [] : meter.peek().split("/").map(Number);
          req.run({ grid: grid.peek() as MidiGrid, ...(key.peek() === "auto" ? {} : { fifths: Number(key.peek()) }), ...(beats ? { beats, beatType } : {}) });
        },
      }],
    });
  });
}
