//! 演唱顺序、断句、试听时间轴与 MIDI。
//!
//! 输入是格式无关的形状（[`crate::view`] 的 `playdoc` / `playsong` / `phrasedoc` / `phrasesong` 由 `ScoreDoc` 拼好）；
//! 产物里引用输入对象的地方一律回下标，由调用方认回对象。
//!
//! - [`playorder`]：反复、房号、D.C./D.S./Coda、`P:` 段落、逐遍演唱顺序、`.Repeat` → `PlayItem` 序列
//! - [`phrase`]：乐句断点（歌词标点 + 音乐信号 + 重复旋律，DP 选行）
//! - [`applybreaks`]：断句之后的容量补刀、并行、行首行尾收拾、排版模式阶梯、按乐句行分页
//! - [`walk`]：按演唱顺序逐遍走小节（首尾裁切、遍末与往回跳换页），投影档排版与识别歌词对照共用
//! - [`timeline`]：按演唱顺序展开的发声音符、光标锚点、节拍器、拍号调号变化点
//! - [`midi`]：标准 MIDI 文件（format 1）
//!
//! 数值与次序口径：`Math.round` / 稳定排序走 `crate::base::js`，表与集合一律按插入次序（同 JS 的 `Map` / `Set`）；
//! 坏输入（没有和弦的小节取时值、越界取小节）回 `Err`，门面（`src/score/play.ts`）照样抛出。

pub mod applybreaks;
pub mod jppitch;
pub mod midi;
pub mod phrase;
pub mod phraseinput;
pub mod playorder;
pub mod timeline;
pub mod walk;

/// 推不下去的坏输入（门面抛出；消息只给开发者看，界面上不显示）。
#[derive(Debug, Clone, PartialEq)]
pub struct PlayError(pub String);

impl std::fmt::Display for PlayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub type PlayResult<T> = Result<T, PlayError>;

pub(crate) fn err<T>(msg: &str) -> PlayResult<T> {
    Err(PlayError(msg.to_string()))
}
