// OMR 管线共用的几何/统计小工具。抽出来只为「同一个式子别写五遍」——
// 判据本身（阈值、取舍）仍留在各自的识别模块里，因为每条都是拿具体曲子换来的。
import type { Rect } from "./types";
import { rcy } from "./types";

/** 中位数（偏上取，长度为偶数时取右中）。空数组返回 fallback。
 *  注意是 `s[s.length >> 1]` 而非两数平均——识别里要的是「一个真实存在的代表值」。 */
export function median(xs: number[], fallback = 0): number {
  const s = [...xs].sort((a, b) => a - b);
  return s.length ? s[s.length >> 1] : fallback;
}

/** `p` 分位：排序后取下标 `min(n-1, floor(n*p))`（空序列返回 0）。
 *  另一种口径 `round((n-1)*p)` 只在 `omr/bookprofile.ts` 用，结果不同，别混。 */
export function quantile(xs: readonly number[], p: number): number {
  if (!xs.length) return 0;
  const a = [...xs].sort((u, v) => u - v);
  return a[Math.min(a.length - 1, Math.floor(a.length * p))];
}

/** 一维区间 [a0,a1] 与 [b0,b1] 的重叠长度（不重叠为 0）。 */
export function overlap1d(a0: number, a1: number, b0: number, b1: number): number {
  return Math.max(0, Math.min(a1, b1) - Math.max(a0, b0));
}

/** 按纵向中心贪心聚成行：升序扫过，落进「已有行中位 y 相差 < tol」的第一行，否则另起一行。
 *
 *  **tol 一律由调用方给**，不设默认值：各调用点的容差是拿具体曲子调出来的，语义也不同
 *  （主体归行 / 补收细横笔 / 补收句末标点），统一成一个值会改变识别结果。见各调用点的注释。 */
export function clusterByY<T>(items: readonly T[], keyOf: (t: T) => number, tol: number): T[][] {
  const sorted = [...items].sort((a, b) => keyOf(a) - keyOf(b));
  const lines: T[][] = [];
  for (const it of sorted) {
    const ln = lines.find((L) => Math.abs(median(L.map(keyOf)) - keyOf(it)) < tol);
    if (ln) ln.push(it); else lines.push([it]);
  }
  return lines;
}

/** 按包围盒中心 y 聚行（clusterByY 的常用特化）。 */
export function clusterRectsByY<T extends { bbox: Rect }>(items: readonly T[], tol: number): T[][] {
  return clusterByY(items, (t) => rcy(t.bbox), tol);
}

