// 打开 Guitar Pro（GP3/4/5、.gpx、.gp）：Rust 读成模型（crates/model/src/formats/gp/）→ 唯一写出端 `toxml.ts` 写成 MusicXML →
// 按打开 MusicXML 的流程落地（转成设置里的默认编辑格式，吉他声部带六线谱）。原文件不动，存盘走另存为。
// 不像 MIDI 要问量化选项：GP 本身记着节奏、调号拍号与弦品。
import type { App } from "./app";
import type { ScoreDoc } from "../model/doc";
import { ModelError, msgText, type ModelMsg } from "../model/msg";
import { dolce } from "../common/dolce";
import { scoreDocToMusicXml } from "../model/toxml";

/** 读不出或太大时抛错，`message` 按界面语言。 */
export function gpToScoreDoc(bytes: Uint8Array, title: string): { doc: ScoreDoc; warnings: string[] } {
  const r = JSON.parse(dolce().gpImport(bytes, title)) as { doc: ScoreDoc; warnings: ModelMsg[] } | { error: ModelMsg };
  if ("error" in r) throw new ModelError(r.error);
  return { doc: r.doc, warnings: r.warnings.map(msgText) };
}

/** 打开一份 Guitar Pro（打开对话框、拖入都走这里；替换前的确认由调用方做过）。落地了返回 true。 */
export async function openGp(app: App, bytes: Uint8Array, path: string): Promise<boolean> {
  const name = path.split(/[\\/]/).pop()!.replace(/\.(gp[345x]?)$/i, "");
  let xml: string;
  let warnings: string[];
  try {
    const r = gpToScoreDoc(bytes, name);
    xml = scoreDocToMusicXml(r.doc);
    warnings = r.warnings;
  } catch (e) {
    app.setStatus(e instanceof Error ? e.message : String(e));
    return false;
  }
  app.importBytes(new TextEncoder().encode(xml), `${name}.musicxml`);
  app.filePath = null; // 存不回 GP：保存走另存为
  await app.onDocumentOpened(warnings);
  return true;
}
