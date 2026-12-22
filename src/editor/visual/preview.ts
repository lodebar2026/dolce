// 点选、插入或改一个音之后短促地响一下，录入时凭耳朵就能核对。
//
// 与试听（`editor/player.ts`）同一份随应用分发的钢琴音色，但各开各的 AudioContext：试听停了会挂起，这里要常驻才能随按随响。
// **不能让 smplr 按音色名去取**：那是从外网下载，桌面版的 CSP 不放行，没网时网页版也不响。
// 音色第一次要响时才加载；加载失败这一次不响，下一次再试。

import type { Accidental } from "../../model/doc";
import { jpPitch } from "../../score/jppitch";
import { loadPiano, type Piano } from "../piano";

const STEP_SEMI: Record<string, number> = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };
const ACC_SEMI: Partial<Record<Accidental, number>> = { sharp: 1, flat: -1, "double-sharp": 2, "double-flat": -2 };

/** 唱名 + 八度点 + 面上的升降号 → MIDI 音高（升降号按「相对调号」近似：升一律 +1、降一律 -1）。 */
export function midiOf(degree: number, octave: number, acc: Accidental | null, fifths: number): number {
  const p = jpPitch(degree, octave, fifths);
  return 12 * (p.octave + 1) + STEP_SEMI[p.step]! + p.alter + (acc ? ACC_SEMI[acc] ?? 0 : 0);
}

export class NotePreview {
  private ctx: AudioContext | null = null;
  private inst: Promise<Piano> | null = null;
  private seq = 0;

  async play(midi: number): Promise<void> {
    const mine = ++this.seq;
    try {
      this.ctx ??= new AudioContext();
      const ctx = this.ctx;
      this.inst ??= loadPiano(ctx);
      await ctx.resume();
      const inst = await this.inst;
      // 等音色的工夫又点了别的音：只响最后那个，不堆在一起
      if (mine !== this.seq) return;
      inst.start({ note: midi, time: ctx.currentTime, duration: 0.3, velocity: 90 });
    } catch (e) {
      console.warn("按键发声不可用", e);
      this.inst = null;
    }
  }
}
