// 符号库分几组、每组放哪些动作（右键菜单另有一份更短的，见 `menuplan.ts`）。组的次序与哪几组先展开随谱种类，见 `scorekind.ts`。
// 最前面的「常用」是从各组挑出来的，也写在 `scorekind.ts`。
// 加动作时要么放进一组，要么写进 `SEARCH_ONLY` / `NOT_IN_LIBRARY`：单测核对几边合起来就是整张动作表。
import type { MsgKey } from "../../i18n";

export type SymbolGroup = "pitch" | "dur" | "marks" | "text" | "bars" | "meas" | "breaks" | "tab" | "edit";

const ids = (s: string): readonly string[] => s.trim().split(/\s+/);

export const SYMBOL_GROUPS: Readonly<Record<SymbolGroup, { title: MsgKey; ids: readonly string[] }>> = {
  pitch: { title: "menu.pitch", ids: ids("note.digit note.letter chord.add oct.up oct.down step.up step.down semi.up semi.down acc.sharp acc.flat acc.natural grace.toggle voice.set") },
  dur: { title: "va.group.dur", ids: ids("dur.set dur.halve dur.double dur.dot sus.add tuplet.toggle") },
  marks: { title: "menu.marks", ids: ids(`slur.toggle tie.toggle deco.fermata deco.fermataInv deco.accent deco.staccato deco.tenuto deco.marcato
    deco.staccatissimo deco.trill deco.mordent deco.turn ottava.up ottava.down`) },
  text: { title: "sym.dyn", ids: ids("dyn.set wedge.cresc wedge.dim dyn.entry text.entry") },
  bars: { title: "menu.bars", ids: ids("bar.single bar.double bar.final bar.repeatStart bar.repeatEnd volta.1 volta.2 jump.segno jump.coda jump.dc jump.ds jump.fine") },
  meas: { title: "va.group.meas", ids: ids("bar.insert meas.insert meas.append meas.delete meas.key meas.keyReread meas.time meas.tempo meas.clef meas.clefReread") },
  breaks: { title: "menu.breaks", ids: ids("brk.line brk.page brk.lineAll brk.pageAll view.formatMarks") },
  tab: { title: "va.group.tab", ids: ids(`tab.focus tab.stringUp tab.stringDown tech.legato tech.hammer-on tech.pull-off tech.slide tech.bend tech.vibrato
    tech.palm-mute tech.let-ring tech.harmonic tech.dead tech.ghost tech.tap`) },
  edit: { title: "sym.edit", ids: ids(`edit.repeat edit.transpose edit.transcribe move.prev move.next move.measPrev move.measNext span.endPrev span.endNext
    sel.beamGroup nav.gotoMeasure`) },
};

/** 不是符号，工具行上又常驻的：符号库里不摆，搜得到 */
export const SEARCH_ONLY: readonly string[] = ids("lyric.entry chord.entry");

/** 不进符号库的：别处常驻（撤销、模式、问题数），或只有键盘按着才有意义的（移动、选择、输品位） */
export const NOT_IN_LIBRARY: ReadonlySet<string> = new Set(ids(`mode.edit mode.insert edit.undo edit.redo edit.copy edit.cut edit.paste del.back del.forward sel.all
  issue.next issue.prev review.confirm compare.style play.toggle mark.next mark.prev tab.fret tab.noteUp tab.noteDown
  nav.prev nav.next nav.extendPrev nav.extendNext nav.home nav.end nav.measPrev nav.measNext nav.extendMeasPrev nav.extendMeasNext`));
