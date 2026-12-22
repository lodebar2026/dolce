// 谱面上的**内联文字输入框**：双击歌词、和弦名、标题这些字，就在那串字原来的位置上改（`InlinePlace`）；
// 问一个值的（小节的调号、速度、跳到第几小节）没有「原来的字」，弹在锚点元素上。
//
// 就地改的框：原字先藏起来，框照它的字体、字号、行高摆在同一条基线上、以它为中心随字数伸缩，看上去就是那个字自己能改了。
// 按键全部留在框里（不冒泡到谱面，否则数字键会被当成插音符）：Enter / Tab 提交并跳到下一个，Shift+Tab 往前，
// Esc 放弃，失焦提交；`opts.keys` 可另定。

export interface InlineDone {
  /** 新的文字；null = 放弃 */
  value: string | null;
  /** 提交后往哪边跳：1 下一个、-1 上一个、0 不跳 */
  nav: -1 | 0 | 1;
  /** 是按 `opts.keys` 里哪个键提交的（歌词录入的空格、连字符……）；Enter / Tab / 失焦为 undefined */
  tag?: string;
}

export interface InlineOptions {
  /** 另外哪些键提交（`ev.key` → 标签，交回 `InlineDone.tag`）。输入法组字时不认 */
  keys?: Readonly<Record<string, string>>;
  place?: InlinePlace;
}

/** 就地改字摆在哪。 */
export interface InlinePlace {
  /** 要改的那串字；`x` 有值时它只是样子（同一行的邻字），真正的位置横向取 `x` 的中心 */
  text: Element;
  /** 这串字画成了几段时（`1=♭B`、带升降号的和弦名）全部的段：一起藏、按合起来的框居中 */
  all?: readonly Element[];
  /** 这里还没有字：横向对着谁（那个音） */
  x?: Element;
  /** 没有字时比 `text` 低几行（要填的段比邻字的段靠下） */
  rows?: number;
}

/** 屏幕上小于这么大的字改起来看不清：框里至少这么大，仍以原字为中心。 */
const MIN_PX = 13;

let ruler: CanvasRenderingContext2D | null = null;

/** 把框摆到 `place` 上；宽度跟着框里现在的字。 */
function layInPlace(input: HTMLInputElement, place: InlinePlace): void {
  const r = place.text.getBoundingClientRect();
  const rs = (place.x ? [place.x] : place.all ?? [place.text]).map((el) => el.getBoundingClientRect());
  const cx = (Math.min(...rs.map((b) => b.left)) + Math.max(...rs.map((b) => b.right))) / 2;
  const cy = place.x ? r.top + r.height / 2 : (Math.min(...rs.map((b) => b.top)) + Math.max(...rs.map((b) => b.bottom))) / 2;
  let size = r.height * 0.8;
  let line = r.height;
  if (place.text instanceof SVGTextElement) {
    const cs = getComputedStyle(place.text);
    const m = place.text.getScreenCTM();
    size = parseFloat(cs.fontSize) * (m ? Math.hypot(m.a, m.b) : 1);
    input.style.fontFamily = cs.fontFamily;
    input.style.fontWeight = cs.fontWeight;
    input.style.fontStyle = cs.fontStyle;
  }
  const mid = cy + (place.rows ?? 0) * size * 1.2;
  if (size < MIN_PX) {
    line *= MIN_PX / size;
    size = MIN_PX;
  }
  const cs = input.style;
  ruler ??= document.createElement("canvas").getContext("2d");
  let w = size;
  if (ruler) {
    ruler.font = `${cs.fontStyle || "normal"} ${cs.fontWeight || "400"} ${size}px ${cs.fontFamily || "sans-serif"}`;
    w = ruler.measureText(input.value).width;
  }
  // 左右各留半个字：光标不贴边，组字中的拼音也有地方
  const width = Math.max(w, size) + size;
  const left = Math.min(Math.max(0, cx - width / 2), Math.max(0, window.innerWidth - width));
  Object.assign(cs, { fontSize: `${size}px`, lineHeight: `${line}px`, height: `${line}px`, width: `${width}px`, left: `${left}px`, top: `${mid - line / 2}px` });
}

let open: HTMLInputElement | null = null;

/** 正开着内联框（谱面键盘让给它）。 */
export function inlineEditing(): boolean {
  return open !== null;
}

export function openInlineEditor(anchor: Element, value: string, onDone: (d: InlineDone) => void, placeholder = "", opts: InlineOptions = {}): void {
  open?.blur();
  const r = anchor.getBoundingClientRect();
  const input = document.createElement("input");
  input.type = "text";
  input.className = "vis-inline";
  input.value = value;
  if (placeholder) {
    // 就地改的框只有一个字宽，提示字会撑开它、压住邻字：只留悬停提示
    if (!opts.place) input.placeholder = placeholder;
    input.title = placeholder;
  }
  const { place } = opts;
  const relay = (): void => { if (place?.text.isConnected) layInPlace(input, place); };
  // 原字藏起来（识别核对视图上盖的是原图，框自己不透明，不用藏）；没字的地方没有可藏的
  const own = place && !place.x ? (place.all ?? [place.text]).filter((el) => el instanceof SVGTextElement) : [];
  if (place) {
    input.classList.add("in-place");
    relay();
    for (const el of own) el.style.visibility = "hidden";
    input.addEventListener("input", relay);
    window.addEventListener("resize", relay);
    document.addEventListener("scroll", relay, true);
  } else {
    const size = Math.max(12, Math.min(40, r.height * 0.8));
    Object.assign(input.style, {
      left: `${r.left - 4}px`,
      top: `${r.top + r.height / 2 - size * 0.8}px`,
      fontSize: `${size}px`,
      width: `${Math.max(r.width + size * 2, size * 4, placeholder ? placeholder.length * size * 0.9 : 0)}px`,
    });
  }
  let finished = false;
  const finish = (d: InlineDone): void => {
    if (finished) return;
    finished = true;
    open = null;
    window.removeEventListener("resize", relay);
    document.removeEventListener("scroll", relay, true);
    for (const el of own) el.style.visibility = "";
    input.remove();
    onDone(d);
  };
  input.addEventListener("keydown", (ev) => {
    ev.stopPropagation();
    if (ev.isComposing || ev.keyCode === 229) return; // 中文输入法组字中：空格、回车是给输入法的
    const tag = opts.keys?.[ev.shiftKey && ev.key === " " ? "Shift+ " : ev.key];
    if (tag !== undefined) {
      ev.preventDefault();
      finish({ value: input.value, nav: tag === "stop" ? 0 : tag.startsWith("prev") ? -1 : 1, tag });
    } else if (ev.key === "Escape") {
      ev.preventDefault();
      finish({ value: null, nav: 0 });
    } else if (ev.key === "Enter" || ev.key === "Tab") {
      ev.preventDefault();
      finish({ value: input.value, nav: ev.shiftKey ? -1 : 1 });
    }
  });
  input.addEventListener("blur", () => finish({ value: input.value, nav: 0 }));
  document.body.appendChild(input);
  open = input;
  input.focus({ preventScroll: true });
  input.select();
}
