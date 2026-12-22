// 打开 MIDI：按自动设置（每拍在 1/16 与三连音之间择优、调号拍号读文件里的）→ `midi/import.ts` 建模型 →
// 唯一写出端 `toxml.ts` 写成 MusicXML → 按打开 MusicXML 的流程落地（转成设置里的编辑格式，多声部进五线谱）。
// 不先弹窗问：打开之后提示条给「调整导入选项」，改了再导入一遍。原 .mid 不动，存盘走另存为。
import { signal } from "@preact/signals-core";
import type { App } from "./app";
import { midiToScoreDoc, type MidiImportOptions } from "../midi/import";
import { scoreDocToMusicXml } from "../model/toxml";
import { notify } from "./ask";
import { t } from "../i18n";

/** 要开「调整导入选项」；窗在 `ui/panels/MidiDialog.tsx`，它看到就弹并清掉 */
export const midiAdjust = signal<{
  options: MidiImportOptions;
  /** 导入之后又改过：重新导入会丢掉这些修改 */
  edited: boolean;
  run(options: MidiImportOptions): void;
} | null>(null);

/** 打开一份 MIDI（打开对话框、拖入都走这里；替换前的确认由调用方做过）。落地了返回 true。 */
export async function openMidi(app: App, bytes: Uint8Array, path: string, options: MidiImportOptions = { grid: "16t" }): Promise<boolean> {
  const name = path.split(/[\\/]/).pop()!.replace(/\.midi?$/i, "");
  let xml: string;
  let warnings: string[];
  try {
    const r = midiToScoreDoc(bytes, name, options);
    xml = scoreDocToMusicXml(r.doc);
    warnings = r.warnings;
  } catch (e) {
    app.setStatus(e instanceof Error ? e.message : String(e));
    return false;
  }
  app.importer.importBytes(new TextEncoder().encode(xml), `${name}.musicxml`);
  app.filePath = null; // 存不回 .mid：保存走另存为
  await app.onDocumentOpened(warnings);
  const opened = app.getText();
  // 换了别的文档（含换格式）提示条就收掉：`App._documentLoaded`
  notify({
    id: "doc", message: t("midi.done"), timeout: 30_000,
    actions: [{
      label: t("midi.adjust"),
      run: () => { midiAdjust.value = { options, edited: app.getText() !== opened, run: (o) => void openMidi(app, bytes, path, o) }; },
    }],
  });
  return true;
}
