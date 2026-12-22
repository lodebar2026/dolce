// 左栏「符号库」：最前面是「常用」，其余按组折叠，这种谱常用的几组排前并展开；能按名称或快捷键搜。动作与右键菜单同一张表。
import { useSignal } from "@preact/signals";
import type { App } from "../../editor/app";
import { KIND_CONFIG } from "../../editor/scorekind";
import { ROWS } from "../../editor/visual/menu";
import { SEARCH_ONLY, SYMBOL_GROUPS, type SymbolGroup } from "../../editor/visual/symbols";
import { t } from "../lang";
import { watchScore } from "../watch";
import { Fold, Panel } from "../kit/controls";
import { ACTIONS, ActionButton, actionText, canDo } from "../shell/ActionButton";

/** 成排的动作拆成一个个按钮 */
const each = (id: string): { id: string; k?: string }[] => ROWS[id]?.keys.map((k) => ({ id, k })) ?? [{ id }];

export function SymbolsPanel({ app }: { app: App }) {
  watchScore(app);
  const query = useSignal("");
  const kind = app.scoreKind.value;
  const first = KIND_CONFIG[kind].symbols;
  const order = [...first, ...(Object.keys(SYMBOL_GROUPS) as SymbolGroup[]).filter((g) => !first.includes(g))];
  // 「时值」里工具行上已经摆着的不再列一遍（五线谱、吉他谱只剩短时值与加倍减半）；搜索仍按全部的搜
  const onTools = new Set(kind === "jianpu" ? [] : KIND_CONFIG[kind].tools);
  const listed = (g: SymbolGroup) => (x: { id: string; k?: string }): boolean => g !== "dur" || !onTools.has(x.k === undefined ? x.id : `${x.id}:${x.k}`);
  const groups = order.map((g) => ({ g, ids: SYMBOL_GROUPS[g].ids.filter((id) => canDo(app, id)) })).filter((x) => x.ids.length);
  const common = KIND_CONFIG[kind].common.map((x) => { const [id, k] = x.split(":") as [string, string?]; return { id, k }; }).filter((x) => canDo(app, x.id));
  const sections = [
    { g: "common", title: t("sym.common"), items: common, open: true },
    ...groups.map(({ g, ids }) => ({ g, title: t(SYMBOL_GROUPS[g].title), items: ids.flatMap(each).filter(listed(g)), open: first.includes(g) })),
  ];
  const q = query.value.trim().toLowerCase();
  // 名称、键对得上的排前面，只在说明里提到的排后面
  const rank = ({ id, k }: { id: string; k?: string }): number => {
    const { face, name, keyText } = actionText(app, id, k);
    if ([face, name, keyText].some((s) => s.toLowerCase().includes(q))) return 0;
    return k === undefined && ACTIONS.get(id)!.help.toLowerCase().includes(q) ? 1 : 2;
  };
  const found = q ? [...groups.flatMap((x) => x.ids), ...SEARCH_ONLY.filter((id) => canDo(app, id))].flatMap(each) : [];
  const hits = q ? [0, 1].flatMap((n) => found.filter((x) => rank(x) === n)) : null;
  return (
    <Panel title={t("ui.symbols.title")} onHelp={() => app.task.openHelp("marks")} onClose={() => app.task.setPanel("none")}>
      <input id="symbol-search" class="k-input p-search" type="search" placeholder={t("sym.search")} aria-label={t("sym.search")} value={query.value}
        onInput={(e) => { query.value = e.currentTarget.value; }}
        onKeyDown={(e) => {
          if (e.key === "Escape" && q) { e.stopPropagation(); query.value = ""; }
          // 回车就用第一个：不必再去点
          else if (e.key === "Enter" && !e.isComposing) document.querySelector<HTMLElement>("#visual-palette .p-hit:not(:disabled)")?.click();
        }} />
      <div id="visual-palette" class="visual-palette">
        {hits ? (hits.length
          ? hits.map(({ id, k }) => <ActionButton key={`${id}:${k}`} app={app} id={id} k={k} class="p-hit" wide />)
          : <p class="k-hint">{t("sym.none")}</p>)
          : sections.map(({ g, title, items, open }) => (
            // 换了谱种类就按新的次序与开合重来
            <Fold key={`${kind}:${g}`} title={title} open={open}>
              <div class="p-symbols" data-group={g}>
                {items.map(({ id, k }) => <ActionButton key={`${id}:${k}`} app={app} id={id} k={k} class="p-symbol" />)}
              </div>
            </Fold>
          ))}
      </div>
    </Panel>
  );
}
