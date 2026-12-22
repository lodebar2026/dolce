// 把现成的 DOM 元素挂进组件：正文归别处管（老对话框、谱面、源码编辑器），Preact 不碰它的内部。
import { useLayoutEffect, useRef } from "preact/hooks";

export function Dom({ nodes, class: cls }: { nodes: readonly HTMLElement[]; class?: string }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => { ref.current!.replaceChildren(...nodes); }, [nodes]);
  return <div ref={ref} class={cls ?? "k-dom"} />;
}
