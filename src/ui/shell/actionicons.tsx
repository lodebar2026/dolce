// 拿字符拼不出样子的几个动作，按钮上直接画。
// 连音、房子的括线用 ⎴ ⎵ 拼会一半朝上一半朝下、数字也进不到括线里；
// 圆滑线与延音线用 ⌢ ⁀ 分不出来，所以连两端的音一起画：圆滑线两端高低不同，延音线两端同高。
import type { ComponentChildren, JSX } from "preact";

const icon = (body: ComponentChildren): JSX.Element => (
  <svg class="sh-act-icon" viewBox="0 0 24 20" width="24" height="20" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">{body}</svg>
);
const head = (x: number, y: number): JSX.Element => <ellipse cx={x} cy={y} rx="2.6" ry="2" fill="currentColor" stroke="none" />;
const num = (x: number, y: number, s: string): JSX.Element => <text x={x} y={y} text-anchor="middle" font-size="11" font-weight="600" fill="currentColor" stroke="none">{s}</text>;
const volta = (n: string): JSX.Element => icon(<><path d="M3 17V4H22" />{num(12, 16, n)}</>);

/** 音符：0 全音符，1 二分，2 四分，3 八分，4 十六分。不用 U+1D15D 起的那几个字：靠系统字体，桌面版里见过整排空白 */
const note = (n: number): JSX.Element => icon(<>
  <ellipse cx={n ? 10 : 12} cy="15" rx="3.4" ry="2.4" transform={`rotate(-20 ${n ? 10 : 12} 15)`} fill={n > 1 ? "currentColor" : "none"} />
  {n > 0 && <path d="M13.2 14V2" />}
  {n > 2 && <path d="M13.2 2Q13.6 5 17 7.5" />}
  {n > 3 && <path d="M13.2 6Q13.6 9 17 11.5" />}
</>);

export const ACTION_ICONS: Record<string, JSX.Element> = {
  "tuplet.toggle": icon(<><path d="M3 9V5H7.5M16.5 5H21V9" />{num(12, 9, "3")}{head(4, 16)}{head(12, 16)}{head(20, 16)}</>),
  "slur.toggle": icon(<><path d="M4 10.5Q9 1.5 20 5" />{head(4, 16)}{head(20, 10.5)}</>),
  "tie.toggle": icon(<><path d="M4 10Q12 2.5 20 10" />{head(4, 15)}{head(20, 15)}</>),
  "dur.set:7": note(0), "dur.set:6": note(1), "dur.set:5": note(2), "dur.set:4": note(3), "dur.set:3": note(4),
  "volta.1": volta("1."),
  "volta.2": volta("2."),
};
