//! Guitar Pro 各版本读出来的**中间结构**：二进制 GP3/4/5（`gp345`）与 XML 的 GP6/7/8（`gpif`）都读成它，
//! 再由 `import` 一处转成 `ScoreDoc`。
//!
//! 只留转写要用的东西，口径统一成：
//! - 弦号从**高音弦**数起（1 = 最细），`GpTrack.tuning[0]` 是 1 弦；音高是 MIDI 号、记**实际发音**；
//! - 品相对变调夹；
//! - 时值 `duration` 是音符种类（1 全音符、2 二分…64 六十四分），附点数另记，连音 `tuplet = (n, m)`：n 个占 m 个的时间；
//! - 推弦曲线 `pos` 在 0–1，`value` 是半音数。

use crate::doc::SlideKind;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpScore {
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub album: String,
    pub words: String,
    pub music: String,
    pub copyright: String,
    pub tab_author: String,
    pub instructions: String,
    pub notices: Vec<String>,
    /// 开头速度（BPM，四分音符）
    pub tempo: f64,
    pub tempo_name: String,
    pub lyrics: Option<GpLyrics>,
    pub bars: Vec<GpMasterBar>,
    pub tracks: Vec<GpTrack>,
}

/// 歌词挂在哪个音轨上，几行各从第几小节起（0 起）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpLyrics {
    pub track: usize,
    pub lines: Vec<(usize, String)>,
}

/// 所有音轨共用的小节头
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpMasterBar {
    pub num: u32,
    pub den: u32,
    /// 调号（升降号数，小调）
    pub key: (i32, bool),
    pub repeat_start: bool,
    /// 反复记号收尾：共奏几遍（GP3/4 记的「再奏几遍」读入时已加 1）
    pub repeat_end: Option<u32>,
    /// 房号：第 k 位是第 k+1 房
    pub alternates: u32,
    pub marker: Option<String>,
    pub double_bar: bool,
    /// 三连音感（摇摆）：0 无、8 八分、16 十六分
    pub triplet_feel: u8,
    /// 跳转记号（segno / coda / D.C. …，GP6+ 才有），MusicXML `<sound>` 的写法
    pub jumps: Vec<GpJump>,
    /// 小节开头另起一行（GP5 的换行标记）
    pub line_break: bool,
    /// 小节开头换速度（GP6+ 的速度自动化）
    pub tempo: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GpJump {
    /// 记号：segno / coda / fine（印在小节开头）
    Mark(&'static str),
    /// 跳转指示：「D.C.」「D.S. al Coda」「To Coda」…（印在小节末）
    Direction(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpTrack {
    pub name: String,
    /// 空弦音高（MIDI），从高音弦排起
    pub tuning: Vec<i32>,
    pub capo: i32,
    pub frets: i32,
    pub percussion: bool,
    /// 画六线谱 / 画五线谱（两样都没设时当两样都画）
    pub show_tab: bool,
    pub show_standard: bool,
    /// 移调乐器（GP6+）：实际 = 记谱 + 这么多半音、八度（与 MusicXML `<transpose>` 同向；吉他记 -1 八度）
    pub transpose_chromatic: i32,
    pub transpose_octave: i32,
    pub bars: Vec<GpBar>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpBar {
    pub voices: Vec<Vec<GpBeat>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpBeat {
    /// 空拍（不占地方的占位，GP 第二声部大多是这个）
    pub empty: bool,
    pub rest: bool,
    pub duration: u32,
    pub dots: u8,
    pub tuplet: Option<(u32, u32)>,
    pub notes: Vec<GpNote>,
    pub text: Option<String>,
    pub chord: Option<GpChord>,
    /// 这一拍起换速度
    pub tempo: Option<f64>,
    /// 扫弦：Some(true) 向上
    pub stroke_up: Option<bool>,
    /// 拨弦方向（上拨 / 下拨记号）：Some(true) 上拨
    pub pick: Option<bool>,
    /// 快速拨弦：8 / 16 / 32
    pub tremolo_picking: Option<u32>,
    /// 摇把曲线（相对半音）
    pub whammy: Option<Vec<(f64, f64)>>,
    pub tap: bool,
    pub slap: bool,
    pub pop: bool,
    pub fade_in: bool,
    pub wide_vibrato: bool,
    /// GP6+ 拍级倚音（GP3–5 的倚音挂在音上，见 `GpNote.grace`）
    pub grace: bool,
    /// 力度（ppp…fff）
    pub dynamic: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpNote {
    pub string: u32,
    /// 不在弦上的音（GP6+ 的钢琴、人声）直接记 MIDI 音高
    pub midi: Option<i32>,
    pub fret: i32,
    /// 延音线连着前一个同弦的音（品照前音）
    pub tie: bool,
    pub dead: bool,
    pub ghost: bool,
    /// 1 重音、2 强重音
    pub accent: u8,
    pub staccato: bool,
    pub let_ring: bool,
    pub palm_mute: bool,
    pub vibrato: bool,
    /// 连到下一个同弦音的击弦 / 勾弦（看品高低定是哪个）
    pub hammer: bool,
    pub slides: Vec<SlideKind>,
    pub bend: Option<Vec<(f64, f64)>>,
    /// 泛音：Some(false) 自然、Some(true) 人工（含点弦、捏、半泛音）
    pub harmonic: Option<bool>,
    pub trill: bool,
    pub tremolo_picking: Option<u32>,
    pub grace: Option<GpGrace>,
    /// 左手指法 0 拇指、1–4 食中无名小；右手 0–4 = p i m a c
    pub left_finger: Option<u8>,
    pub right_finger: Option<u8>,
}

/// 音上的倚音（GP3–5）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpGrace {
    pub fret: i32,
    pub duration: u32,
    /// 0 无、1 滑、2 推、3 击勾
    pub transition: u8,
    pub dead: bool,
}

/// 和弦图
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpChord {
    pub name: String,
    /// 图顶第几品（≤ 1 = 画琴枕）
    pub first_fret: i32,
    /// 各弦的品（从高音弦排起），-1 不弹
    pub frets: Vec<i32>,
    /// 横按：(品, 起弦, 止弦)，弦号从高音弦数起
    pub barres: Vec<(i32, u32, u32)>,
}
