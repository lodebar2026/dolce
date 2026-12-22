// 格式参考：术语速查，加一张张「说明 / 源码 / 画出来的样子」。正文在 `src/help/fmt*.ts`。
import { useEffect, useRef } from "preact/hooks";
import type { App } from "../../editor/app";
import { openExternal } from "../../editor/update";
import { render123ExampleSvg, renderExampleSvg } from "../../help/example";
import { EXAMPLES_123, GLOSSARY_123, INTRO_123, SPEC_123_URL, wrap123, type NotationExample } from "../../help/fmt123";
import { EXAMPLES_123_TEXT_EN, GLOSSARY_123_EN, INTRO_123_EN } from "../../help/fmt123.en";
import { EXAMPLES_JPW, GLOSSARY_JPW, INTRO_JPW, wrapJpw } from "../../help/fmtjpw";
import { EXAMPLES_JPW_TEXT_EN, GLOSSARY_JPW_EN, INTRO_JPW_EN } from "../../help/fmtjpw.en";
import { lang, t } from "../lang";
import { Fold } from "../kit/controls";
import { Rich } from "./rich";

type FormatDoc = "fmt.123" | "fmt.jpwabc";

/** 123 的源码是否自带头部（首行是字段，含中文字段名）；不带就补 `K:` `M:`。 */
const has123Header = (code: string): boolean => /^(?:[A-Za-z]|[\u4e00-\u9fff]+)[:：]/.test(code.trimStart());

const DOCS = {
  "fmt.123": {
    zh: { intro: INTRO_123, glossary: GLOSSARY_123 }, en: { intro: INTRO_123_EN, glossary: GLOSSARY_123_EN },
    examples: EXAMPLES_123, textEn: EXAMPLES_123_TEXT_EN, spec: SPEC_123_URL,
    draw: (app: App, ex: NotationExample) => render123ExampleSvg(app.meta, ex.render || (has123Header(ex.code) ? ex.code : wrap123(ex.code)), { titlePage: ex.titlePage }),
  },
  "fmt.jpwabc": {
    zh: { intro: INTRO_JPW, glossary: GLOSSARY_JPW }, en: { intro: INTRO_JPW_EN, glossary: GLOSSARY_JPW_EN },
    examples: EXAMPLES_JPW, textEn: EXAMPLES_JPW_TEXT_EN, spec: null,
    draw: (app: App, ex: NotationExample) => renderExampleSvg(app.meta, ex.render || (ex.code.trimStart().startsWith(".") ? ex.code : wrapJpw(ex.code)), { titlePage: ex.titlePage }),
  },
} as const;

/** 示例画出来的样子。滚到跟前才画：一篇有几十张 */
function Drawn({ app, id, ex }: { app: App; id: FormatDoc; ex: NotationExample }) {
  const at = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = at.current!;
    const seen = new IntersectionObserver((hits) => {
      if (!hits.some((h) => h.isIntersecting)) return;
      seen.disconnect();
      const svg = DOCS[id].draw(app, ex);
      if (svg) box.replaceChildren(svg);
      else box.hidden = true;
    }, { rootMargin: "300px" });
    seen.observe(box);
    return () => seen.disconnect();
  }, [ex]);
  return <div class="hp-drawn" ref={at} />;
}

export function FormatGuide({ app, id }: { app: App; id: FormatDoc }) {
  const doc = DOCS[id];
  const en = lang.value === "en";
  const { intro, glossary } = en ? doc.en : doc.zh;
  return (
    <>
      <p><Rich text={intro} /></p>
      {doc.spec && <p><button type="button" class="k-link" onClick={() => void openExternal(doc.spec)}>{t("help.spec123")}</button></p>}
      <Fold title={t("help.glossary")}>
        <dl class="hp-gloss">{glossary.map(([term, desc]) => [<dt key={term}><Rich text={term} /></dt>, <dd key={`${term}:`}><Rich text={desc} /></dd>])}</dl>
      </Fold>
      {doc.examples.map((ex, i) => {
        const text = (en && doc.textEn[i]) || ex;
        return (
          <section class="hp-example" key={i}>
            <h3>{text.title}{ex.level !== "常用" && <small>{t("help.level.adv")}</small>}</h3>
            {text.body.map((line) => <p key={line}><Rich text={line} /></p>)}
            <pre>{ex.code}</pre>
            {ex.render !== false && <Drawn app={app} id={id} ex={ex} />}
          </section>
        );
      })}
    </>
  );
}
