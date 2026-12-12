//! 简谱数字上下那一摞（高音点 / 减时线 / 低音点）的竖向落点：**墨迹到墨迹等距**，一道空 `gap` 管到底。纯算术。
//!
//! ```text
//! 上：数字墨迹顶 →gap→ 高音点 1 →gap→ 高音点 2 …
//! 下：数字墨迹底 →gap→ 减时线 1 →gap→ … →gap→ 低音点 1 →gap→ 低音点 2 …
//! gap = stack-gap × 数字墨迹高
//! ```
//!
//! - **全部等距**（用户口径「八度点、减时线的视觉间距要均匀一致」）：成书、投影档也不留例外。从前各引擎各有一套步长
//!   （上下两侧 gap 不同、减时线按线心而低音点按墨迹摆、成书用原书量的三个层距、混排照原 C++ 工程写死 tenths），
//!   都换成这一份，相关旧样式键已删（`beam-top`、`beam-dist`、`octave-dot-dist`、`octave-up-y`、`octave-down-dy`、`beam-top-y`）。
//! - `gap` 按**数字墨迹高的比例**给：混排里缩小的简谱层、倚音（墨迹高只有主音一半，`grace.rs`）都自己跟着缩，不另设常数。
//! - 简谱弧离两摞墨迹顶也只隔这一道 `gap`（`arc::jp_arc_y`，用户定「与叠层同一道空」）。
//! - 与原 C++ 工程的两处刻意背离：它自己就不等距（按 `octaveDotDist` 步进高音点、另一个原点抬弧），只取它的绝对高度作校准；
//!   它把最外一层点钉死向内填，只有一个点时与数字空开一大截——这里从数字向外堆，`i = 0` 最靠近数字。

/// `stack-gap` 的缺省值（÷ 数字墨迹高）。用户在 0.2 与 0.17 之间试过后定的。
pub const STACK_GAP_DEFAULT: f64 = 0.17;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StackStyle {
    /// 相邻两件墨迹之间的空（已乘好 H）
    pub gap: f64,
    pub dot_radius: f64,
    pub beam_width: f64,
}

/// 第 `i` 个高音点（0 = 离数字最近）的圆心 y。
pub fn high_dot_y(ink_top: f64, i: f64, s: &StackStyle) -> f64 {
    ink_top - s.gap - s.dot_radius - i * (2.0 * s.dot_radius + s.gap)
}

/// 第 `level` 层减时线（1 起）的线心 y。
pub fn beam_y(ink_bottom: f64, level: f64, s: &StackStyle) -> f64 {
    ink_bottom + s.gap + s.beam_width / 2.0 + (level - 1.0) * (s.beam_width + s.gap)
}

/// `n` 层减时线最下一层的墨迹底；没有减时线就是数字墨迹底。
pub fn beams_bottom(ink_bottom: f64, n: f64, s: &StackStyle) -> f64 {
    if n > 0.0 {
        ink_bottom + n * (s.gap + s.beam_width)
    } else {
        ink_bottom
    }
}

/// 第 `i` 个低音点的圆心 y，挂在 `beams` 层减时线之下。
pub fn low_dot_y(ink_bottom: f64, beams: f64, i: f64, s: &StackStyle) -> f64 {
    beams_bottom(ink_bottom, beams, s) + s.gap + s.dot_radius + i * (2.0 * s.dot_radius + s.gap)
}

/// `oct` 个八度点逐颗的圆心 y，离数字最近的在前：正数是高音点（挂在 `ink_top` 之上），负数是低音点（挂在 `beams` 层减时线之下）。
/// 简谱数字、简谱里的小字提示、五线谱上方的简谱数字摆八度点都走这一份；横向位置（简谱直接用数字的 x，五线谱对准数字墨迹中心）
/// 与点的半径各由调用方给，这里只管竖向。
pub fn octave_dot_ys(oct: f64, ink_top: f64, ink_bottom: f64, beams: f64, s: &StackStyle) -> impl Iterator<Item = f64> + '_ {
    let n = oct.abs();
    (0u32..).map(f64::from).take_while(move |&i| i < n).map(move |i| if oct > 0.0 { high_dot_y(ink_top, i, s) } else { low_dot_y(ink_bottom, beams, i, s) })
}

/// `oct` 个高音点之后这一摞的墨迹顶。
pub fn stack_top(ink_top: f64, oct: f64, s: &StackStyle) -> f64 {
    if oct > 0.0 {
        high_dot_y(ink_top, oct - 1.0, s) - s.dot_radius
    } else {
        ink_top
    }
}

/// 减时线 + 低音点之后这一摞的墨迹底。
pub fn stack_bottom(ink_bottom: f64, beams: f64, low_dots: f64, s: &StackStyle) -> f64 {
    if low_dots > 0.0 {
        low_dot_y(ink_bottom, beams, low_dots - 1.0, s) + s.dot_radius
    } else {
        beams_bottom(ink_bottom, beams, s)
    }
}
