// 简谱数字 → 五线谱音高拼写（step/alter/octave）的门面。两份实现一旦漂移，导出→导入的往返数字就会错。
//
// 可动 do：数字 1=主音，按调号求该音级的升降。
//
// 换算口径只在 Rust 一份；`MusicCommon` / `applyJpPitch` 只剩无头校验（`jianpu/jianpuinput.ts`、`model/keyshift.ts`）用。

import { dolce } from "../common/dolce";

/** C 大调音名表（fifths=0 时 1..7 对应 C D E F G A B）。 */
export const STEPS = ["C", "D", "E", "F", "G", "A", "B"];

// 下面四个是门面：口径在 Rust `crates/model/src/jppitch.rs`（判据与《简谱通用规范》依据写在那边），经 dolce-wasm 调用。

/** fifths→主音音级索引(0=C，CDEFGAB 顺序)。 */
export function tonicStep(fifths: number): number {
  return dolce().jpTonicStep(fifths);
}

/** 调号下某音级（C=0…B=6）的固定升降。 */
export function keyAlter(stepIdx: number, fifths: number): number {
  return dolce().jpKeyAlter(stepIdx, fifths);
}

/** 主音字母为 B 的调（B / bB）整体降一个八度（无点的「1」落在 B3…A4）。 */
export function jpTonicOctaveShift(fifths: number): number {
  return dolce().jpTonicOctaveShift(fifths);
}

/** 数字音符 → {step, alter, octave(科学记号)}。digit 1-7，octave 为简谱八度点偏移。 */
export function jpPitch(digit: number, jpOctave: number, fifths: number): {
  step: string; alter: number; octave: number;
} {
  return JSON.parse(dolce().jpPitch(digit, jpOctave, fifths)) as { step: string; alter: number; octave: number };
}

// ---------------- 简谱表述 → Note.pitch（导入侧） ----------------
// `.jpwabc` 读入（model/fromjpw.ts）与试听输入（crates/model/src/view/phrasesong.rs）都要把简谱表述落成 pitch/step。
// 两处曾各写一份逐行同构的 calcPitch——音高或临时记号算错就是错音，故只留这一处。

/** 一个声部在小节内的调号状态。`alter` 是**小节内延续**的临时记号（按简谱数字键）。 */
export interface JpKeyState {
  basePitch: number;
  fifths: number;
  alter: Record<string, number>;
}

/** 把简谱表述（number / jpOctave / jpAlter）落成 nt.pitch 与 nt.step，并更新 stat.alter。
 *  `0` 是休止：pitch 归零、置 rest。 */
export function applyJpPitch(stat: JpKeyState, nt: {
  number: string; jpOctave: number; jpAlter: string;
  pitch: number; step: string; rest: boolean; chord: { rest: boolean };
}): void {
  if (nt.number === "0") {
    nt.pitch = 0;
    nt.rest = true;
    nt.chord.rest = true;
    return;
  }
  let res = stat.basePitch + nt.jpOctave * 12 + MusicCommon.stepToPitch(nt.number);
  nt.step = MusicCommon.jpToStep(nt.number, stat.fifths);
  switch (nt.jpAlter) {
    case "b": stat.alter[nt.number] = -1; break;
    case "n": delete stat.alter[nt.number]; break;
    case "#": stat.alter[nt.number] = 1; break;
  }
  res += stat.alter[nt.number] ?? 0;
  nt.pitch = res;
}

export class MusicCommon {
  static readonly fifthCircle = [4, 1, 5, 2, 6, 3, 7];
  static readonly steps = "CDEFGAB";
  static readonly keys = [
    "bC", "bG", "bD", "bA", "bE", "bB", "F",
    "C", "G", "D", "A", "E", "B", "#F", "#C",
  ];

  static readonly _stepToPitch: Record<string, number> = {
    C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11,
    "1": 0, "2": 2, "3": 4, "4": 5, "5": 7, "6": 9, "7": 11,
  };

  static stepToPitch(st: string): number {
    if (!(st in MusicCommon._stepToPitch)) throw new Error("");
    return MusicCommon._stepToPitch[st];
  }

  /**
   * 简谱数字 → 音名字母。字母取自调号的**拼写**（fifths → keys[]），不是 basePitch：
   * 同音高的升/降两种拼写字母不同（#C 的 1 是 C、bD 的 1 是 D；#F 对 bG 同理），
   * 只看 basePitch 分不开。原 Kotlin 按 basePitch 查表，bD/#C/bG/#F 四个调根本没有
   * 表项、直接抛错——`1=#C` 的谱因此整首排不出来（代码区有文本、排版是空的）。
   */
  static jpToStep(num: string, fifths: number): string {
    const tonic = MusicCommon.keys[fifths + 7];
    if (!tonic) throw new Error("");
    const letter = tonic[tonic.length - 1]; // 去掉 b/# 前缀
    const idx = MusicCommon.steps.indexOf(letter) + (num.charCodeAt(0) - "1".charCodeAt(0));
    return MusicCommon.steps[idx % 7];
  }

  /** 音名字母在该调号下的固定升降。实现只在 jppitch.ts::keyAlter 一处
   *  （原来这里另有一份用 fifthCircle 的等价实现，两份漂移就会出错音）。 */
  static getAlter(st: string, fifths: number): number {
    return keyAlter(MusicCommon.steps.indexOf(st), fifths);
  }

  static getBasePitchOfKey(key: { fifths: number }): number {
    return MusicCommon.getBasePitch(MusicCommon.keys[key.fifths + 7]);
  }

  static keyNameToFifth(n: string): number {
    let nn = n;
    if (nn.length === 2) {
      if (n[1] === "b" || n[1] === "#") nn = `${n[1]}${n[0]}`;
    }
    return MusicCommon.keys.indexOf(nn) - 7;
  }

  static getBasePitch(key: string): number {
    let res = 0;
    let step = key;
    if (step.includes("b")) {
      res = -1;
      step = step.replace(/b/g, "");
    }
    if (step.includes("#")) {
      res = 1;
      step = step.replace(/#/g, "");
    }
    res += MusicCommon.stepToPitch(step[0]);
    // 无点 1 落在 B3..A4 一个八度里，只有字母 B 的调降八度（《简谱通用规范》23-24 页的
    // 各调音域对照表；判据与 jppitch.ts::jpTonicOctaveShift 同源，那边按 fifths 判）。
    res += step[0] === "B" ? 48 : 60;
    return res;
  }
}

/** 调号（fifths）与它的调名拼写（`bB` / `#F` / `C`…）。 */
export class Key {
  fifths = 0;
  get name(): string {
    return MusicCommon.keys[this.fifths + 7]!;
  }
}
