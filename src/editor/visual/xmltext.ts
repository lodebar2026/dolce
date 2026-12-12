// 可视化编辑里文字条目的小工具：原文里 XML 实体的转义与反转义（MusicXML / 页眉字段原文），谱面元素里的 `<text>`。

const XML_ENT: Record<string, string> = { "&amp;": "&", "&lt;": "<", "&gt;": ">", "&quot;": '"', "&apos;": "'" };
export function unescapeXml(s: string): string {
  return s.replace(/&(amp|lt|gt|quot|apos);|&#(\d+);|&#x([0-9a-f]+);/gi, (m, _n, dec, hex) =>
    dec ? String.fromCodePoint(Number(dec)) : hex ? String.fromCodePoint(parseInt(hex, 16)) : XML_ENT[m] ?? m);
}
export function escapeXml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

/** 元素里的 `<text>`：简谱那一路是一个 `<g>` 里收着字，五线谱的歌词字本身就是 `<text>`。 */
export function textsOf(el: Element): SVGTextElement[] {
  return el instanceof SVGTextElement ? [el] : [...el.querySelectorAll("text")];
}
