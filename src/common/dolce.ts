// dolce-wasm 的实例（模型 / 格式 / 排版迁 Rust 期间的同步门面）：载入一次，之后各处同步调。
// 网页与桌面（WebView）在 `main.ts` 开机时 `await loadDolce()`；Node（out/cli 各入口、vitest）由 `cli/dolcewasm.node.ts` 读文件 `initSync`。
// 没载就调用抛错（不静默退回 TS：已迁的判据 TS 那份删了）。
//
// **Rust panic 在 wasm 里是 trap**（`WebAssembly.RuntimeError: unreachable`）：那一刻借出的 RefCell、分配器都可能停在半截，
// 这个实例之后的调用随时再炸。所以实例外面套一层：任一导出函数抛 RuntimeError 就后台重载一份新的（胶水模块也重新 import，
// wasm-bindgen 的胶水是单例、同一份不会再实例化），载好后换上、再调 `onDolceReload` 登记的回调补开机时设进去的状态（排版宿主）。
// 旧实例上建的对象（JpAccidentalCarry 等）仍连着旧胶水，不会误碰新实例的内存。本次调用照常抛给调用方。
import type { DolceWasm } from "./dolcewasm";

let inst: DolceWasm | null = null;
let reloader: (() => Promise<DolceWasm>) | null = null;
let reloading = false;
const reloadHooks: Array<() => void> = [];

/** 导出函数套一层：抛 `WebAssembly.RuntimeError` 时触发重载。类（wasm-bindgen 的 `class`）原样给，好让 `new`。 */
function guard(w: DolceWasm): DolceWasm {
  const wrapped = new Map<PropertyKey, unknown>();
  return new Proxy(w, {
    get(target, prop) {
      const v = Reflect.get(target, prop) as unknown;
      if (typeof v !== "function" || /^class\b/.test(Function.prototype.toString.call(v))) return v;
      let f = wrapped.get(prop);
      if (!f) {
        f = (...args: unknown[]) => {
          try {
            return (v as (...a: unknown[]) => unknown).apply(target, args);
          } catch (e) {
            if (e instanceof WebAssembly.RuntimeError) trapped();
            throw e;
          }
        };
        wrapped.set(prop, f);
      }
      return f;
    },
  });
}

function trapped(): void {
  if (!reloader || reloading) return;
  reloading = true;
  console.warn("dolce-wasm 出了 trap，重载实例");
  reloader()
    .then((w) => {
      inst = guard(w);
      for (const h of reloadHooks) h();
    })
    .catch((e: unknown) => console.error("dolce-wasm 重载失败", e))
    .finally(() => {
      reloading = false;
    });
}

/** 载入好的 wasm 交给门面（两种宿主的载入器调）；`reload` 载一份全新的实例（trap 后用，见文件头）。 */
export function setDolce(w: DolceWasm, reload?: () => Promise<DolceWasm>): void {
  inst = guard(w);
  reloader = reload ?? null;
}

/** 登记重载后要补的状态（开机时设进 wasm 的东西，如排版宿主）。 */
export function onDolceReload(f: () => void): void {
  reloadHooks.push(f);
}

/** 门面用：取已载入的 wasm */
export function dolce(): DolceWasm {
  if (!inst) throw new Error("dolce-wasm 还没载入（网页 main.ts::loadDolce / Node cli/dolcewasm.node.ts）");
  return inst;
}

/** 浏览器载入 public/redist/dolce/ 下的一份 wasm：胶水按文本取来、从 Blob 地址 import
 *  （开发服务器不让把 public/ 下的脚本当模块加载，同 `omrrust/worker.ts`），再按地址实例化。 */
export async function importDolceWasm<T extends { default(init: { module_or_path: string }): Promise<object> }>(base: string, name: string): Promise<T> {
  const dir = new URL(`${base}redist/dolce/`, location.href).href;
  const r = await fetch(`${dir}${name}.js`);
  if (!r.ok) throw new Error(`取 ${name} 失败（${r.status}）`);
  const blob = URL.createObjectURL(new Blob([await r.text()], { type: "text/javascript" }));
  let w: T;
  try {
    w = (await import(/* @vite-ignore */ blob)) as T;
  } finally {
    URL.revokeObjectURL(blob);
  }
  await w.default({ module_or_path: `${dir}${name}_bg.wasm` });
  return w;
}

/** 开机载入（`main.ts`） */
export async function loadDolce(base: string): Promise<void> {
  if (inst) return;
  const load = () => importDolceWasm<DolceWasm>(base, "dolce_wasm");
  setDolce(await load(), load);
}
