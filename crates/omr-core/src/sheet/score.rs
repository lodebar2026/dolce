//! 五线谱识别结果模型（整曲）：声部、小节、谱号 / 调号 / 拍号、小节线样式与反复、分行分页、音与记号、歌词、弧。
//! 建 `ScoreDoc`、写 MusicXML 在 `omr-core::todoc::staff`（经唯一写出端 `dolce-model::toxml`）。
use crate::sheet::music::{BarStyle, Clef, Key, Pitch, Time};
use crate::sheet::result::Src;
use crate::text::header::Credit;
use crate::text::lyrics::Syllabic;
use crate::text::words::Jump;
use serde::{Deserialize, Serialize};

/// 一处印出来的谱号 / 调号 / 拍号（有哪样写哪样）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attrs {
    pub clef: Option<Clef>,
    pub key: Option<Key>,
    pub time: Option<Time>,
    /// 谱号属于第几谱表（多谱表的声部；0 / 1 都是第一谱表）。
    #[serde(default)]
    pub staff: u8,
    /// 只对 [`Measure::mid`] 有意义：换在本小节哪一刻（右边第一个音的起拍；右边没有音的是小节末）。
    /// `None` 即小节起头（写在小节内容之前）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onset: Option<u32>,
}

impl Attrs {
    pub fn is_empty(&self) -> bool {
        self.clef.is_none() && self.key.is_none() && self.time.is_none()
    }
}

/// 写出用的时值单位：一个四分音符这么多份。
pub const DIVISIONS: u32 = 24;

/// 拍号 `t` 下一小节多少份。
pub fn measure_divisions(t: Time) -> u32 {
    t.beats as u32 * DIVISIONS * 4 / (t.beat_type as u32).max(1)
}

/// 时值的基本型（不含附点）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NoteType {
    Whole,
    Half,
    Quarter,
    Eighth,
    N16th,
    N32nd,
}

impl NoteType {
    pub fn xml(&self) -> &'static str {
        match self {
            NoteType::Whole => "whole",
            NoteType::Half => "half",
            NoteType::Quarter => "quarter",
            NoteType::Eighth => "eighth",
            NoteType::N16th => "16th",
            NoteType::N32nd => "32nd",
        }
    }
    /// 占多少份（`DIVISIONS` 口径）。
    pub fn divisions(&self) -> u32 {
        match self {
            NoteType::Whole => DIVISIONS * 4,
            NoteType::Half => DIVISIONS * 2,
            NoteType::Quarter => DIVISIONS,
            NoteType::Eighth => DIVISIONS / 2,
            NoteType::N16th => DIVISIONS / 4,
            NoteType::N32nd => DIVISIONS / 8,
        }
    }
    /// 带 `dots` 个附点占多少份。
    pub fn dotted(&self, dots: u8) -> u32 {
        let base = self.divisions();
        (0..dots).fold((base, base), |(sum, last), _| (sum + last / 2, last / 2)).0
    }
}

/// 贴着音的奏法记号。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Art {
    Fermata,
    Staccato,
    /// 断奏楔（▼）。
    Staccatissimo,
    Tenuto,
    Accent,
    /// 装饰音：颤音（tr，`trill-mark`）、波音（带竖杠，`mordent`）、逆波音（不带竖杠的短颤，`inverted-mordent`）。
    Trill,
    Mordent,
    InvertedMordent,
    Arpeggiate,
    /// 换气记号（逗号），记在换气前的那个音上。
    Breath,
    /// 单音震音，带斜线道数（1–4）。
    Tremolo(u8),
    /// 双音震音（两个和弦之间悬着几道杠）的起头 / 收尾那个，带道数（1–4）；两个和弦各占印的时值的一半（`tuplet` 记 2:1、不印括号）。
    TremoloStart(u8),
    TremoloStop(u8),
}

/// 连音：`actual` 个音占 `normal` 个的时值；`start` / `stop` 标这一组的头尾。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tuplet {
    pub actual: u8,
    pub normal: u8,
    pub start: bool,
    pub stop: bool,
}

/// 弧的种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpanKind {
    Slur,
    Tied,
}

/// 弧在这个音上的一端：圆滑线按 `number` 配对（同时开着的几条各用一个号）；延音线记在 `pitch` 那个音上（和弦里连的是哪个音）。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpanMark {
    pub kind: SpanKind,
    pub start: bool,
    pub number: u8,
    /// 画在音的上方（朝上拱）。
    pub above: bool,
    pub pitch: Option<Pitch>,
    /// 这一端落在这个音前面的第几个倚音上（[`Event::graces`] 的下标；`None` 落在音自己上）。
    #[serde(default)]
    pub grace: Option<usize>,
    /// 识别 id 与源框（两端同一个；id 只写在起端）。
    #[serde(default)]
    pub src: Src,
}

/// 松叶的一端。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Wedge {
    Crescendo,
    Diminuendo,
    Stop,
}

/// 房子的一端：第几遍唱（印着「1.3」的是两遍共用）；止端 `closed` 即右端有收口的钩。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ending {
    pub numbers: Vec<u8>,
    pub closed: bool,
}

/// 挂在音上的一个歌词音节：第几行词（1 起，自上而下）、字（印刷段号并在字前：`1.道`、`1 Be`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lyric {
    pub number: u8,
    pub text: String,
    pub syllabic: Syllabic,
    /// 印在谱表上方。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub above: bool,
    #[serde(default)]
    pub src: Src,
}

/// 写在音前面的记号与文字（挂在这个拍点上）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Dir {
    /// 和弦记号（归一后的写法，如 `F#m7/C#`）。
    Harmony(String),
    /// 文字指示；跳转记号另带播放语义。
    Words { text: String, above: bool, jump: Option<Jump> },
    /// 力度（`mf`）。
    Dynamics(String),
    /// 节拍器：每分钟多少个 `unit`（拍单位）；`circa` 即印着 `c.`。
    Metronome { per_minute: u32, upto: Option<u32>, circa: bool, unit: NoteType, paren: bool },
    /// 排练号（照谱面连括号记，如 `【A】`）。
    Rehearsal(String),
    /// 𝄋 / ⊕ 字形（跳转的落点）。
    Segno,
    Coda,
    /// 松叶的起端 / 止端。
    Wedge(Wedge),
    /// 八度线的起端：实际音高比记谱高几个八度（8va 是 1、8vb 是 −1）；止端为 None。
    Octave(Option<i8>),
}

/// 挂在拍点上的一条记号 / 文字，带识别出处（文字指示、节拍器、力度有识别 id；和弦记号、松叶只有框或什么都没有）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub dir: Dir,
    #[serde(default)]
    pub src: Src,
    /// 落在所挂的这个音起拍之后这么多 divisions（大谱表的松叶起在另一行谱的拍点上、本行那时没有音）。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub late: u32,
}

impl From<Dir> for Placed {
    fn from(dir: Dir) -> Self {
        Placed { dir, src: Src::default(), late: 0 }
    }
}

/// 一个落选候选（换候选用）：改成什么、花费（越小越像；与满拍裁决同一把尺子）。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventAlt {
    pub choice: Choice,
    pub cost: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Choice {
    /// 改成这个时值（音符种类 + 附点数；实心 / 空心随种类走）。
    Duration { ntype: NoteType, dots: u8 },
    /// 删掉（不是音 / 不是休止）。
    Drop,
}

/// 和弦里一个音（或休止）的识别出处：哪个音高（休止为 None）、识别 id、源框。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeadSrc {
    pub pitch: Option<Pitch>,
    pub src: Src,
}

/// 六线谱上的一个品位：第几弦（1 = 高音弦）、第几品（相对变调夹），配上的音。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabFret {
    pub pitch: Pitch,
    pub string: u8,
    /// 死音的品位印的是「X」，由音高与推出的调弦补算。
    pub fret: u8,
    /// 死音（闷音）。
    #[serde(default)]
    pub dead: bool,
}

/// 一个事件：和弦（`pitches` 自低到高；单音也是）或休止（`pitches` 为空）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub pitches: Vec<Pitch>,
    pub ntype: NoteType,
    pub dots: u8,
    /// 符干朝上 / 朝下；没有干（全音符、休止）为 None。
    pub stem_up: Option<bool>,
    /// 在小节里的起拍时刻（份）与声部（1 / 2；一行谱至多两个声部，共用的元素记在声部 1）。
    pub onset: u32,
    pub voice: u8,
    /// 第几谱表（1 起；钢琴大谱表的左手是 2）。
    #[serde(default)]
    pub staff: u8,
    pub arts: Vec<Art>,
    pub tuplet: Option<Tuplet>,
    #[serde(default)]
    pub lyrics: Vec<Lyric>,
    #[serde(default)]
    pub pre: Vec<Placed>,
    /// 写在音后面的记号（松叶收在小节末、后面没有音可挂的止端）。
    #[serde(default)]
    pub post: Vec<Placed>,
    /// 弧的各端（圆滑线、延音线）。
    #[serde(default)]
    pub spans: Vec<SpanMark>,
    /// 谱面上明印的临时记号（哪个音、升 1 / 降 −1 / 还原 0），写成 `<accidental>`。
    #[serde(default)]
    pub shown: Vec<(Pitch, i8)>,
    /// 倚音上明印的临时记号（同 `shown`，各倚音合一张）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grace_shown: Vec<(Pitch, i8)>,
    /// 印成叉形头（×）的音，写成 `<notehead>x</notehead>`。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cross: Vec<Pitch>,
    /// 各音（休止一条）的识别 id 与源框；写出时 `<note id>` 按音高从这里取。
    #[serde(default)]
    pub src: Vec<HeadSrc>,
    /// 落选候选（花费从小到大）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alts: Vec<EventAlt>,
    /// 挂在前面的倚音（自左而右；每个是一个小音符或倚音和弦的各音；写出成带斜杠的小音符）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graces: Vec<Vec<Pitch>>,
    /// 倚音与主音之间连着一条弧（从第一个倚音到主音）。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grace_slur: bool,
    /// 六线谱上与这个和弦同一列的品位（`pitch` 是配上的那个音）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frets: Vec<TabFret>,
    /// 杠组号（整曲内唯一；同一条杠连着的音同号，写出时同一声部里挨着的同号音连成一组 `<beam>`）。0 = 不在杠上。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub beam: u32,
}

impl Event {
    pub fn new(pitches: Vec<Pitch>, ntype: NoteType, dots: u8, stem_up: Option<bool>) -> Self {
        Event { pitches, ntype, dots, stem_up, onset: 0, voice: 1, staff: 1, arts: Vec::new(), tuplet: None, lyrics: Vec::new(), pre: Vec::new(), post: Vec::new(), spans: Vec::new(), shown: Vec::new(), grace_shown: Vec::new(), cross: Vec::new(), src: Vec::new(), alts: Vec::new(), graces: Vec::new(), grace_slur: false, frets: Vec::new(), beam: 0 }
    }

    /// 这个音（休止为 None）的识别出处。
    pub fn src_of(&self, pitch: Option<&Pitch>) -> Src {
        self.src.iter().find(|h| h.pitch.as_ref() == pitch).or_else(|| self.src.first().filter(|_| pitch.is_none())).map_or(Src::default(), |h| h.src)
    }

    pub fn divisions(&self) -> u32 {
        let d = self.ntype.dotted(self.dots);
        self.tuplet.map_or(d, |t| d * t.normal as u32 / (t.actual as u32).max(1))
    }
}

/// 一个小节（一个声部的）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    /// 小节起头印的。
    pub attrs: Attrs,
    /// 其余谱表在小节起头印的谱号（多谱表的声部；`staff` 记第几谱表）。
    #[serde(default)]
    pub staff_attrs: Vec<Attrs>,
    /// 小节中途换的（按谱面次序；`staff` 记第几谱表，`onset` 记换在哪一刻）。
    pub mid: Vec<Attrs>,
    /// 音与休止（各带起拍时刻与声部）。
    pub events: Vec<Event>,
    /// 右小节线；`None` 即普通单线。
    pub right: Option<BarStyle>,
    /// 右线左侧有反复点（反复结束）。
    pub repeat_end: bool,
    /// 左线右侧有反复点（反复开始）。
    pub repeat_start: bool,
    pub new_system: bool,
    pub new_page: bool,
    /// 上一行行末没印右线、这一小节是跨行劈开的后半截（MusicXML `implicit`；判分时上一行行末那条线不计）。
    pub implicit: bool,
    /// 房子从这一小节的左线起 / 到这一小节的右线止。
    #[serde(default)]
    pub ending_start: Option<Ending>,
    #[serde(default)]
    pub ending_stop: Option<Ending>,
    /// 谱面上印成一个多小节休止的起始小节：连自己共几小节（后面那几个整小节休止是拼接时展开的；写成 `measure-style/multiple-rest`）。普通小节为 0。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub multi_rest: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub measures: Vec<Measure>,
    /// 谱表数（钢琴大谱表 2；0 / 1 都是单谱表）。
    #[serde(default)]
    pub staves: u8,
    /// 声部名（谱表左边印的、或分谱合订里各份页眉上的乐器名）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// 弦乐器（谱表下挂着六线谱的声部）：调弦，高音弦在前、实际音高。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuning: Option<Vec<Pitch>>,
    /// 分谱合订里这一份自己的页眉（这一组首页印的，去掉乐器名那条）；`Some` 即这个声部是合订里单独的一份，写出时另成一份谱（[`Score::part_scores`]）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits: Option<Vec<Credit>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub title: Option<String>,
    /// 第一页的页眉各条（字号是点）。
    #[serde(default)]
    pub credits: Vec<Credit>,
    pub parts: Vec<Part>,
    /// 原谱的版面（照原图分行分页排要它；写出成 `<defaults>` 与各系统首小节的 `<print>`）。分谱合订、量不出谱表高的没有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<SourceLayout>,
}

/// 原谱的版面，长度一律是 MusicXML 的 tenths（谱表高 40）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SourceLayout {
    /// 谱表高（毫米；`<scaling>` 的 40 tenths）。
    pub staff_mm: f64,
    /// 纸（首页）。
    pub page_w: f64,
    pub page_h: f64,
    /// 页边距：左、右、上、下。
    pub margins: [f64; 4],
    /// 各系统，与各声部「行首小节」（首小节与 `new_system` / `new_page` 的小节）逐个对应。
    pub systems: Vec<SourceSystem>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SourceSystem {
    /// 系统左右缩进（离页边距）。
    pub left: f64,
    pub right: f64,
    /// 离上一系统底的距离；页首系统是离上边距的距离（`top-system-distance`）。
    pub distance: f64,
    pub page_top: bool,
    /// 各谱表离上一谱表（按声部、谱表号自上而下叠的次序）的距离：(声部, 谱表号 1 起, 距离)。每个系统的第一个谱表不记。
    pub staves: Vec<(usize, u8, f64)>,
}

impl Score {
    /// 分谱合订拆成的各份（声部名或「声部 n」、只含这一个声部的谱，页眉换成这一份自己的）。不是合订的回空。
    pub fn part_scores(&self) -> Vec<(String, Score)> {
        self.parts
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let credits = p.credits.clone()?;
                let title = credits.iter().find(|c| c.kind == Some(crate::text::header::CreditType::Title)).map(|c| c.text.trim().to_string()).filter(|t| !t.is_empty()).or_else(|| self.title.clone());
                let name = p.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("声部{}", i + 1));
                Some((name, Score { title, credits, parts: vec![Part { credits: None, ..p.clone() }], layout: None }))
            })
            .collect()
    }
}
