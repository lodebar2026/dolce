// 应用能打开的文件类型。**规则只在这里写一次**——以前散在四处（app.ts 的 FANQIE_EXT_RE、
// main.ts 的 RECOG_EXT_RE、拖放分支里的内联正则、文件对话框的 accept 串），
// 而且已经不一致：浏览器拖放分支根本不做白名单，Tauri 分支做。

/** 文本谱（番茄 / 诗歌本）。保存用 `.jps`（`formats.ts::defaultExt`），其余只为打开旧文件。`.txt` 太泛，进来后还要靠 sniffDialect 二次确认。 */
export const FANQIE_EXT = ["jps", "pu", "fq", "txt"] as const;
/** 123 格式（简谱主格式，ABC 方言）。UTF-8，一首一文件。 */
export const J123_EXT = ["123"] as const;
/** jianpu-ly 的输入文本。**扩展名是它自己 `--export-jly` 写出来的**（上游 README 命令行选项），
 *  也是判"这是不是 jianpu-ly"的**唯一决定性依据** —— 它的输入里没有版本行 / 签名 / 必需项，
 *  内容嗅探只能是特征猜测，所以不做（详见 `jly/fromjly.ts` 文件头）。 */
export const JLY_EXT = ["jly"] as const;
/** Muse 曲谱软件的 `.jcx`（ABC 方言，`%MUSE2` 是 GBK、`%MUSE3` 是 UTF-8，见 `common/jcx.ts`）。 */
export const JCX_EXT = ["jcx"] as const;
/** 标准 MIDI 文件：打开时量化成谱（`editor/midi-import.ts`），不走 `importBytes`。 */
export const MIDI_EXT = ["mid", "midi"] as const;
/** Guitar Pro（GP3/4/5 二进制、GP6 `.gpx`、GP7/8 `.gp`，Rust 按文件头认）：打开时转成谱（`editor/gp-import.ts`），不走 `importBytes`。 */
export const GP_EXT = ["gp", "gpx", "gp5", "gp4", "gp3"] as const;
/** 识别项目（原图 + 识别结果 + 在改的原文，`editor/omrproject.ts`）。 */
export const PROJECT_EXT = ["dolce"] as const;
/** 乐谱文档（编辑器直接打开的）。 */
export const DOC_EXT = [
  "jpwabc", ...J123_EXT, ...JLY_EXT, ...FANQIE_EXT, "xml", "musicxml", "abc", ...JCX_EXT, ...MIDI_EXT, ...GP_EXT, ...PROJECT_EXT,
] as const;
// **以前这里有个 `CONVERTED_EXT`**：`.xml`/`.musicxml`/`.abc` 导入后要强制另存为别的格式，
// 所以不记文件路径。现在五种源格式都原生打开、存回原格式，这个概念没有了。

/** 走 OMR 识别的图片 / PDF。 */
export const IMAGE_EXT = ["png", "jpg", "jpeg", "webp", "bmp", "gif", "pdf"] as const;

const re = (exts: readonly string[]): RegExp => new RegExp(`\\.(${exts.join("|")})$`, "i");

export const isFanqieFile = (name: string): boolean => re(FANQIE_EXT).test(name);
export const is123File = (name: string): boolean => re(J123_EXT).test(name);
export const isJcxFile = (name: string): boolean => re(JCX_EXT).test(name);
export const isJlyFile = (name: string): boolean => re(JLY_EXT).test(name);
export const isDocFile = (name: string): boolean => re(DOC_EXT).test(name);
export const isImageFile = (name: string): boolean => re(IMAGE_EXT).test(name);
export const isProjectFile = (name: string): boolean => re(PROJECT_EXT).test(name);
export const isMidiFile = (name: string): boolean => re(MIDI_EXT).test(name);
export const isGpFile = (name: string): boolean => re(GP_EXT).test(name);
/** 打开时先转成谱、不按原格式存回的（MIDI、Guitar Pro）：走 `App.openConverted` */
export const isConvertedFile = (name: string): boolean => isMidiFile(name) || isGpFile(name);

/** 几份原图按文件名排页序：数字按数值比（1、2、10，不是 1、10、2），不分大小写。路径也可直接比（同一目录下拖、选进来的）。 */
export const byFileName = (a: string, b: string): number => a.localeCompare(b, "zh", { numeric: true, sensitivity: "base" });

/** `<input type=file accept>` 用的串。 */
export const acceptAttr = (exts: readonly string[]): string => exts.map((e) => `.${e}`).join(",");

/** 图片选择框的 accept（MIME + 扩展名双保险：部分浏览器只认其一）。 */
export const IMAGE_ACCEPT =
  "image/png,image/jpeg,image/webp,image/bmp,image/gif,application/pdf,.pdf";
