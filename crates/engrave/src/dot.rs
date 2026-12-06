//! 实心圆：八度点、附点、反复点共用（`engrave/dot.ts`）。
//!
//! 画的是矢量圆而非 `.` 字形；混排简谱层移植时要留神：圆心要落在该字形的**墨心**上
//! （原 C++ 工程给的是 `.` 的基线笔位，照搬就整颗点偏下）。

use crate::scene::Node;

/// 实心圆：四段三次贝塞尔的标准正圆近似（k = 0.5523）。
pub fn jp_dot(cx: f64, cy: f64, r: f64, color: f64) -> Node {
    let mut n = Node::path();
    let p = n.path_mut();
    p.fill = true;
    p.stroke = false;
    p.fill_color = color;
    let k = r * 0.5523;
    p.move_to(cx - r, cy);
    p.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
    p.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
    p.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
    p.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
    p.close();
    n
}
