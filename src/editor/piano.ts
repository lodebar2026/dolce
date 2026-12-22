// 采样钢琴：试听（player.ts）与点选、改音时的短音（visual/preview.ts）共用这一份取法。

import { Soundfont } from "smplr";
import { asset } from "../common/asset";

/** 钢琴音色（FluidR3 GM 的大钢琴，MIDI.js 格式）：随应用分发，不联网。
 *  只带 mp3 一份——各家浏览器与桌面 WebView 都能解。 */
const PIANO_SOUNDFONT = "redist/soundfont/acoustic_grand_piano-mp3.js";

export type Piano = ReturnType<typeof Soundfont>;

/** 在 `ctx` 里载入钢琴，可以出声了才返回。 */
export async function loadPiano(ctx: AudioContext): Promise<Piano> {
  const inst = Soundfont(ctx, { instrumentUrl: asset(PIANO_SOUNDFONT) });
  await inst.ready;
  return inst;
}
