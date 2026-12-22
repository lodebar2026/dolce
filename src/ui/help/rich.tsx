// 帮助正文的两种标记：`**加粗**`（界面上的按钮名）与 `` `等宽` ``（按键、源码）。
import type { ComponentChild } from "preact";

export function Rich({ text }: { text: string }) {
  const out: ComponentChild[] = [];
  let last = 0;
  for (const m of text.matchAll(/`([^`]+)`|\*\*([^*]+)\*\*/g)) {
    out.push(text.slice(last, m.index));
    out.push(m[1] !== undefined ? <code key={m.index}>{m[1]}</code> : <strong key={m.index}>{m[2]}</strong>);
    last = m.index + m[0].length;
  }
  out.push(text.slice(last));
  return <>{out}</>;
}
