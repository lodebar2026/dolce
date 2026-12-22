// 按钮。每屏只放一个 primary；次要操作用 quiet，只有图标的必须给 title（同时作读屏名）。
import type { ComponentChildren, TargetedMouseEvent } from "preact";
import type { LucideIcon } from "lucide-preact";

export interface ButtonProps {
  id?: string;
  kind?: "primary" | "normal" | "quiet" | "danger";
  size?: "small" | "control" | "large";
  icon?: LucideIcon;
  /** 按下状态（开关钮） */
  pressed?: boolean;
  title?: string;
  disabled?: boolean;
  hidden?: boolean;
  class?: string;
  /** 按下时不抢谱面的焦点（工具行、符号库） */
  keepFocus?: boolean;
  onClick?: (e: TargetedMouseEvent<HTMLButtonElement>) => void;
  children?: ComponentChildren;
}

export function Button({ kind = "normal", size = "control", icon: Icon, pressed, keepFocus, class: cls = "", children, title, ...rest }: ButtonProps) {
  const bare = children === undefined || children === null || children === "";
  return (
    <button
      type="button"
      {...rest}
      class={`k-btn k-${kind} k-${size}${bare ? " k-icon-only" : ""}${pressed ? " active" : ""} ${cls}`.trim()}
      title={title}
      aria-label={bare ? title : undefined}
      aria-pressed={pressed}
      onMouseDown={keepFocus ? (e) => e.preventDefault() : undefined}
    >
      {Icon && <Icon size={size === "small" ? 16 : 18} aria-hidden="true" />}
      {children}
    </button>
  );
}
