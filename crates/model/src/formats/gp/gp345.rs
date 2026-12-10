//! 二进制 Guitar Pro 3 / 4 / 5（`.gp3` `.gp4` `.gp5`）→ [`GpScore`]。
//!
//! 整份文件是一条顺序流，各版本在同一骨架上增减字段：
//!
//! 版本串 → 曲目信息 →（GP4+）歌词 →（GP5）主效果器、页面设置 → 速度、调号 → 64 个 MIDI 通道
//! →（GP5）19 个跳转记号的小节号 → 小节数、音轨数 → 各小节头 → 各音轨 → 逐小节逐音轨的拍。
//!
//! 每一拍、每个音前面都有一个标志字节，后面跟哪些字段全看标志位，所以字段的**先后与位宽**就是格式本身，
//! 下面逐函数照写，版本差异就地用 `self.ver` 分。播放用的数据（RSE 音色、均衡器、混音表的音量声像）
//! 只读过不留；转写不用的效果（淡入、颤音条细节以外）也只读过。
//!
//! 几处容易读错的：
//! - GP5 小节头之间隔一个空字节（第一个之前没有），没有房号时房号字节的位置也留一个空字节；
//! - GP5 第一条音轨前、以及 5.00 版每条音轨前，各有一个空字节；音轨之后 5.00 空两字节、5.10 空一字节；
//! - GP5 每小节两个声部，小节末一个换行标志字节；GP3/4 只有一个声部；
//! - 扫弦方向两个字节 GP3/4 先「下」后「上」，GP5 反过来；
//! - 推弦 / 摇把曲线的位置以 60 为满、幅度以 100 为一个全音（50 为半音）；
//! - GP3/4 的反复次数记「再奏几遍」，GP5 记「共奏几遍」。

use super::io::{Eof, Reader, R};
use super::song::*;
use crate::doc::SlideKind;

/// 文件头的版本串：`FICHIER GUITAR PRO v5.10` → 510
pub fn version_of(data: &[u8]) -> Option<u32> {
    let len = *data.first()? as usize;
    let s = std::str::from_utf8(data.get(1..1 + len.min(30))?).ok()?;
    let rest = s.strip_prefix("FICHIER GUITAR PRO ")?;
    let v = rest.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let (major, minor) = v.split_once('.')?;
    let major: u32 = major.parse().ok()?;
    let minor: u32 = minor.get(..2)?.parse().ok()?;
    (3..=5).contains(&major).then_some(major * 100 + minor)
}

/// 读整份文件。读过头（截断、不是这几个版本）回 `Err`
pub fn read_gp345(data: &[u8]) -> R<GpScore> {
    let ver = version_of(data).ok_or(Eof)?;
    let mut p = P { r: Reader::new(data), ver, pending_harmonic: None };
    p.r.skip(31)?;
    p.song()
}

struct P<'a> {
    r: Reader<'a>,
    ver: u32,
    /// GP3 整拍泛音（拍效果在音之前读到），读这一拍的音时补上
    pending_harmonic: Option<bool>,
}

/// 混音表里带的速度变化
struct Mix {
    tempo: Option<f64>,
}

impl P<'_> {
    fn gp5(&self) -> bool {
        self.ver >= 500
    }

    fn song(&mut self) -> R<GpScore> {
        let mut s = GpScore::default();
        self.info(&mut s)?;
        let mut triplet_feel = 0;
        if !self.gp5() && self.r.bool()? {
            triplet_feel = 8;
        }
        if self.ver >= 400 {
            s.lyrics = Some(self.lyrics()?);
        }
        if self.ver > 500 {
            // 主效果器：音量、一个未知整数、11 段均衡
            self.r.skip(4 + 4 + 11)?;
        }
        if self.gp5() {
            self.page_setup()?;
            s.tempo_name = self.r.int_byte_size_string()?;
        }
        s.tempo = self.r.i32()? as f64;
        if self.ver > 500 {
            self.r.bool()?; // 不显示速度
        }
        let key = self.r.i8()? as i32;
        self.r.skip(3)?;
        if self.ver >= 400 {
            self.r.skip(1)?; // 八度
        }
        self.r.skip(64 * 12)?; // MIDI 通道表
        let mut directions = [-1i32; 19];
        if self.gp5() {
            for d in &mut directions {
                *d = self.r.i16()? as i32;
            }
            self.r.skip(4)?; // 混响
        }
        let bar_count = self.r.i32()?;
        let track_count = self.r.i32()?;
        if !(0..=10000).contains(&bar_count) || !(1..=128).contains(&track_count) {
            return Err(Eof);
        }
        let mut prev: Option<GpMasterBar> = None;
        for i in 0..bar_count as usize {
            let mut b = self.master_bar(i, prev.as_ref(), key)?;
            if triplet_feel != 0 {
                b.triplet_feel = triplet_feel;
            }
            prev = Some(b.clone());
            s.bars.push(b);
        }
        apply_directions(&mut s.bars, &directions);
        for i in 0..track_count as usize {
            let t = self.track(i)?;
            s.tracks.push(t);
        }
        if self.gp5() {
            self.r.skip(if self.ver == 500 { 2 } else { 1 })?;
        }
        for bi in 0..s.bars.len() {
            for ti in 0..s.tracks.len() {
                let n_strings = s.tracks[ti].tuning.len();
                let (bar, mix, line_break) = self.bar(n_strings)?;
                if line_break {
                    s.bars[bi].line_break = true;
                }
                let _ = mix;
                s.tracks[ti].bars.push(bar);
            }
        }
        Ok(s)
    }

    fn info(&mut self, s: &mut GpScore) -> R<()> {
        s.title = self.r.int_byte_size_string()?;
        s.subtitle = self.r.int_byte_size_string()?;
        s.artist = self.r.int_byte_size_string()?;
        s.album = self.r.int_byte_size_string()?;
        if self.gp5() {
            s.words = self.r.int_byte_size_string()?;
            s.music = self.r.int_byte_size_string()?;
        } else {
            // GP3/4 只有一个「作者」，记作曲
            s.music = self.r.int_byte_size_string()?;
        }
        s.copyright = self.r.int_byte_size_string()?;
        s.tab_author = self.r.int_byte_size_string()?;
        s.instructions = self.r.int_byte_size_string()?;
        let n = self.r.i32()?;
        if !(0..=1000).contains(&n) {
            return Err(Eof);
        }
        for _ in 0..n {
            s.notices.push(self.r.int_byte_size_string()?);
        }
        Ok(())
    }

    fn lyrics(&mut self) -> R<GpLyrics> {
        let track = self.r.i32()?;
        let mut lines = vec![];
        for _ in 0..5 {
            let start = self.r.i32()?;
            let text = self.r.int_size_string()?;
            if !text.trim().is_empty() {
                lines.push(((start.max(1) - 1) as usize, text));
            }
        }
        Ok(GpLyrics { track: (track.max(1) - 1) as usize, lines })
    }

    /// 页面设置：纸张、边距、比例、页眉页脚开关与 10 条页眉页脚模板（只读过）
    fn page_setup(&mut self) -> R<()> {
        self.r.skip(30)?;
        for _ in 0..10 {
            self.r.int_byte_size_string()?;
        }
        Ok(())
    }

    fn master_bar(&mut self, index: usize, prev: Option<&GpMasterBar>, song_key: i32) -> R<GpMasterBar> {
        if self.gp5() && index > 0 {
            self.r.skip(1)?;
        }
        let flags = self.r.u8()?;
        let mut b = GpMasterBar {
            num: prev.map_or(4, |p| p.num),
            den: prev.map_or(4, |p| p.den),
            key: prev.map_or((song_key, false), |p| p.key),
            triplet_feel: 0,
            ..GpMasterBar::default()
        };
        if flags & 0x01 != 0 {
            b.num = self.r.i8()?.max(1) as u32;
        }
        if flags & 0x02 != 0 {
            b.den = self.r.i8()?.max(1) as u32;
        }
        b.repeat_start = flags & 0x04 != 0;
        if flags & 0x08 != 0 {
            let n = self.r.i8()?.max(0) as u32;
            b.repeat_end = Some(if self.gp5() { n.max(2) } else { n + 1 });
        }
        if !self.gp5() && flags & 0x10 != 0 {
            // GP3/4 记的是这一房的房号
            let n = self.r.u8()? as u32;
            b.alternates = if (1..=31).contains(&n) { 1 << (n - 1) } else { 0 };
        }
        if flags & 0x20 != 0 {
            b.marker = Some(self.r.int_byte_size_string()?);
            self.r.skip(4)?; // 颜色
        }
        if flags & 0x40 != 0 {
            let k = self.r.i8()? as i32;
            let minor = self.r.i8()? != 0;
            b.key = (k, minor);
        }
        if self.gp5() {
            if flags & 0x10 != 0 {
                b.alternates = self.r.u8()? as u32;
            }
            if flags & 0x03 != 0 {
                self.r.skip(4)?; // 符杠分组
            }
            if flags & 0x10 == 0 {
                self.r.skip(1)?;
            }
            b.triplet_feel = match self.r.u8()? {
                1 => 8,
                2 => 16,
                _ => 0,
            };
        }
        b.double_bar = flags & 0x80 != 0;
        Ok(b)
    }

    fn track(&mut self, index: usize) -> R<GpTrack> {
        if self.gp5() && (index == 0 || self.ver == 500) {
            self.r.skip(1)?;
        }
        let flags = self.r.u8()?;
        let mut t = GpTrack { percussion: flags & 0x01 != 0, show_tab: true, show_standard: true, ..GpTrack::default() };
        t.name = self.r.byte_size_string(40)?;
        let n = self.r.i32()?;
        if !(1..=7).contains(&n) {
            return Err(Eof);
        }
        for i in 0..7 {
            let v = self.r.i32()?;
            if i < n {
                t.tuning.push(v);
            }
        }
        self.r.skip(4)?; // 端口
        let channel = self.r.i32()?;
        if channel == 10 {
            t.percussion = true;
        }
        self.r.skip(4)?; // 效果通道
        t.frets = self.r.i32()?;
        t.capo = self.r.i32()?.max(0);
        self.r.skip(4)?; // 颜色
        if self.gp5() {
            let f2 = self.r.i16()?;
            t.show_tab = f2 & 0x0001 != 0;
            t.show_standard = f2 & 0x0002 != 0;
            if !t.show_tab && !t.show_standard {
                t.show_tab = true;
                t.show_standard = true;
            }
            self.r.skip(1 + 1)?; // 自动重音、MIDI 音色库
            // RSE：人性化 1、未知 3 个整数、未知 12 字节、音色 4 个整数（5.00 末项是短整数 + 1 空字节）
            self.r.skip(1 + 12 + 12)?;
            self.r.skip(if self.ver == 500 { 4 * 3 + 2 + 1 } else { 4 * 4 })?;
            if self.ver > 500 {
                self.r.skip(4)?; // 3 段均衡 + 增益
                self.r.int_byte_size_string()?; // 效果名
                self.r.int_byte_size_string()?; // 效果类别
            }
        }
        Ok(t)
    }

    /// 一条音轨的一小节。回（拍，混音表速度，GP5 换行标志）
    fn bar(&mut self, n_strings: usize) -> R<(GpBar, Mix, bool)> {
        let voices = if self.gp5() { 2 } else { 1 };
        let mut bar = GpBar::default();
        let mut mix = Mix { tempo: None };
        for _ in 0..voices {
            let n = self.r.i32()?;
            if !(0..=1024).contains(&n) {
                return Err(Eof);
            }
            let mut beats = vec![];
            for _ in 0..n {
                let b = self.beat(n_strings, &mut mix)?;
                beats.push(b);
            }
            bar.voices.push(beats);
        }
        // 换行标志：文件最后一小节没有这个字节
        let line_break = self.gp5() && self.r.remaining() > 0 && self.r.u8()? == 1;
        Ok((bar, mix, line_break))
    }

    fn beat(&mut self, n_strings: usize, mix: &mut Mix) -> R<GpBeat> {
        let flags = self.r.u8()?;
        let mut b = GpBeat::default();
        self.pending_harmonic = None;
        if flags & 0x40 != 0 {
            match self.r.u8()? {
                0 => b.empty = true,
                2 => b.rest = true,
                _ => {}
            }
        }
        let d = self.r.i8()?;
        b.duration = 1u32 << ((d as i32 + 2).clamp(0, 7));
        b.dots = (flags & 0x01 != 0) as u8;
        if flags & 0x20 != 0 {
            b.tuplet = tuplet_of(self.r.i32()?);
        }
        if flags & 0x02 != 0 {
            b.chord = Some(self.chord(n_strings)?);
        }
        if flags & 0x04 != 0 {
            b.text = Some(self.r.int_byte_size_string()?);
        }
        if flags & 0x08 != 0 {
            self.beat_effects(&mut b)?;
        }
        if flags & 0x10 != 0 {
            let m = self.mix_table()?;
            if m.tempo.is_some() {
                b.tempo = m.tempo;
                mix.tempo = m.tempo;
            }
        }
        let strings = self.r.u8()?;
        for s in 1..=7u32 {
            if s as usize <= n_strings && strings & (1 << (7 - s)) != 0 {
                let n = self.note(s, &mut b)?;
                b.notes.push(n);
            }
        }
        if self.gp5() {
            let f2 = self.r.i16()?;
            if f2 & 0x0800 != 0 {
                self.r.skip(1)?;
            }
        }
        if b.notes.is_empty() && !b.empty {
            b.rest = true;
        }
        Ok(b)
    }

    fn beat_effects(&mut self, b: &mut GpBeat) -> R<()> {
        if self.ver < 400 {
            let f = self.r.u8()?;
            b.wide_vibrato = f & 0x03 != 0;
            b.fade_in = f & 0x10 != 0;
            if f & 0x20 != 0 {
                match self.r.u8()? {
                    0 => {
                        let v = self.r.i32()? as f64 / 50.0;
                        b.whammy = Some(vec![(0.0, 0.0), (0.5, v), (1.0, 0.0)]);
                    }
                    k => {
                        self.r.skip(4)?;
                        set_slap(b, k as i8);
                    }
                }
            }
            if f & 0x40 != 0 {
                self.stroke(b)?;
            }
            // 0x04 / 0x08：整拍自然 / 人工泛音。音还没读，读音时补到各音上
            if f & 0x0c != 0 {
                self.pending_harmonic = Some(f & 0x08 != 0);
            }
            return Ok(());
        }
        let f1 = self.r.u8()?;
        let f2 = self.r.u8()?;
        b.wide_vibrato = f1 & 0x02 != 0;
        b.fade_in = f1 & 0x10 != 0;
        if f1 & 0x20 != 0 {
            let k = self.r.i8()?;
            set_slap(b, k);
        }
        if f2 & 0x04 != 0 {
            b.whammy = Some(self.bend()?);
        }
        if f1 & 0x40 != 0 {
            self.stroke(b)?;
        }
        // f2 0x01 是轮扫（只有标志），0x02 后跟拨弦方向：1 上拨、2 下拨
        if f2 & 0x02 != 0 {
            b.pick = match self.r.i8()? {
                1 => Some(true),
                2 => Some(false),
                _ => None,
            };
        }
        Ok(())
    }

    fn stroke(&mut self, b: &mut GpBeat) -> R<()> {
        let first = self.r.i8()?;
        let second = self.r.i8()?;
        // GP3/4：先下后上；GP5 反过来
        let (down, up) = if self.gp5() { (second, first) } else { (first, second) };
        b.stroke_up = if up > 0 {
            Some(true)
        } else if down > 0 {
            Some(false)
        } else {
            None
        };
        Ok(())
    }

    /// 推弦 / 摇把曲线：类型、幅度、点数，每点（位置 0–60、幅度 100 = 全音、颤音）
    fn bend(&mut self) -> R<Vec<(f64, f64)>> {
        self.r.skip(1 + 4)?;
        let n = self.r.i32()?;
        if !(0..=64).contains(&n) {
            return Err(Eof);
        }
        let mut pts = vec![];
        for _ in 0..n {
            let pos = self.r.i32()? as f64 / 60.0;
            let v = self.r.i32()? as f64 / 50.0;
            self.r.skip(1)?;
            pts.push((pos.clamp(0.0, 1.0), v));
        }
        Ok(pts)
    }

    fn mix_table(&mut self) -> R<Mix> {
        self.r.skip(1)?; // 音色
        if self.gp5() {
            self.r.skip(16)?; // RSE 音色（5.00 是 15 字节 + 1 空字节，总数相同）
        }
        let mut vals = [0i8; 6]; // 音量、声像、合唱、混响、相位、颤音
        for v in &mut vals {
            *v = self.r.i8()?;
        }
        if self.gp5() {
            self.r.int_byte_size_string()?; // 速度名
        }
        let tempo = self.r.i32()?;
        for v in vals {
            if v >= 0 {
                self.r.skip(1)?;
            }
        }
        if tempo >= 0 {
            self.r.skip(1)?;
            if self.ver > 500 {
                self.r.skip(1)?;
            }
        }
        if self.ver >= 400 {
            self.r.skip(1)?; // 作用于全部音轨的标志
        }
        if self.gp5() {
            self.r.skip(1)?; // 哇音
            if self.ver > 500 {
                self.r.int_byte_size_string()?;
                self.r.int_byte_size_string()?;
            }
        }
        Ok(Mix { tempo: (tempo > 0).then_some(tempo as f64) })
    }

    fn chord(&mut self, n_strings: usize) -> R<GpChord> {
        let mut c = GpChord::default();
        let new_format = self.r.bool()?;
        if !new_format {
            c.name = self.r.int_byte_size_string()?;
            c.first_fret = self.r.i32()?;
            if c.first_fret != 0 {
                for _ in 0..6 {
                    c.frets.push(self.r.i32()?);
                }
            }
            c.frets.truncate(n_strings);
            return Ok(c);
        }
        if self.ver < 400 {
            // GP3 新式和弦：升降、3 空、根音、类型、扩展、低音、调性（整数）、加音，名字 22，五九十一度（整数）
            self.r.skip(1 + 3 + 4 * 5 + 1)?;
            c.name = self.r.byte_size_string(22)?;
            self.r.skip(4 * 3)?;
            c.first_fret = self.r.i32()?;
            for _ in 0..6 {
                c.frets.push(self.r.i32()?);
            }
            let nb = self.r.i32()?;
            let mut fr = [0i32; 2];
            let mut st = [0i32; 2];
            let mut en = [0i32; 2];
            for v in &mut fr {
                *v = self.r.i32()?;
            }
            for v in &mut st {
                *v = self.r.i32()?;
            }
            for v in &mut en {
                *v = self.r.i32()?;
            }
            self.r.skip(7 + 1)?;
            for i in 0..(nb.clamp(0, 2) as usize) {
                c.barres.push(barre(fr[i], st[i], en[i]));
            }
        } else {
            // GP4/5：升降、3 空、根音 / 类型 / 扩展（字节）、低音、调性（整数）、加音，名字 22，五九十一度（字节）
            self.r.skip(1 + 3 + 3 + 4 + 4 + 1)?;
            c.name = self.r.byte_size_string(22)?;
            self.r.skip(3)?;
            c.first_fret = self.r.i32()?;
            for _ in 0..7 {
                c.frets.push(self.r.i32()?);
            }
            let nb = self.r.u8()?;
            let fr = self.r.bytes(5)?.to_vec();
            let st = self.r.bytes(5)?.to_vec();
            let en = self.r.bytes(5)?.to_vec();
            self.r.skip(7 + 1 + 7 + 1)?; // 省略音、空、指法、显示
            for i in 0..(nb.min(5) as usize) {
                c.barres.push(barre(fr[i] as i32, st[i] as i32, en[i] as i32));
            }
        }
        c.frets.truncate(n_strings);
        Ok(c)
    }

    fn note(&mut self, string: u32, b: &mut GpBeat) -> R<GpNote> {
        let flags = self.r.u8()?;
        let mut n = GpNote { string, ghost: flags & 0x04 != 0, ..GpNote::default() };
        if self.ver >= 400 {
            n.accent = if flags & 0x02 != 0 {
                2
            } else if flags & 0x40 != 0 {
                1
            } else {
                0
            };
        }
        if flags & 0x20 != 0 {
            match self.r.u8()? {
                2 => n.tie = true,
                3 => n.dead = true,
                _ => {}
            }
        }
        if !self.gp5() && flags & 0x01 != 0 {
            self.r.skip(2)?; // 与拍不同的时值（已废弃的写法），不用
        }
        if flags & 0x10 != 0 {
            let v = self.r.i8()?;
            b.dynamic = dynamic_of(v);
        }
        if flags & 0x20 != 0 {
            n.fret = self.r.i8()? as i32;
        }
        if flags & 0x80 != 0 {
            let l = self.r.i8()?;
            let r = self.r.i8()?;
            n.left_finger = (0..=4).contains(&l).then_some(l as u8);
            n.right_finger = (0..=4).contains(&r).then_some(r as u8);
        }
        if self.gp5() {
            if flags & 0x01 != 0 {
                self.r.skip(8)?; // 时值百分比
            }
            self.r.skip(1)?; // 第二标志（升降号互换）
        }
        if flags & 0x08 != 0 {
            self.note_effects(&mut n)?;
        }
        if let Some(a) = self.pending_harmonic {
            n.harmonic = Some(a);
        }
        Ok(n)
    }

    fn note_effects(&mut self, n: &mut GpNote) -> R<()> {
        if self.ver < 400 {
            let f = self.r.u8()?;
            n.hammer = f & 0x02 != 0;
            n.let_ring = f & 0x08 != 0;
            if f & 0x01 != 0 {
                n.bend = Some(self.bend()?);
            }
            if f & 0x10 != 0 {
                n.grace = Some(self.grace()?);
            }
            if f & 0x04 != 0 {
                n.slides.push(SlideKind::Shift);
            }
            return Ok(());
        }
        let f1 = self.r.u8()?;
        let f2 = self.r.u8()?;
        n.hammer = f1 & 0x02 != 0;
        n.let_ring = f1 & 0x08 != 0;
        n.staccato = f2 & 0x01 != 0;
        n.palm_mute = f2 & 0x02 != 0;
        n.vibrato = f2 & 0x40 != 0;
        if f1 & 0x01 != 0 {
            n.bend = Some(self.bend()?);
        }
        if f1 & 0x10 != 0 {
            n.grace = Some(self.grace()?);
        }
        if f2 & 0x04 != 0 {
            n.tremolo_picking = Some(match self.r.i8()? {
                1 => 8,
                3 => 32,
                _ => 16,
            });
        }
        if f2 & 0x08 != 0 {
            if self.gp5() {
                let m = self.r.u8()?;
                for (bit, k) in [
                    (0x01, SlideKind::Shift),
                    (0x02, SlideKind::Legato),
                    (0x04, SlideKind::OutDown),
                    (0x08, SlideKind::OutUp),
                    (0x10, SlideKind::InFromBelow),
                    (0x20, SlideKind::InFromAbove),
                ] {
                    if m & bit != 0 {
                        n.slides.push(k);
                    }
                }
            } else {
                let k = match self.r.i8()? {
                    -2 => Some(SlideKind::InFromAbove),
                    -1 => Some(SlideKind::InFromBelow),
                    1 => Some(SlideKind::Shift),
                    2 => Some(SlideKind::Legato),
                    3 => Some(SlideKind::OutDown),
                    4 => Some(SlideKind::OutUp),
                    _ => None,
                };
                n.slides.extend(k);
            }
        }
        if f2 & 0x10 != 0 {
            let k = self.r.i8()?;
            if self.gp5() {
                match k {
                    2 => self.r.skip(3)?, // 人工泛音的音高：音级、升降、八度
                    3 => self.r.skip(1)?, // 点弦泛音的品
                    _ => {}
                }
            }
            n.harmonic = Some(k != 1);
        }
        if f2 & 0x20 != 0 {
            self.r.skip(2)?; // 颤音：另一品、速度
            n.trill = true;
        }
        Ok(())
    }

    fn grace(&mut self) -> R<GpGrace> {
        let mut g = GpGrace::default();
        if self.gp5() {
            g.fret = self.r.u8()? as i32;
            self.r.skip(1)?; // 力度
            g.transition = self.r.u8()?;
            g.duration = 1 << (7 - self.r.u8()?.clamp(1, 3) as u32);
            g.dead = self.r.u8()? & 0x01 != 0;
        } else {
            let fret = self.r.i8()?;
            self.r.skip(1)?;
            g.duration = 1 << (7 - self.r.u8()?.clamp(1, 3) as u32);
            g.transition = self.r.i8()?.max(0) as u8;
            g.dead = fret < 0;
            g.fret = fret.max(0) as i32;
        }
        Ok(g)
    }
}

/// 连音：GP 只记 n，占几个的时间按通行的对应
fn tuplet_of(n: i32) -> Option<(u32, u32)> {
    let m = match n {
        3 => 2,
        5..=7 => 4,
        9..=13 => 8,
        _ => return None,
    };
    Some((n as u32, m))
}

fn set_slap(b: &mut GpBeat, k: i8) {
    match k {
        1 => b.tap = true,
        2 => b.slap = true,
        3 => b.pop = true,
        _ => {}
    }
}

/// 力度字节 1–8 → ppp…fff（缺省 6 = f）
fn dynamic_of(v: i8) -> Option<&'static str> {
    const NAMES: [&str; 8] = ["ppp", "pp", "p", "mp", "mf", "f", "ff", "fff"];
    (1..=8).contains(&v).then(|| NAMES[v as usize - 1])
}

fn barre(fret: i32, a: i32, b: i32) -> (i32, u32, u32) {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    (fret, lo.max(1) as u32, hi.max(1) as u32)
}

/// GP5 的 19 个跳转记号（各记一个小节号，-1 = 没有）挂到小节上。
/// 前 5 个是记号（印在小节开头），后 14 个是跳转指示（印在小节末）
fn apply_directions(bars: &mut [GpMasterBar], dirs: &[i32; 19]) {
    const MARKS: [&str; 5] = ["coda", "coda", "segno", "segno", "fine"];
    const JUMPS: [&str; 14] = [
        "D.C.",
        "D.C. al Coda",
        "D.C. al Double Coda",
        "D.C. al Fine",
        "D.S.",
        "D.S. al Coda",
        "D.S. al Double Coda",
        "D.S. al Fine",
        "D.S.S.",
        "D.S.S. al Coda",
        "D.S.S. al Double Coda",
        "D.S.S. al Fine",
        "To Coda",
        "To Double Coda",
    ];
    for (i, &d) in dirs.iter().enumerate() {
        if d < 1 || d as usize > bars.len() {
            continue;
        }
        let b = &mut bars[d as usize - 1];
        if i < 5 {
            b.jumps.push(GpJump::Mark(MARKS[i]));
        } else {
            b.jumps.push(GpJump::Direction(JUMPS[i - 5].into()));
        }
    }
}
