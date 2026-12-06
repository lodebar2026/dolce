//! 只留旋律：歌本里「只印主旋律」的曲目（清单 `meta["layout.melody-only"]`）与成书读谱都只留第一个声部。
//!
//! 第二步（读完整条后删非旋律音）在混排引擎里（`MixedOptions.melodyOnly` → `read.rs::remove_none_melody`），不在这里。
//!
//! **分两步、次序照原 C++ 工程 `util/pao.cpp`**：读谱前只裁声部（这里，P1 内部一个音不动）；删非旋律音要等混排引擎
//! 把弧与延音线配完对、方向也推断完。删早了 `guessTiedPlacement` 看到的全是单音 Entry：方向退化成按符干猜，
//! 还会多加 `yOffsetType` 的 8 tenths（《祂怜悯更多》《所有美善力量》末两行的延音线）。
//! 和弦符号不受影响——它在小节表里，不挂音符。

use crate::doc::{ElementId, Song};
use std::collections::HashSet;

/// 只留第一个声部（P1）。挂在被删声部元素上的记号一并删掉，免得端点悬空。就地改。
pub fn keep_first_part(song: &mut Song) {
    if song.parts.is_empty() {
        return;
    }
    song.parts.truncate(1);
    let pid = song.parts[0].id.clone();
    if let Some(gs) = song.part_groups.as_mut() {
        gs.retain(|g| g.parts.iter().all(|p| *p == pid));
    }
    let kept: HashSet<ElementId> = song.parts[0].measures.iter().flat_map(|m| m.elements.iter().map(|e| e.id())).collect();
    song.marks.retain(|mk| kept.contains(&mk.start) && kept.contains(&mk.end));
}
