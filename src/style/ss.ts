// `.ss` 歌本样式表：文本 ↔ `StyleRule[]`。语法规范见 docs/格式/ss.md。
//
// 解析只在 Rust 一份（`crates/engrave/src/style/ss.rs`，判据、报错文字、属性表都在那边），这里是门面，另留 AST 类型与写出端
// `printSs`（Rust 没有通用写出端，`ss-roundtrip` 拿它往返核对）。长度表达式、字段插值、组件调用都原样存成 AST，
// 排版时由 Rust 按上下文求值。
//
// 无 DOM 依赖（Node CLI 与浏览器两侧都要 import）。
import type { StyleRule } from "./cascade";
import type { DeepPartial, FontRef, StyleSheet } from "./sheet";
import { dolce } from "../common/dolce";

// ───────────────────────── AST ─────────────────────────

/** 表达式。长度、数字、布尔、标识符、函数调用、四则运算、空格序列、逗号列表。 */
export type Expr =
  | { k: "num"; v: number; unit?: string }
  | { k: "str"; v: string }
  | { k: "id"; v: string }
  | { k: "hash"; v: string }
  | { k: "call"; name: string; args: Expr[] }
  | { k: "bin"; op: "+" | "-" | "*" | "/"; a: Expr; b: Expr }
  | { k: "neg"; a: Expr }
  | { k: "seq"; items: Expr[] }
  | { k: "list"; items: Expr[] };

export type Slot = "left" | "center" | "right" | "inner" | "outer";
export const SLOTS: readonly Slot[] = ["left", "center", "right", "inner", "outer"];

/** 插值串里的一段：字面文字或 `{路径 | 过滤器 …}`。 */
export type TextPart = string | { path: string; filters: string[] };

export type Content =
  | { kind: "text"; parts: TextPart[] }
  | { kind: "component"; name: string; args: Expr[] };

export interface CellLine {
  content: Content;
  role?: string;
  at?: Expr;
}

export interface Cell {
  slot: Slot;
  lines: CellLine[];
  /** 块形式的其余声明：dx dy line-height avoid … */
  props: Record<string, Expr>;
}

export interface Row {
  props: Record<string, Expr>;
  cells: Cell[];
}

export interface Region {
  props: Record<string, Expr>;
  rows: Row[];
}

export const REGION_NAMES = ["song-head", "song-foot", "page-header", "page-footer", "toc"] as const;
export type RegionName = (typeof REGION_NAMES)[number];

/** `StyleSheet.template`：模板区域、装页、具名字体。 */
export interface TemplateSheet {
  regions?: Partial<Record<string, Region>>;
  flow?: Record<string, Expr>;
  /** `@toc` 成书目录几何（键见 `keys.ts::TOC_KEYS`）。 */
  toc?: Record<string, Expr>;
  /** `@font-face` 具名字体，解析期就归一化成 `FontRef`（角色的 `font:` 引它）。 */
  fonts?: Record<string, FontRef>;
}


// ───────────────────────── 读入（Rust）─────────────────────────

/** 角色声明里 kebab-case 的属性 → `RoleDecl` 字段（写出时反查）。 */
const ROLE_PROP_FIELD: Record<string, string> = { "align-mode": "alignMode", "baseline-adjust": "baselineAdjust" };
const camelToKebab = (v: string): string => v.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);

export interface ParseResult {
  rules: StyleRule[];
}

/** 解析一份 `.ss`（Rust `dolce_engrave::style::ss::parse_ss`）。写错抛 `Error`，`message` 是 `行:列 说明`。 */
export function parseSs(src: string): ParseResult {
  return { rules: JSON.parse(dolce().ssParse(src)) as StyleRule[] };
}

// ───────────────────────── 写出 ─────────────────────────

export function printExpr(e: Expr): string {
  switch (e.k) {
    case "num":
      return `${e.v}${e.unit ?? ""}`;
    case "str":
      return JSON.stringify(e.v);
    case "id":
      return e.v;
    case "hash":
      return `#${e.v}`;
    case "call":
      return `${e.name}(${e.args.map(printExpr).join(", ")})`;
    case "bin": {
      const wrap = (x: Expr): string => (x.k === "bin" && (x.op === "+" || x.op === "-") && (e.op === "*" || e.op === "/") ? `(${printExpr(x)})` : printExpr(x));
      const right = e.b.k === "bin" && (e.op === "-" || e.op === "/" || ((e.b.op === "+" || e.b.op === "-") && (e.op === "*"))) ? `(${printExpr(e.b)})` : wrap(e.b);
      return `${wrap(e.a)} ${e.op} ${right}`;
    }
    case "neg":
      return `-${printExpr(e.a)}`;
    case "seq":
      return e.items.map(printExpr).join(" ");
    case "list":
      return e.items.map(printExpr).join(", ");
  }
}

function printValue(v: unknown, key?: string): string {
  if (typeof v === "number") {
    if ((key === "ink" || key === "background" || key === "color") && Number.isInteger(v) && v > 0xffffff) {
      return `#${(v >>> 0).toString(16).padStart(8, "0")}`;
    }
    return String(v);
  }
  if (typeof v === "boolean") return String(v);
  if (typeof v === "string") return /^-?\d+(\.\d+)?(pt|em|sp)$/.test(v) || /^[A-Za-z_][A-Za-z0-9_-]*$/.test(v) ? v : JSON.stringify(v);
  if (Array.isArray(v)) return v.map((x) => printValue(x)).join(" ");
  if (v && typeof v === "object" && "k" in v) return printExpr(v as Expr);
  return JSON.stringify(v);
}

function printInterp(parts: TextPart[]): string {
  return JSON.stringify(
    parts
      .map((p) =>
        typeof p === "string"
          ? p.replace(/\{/g, "{{").replace(/\}/g, "}}")
          : `{${[p.path, ...p.filters].join(" | ")}}`,
      )
      .join(""),
  );
}

function printContent(c: Content): string {
  return c.kind === "text" ? printInterp(c.parts) : `${c.name}(${c.args.map(printExpr).join(", ")})`;
}

function printDecls(d: Record<string, Expr>, ind: string): string[] {
  return Object.entries(d).map(([k, v]) => `${ind}${k}: ${printExpr(v)};`);
}

function printRegionBody(reg: Region, ind: string): string[] {
  const L = printDecls(reg.props, ind);
  for (const row of reg.rows) {
    const rp = Object.entries(row.props);
    L.push(`${ind}row${rp.length ? `(${rp.map(([k, v]) => `${k}: ${printExpr(v)}`).join("; ")})` : ""} {`);
    for (const cell of row.cells) L.push(...printCell(cell, ind + "  "));
    L.push(`${ind}}`);
  }
  return L;
}

function printLine(l: CellLine, role: boolean, at: boolean): string {
  return `${printContent(l.content)}${role && l.role ? ` as ${l.role}` : ""}${at && l.at ? ` at ${printExpr(l.at)}` : ""}`;
}

/** 块形式里全格一致的 role / at 写成 `role:` / `at:`，逐行不同的写在各行上（`内容 as 角色 at 位置`）。 */
function printCell(cell: Cell, ind: string): string[] {
  const simple = Object.keys(cell.props).length === 0;
  if (simple) return [`${ind}${cell.slot}: ${cell.lines.map((l) => printLine(l, true, true)).join(", ")};`];
  const same = (f: (l: CellLine) => string | undefined): string | undefined => {
    const v = cell.lines[0] ? f(cell.lines[0]) : undefined;
    return v !== undefined && cell.lines.every((l) => f(l) === v) ? v : undefined;
  };
  const role = same((l) => l.role);
  const atStr = same((l) => (l.at ? printExpr(l.at) : undefined));
  const L = [`${ind}${cell.slot} {`];
  L.push(`${ind}  content: ${cell.lines.map((l) => printLine(l, role === undefined, atStr === undefined)).join(", ")};`);
  if (role) L.push(`${ind}  role: ${role};`);
  if (atStr) L.push(`${ind}  at: ${atStr};`);
  L.push(...printDecls(cell.props, ind + "  "));
  L.push(`${ind}}`);
  return L;
}


/** 一条规则的 `set` → 语句（不含 when 包装）。 */
function printSet(set: DeepPartial<StyleSheet>, ind: string): string[] {
  const L: string[] = [];
  const tpl = set.template as TemplateSheet | undefined;
  for (const [name, f] of Object.entries(tpl?.fonts ?? {})) {
    const body = Object.entries(f ?? {}).map(([k, v]) => `${ind}  ${k}: ${printValue(v)};`);
    L.push(`${ind}@font-face ${name} {`, ...body, `${ind}}`);
  }
  if (set.page) {
    L.push(`${ind}@page {`);
    for (const [k, v] of Object.entries(set.page)) L.push(`${ind}  ${k}: ${printValue(v, k)};`);
    L.push(`${ind}}`);
  }
  for (const [role, decl] of Object.entries(set.roles ?? {})) {
    const body = Object.entries(decl ?? {}).map(([k, v]) => {
      const prop = Object.entries(ROLE_PROP_FIELD).find(([, f]) => f === k)?.[0] ?? k;
      return `${prop}: ${printValue(k === "alignMode" && typeof v === "string" ? camelToKebab(v) : v, k)};`;
    });
    L.push(`${ind}${role} { ${body.join(" ")} }`);
  }
  for (const eng of ["jianpu", "staff", "break"] as const) {
    const blk = set[eng] as { preset?: string; overrides?: Record<string, unknown> } | undefined;
    if (!blk) continue;
    const body: string[] = [];
    if (blk.preset) body.push(`preset: ${blk.preset};`);
    for (const [k, v] of Object.entries(blk.overrides ?? {})) body.push(`${k}: ${printValue(v)};`);
    L.push(`${ind}@${eng} { ${body.join(" ")} }`);
  }
  for (const [name, reg] of Object.entries(tpl?.regions ?? {})) {
    if (!reg) continue;
    L.push(`${ind}@template ${name} {`, ...printRegionBody(reg as Region, ind + "  "), `${ind}}`);
  }
  if (tpl?.flow) L.push(`${ind}@flow {`, ...printDecls(tpl.flow, ind + "  "), `${ind}}`);
  if (tpl?.toc) L.push(`${ind}@toc {`, ...printDecls(tpl.toc, ind + "  "), `${ind}}`);
  return L;
}

/** 规则 → `.ss` 文本。`parseSs(printSs(r)).rules` 与 `r` 逐字段一致（`ss-roundtrip.mjs` 把关）。 */
export function printSs(rules: readonly StyleRule[]): string {
  const L: string[] = [];
  for (const r of rules) {
    const w = { ...(r.when ?? {}) } as Record<string, unknown>;
    const conds = Object.entries(w).filter(([, v]) => v !== undefined);
    let ind = "";
    const close: string[] = [];
    if (conds.length) {
      L.push(`${ind}@media ${conds.map(([k, v]) => `(${k}: ${v})`).join(" and ")} {`);
      close.unshift(`${ind}}`);
      ind += "  ";
    }
    L.push(...printSet(r.set, ind));
    L.push(...close);
  }
  return L.join("\n") + "\n";
}
