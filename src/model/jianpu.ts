// **简谱语义层**的门面：唱名与八度点、相对调号的临时记号（小节内按唱名延续）、调号拼写、和弦原文。
//
// 口径只在 Rust 一份（`crates/model/src/jianpu.rs`、`jppitch.rs`、`harmony.rs`，绑定 `crates/wasm/src/jianpu.rs`）：
// 原先这里另有一份 TS 实现，两份一漂移，屏幕上的唱名就和写出端对不上，所以只留门面。
// 改写度数的两个函数在 Rust 上算出逐音的度数，再按同样次序写回原对象（对象身份不变）。
//
// 无 DOM 依赖（Node CLI 要 import）。

import type { Accidental, Degree, Harmony, Key, Part, Pitch, Song } from "./doc";
import { dolce } from "../common/dolce";
import { call } from "./rustdoc";

const J = JSON.stringify;

/** 逐和弦音写回度数（次序：小节 → 元素 → 和弦音，同 Rust `degrees_of`）；`null` 的不动。 */
function writeDegrees(parts: readonly Part[], degrees: (Degree | null)[]): void {
  let i = 0;
  for (const p of parts) {
    for (const m of p.measures) {
      for (const el of m.elements) {
        if (el.kind !== "chord") continue;
        for (const n of el.notes) {
          const d = degrees[i++];
          if (d) n.degree = d;
        }
      }
    }
  }
}

/** 简谱度数 → 绝对音高（单音，不看小节内延续——那要 `AccidentalCarry.pitch`）。休止回 null。
 *  面上的记号**相对调号**：`1=F` 里 `#4` 是 B 本位，还原号是回到调号本身。 */
export function pitchFromDegree(degree: Degree, key: Key): Pitch | null {
  const out = call(() => dolce().jianpuPitchFromDegree(J(degree), J(key)));
  return out === undefined ? null : (JSON.parse(out) as Pitch);
}

/** 绝对音高 → 简谱度数（唱名 + 八度点，主音字母为 B 的调降一个八度）。临时记号不在这里判，由调用方给 `accidental`。 */
export function degreeFromPitch(pitch: Pitch, key: Key, accidental?: Accidental): Degree {
  return JSON.parse(call(() => dolce().jianpuDegreeFromPitch(J(pitch), J(key), accidental))) as Degree;
}

/** 一小节里（一条谱表上）**按唱名延续**的临时记号状态（Rust `jianpu::AccidentalCarry`）。
 *  - `mark`：音高 → 面上要印的记号（MusicXML 来源进简谱）
 *  - `pitch`：度数 + 面上的记号 → 音高（简谱来源进 MusicXML）
 *  - `repair`：写出前核对照面上的记号读回会不会读偏，会就回要改印的记号
 *  wasm 对象随本对象回收（wasm-bindgen 的 FinalizationRegistry）。 */
export class AccidentalCarry {
  private readonly c = call(() => new (dolce().JpAccidentalCarry)());

  mark(pitch: Pitch, key: Key): Accidental | undefined {
    return call(() => this.c.mark(J(pitch), J(key))) as Accidental | undefined;
  }

  repair(degree: Degree, actual: Pitch, key: Key): Accidental | undefined {
    return call(() => this.c.repair(J(degree), J(actual), J(key))) as Accidental | undefined;
  }

  pitch(degree: Degree, key: Key): Pitch {
    return JSON.parse(call(() => this.c.pitch(J(degree), J(key)))) as Pitch;
  }
}

/** 调号的主音拼写（前置形：`"D"`、`"bB"`、`"#F"`）。来源给了 `spelling` 就用它；只有 `fifths` 的由升降号数推：
 *  `"major"` 取大调主音（简谱 `1=` 用），`"mode"` 在 minor/aeolian 时取关系小调主音（ABC `K:Am` 用）。 */
export function keySpelling(key: Key, tonic: "major" | "mode" = "major"): string {
  return call(() => dolce().jianpuKeySpelling(J(key), tonic === "mode"));
}

/** 按绝对音高给一个声部**重算**简谱度数与面上要印的临时记号（按起拍先后过音；每条谱表旋律 / 全部两份延续状态，
 *  旋律只跟旋律音延续，口径见 Rust `jianpu::assign_degrees`）。 */
export function assignDegrees(part: Part, initialKey: Key): void {
  writeDegrees([part], JSON.parse(call(() => dolce().jianpuAssignDegrees(J(part), J(initialKey)))) as (Degree | null)[]);
}

/** 用绝对音高补出简谱度数（已有度数的不动）。**只给音高、不给度数的来源（ABC、MusicXML）都要过这一步**——
 *  简谱排版、`emit123`、播放都按度数走。 */
export function fillDegreesFromPitch(song: Song): void {
  writeDegrees(song.parts, JSON.parse(call(() => dolce().jianpuFillDegrees(J(song)))) as (Degree | null)[]);
}

/** 结构化和弦 → 简谱面上印的原文（`"Am7"`、`"G/B"`，升降号写 `#`/`b`）。有原文 `text` 时直接用原文。 */
export function harmonyText(h: Harmony): string {
  return call(() => dolce().harmonyText(J(h), false));
}

/** 速度按**四分等值**：`tempoBeat` 为 3/8（附点四分）时 `♩.=60` → 90。只剩无头校验的 `jianpuinput.ts` 用；
 *  写出端用的是 Rust `jianpu::quarter_tempos`（同口径）。 */
export function quarterTempos(song: Song): (number | string)[] {
  const b = song.tempoBeat;
  if (!b || b.num * 4 === b.den) return [...(song.tempos ?? [])];
  return (song.tempos ?? []).map((t) => (typeof t === "number" ? Math.round((t * 4 * b.num) / b.den) : t));
}
