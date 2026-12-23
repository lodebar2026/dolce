// 动作按钮上的乐谱符号：取 Bravura 的字，与谱面上画出来的是同一套。
// 不用 Unicode 音乐符号（♯ 𝄐 𝅘𝅥 …）：那几个字靠系统字体，各平台粗细大小不一，桌面版里见过整排空白。
// 小节线也是自己画的：谱面上的线不是 Bravura 的字，简谱与五线谱的粗细比还不一样（见 `BARS`）。
// 没有现成字的（圆滑线、延音线、连音、连着的符杠）拿 Bravura 的符头、数字配上线拼；短顿音照谱面画实心三角（见排版器的 `draw_staccatissimo`）。
//
// Bravura 的行盒约 4 em 高，直接写在按钮里会把行撑开，所以都放进定好宽高的 `<svg>`，按墨迹盒居中。
import { Fragment, type ComponentChildren, type JSX } from "preact";

/** 码位与墨迹盒 [左, 下, 右, 上]：谱线间距为 1，纵向朝上，抄自 `bravura_metadata.json` 的 `glyphBBoxes` */
const G = {
  whole: [0xe1d2, 0, -0.55, 1.84, 0.54], half: [0xe1d3, 0, -0.58, 1.36, 3.5], quarter: [0xe1d5, 0, -0.56, 1.33, 3.5],
  n8: [0xe1d7, 0, -0.55, 2.26, 3.49], n16: [0xe1d9, 0, -0.55, 2.32, 3.49], n32: [0xe1db, 0, -0.55, 2.25, 4.09], n64: [0xe1dd, 0, -0.55, 2.25, 4.89],
  dot: [0xe1e7, 0, -0.2, 0.4, 0.2], head: [0xe0a4, 0, -0.5, 1.18, 0.5], rest: [0xe4e5, 0, -1.5, 1.08, 1.49],
  grace: [0xe560, 0, -0.33, 1.43, 2.1],
  sharp: [0xe262, 0, -1.39, 1, 1.4], flat: [0xe260, 0, -0.7, 0.9, 1.76], natural: [0xe261, 0, -1.34, 0.67, 1.36],
  fermata: [0xe4c0, 0, -0.01, 2.42, 1.32], fermataInv: [0xe4c1, 0, -1.33, 2.42, 0],
  accent: [0xe4a0, 0, 0, 1.36, 0.98], jpStaccato: [0xe0c7, 0, -0.5, 1.17, 0.5], staccato: [0xe4a2, 0, 0, 0.34, 0.34], tenuto: [0xe4a4, 0, 0, 1.35, 0.19], marcato: [0xe4ac, 0, 0, 0.94, 1.01],
  trill: [0xe566, 0, -0.04, 2.08, 1.56], mordent: [0xe56d, 0, -0.29, 2.92, 1.28], turn: [0xe567, 0, 0, 1.84, 0.87],
  segno: [0xe047, 0, -0.11, 2.2, 3.04], coda: [0xe048, 0, -0.63, 3.82, 3.59], clef: [0xe050, 0, -2.63, 2.68, 4.39],
  time3: [0xe083, 0.08, -1, 1.6, 1], time4: [0xe084, 0.08, -1, 1.8, 1],
  cresc: [0xe53e, 0, 0.37, 2.94, 1.42], dim: [0xe53f, 0, 0.37, 2.94, 1.42], va: [0xe511, 0, -0.04, 3.54, 1.85], vb: [0xe51c, 0, -0.04, 3.18, 1.85],
  dynPP: [0xe52b, -0.33, -0.57, 2.91, 1.1], dynP: [0xe520, -0.36, -0.57, 1.46, 1.1], dynMP: [0xe52c, -0.08, -0.57, 3.3, 1.1], dynMF: [0xe52d, -0.08, -0.66, 3.27, 1.72],
  dynF: [0xe522, -0.56, -0.61, 1.46, 1.78], dynFF: [0xe52f, -0.54, -0.61, 2.44, 1.78], dynSFZ: [0xe539, 0, -0.61, 2.93, 1.78],
  tuplet3: [0xe883, 0.04, -0.03, 1.22, 1.5],
  xHead: [0xe0a9, 0, -0.5, 1.16, 0.5], diamond: [0xe0dd, 0, -0.5, 1, 0.5], parenL: [0xe0f5, 0, -0.72, 0.44, 0.72], parenR: [0xe0f6, -0.14, -0.72, 0.29, 0.72],
  vibrato: [0xeab0, -0.06, 0, 0.67, 0.48],
} as const satisfies Record<string, readonly [number, number, number, number, number]>;
type Name = keyof typeof G;

/** 一格谱线间距画几像素：四分音符正好 17px 高 */
const SP = 4.25;
const H = 20;

/** 一个字与它的原点（谱线间距，纵向朝上） */
type Part = readonly [Name, number, number];

/** 一块画布：`parts` 是字，`own` 是自己画的线。内容占 [0, `w`] × [`bottom`, `top`]（谱线间距），居中放；`k` 放大几倍，太高的自动缩回来 */
function board(w: number, bottom: number, top: number, k: number, parts: readonly Part[], own?: ComponentChildren): JSX.Element {
  const u = Math.min(SP * k, (H - 1) / (top - bottom));
  const width = Math.ceil(w * u) + 1;
  return (
    <svg class="sh-act-icon" width={width} height={H} viewBox={`-0.5 ${-H / 2 - ((top + bottom) / 2) * u} ${width} ${H}`} aria-hidden="true">
      {parts.map(([n, x, y]) => <text class="sh-glyph" x={x * u} y={-y * u} font-size={4 * u}>{String.fromCharCode(G[n][0])}</text>)}
      {/* 自己画的线、弧按谱线间距写坐标（纵向朝下），这里一并放大 */}
      <g transform={`scale(${u})`}>{own}</g>
    </svg>
  );
}

/** 几个字横着排开 */
function row(k: number, names: readonly Name[], gap = 0.4): JSX.Element {
  let x = 0;
  const parts = names.map((n): Part => {
    const [, l, , r] = G[n];
    const here = x - l;
    x += r - l + gap;
    return [n, here, 0];
  });
  return board(x - gap, Math.min(...names.map((n) => G[n][2])), Math.max(...names.map((n) => G[n][4])), k, parts);
}

/** 时值：符头都落在同一高度上，成排时才齐 */
const note = (n: Name): JSX.Element => board(G[n][3], -0.6, Math.max(3.5, G[n][4]), 1, [[n, 0, 0]]);
/** 力度：基线对齐，p 与 f 并排才不一高一低 */
const dyn = (n: Name): JSX.Element => board(G[n][3] - G[n][1], -0.66, 1.78, 1.3, [[n, -G[n][1], 0]]);
const line = (d: string): JSX.Element => <path d={d} fill="none" stroke="currentColor" stroke-width="0.24" />;
/** 弧：中间厚两头尖 */
const arc = (d: string): JSX.Element => <path d={d} fill="currentColor" />;
/** 简谱的数字：与按钮上的「1·」「1 –」同一种字。`x` 是左沿，`s` 是字号（谱线间距） */
const num = (d: string, x: number, y = 0, s = 3.2): JSX.Element => <text x={x} y={y} font-size={s} fill="currentColor">{d}</text>;
/** 简谱的「1」带八度点、减时线：`own` 以数字中线为 x=0、基线为 y=0，三个用同一块画布，成排时数字一样高。
 *  不用组合字符（U+0307 / U+0323 / U+0332）叠：点落在哪由字体定，界面字体没有配好的组合时会掉到数字右边 */
const one = (own: ComponentChildren): JSX.Element =>
  board(2.4, -1, 3.5, 1, [], <g transform="translate(1.2 0)"><text text-anchor="middle" font-size="3.55" fill="currentColor">1</text>{own}</g>);
const octDot = (y: number): JSX.Element => <circle cx="0" cy={y} r="0.3" fill="currentColor" />;
const volta = (n: string): JSX.Element => board(4.6, 0, 3.4, 1, [], <>{line("M0.12 0V-3.28H4.6")}<text x="0.8" y="-0.5" font-size="2.6" fill="currentColor">{n}</text></>);
const words = (...x: ComponentChildren[]): JSX.Element => <Fragment>{x}</Fragment>;

/** 小节线的尺寸，折成线高为 4：照排版器画出来的比例（`crates/engrave` 的 `JpStroke` 与 `LineWidths`，画法见 `barline.rs`）。
 *  简谱线高 37.3、细 2、粗 3.5，间隔等于粗线；五线谱线高 40、细 1.5、粗 5、间隔 5。`dot` 是反复点半径，`dotAt` 是点心到线边的距离（[左反复, 右反复]），`dotY` 是点心离中线多远 */
const BARS = {
  jianpu: { light: 0.214, heavy: 0.375, gap: 0.375, dot: 0.25, dotAt: [0.64, 0.64], dotY: 0.67 },
  staff: { light: 0.15, heavy: 0.5, gap: 0.5, dot: 0.2, dotAt: [0.95, 0.62], dotY: 0.5 },
};
type BarKind = keyof typeof BARS;

/** 小节线放大几倍，和放大后一格几像素 */
const BAR_K = 1.1, BAR_U = SP * BAR_K;
/** 宽度凑到半像素、最细 1 像素：不凑的话，同样的细线落在像素中间就发灰，几条线深浅不一 */
const snap = (v: number): number => Math.max(2, Math.round(v * BAR_U * 2)) / 2 / BAR_U;

/** 一条小节线：`l` 细线、`h` 粗线、`:` 反复点，从左到右写 */
function bar(kind: BarKind, spec: string): JSX.Element {
  const b = BARS[kind], light = snap(b.light), heavy = snap(b.heavy), gap = snap(b.gap), own: JSX.Element[] = [];
  let x = 0, prev = "";
  for (const c of spec) {
    if (c === ":") {
      const cx = prev ? x + b.dotAt[0]! : b.dot;
      own.push(<circle cx={cx} cy={-2 - b.dotY} r={b.dot} />, <circle cx={cx} cy={-2 + b.dotY} r={b.dot} />);
      x = prev ? cx + b.dot : snap(cx + b.dotAt[1]!);
    } else {
      if (prev && prev !== ":") x += gap;
      const w = c === "h" ? heavy : light;
      own.push(<rect x={x} y={-4} width={w} height={4} />);
      x += w;
    }
    prev = c;
  }
  return board(x, 0, 4, BAR_K, [], <g fill="currentColor">{own}</g>);
}
const barIcons = (kind: BarKind): Record<string, JSX.Element> => ({
  "bar.insert": bar(kind, "l"), "bar.single": bar(kind, "l"), "bar.double": bar(kind, "ll"), "bar.final": bar(kind, "lh"),
  "bar.repeatStart": bar(kind, "hl:"), "bar.repeatEnd": bar(kind, ":lh"),
  "meas.append": words("+\u2009", bar(kind, "l")), "meas.insert": words(bar(kind, "l"), "\u2009+"), "meas.delete": words("\u2212\u2009", bar(kind, "l")),
});

/** 按动作（`id`，成排的是 `id:键`） */
export const ACTION_ICONS: Record<string, JSX.Element> = {
  "dur.set:7": note("whole"), "dur.set:6": note("half"), "dur.set:5": note("quarter"), "dur.set:4": note("n8"), "dur.set:3": note("n16"), "dur.set:2": note("n32"), "dur.set:1": note("n64"),
  "oct.up": one(octDot(-3.2)), "oct.down": one(octDot(0.7)), "dur.halve": one(line("M-1 0.6H1")),
  "acc.sharp": row(1.1, ["sharp"]), "acc.flat": row(1.1, ["flat"]), "acc.natural": row(1.1, ["natural"]),
  // 简谱上连的是数字，不是符头（五线谱的见 `STAFF_ICONS`）
  "slur.toggle": board(5.2, 0, 4, 1, [], <>{num("1", 0)}{num("2", 3.2)}{arc("M0.9 -2.8Q2.6 -4.7 4.3 -2.8Q2.6 -4.1 0.9 -2.8Z")}</>),
  "tie.toggle": board(5.2, 0, 4, 1, [], <>{num("1", 0)}{num("1", 3.2)}{arc("M0.9 -2.8Q2.6 -4.7 4.3 -2.8Q2.6 -4.1 0.9 -2.8Z")}</>),
  "tuplet.toggle": board(6.6, 0, 4.5, 1, [["tuplet3", 2.67, 3]], <>{num("1", 0)}{num("2", 2.4)}{num("3", 4.7)}{line("M0.6 -2.8V-3.75H2.3M4.3 -3.75H6V-2.8")}</>),
  "grace.toggle": board(3.6, 0, 4, 1, [], <>{num("2", 0, -2, 2.4)}{num("1", 1.6)}{line("M0.7 -1.6V-1.2Q0.7 -0.9 1.5 -0.9")}</>),
  "sel.beamGroup": board(4.4, -0.8, 2.5, 1, [], <>{num("1", 0)}{num("2", 2.4)}{line("M0.1 0.65H4.3")}</>),
  "deco.fermata": row(1.4, ["fermata"]), "deco.fermataInv": row(1.4, ["fermataInv"]),
  "deco.accent": row(1.8, ["accent"]), "deco.staccato": row(1.7, ["jpStaccato"]), "deco.tenuto": row(1.8, ["tenuto"]), "deco.marcato": row(1.8, ["marcato"]),
  "deco.staccatissimo": board(0.54, -0.77, 0, 2.2, [], <path d="M0 0H0.54L0.27 0.77Z" fill="currentColor" />),
  "deco.trill": row(1.4, ["trill"]), "deco.mordent": row(1.3, ["mordent"]), "deco.turn": row(1.5, ["turn"]),
  "dyn.set:pp": dyn("dynPP"), "dyn.set:p": dyn("dynP"), "dyn.set:mp": dyn("dynMP"), "dyn.set:mf": dyn("dynMF"), "dyn.set:f": dyn("dynF"), "dyn.set:ff": dyn("dynFF"), "dyn.set:sfz": dyn("dynSFZ"),
  "wedge.cresc": row(1.4, ["cresc"]), "wedge.dim": row(1.4, ["dim"]),
  "ottava.up": row(1.4, ["va"]), "ottava.down": row(1.4, ["vb"]),
  ...barIcons("jianpu"),
  "volta.1": volta("1"), "volta.2": volta("2"),
  "jump.segno": row(1.2, ["segno"]), "jump.coda": row(1, ["coda"]),
  "meas.time": board(1.9, -2.2, 2.4, 1, [], <>{num("3", 0, -0.35, 2.7)}{num("4", 0, 2.2, 2.7)}{line("M0 0H1.7")}</>),
  "meas.tempo": words(row(0.8, ["quarter"]), "\u2009="),
  "meas.clef": row(1, ["clef"]), "meas.clefReread": words(row(1, ["clef"]), "\u21BB"),
  "tech.vibrato": row(1.5, ["vibrato", "vibrato", "vibrato", "vibrato"], -0.06), "tech.harmonic": row(1.8, ["diamond"]),
  "tech.dead": row(1.6, ["xHead"]), "tech.ghost": row(1.4, ["parenL", "head", "parenR"], 0.15),
};

const KEY_SIG = board(2.2, -2.2, 2.4, 1, [["sharp", 0, 1], ["sharp", 1.1, -0.5]]);
/** 五线谱 / 混排上另画的：小节线，顿音，连线（连的是符头），拍号调号，和换成音符的那几个（简谱上写「1·」「1 –」「0」，见 `menu.ts`） */
export const STAFF_ICONS: Record<string, JSX.Element> = {
  ...barIcons("staff"),
  "deco.staccato": row(3, ["staccato"]), // 简谱上是 ▼：数字上方的圆点是高音点（排版器 `articulation.rs`）
  "slur.toggle": board(4.8, -1.4, 2.3, 1, [["head", 0, -0.9], ["head", 3.6, 0.3]], arc("M0.5 -0.1Q1.3 -2.9 4.2 -1.3Q1.5 -2.3 0.5 -0.1Z")),
  "tie.toggle": board(4.8, -0.5, 2, 1, [["head", 0, 0], ["head", 3.6, 0]], arc("M0.6 -0.9Q2.4 -2.7 4.2 -0.9Q2.4 -2.1 0.6 -0.9Z")),
  "tuplet.toggle": board(5.2, -0.5, 2.75, 1, [["head", 0, 0], ["head", 2, 0], ["head", 4, 0], ["tuplet3", 1.97, 1.2]], line("M0.12 -1.2V-1.95H1.6M3.6 -1.95H5.08V-1.2")),
  "grace.toggle": row(1.5, ["grace"]),
  "sel.beamGroup": board(3.7, -0.5, 3, 1, [["head", 0, 0], ["head", 2.5, 0]], <>{line("M1.06 -0.15V-3M3.56 -0.15V-3")}<path d="M0.94 -3H3.68V-2.5H0.94Z" fill="currentColor" /></>),
  "meas.time": board(1.9, -2, 2, 1, [["time3", 0.1, 1], ["time4", 0, -1]]),
  // 五线谱的调号是升降号，不写「1=」
  "meas.key": KEY_SIG, "meas.keyReread": words(KEY_SIG, "\u21BB"),
  "dur.dot": board(2.1, -0.6, 3.5, 1, [["quarter", 0, 0], ["dot", 1.7, 0]]),
  "sus.add": words(note("quarter"), "\u2009+"),
  "note.digit:0": row(1.2, ["rest"]),
};
