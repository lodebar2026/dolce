// 版面板块右栏「分行」以下的设置：纸张、大小与写法、页眉、颜色。只列当前版面真正生效的项
// （投影 / 简谱 / 五线谱各走各的排版，参数不通用，摆出来改了没反应）。
// 改一项写一项：没动的不写回，免得把「跟随文件」悄悄钉成一个具体的值。改过的有标记，单项可以恢复。
import type { ComponentChildren } from "preact";
import type { App } from "../../editor/app";
import type { PaperChoice, PaperEngine, StyleItem } from "../../editor/stylestate";
import { notify } from "../../editor/ask";
import type { MsgKey } from "../../i18n";
import { NOTE_FONTS } from "../../style/fonts";
import { HEADER_ROLES } from "../../style/header";
import { CUSTOM_PAPER, pageMargins, resolvePaper } from "../../style/paper";
import type { PageDecl } from "../../style/sheet";
import { ORIGINAL_PAPERS, PAGE_RATIOS, PAPER_SIZES } from "../../style/themes";
import { t } from "../lang";
import { Button } from "../kit/Button";
import { Fold, Row, Switch } from "../kit/controls";

const PT_PER_MM = 72 / 25.4;
/** 「长图」是个键，界面上按语言显示 */
const LONG = "长图";
const paperName = (k: string): string => (k === LONG ? t("paper.longImage") : k);
const isPaperKey = (k: string | undefined): boolean => k !== undefined && (ORIGINAL_PAPERS as readonly string[]).includes(k);

const commitOnEnter = (e: KeyboardEvent): void => {
  if (e.key === "Enter") (e.currentTarget as HTMLElement).blur();
};

/** 纸张一句话：「A4 竖」 */
function describePage(p: PageDecl): string {
  const size = resolvePaper(p);
  if (size === null) return t("paper.longImage");
  const name = p.paper === CUSTOM_PAPER && size ? `${Math.round(size.w / PT_PER_MM)}×${Math.round(size.h / PT_PER_MM)}mm` : p.paper ?? "";
  return `${name} ${t(size && size.w > size.h ? "paper.landscape" : "paper.portrait")}`;
}

/** 数字框：提交时才写；留空 = 恢复（`onClear`），超出范围收进范围内 */
function Num({ id, value, min, max, step, placeholder, title, onSet, onClear }: {
  id?: string; value: number | null; min: number; max: number; step?: number; placeholder?: string; title?: string;
  onSet: (v: number) => void; onClear?: () => void;
}) {
  return (
    <input id={id} class="k-input" type="number" min={min} max={max} step={step} value={value ?? ""} placeholder={placeholder} title={title} onKeyDown={commitOnEnter}
      onChange={(e) => {
        const s = e.currentTarget.value.trim(), v = Number(s);
        if (s && Number.isFinite(v)) return onSet(Math.min(max, Math.max(min, v)));
        if (onClear) onClear();
        else e.currentTarget.value = String(value ?? "");
      }} />
  );
}

const hex = (argb: number): string => `#${((argb >>> 0) & 0xffffff).toString(16).padStart(6, "0")}`;

/** 每个组件都要自己订阅：`@preact/signals` 会跳过「属性没变、自己又没读过 signal」的子组件，父组件重画带不动它 */
const watch = (app: App): void => void app.revision.value;

export function LayoutSettings({ app }: { app: App }) {
  watch(app);
  const st = app.style;
  const isMixed = app.mode === "mixed"; // 五线谱 / 混排
  const isProj = !isMixed && app.viewMode === "expanded";
  const isJianpu = !isMixed && !isProj;
  const set = (o: Parameters<App["applyRenderSettings"]>[0]): void => void app.applyRenderSettings(o);
  /** 一行一项，改过的带恢复钮 */
  const item = (label: MsgKey, key: StyleItem, el: ComponentChildren) => (
    <Row label={t(label)} changed={st.changed(key)} onReset={() => app.resetStyleItem(key)}>{el}</Row>
  );
  const color = (id: string, value: number, on: (v: number) => void) => (
    <input id={id} class="k-color" type="color" value={hex(value)} onChange={(e) => {
      const rgb = parseInt(e.currentTarget.value.slice(1), 16);
      if (Number.isFinite(rgb)) on((0xff000000 | rgb) >>> 0);
    }} />
  );
  const size = st.staffSizeState();
  const follow = (v: number | null, factory: number): string => (v ? t("settings.staffFollow", { v }) : t("settings.factoryValue", { v: factory }));
  const anyChanged = st.anyChanged();

  return (
    <div class="k-resettable">
      <h3 class="sh-group">{t("paper.paper")}</h3>
      {isProj ? (
        <>
          {item("settings.ratio", "ratio", (
            <select id="lay-ratio" class="k-select" value={Object.keys(PAGE_RATIOS).find((k) => PAGE_RATIOS[k]![0] === st.pageW && PAGE_RATIOS[k]![1] === st.pageH) ?? ""}
              onChange={(e) => { const r = PAGE_RATIOS[e.currentTarget.value]; if (r) set({ pageW: r[0], pageH: r[1] }); }}>
              {Object.keys(PAGE_RATIOS).map((k) => <option key={k} value={k}>{k}</option>)}
            </select>
          ))}
          {/* 「每页行数」写进 `.jpwabc` 的 `.Layout` 段，别的格式没有这个段 */}
          {app.docFormat === "jpwabc" && (
            <Row label={t("settings.linesPerPage")}>
              <input id="lay-lines" class="k-input" value={app.getLinesPerPage()} placeholder={t("settings.linesPlaceholder")} onKeyDown={commitOnEnter}
                onChange={(e) => { const v = e.currentTarget.value.trim(); if (v !== app.getLinesPerPage()) app.setLinesPerPage(v); }} />
            </Row>
          )}
          <div class="lay-switches">
            <Switch id="lay-pair" checked={st.pairPages} onChange={(v) => set({ pairPages: v })}>{t("settings.pairPages")}</Switch>
            <Switch id="lay-no-intro" checked={st.noIntro} onChange={(v) => set({ noIntro: v })}>{t("settings.noIntro")}</Switch>
          </div>
        </>
      ) : <PaperRows app={app} engine={isMixed ? "staff" : "jianpu"} />}

      <h3 class="sh-group">{t("ui.layout.sizes")}</h3>
      {!isMixed && item("settings.fontSize", "fontSize", <Num id="lay-font-size" value={st.fontSize} min={6} max={72} step={0.5} onSet={(v) => set({ fontSize: v })} />)}
      {isMixed && item("settings.staffSize", "staffSize",
        <Num id="lay-staff-size" value={size.user.mm} min={3} max={15} step={0.1} placeholder={follow(size.doc.mm, 7)} title={t("settings.staffNote")} onSet={(v) => set({ staffSize: { mm: v } })} onClear={() => app.resetStyleItem("staffSize")} />)}
      {isMixed && item("settings.lyricSize", "lyricSize",
        <Num id="lay-lyric-size" value={size.user.lyricPt} min={5} max={40} step={0.5} placeholder={follow(size.doc.lyricPt, 9.9)} onSet={(v) => set({ staffSize: { lyricPt: v } })} onClear={() => app.resetStyleItem("lyricSize")} />)}
      {isJianpu && item("settings.noteFont", "noteFont", (
        <select id="lay-note-font" class="k-select" value={st.noteFont} onChange={(e) => set({ noteFont: e.currentTarget.value })}>
          <option value="">{t("settings.noteFont.follow")}</option>
          {NOTE_FONTS.map((f) => <option key={f.id} value={f.id}>{t(`settings.noteFont.${f.id}` as MsgKey)}</option>)}
        </select>
      ))}
      {isJianpu && item("settings.chordAccidental", "chordAccidental", (
        <select id="lay-chord-acc" class="k-select" value={st.chordAccidental} onChange={(e) => set({ chordAccidental: e.currentTarget.value as "" | "before" | "after" })}>
          <option value="">{t("settings.chordAccidental.source")}</option>
          <option value="before">{t("settings.chordAccidental.before")}</option>
          <option value="after">{t("settings.chordAccidental.after")}</option>
        </select>
      ))}
      {isMixed && (
        <div class="lay-switches">
          <Switch id="lay-bar-num" checked={!app.mixedHideBarNumber} onChange={(v) => void app.views.setMixedHideBarNumber(!v)}>{t("ui.layout.barNumbers")}</Switch>
        </div>
      )}

      <Fold title={t("role.group")}><HeaderFonts app={app} /></Fold>
      <Fold title={t("ui.layout.colors")}>
        {!isMixed && item("settings.color", "color", color("lay-ink", st.color, (v) => set({ color: v })))}
        {item("settings.bgColor", "bgColor", color("lay-paper-color", st.bgColor, (v) => set({ bgColor: v })))}
      </Fold>
      {anyChanged && (
        <Button id="lay-reset" size="small" onClick={() => {
          const back = app.resetRenderSettings();
          notify({ id: "layout-reset", message: t("ui.layout.resetDone"), timeout: 12_000, actions: [{ label: t("ui.undo"), run: back }] });
        }}>{t("settings.reset")}</Button>
      )}
    </div>
  );
}

/** 纸（谱里写了纸时多一项「跟随文件」）、方向、四边距（mm，留空 = 自动）。简谱档与五线谱 / 混排各记各的 */
function PaperRows({ app, engine }: { app: App; engine: PaperEngine }) {
  watch(app);
  const st = app.style.paperState(engine);
  const changed = app.style.changed("paper");
  const following = !st.userSet && st.doc !== null;
  const page = resolvePaper(st.page);
  const paper = isPaperKey(st.page.paper) ? st.page.paper! : page ? CUSTOM_PAPER : LONG;
  const orientation = page && page.w > page.h ? "landscape" as const : "portrait" as const;
  // 现在这组边距；没写的是排版器自己定，显示「自动」
  const mm = pageMargins(st.page)?.map((v) => Math.round(v / PT_PER_MM)) ?? null;
  const margin = st.page.margin ? pageMargins(st.page) ?? null : null;
  const set = (choice: PaperChoice): void => void app.applyRenderSettings({ paper: { [engine]: choice } });
  const setMargin = (i: number, s: string): void => {
    const v = Number(s);
    // 清掉一边 = 四边都回到自动；原来是自动的，填了一边其余跟着取同一个数，不必四格都填才生效
    if (!s.trim() || !Number.isFinite(v) || v < 0) return set({ paper, orientation, margin: null });
    const next = (mm ?? [v, v, v, v]).map((x, k) => (k === i ? v : x));
    set({ paper, orientation, margin: next.map((x) => Math.round(Math.min(100, x) * PT_PER_MM * 10) / 10) });
  };
  const sides = [t("paper.top"), t("paper.right"), t("paper.bottom"), t("paper.left")];
  return (
    <>
      <Row label={t("paper.paper")} changed={changed} onReset={() => set("follow")}>
        <select id="lay-paper" class="k-select" value={following ? "follow" : paper}
          onChange={(e) => { const v = e.currentTarget.value; set(v === "follow" ? "follow" : { paper: v, orientation: following ? "portrait" : orientation, margin: following ? null : margin }); }}>
          {st.doc && <option value="follow">{t("paper.followFile", { what: describePage(st.doc) })}</option>}
          {paper === CUSTOM_PAPER && !following && <option value={CUSTOM_PAPER}>{describePage(st.page)}</option>}
          {ORIGINAL_PAPERS.map((k) => {
            const wh = PAPER_SIZES[k];
            // 名字里没写尺寸的补上（mm）
            return <option key={k} value={k}>{wh && !k.includes("×") ? `${k}（${Math.round(wh[0] / PT_PER_MM)}×${Math.round(wh[1] / PT_PER_MM)}mm）` : paperName(k)}</option>;
          })}
        </select>
      </Row>
      {!following && paper !== LONG && paper !== CUSTOM_PAPER && (
        <Row label={t("paper.orientation")}>
          <select id="lay-orient" class="k-select" value={orientation} onChange={(e) => set({ paper, orientation: e.currentTarget.value as "portrait" | "landscape", margin })}>
            <option value="portrait">{t("paper.portraitOpt")}</option>
            <option value="landscape">{t("paper.landscapeOpt")}</option>
          </select>
        </Row>
      )}
      {!following && paper !== CUSTOM_PAPER && (
        <div class="k-row lay-margins" role="group" aria-label={t("paper.margins")}>
          <span class="k-row-label">{t("paper.margins")}</span>
          <div>
            {sides.map((s, i) => (
              <label key={s}><span>{s}</span>
                <input class="k-input" type="number" min="0" max="100" value={mm?.[i] ?? ""} placeholder={t("ui.layout.auto")} title={t("paper.marginTitle", { side: s })}
                  onKeyDown={commitOnEnter} onChange={(e) => setMargin(i, e.currentTarget.value)} />
              </label>
            ))}
          </div>
        </div>
      )}
    </>
  );
}

/** 页眉字体下拉里的几支常用字。值是 CSS 字体栈（Mac / Windows 各给一支，缺了由浏览器回退） */
const HEADER_FAMILIES: readonly [MsgKey | null, string][] = [
  ["font.hei", "PingFang SC, Microsoft YaHei, sans-serif"],
  ["font.song", "Songti SC, SimSun, serif"],
  ["font.kai", "Kaiti SC, STKaiti, KaiTi, serif"],
  ["font.fangsong", "STFangsong, FangSong, serif"],
  ["font.weibei", "Weibei SC, STXinwei, serif"],
  ["font.yuan", "Yuanti SC, YouYuan, sans-serif"],
  [null, "Times New Roman, Times, serif"],
];

/** 标题 / 副标题 / 经文 / 词曲作者的字体字号，各版面共用一份 */
function HeaderFonts({ app }: { app: App }) {
  watch(app);
  const st = app.style.headerState();
  return (
    <>
      <p class="k-hint">{t("ui.layout.headerShared")}</p>
      {HEADER_ROLES.map((role) => {
        const doc = st.doc[role], user = st.user[role];
        const family = user?.family ?? "", size = user?.size ?? null;
        const known = !family || HEADER_FAMILIES.some(([, s]) => s === family);
        const set = (f: { family: string | null; size: number | null }): void => app.setHeaderFont(role, f);
        return (
          <Row key={role} label={t(`role.${role}`)} changed={!!family || !!size} onReset={() => set({ family: null, size: null })}>
            <span class="lay-font">
              <select id={`lay-${role}-font`} class="k-select" value={family} onChange={(e) => set({ family: e.currentTarget.value || null, size })}>
                <option value="">{doc?.family ? t("paper.followFile", { what: doc.family.split(",")[0]! }) : t("font.default")}</option>
                {HEADER_FAMILIES.map(([label, stack]) => <option key={stack} value={stack}>{label ? t(label) : "Times"}</option>)}
                {!known && <option value={family}>{family.split(",")[0]}</option>}
              </select>
              <Num id={`lay-${role}-size`} value={size && Math.round(size * 10) / 10} min={6} max={120} placeholder={doc?.size ? String(Math.round(doc.size)) : t("ui.layout.auto")}
                title={t("font.sizeTitle", { fallback: t(doc?.size ? "font.followFile" : "font.factory") })}
                onSet={(v) => set({ family: family || null, size: v })} onClear={() => set({ family: family || null, size: null })} />
            </span>
          </Row>
        );
      })}
    </>
  );
}
