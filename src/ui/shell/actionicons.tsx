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

export const ACTION_ICONS: Record<string, JSX.Element> = {
  "tuplet.toggle": icon(<><path d="M3 9V5H7.5M16.5 5H21V9" />{num(12, 9, "3")}{head(4, 16)}{head(12, 16)}{head(20, 16)}</>),
  "slur.toggle": icon(<><path d="M4 10.5Q9 1.5 20 5" />{head(4, 16)}{head(20, 10.5)}</>),
  "tie.toggle": icon(<><path d="M4 10Q12 2.5 20 10" />{head(4, 15)}{head(20, 15)}</>),
  "volta.1": volta("1."),
  "volta.2": volta("2."),
};
