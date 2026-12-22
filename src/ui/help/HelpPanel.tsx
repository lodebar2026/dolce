// 帮助栏：贴着右边打开，不盖谱面，照着做得到。顶上搜索，其下是眼下用得上的几条与分组目录；条目正文在 `src/help/`。
import { useSignal, useSignalEffect } from "@preact/signals";
import { useEffect, useRef } from "preact/hooks";
import { ArrowLeft, ArrowRight, X } from "lucide-preact";
import type { App } from "../../editor/app";
import { isTauriRuntime } from "../../editor/fileio";
import type { OpenFlow } from "../../editor/openflow";
import { article, HELP_GROUPS, inGroup, searchHelp, searchKeys, suggested, type HelpContext, type HelpId } from "../../help";
import { lang, t } from "../lang";
import { Button } from "../kit/Button";
import { Fold } from "../kit/controls";
import { FormatGuide } from "./Formats";
import { canGo, goTo } from "./goto";
import { Rich } from "./rich";
import { KeyList, keyLines, Shortcuts } from "./Shortcuts";

/** 帮助栏盖着右栏（窄窗口，见 help.css）：去了别处就得让开 */
const covering = (): boolean => matchMedia("(max-width: 1360px)").matches;

function Links({ app, ids }: { app: App; ids: readonly HelpId[] }) {
  const kind = app.scoreKind.value;
  return (
    <ul class="hp-links">
      {ids.map((id) => {
        const a = article(id, lang.value);
        const only = a.kinds && !a.kinds.includes(kind) ? a.kinds.map((k) => t(`new.${k}`)).join(t("help.or")) : "";
        return (
          <li key={id}>
            <button type="button" data-help={id} onClick={() => app.task.openHelp(id)}>
              <span>{a.title}</span>{only && <small>{only}</small>}
            </button>
          </li>
        );
      })}
    </ul>
  );
}

function Home({ app }: { app: App }) {
  const { task, omr } = app;
  const kind = app.scoreKind.value;
  const cx: HelpContext = { kind, board: task.board.value, comparing: omr.sideView.showing, start: task.atStart.value };
  return (
    <>
      <h3 class="sh-group">{t("help.now")}</h3>
      <Links app={app} ids={suggested(cx)} />
      {HELP_GROUPS.map((g) => <Fold key={g} title={t(`help.group.${g}`)}><Links app={app} ids={inGroup(g, kind)} /></Fold>)}
    </>
  );
}

function Found({ app, query }: { app: App; query: string }) {
  const ids = searchHelp(query, app.scoreKind.value);
  const keys = searchKeys(query, keyLines(app.visual.keySet()), (l) => l).slice(0, 8);
  if (!ids.length && !keys.length) return <p class="k-hint" role="status">{t("help.none", { q: query })}</p>;
  return (
    <>
      <Links app={app} ids={ids} />
      {keys.length > 0 && <><h3 class="sh-group">{t("help.group.keys")}</h3><KeyList lines={keys} /></>}
    </>
  );
}

function Topic({ app, flow, id }: { app: App; flow: OpenFlow; id: HelpId }) {
  const a = article(id, lang.value);
  const kind = app.scoreKind.value;
  void app.revision.value;
  const other = a.kinds && !a.kinds.includes(kind);
  return (
    <article class="hp-topic">
      <h2>{a.title}</h2>
      {(other || (a.desktop && !isTauriRuntime())) && (
        <p class="k-hint">{other ? t("help.onlyKinds", { kinds: a.kinds!.map((k) => t(`new.${k}`)).join(t("help.or")) }) : t("help.onlyDesktop")}</p>
      )}
      <p><Rich text={a.lead} /></p>
      {a.steps && <ol>{a.steps.map((s) => <li key={s}><Rich text={s} /></li>)}</ol>}
      {a.go && canGo(app, a.go) && (
        <Button id="help-go" size="small" icon={ArrowRight} onClick={() => {
          if (covering()) app.task.closeHelp();
          goTo(app, flow, a.go!);
        }}>{t("help.go")}</Button>
      )}
      {id === "keys" && <Shortcuts now={app.visual.keySet()} />}
      {(id === "fmt.123" || id === "fmt.jpwabc") && <FormatGuide key={id} app={app} id={id} />}
      {a.more && (a.steps
        ? <Fold title={t("help.more")}><ul>{a.more.map((s) => <li key={s}><Rich text={s} /></li>)}</ul></Fold>
        : <ul>{a.more.map((s) => <li key={s}><Rich text={s} /></li>)}</ul>)}
    </article>
  );
}

export function HelpPanel({ app, flow }: { app: App; flow: OpenFlow }) {
  const at = app.task.help.value;
  return at === null ? null : <Opened app={app} flow={flow} at={at} />;
}

function Opened({ app, flow, at }: { app: App; flow: OpenFlow; at: "home" | HelpId }) {
  const query = useSignal("");
  const search = useRef<HTMLInputElement>(null);
  const body = useRef<HTMLDivElement>(null);
  // 从别处点「?」换了条目：搜索词收起，正文回到顶上
  useSignalEffect(() => {
    void app.task.help.value;
    query.value = "";
    body.current?.scrollTo(0, 0);
  });
  useEffect(() => { search.current?.focus(); }, []);
  const close = (): void => {
    app.task.closeHelp();
    if (!app.task.atStart.peek()) app.visual.runner.refocus();
  };
  const q = query.value.trim();
  return (
    <section class="k-panel" aria-label={t("help.title")} onKeyDown={(e) => {
      if (e.key !== "Escape") return;
      e.preventDefault(); // 别再往外当成「取消识别」
      e.stopPropagation();
      if (query.peek()) query.value = "";
      else close();
    }}>
      <header>
        {(at !== "home" || q) && <Button id="help-back" kind="quiet" size="small" icon={ArrowLeft} title={t("help.back")} onClick={() => { if (q) query.value = ""; else app.task.openHelp(); }} />}
        <h2>{t("help.title")}</h2>
        <Button id="help-close" kind="quiet" size="small" icon={X} title={t("help.close")} onClick={close} />
      </header>
      <div class="hp-search">
        <input id="help-search" ref={search} class="k-input" type="search" value={query.value} placeholder={t("help.search")} aria-label={t("help.search")}
          onInput={(e) => { query.value = e.currentTarget.value; }} />
      </div>
      <div class="k-panel-body" ref={body}>
        {q ? <Found app={app} query={q} /> : at === "home" ? <Home app={app} /> : <Topic app={app} flow={flow} id={at} />}
      </div>
    </section>
  );
}
