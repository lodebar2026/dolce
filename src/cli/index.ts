// Node CLI 侧的入口：汇出样式表那一摊，由 `npm run build:cli`（vite --ssr）打成
// out/cli/index.js 供脚本 import（识别在 Rust 的 dolce 命令行，不经这里；读原书 PDF 的分析模块在私有仓库，自己构建）。
//
// **这里只能汇出不碰 DOM 的模块**——page-report / pdf-diff 一类脚本不起浏览器。
// 排版件（依赖 common/measure.ts 的）走 `cli/engrave.ts`（它装测量后端），也不进这里。
// 成书样式与标点挤压（`./book`）载 dolce-wasm，先 `npm run build:wasm`。
export * from "../style/sheet";
export * from "../style/cascade";
export * from "../style/ss";
export * from "../style/template";
export * from "../style/themes";
export * from "./book"; // 成书样式与标点挤压（实现在 Rust，经 dolce-wasm）
export type * from "../style/bookstyle";
export { creatorOf, creatorTypeOf, META_KEYS } from "../model/metakeys";
export type { Binary, Component, Rect, JpNum, StaffRow, RecognizedScore, TextRegion } from "../omr/types";
