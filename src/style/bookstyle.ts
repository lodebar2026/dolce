// 书籍样式：一本书「长什么样」的完整参数集——页面/版心、各角色的字体与字号、
// 各处间距。**两条重排路唯一共享的东西**：
//
//   A 路（relayout --mode=text，文字原位替换）  位置来自原件 PageSpec，样式来自这里
//   B 路（rebuild，从 musicxml 数据重排）        位置由排版引擎算，样式也来自这里
//
// 值一律由 私有仓库 `pdflayout/stats.ts` 从原书 `out/pdf-layout.json` 统计**中位数**得来（见 scripts/gen-bookstyle.mjs），
// 不是拍脑袋的常量——「保留原书的字体与间距特征」就落在这里。
//
// 单位约定（**改字段前先看这条**）：
//   - 角色的 `size` 是**字号**（font-size，pt），不是墨迹高。原书只量得到墨迹高，
//     换成字号在生成时做（私有仓库 `pdflayout/stats.ts::inferBookStyle` 的 `inkRatio`，按各角色的样本字实测字体）。
//   - 随字号缩放的量一律存 em（`*Em` 后缀），基准是**音符字号** `roles.note.size`；
//     换字号时版式自动跟随。
//   - 不随字号缩放的量（线宽、点直径、页面尺寸、页边距）存 pt。
//
// **这里只有类型**：缺省值、校验、样本字、样式表读写都在 Rust（`crates/engrave/src/style/bookstyle.rs`、`bookss.rs`），
// Node 脚本经 dolce-wasm 调（门面 `cli/book.ts`）。
import type { AlignMode, FontRef, StyleRole } from "./sheet";

export interface RoleStyle {
  /** 引用 BookStyle.fonts 的键。 */
  font: string;
  /** 字号（font-size，pt）：同类型字形墨迹高的中位数 ÷ 样本字的墨迹占比（见 `crates/engrave/src/style/bookstyle.rs::INK_SAMPLE`）。 */
  size: number;
  /** 基线修正（× size）：PageSpec 的 baselineY 是**字形下缘中位数**、不是真基线，
   *  换字体后拉丁/数字行会整体错半个字。由 `scripts/relayout.mjs --calibrate` 标定一次写回。 */
  baselineAdjust: number;
  align: AlignMode;
  color?: number;
}

/** 间距。命名规则：`*Em` 随字号缩放（基准音符字号 roles.note.size；个别项按歌词字号，见 `style/book.ts`），其余为 pt。
 *  每一项的量法见 docs/实现/成书排版.md 的「书籍样式」一节与私有仓库统计脚本的注释。
 *  **只留排版真正读的量**：原书量到而排版不用的（`ink*` 描边宽、各处到谱行的距离…）只进
 *  `bookstyle-report.md` 作比对，不进这里。样式表里的写法见 `style/keys.ts` 的 `book` 一列。 */
export interface BookMetrics {
  // —— 谱行与行内 ——
  systemGapEm: number; // 谱行净距：上一行末条歌词 baseline → 下一行 noteTop
  noteStepEm: number; // 同一谱行相邻音符的 x 步距（去掉跨小节线那一档）
  /** 相邻歌词字的**间隙** ÷ 歌词字号。排版器只保证歌词不重叠，字距会压到 0；
   *  原书的歌词字之间是有呼吸的，不给这道间隙，一行会挤进三十几个字。 */
  lyricGapEm?: number;
  /** 房号/三连音括线的线宽（pt）与「脚」长 ÷ 音符字号。从原书量的（inventory 的 `bracket` 类）。 */
  bracketWidth?: number;
  bracketFootEm?: number;

  // —— 纵向栅格（减时线；叠层等距见 crates/engrave/src/stack.rs 模块注释）——

  // —— 反复 ——
  repeatDotDiam: number; // pt

  // —— 上下带 ——
  chordToNoteEm: number; // 和弦 baseline → 音符墨迹上缘
  /** 和弦排成纯文本（原书就是一行普通文字，没有 SMuFL 字形）。见 `JianpuStyle.look.chordPlain`。 */
  chordPlain?: boolean;
  /** 升降号写在字母前/后（见 `JianpuStyle.look.accidentalSide`）。 */
  accidentalSide?: "before" | "after";
  /** 临时记号的样子；不给 = `classic`（照原书）。见 `JianpuStyle.look.accidentalStyle`。 */
  accidentalStyle?: "csym" | "classic";
  lyricToLyricEm: number; // 相邻歌词行 baseline 差

  // —— 线与弧 ——
  //
  // 引擎的 slurTieThickness / jpBeamWidth / barlineWidth 是**按 fontSize≈28 调出来的绘制厚度**，
  // 不是原书的描边宽（0.19pt 上下），所以一律存 `*Em`（× 字号）。
  /** 弧的**凸起高度**（× 音符字号）。引擎的弧高公式是按 fontSize≈28 的绝对像素调的，
   *  换成成书的小字号后按比例缩会扁成一条线，所以这里给一个明确的物理目标，
   *  由 style/book.ts::bookJianpuStyle 反算缩放系数。 */
  slurArcEm: number;
  /** 弧顶的**上限**与**下限**，× 音符字号（与 `slurArcEm` 同口径）。
   *  对数公式两头都失控：长跨度一路长高去顶和弦，短跨度塌成一条直线。
   *  原书实测（1205 条，页 40-240）：跨度 0-25pt 的弧高恒为 0.41 × 音符墨迹高
   *  （最短两桶完全相同，说明原书短弧是**定高**的），60-90pt 也才 0.66；
   *  Times 数字墨迹占字号 0.674，折成字号口径是 0.276 / 0.445。
   *  折成简谱尺子的 `arc.max_height` 在 `crates/engrave/src/style/book.rs`。 */
  slurMaxArcEm?: number;
  slurMinArcEm?: number;
  /** 跨度超过「这么多个音符步距」就改画扁平长连音线（两端小钩 + 水平细线，
   *  open-fanqie 的 `slurStyle: auto` 就是这么干的，只是它的阈值约 4 个音符）。
   *  0 = 一律画弧。**手调常量，不从原书量。** */
  slurFlatSpanSteps?: number;
  /** 弧罩住这么多个音符就改画扁平式（与跨度阈值并用，取先满足的那个）。0 = 不看。 */
  slurFlatNotes?: number;
  /** 弧的**宽高比**（跨度 ÷ 弧顶高）超过它就改画扁平式。 */
  slurFlatRatio?: number;
  /** 引擎绘制厚度，× 歌词字号。默认取引擎在 fontSize 28 下的比例，保持它调好的观感。 */
  slurThicknessEm: number;
  barlineWidthEm: number; // × 歌词字号
  finalBarlineWidthEm: number; // × 歌词字号

  /** 弧 / 上方带离叠层顶的空（em），原书量的（高音点上距 / 低音点下距 / 减时线首层距三者的均值）。
   *  → `JianpuStyle.vertical.slurGap`。样式键 `slur-gap`。 */
  stackGapEm: number;
  /** 叠层（八度点、减时线）的空 ÷ 数字墨迹高；不给 = 各引擎同一个缺省。样式键 `stack-gap`。 */
  stackGap?: number;
}

export interface PageMargin {
  /** 装订侧 / 切口侧（mirror 为真时按页奇偶换边）。 */
  inner: number;
  outer: number;
  top: number;
  bottom: number;
}

/** 谱面起排的几个绝对位置（页内 y，pt）。原书整本统一版式，不随内容浮动。
 *  标题块里各行的基线（标题、调号拍号、署名、页眉）直接写在歌本模板的 `row(baseline: …)` 里，不在这里。
 *  样式表里写在 `@flow` 块（`number-baseline` / `first-system-top` …）。 */
export interface TitleBlock {
  /** 曲号基线：半页起排时标题块整体下移的参照。 */
  numberBaseline: number;
  /** 首页第一条谱行的音符墨迹上缘。内容整体按它对齐（见 scripts/rebuild.mjs）。 */
  firstSystemTop: number;
  /** 续页第一条谱行的音符墨迹上缘。 */
  contSystemTop: number;
  /** **半页起排**：上一首的内容墨迹底 → 本首曲号基线的净距（原书 25 处实测中位数）。 */
  midStartGap: number;
  /** 页码基线：谱面下界按它算（页脚不压谱）。 */
  footerBaseline: number;
}

/** 断句与行宽。样式表里断句那组写在 `@break`（与谱式无关，五线谱以后也用），
 *  `verseNumbers` / `maxHorizontalScale` 写在 `@jianpu`。 */
export interface BookLayoutOpts {
  linesPerPage: number;
  phrase: boolean;
  /** 乐句排版的目标行长（小节数）。**0 = 按版心容量折算**（crates/model/src/play `phrase.rs::target_meas_for_cells`），
   *  成书走这个：容量由版心宽 ÷ 音符步距实测（见 scripts/rebuild.mjs），除以本曲「每小节几格」
   *  就是一行该放几小节。给死一个小节数（原来是 4）就得靠「两两并短行」去凑满版心，
   *  而并行只能成对，段里落单的那一行并不进去——377《我宁愿有耶稣》副歌因此排成
   *  12 小节 + 6 小节两行。 */
  phraseTargetMeas: number;
  /** 行长代价的权重。**目标行长按容量折算之后要调小**（0.25）：目标本身已经是版心宽，
   *  行长代价再重就会压过「断在乐句收尾处」，把行末从标点上挪走
   *  （全书实测：行末收标点 94.1% → 81.2%，权重 4 时）。 */
  phraseLenWeight: number;
  /** 断点强度的权重：让「断在长音 + 标点上」压过「各行一样长」。 */
  phraseBreakWeight: number;
  /** **摊匀行长**的权重（`phrase.ts` 跑第二遍 DP 用；0 = 关）。行数由第一遍定，
   *  第二遍把目标改成「本段小节数 ÷ 行数」——原书每行都差不多长，只按容量排会
   *  一行顶格、一行半幅（051《赞美我主君王》12/14/24 格）。 */
  phraseEvenWeight?: number;
  /** 「别把一句话的最后一小截甩到下一行开头」的权重（crates/model/src/play `phrase.rs::head_penalty`；0 = 关）。 */
  phraseTailWeight?: number;
  /** **断句只看内容**（默认开）：与纸张有关的分（行长目标、行数、稀疏/密排）一律不进评分，
   *  版心宽度只剩「超容量是硬约束」这一个作用。见 `score/play.ts::PhraseOptions.contentOnly`
   *  与 `applybreaks.ts::chooseLineLayout` 的模式阶梯。 */
  phraseContentOnly?: boolean;
  /** **平行乐句开头**的加分（0 = 关，默认 6）。一行的头几个音与另一行相同时，把它们各自
   *  排成行首，两行就对齐得上（070 副歌两行、077 的 `13|5565|`、175 的一二行）。
   *  见 `score/play.ts::headFpOf`。 */
  phraseParallelWeight?: number;
  /** **行末收在长音上**的加分（0 = 关，成书 3；编辑器那 15 首的基线不开）。
   *  与 `phraseParallelWeight` 是一对——那条管「下一行从哪儿起」，这条管「本行在哪儿收」。
   *  见 `score/play.ts::PhraseOptions.tailLongWeight`。 */
  phraseTailLongWeight?: number;
  /** **行数多的方案优先**的容差（内容层，与版心无关；0 = 关，成书 4）。
   *  并回去是 B 档 `mergePairsUniform` 的活，而把一行劈开谁也补不回来。
   *  见 `score/play.ts::PhraseOptions.moreRowsSlack`。 */
  phraseMoreRowsSlack?: number;
  /** **纸张当平局裁判**的容差（0 = 关，成书就是 0：版心不影响断句）。
   *  见 `score/play.ts::PhraseOptions.fitSlack`。 */
  phraseFitSlack?: number;
  /** 是否允许在小节中间换行。**默认允许**：原书每行都在小节线上收尾，但那是固定版式的结果——
   *  弱起谱（005《荣耀归与天父》）每句都收在小节中间的长音上，只认小节线就一条乐句断点都找不到，
   *  只能靠容量保险每 6 小节机械切一刀，句子被拦腰截断。phrase 的 DP 本来就给行内断点加罚 6、
   *  只有句号/长音级的强信号才用得上它，交给它判断比在这里一刀切掉更准。
   *  全书实测：行末收在标点上的谱行 60.7% → 89.3%，过短行 9.4% → 7.3%，谱行数 +7%。 */
  phraseMidBreak: boolean;
  /** 允不允许**每 2 句排一行**（模式阶梯的 B 档，`applybreaks.ts::chooseLineLayout`）。
   *  原书绝大多数是一行两句：005《荣耀归与天父》每小节才 3.2 格，一句一行只用得上半幅版心
   *  （13 格 / 容量 27）；而 001《圣哉，圣哉，圣哉》两句 32 格 > 容量 31，那首本来就是一句一行。
   *  关掉 = 一律一句一行（放不下才退到均匀排版）。 */
  phraseMergeShort: boolean;
  /** 歌词段号（行首 `1.` `2.`）：`always` / `never` / `auto`（段数多于 3 才标）。
   *  成书默认 `auto`——原书两三段的谱不标段号，段数多的才标。 */
  verseNumbers: "always" | "never" | "auto";
  maxHorizontalScale: number;
}

/** 目录与索引页的几何（pt，由私有仓库 pdflayout/stats.ts 从原书目录/索引页实测）。排法仍在 `crates/layout/src/book/parts.rs::toc_pages`，
 *  样式表里写在 `@toc`（键表 `style/keys.ts::TOC_KEYS`）。 */
export interface TocRule {
  /** 引导点字符。 */
  leader: string;
  lineGap: number;
  firstBaseline: number;
  left: number;
  right: number;
  /** 首句/笔划索引是两栏，行距比目录紧。 */
  indexColumns: number;
  indexLineGap: number;
  indexFirstBaseline: number;
  /** 页题基线（「目录」「诗题笔划索引」）。 */
  titleBaseline: number;
  /** 分类标题上下的净距（上一条目基线 → 标题基线 / 标题基线 → 下一条目基线），
   *  由私有仓库 pdflayout/stats.ts 从原书目录页实测。缺省时按行距推。 */
  headingGapAbove?: number;
  headingGapBelow?: number;
}

/** 成书样式的**内存形态**：由歌本 `.ss` 算出（`crates/engrave/src/style/bookss.rs::book_style_of`），没有文件形态。 */
export interface BookStyle {
  /** 书的标识（取样式表文件名），出书时写进 DrawList。 */
  id: string;
  page: {
    w: number;
    h: number;
    /** 对开页镜像：奇数页 inner 在左、偶数页在右。 */
    mirror: boolean;
    margin: PageMargin;
  };
  fonts: Record<string, FontRef>;
  roles: Record<StyleRole, RoleStyle>;
  metrics: BookMetrics;
  layout: BookLayoutOpts;
  toc: TocRule;
  titleBlock: TitleBlock;
}
