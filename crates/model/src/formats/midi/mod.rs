//! MIDI 导入（门面 `src/midi/import.ts`）：SMF 读取（[`smf`]）与量化建模（[`import`]，直出 MusicXML 形状的 `ScoreDoc`）。
//!
//! 与 `dolce-model::play::midi`（写出）方向相反。提示与报错只出 `Msg` 键（`midi.*`），文字由门面按界面语言给。

pub mod import;
pub mod smf;
