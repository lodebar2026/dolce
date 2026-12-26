//! 逐块特征（`countHoles`、`countPerim`）、整页找孔（`findHoles`）与孔的凸度（`holeSolidity`）。

/// 逐块的孔数、最大孔面积、周长。`boxes` 是 `[id, x, y, w, h] * n`，返回 `[holes, biggest, perim] * n`
/// （`holeFill = biggest / max(1, w·h)` 由调用方照原式算）。
pub fn contour_features(labels: &[i32], w: usize, h: usize, boxes: &[i32]) -> Vec<i32> {
    let n = boxes.len() / 5;
    let mut out = Vec::with_capacity(n * 3);
    let mut blocked: Vec<u8> = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    for c in 0..n {
        let (id, bx, by, bw0, bh0) = (boxes[c * 5], boxes[c * 5 + 1] as usize, boxes[c * 5 + 2] as usize, boxes[c * 5 + 3] as usize, boxes[c * 5 + 4] as usize);
        // ── 孔：盒 + 一圈留白里，从边界够不着的背景团（小于 3 像素的不算）
        let (bw, bh) = (bw0 + 2, bh0 + 2);
        blocked.clear();
        blocked.resize(bw * bh, 0);
        for y in 1..bh - 1 {
            let row = (by + y - 1) * w + bx - 1;
            for x in 1..bw - 1 {
                if labels[row + x] == id {
                    blocked[y * bw + x] = 1;
                }
            }
        }
        let mut flood = |i: usize, blocked: &mut Vec<u8>| -> u32 {
            let mut size = 0u32;
            blocked[i] = 1;
            stack.clear();
            stack.push(i as u32);
            while let Some(cur) = stack.pop() {
                let cur = cur as usize;
                size += 1;
                let (y, x) = (cur / bw, cur % bw);
                if x + 1 < bw && blocked[cur + 1] == 0 {
                    blocked[cur + 1] = 1;
                    stack.push((cur + 1) as u32);
                }
                if x > 0 && blocked[cur - 1] == 0 {
                    blocked[cur - 1] = 1;
                    stack.push((cur - 1) as u32);
                }
                if y + 1 < bh && blocked[cur + bw] == 0 {
                    blocked[cur + bw] = 1;
                    stack.push((cur + bw) as u32);
                }
                if y > 0 && blocked[cur - bw] == 0 {
                    blocked[cur - bw] = 1;
                    stack.push((cur - bw) as u32);
                }
            }
            size
        };
        flood(0, &mut blocked);
        let (mut holes, mut biggest) = (0i32, 0i32);
        for y in 1..bh - 1 {
            for x in 1..bw - 1 {
                let i = y * bw + x;
                if blocked[i] != 0 {
                    continue;
                }
                let size = flood(i, &mut blocked) as i32;
                if size < 3 {
                    continue;
                }
                holes += 1;
                if size > biggest {
                    biggest = size;
                }
            }
        }
        // ── 周长：八邻域里有一个不是本块（或出图）就算边界
        let mut perim = 0i32;
        for y in by..by + bh0 {
            for x in bx..bx + bw0 {
                if labels[y * w + x] != id {
                    continue;
                }
                let mut edge = false;
                'nb: for dy in -1i64..=1 {
                    for dx in -1i64..=1 {
                        let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                        if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 || labels[ny as usize * w + nx as usize] != id {
                            edge = true;
                            break 'nb;
                        }
                    }
                }
                if edge {
                    perim += 1;
                }
            }
        }
        out.extend_from_slice(&[holes, biggest, perim]);
    }
    out
}

/// 整页：从四边洪泛掉通到页外的背景，剩下的背景团（4 邻接）面积够 `min_area` 的就是孔。返回 `[x, y, w, h] * n`，按光栅序。
pub fn find_holes(data: &[u8], w: usize, h: usize, min_area: u32) -> Vec<i32> {
    find_holes_area(data, w, h, min_area).as_chunks::<5>().0.iter().flat_map(|c| [c[0], c[1], c[2], c[3]]).collect()
}

/// 同 [`find_holes`]，每个孔多带面积：`[x, y, w, h, area] * n`。
pub fn find_holes_area(data: &[u8], w: usize, h: usize, min_area: u32) -> Vec<i32> {
    let mut out = Vec::new();
    for_each_hole(data, w, h, 0, |o| {
        if o.area >= min_area as usize {
            out.extend_from_slice(&[o.x0 as i32, o.y0 as i32, (o.x1 - o.x0 + 1) as i32, (o.y1 - o.y0 + 1) as i32, o.area as i32]);
        }
    });
    out
}

/// 一个孔：外接盒（含两端）、面积、像素下标（面积不过 `px_cap` 时是全部像素，否则只记了前 `px_cap` 个）。
pub struct Hole<'a> {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
    pub area: usize,
    pub px: &'a [usize],
}

/// 整页逐个孔回调：非零算墨（挡路），通到页外的背景不算，剩下的背景团（4 邻接）按块首像素的光栅序逐个交给 `f`。
/// 找孔、填小白缝（扫描件实心笔画里的缝、网点的白隙）、问「有没有孔」都走这一份；要改像素的调用方给 `px_cap`
/// （只填小孔的给填的面积上限，大孔不多记像素），只看盒与面积的给 0。
///
/// 按行取白段、上下行相接的并成一团，不逐像素洪泛：一页大半是连到页外的空白，洪泛每个像素都要进出一次栈，
/// 而一张图识别里要找十来趟孔。
pub fn for_each_hole(data: &[u8], w: usize, h: usize, px_cap: usize, mut f: impl FnMut(&Hole)) {
    if w == 0 || h == 0 {
        return;
    }
    fn root(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    // 白段 (行, 首列, 末列)；并的时候总让序号小的当根，根就是团里光栅序最先的那段
    let mut runs: Vec<(u32, u32, u32)> = Vec::new();
    let mut up: Vec<u32> = Vec::new();
    let mut above = 0..0;
    for (y, row) in data.chunks_exact(w).take(h).enumerate() {
        let start = runs.len();
        let mut x = 0;
        let mut k = above.start;
        while let Some(a) = row[x..].iter().position(|&v| v == 0).map(|d| x + d) {
            // 空白多是长段，先十六个一跳
            let skip = row[a..].as_chunks::<16>().0.iter().take_while(|c| **c == [0; 16]).count() * 16;
            let e = row[a + skip..].iter().position(|&v| v != 0).map_or(w, |d| a + skip + d);
            let i = runs.len() as u32;
            runs.push((y as u32, a as u32, e as u32 - 1));
            up.push(i);
            while k < above.end && (runs[k].2 as usize) < a {
                k += 1;
            }
            let mut j = k;
            while j < above.end && (runs[j].1 as usize) < e {
                let (p, q) = (root(&mut up, i), root(&mut up, j as u32));
                up[p.max(q) as usize] = p.min(q);
                j += 1;
            }
            x = e;
        }
        above = start..runs.len();
    }
    /// 一团：外接盒、面积、碰没碰页边、最后一段（接链用）
    #[derive(Clone, Copy)]
    struct Blob {
        x0: u32,
        x1: u32,
        y1: u32,
        area: usize,
        edge: bool,
        last: u32,
    }
    let mut blobs: Vec<Blob> = Vec::new();
    // 根段 → 团号；同团的段按序串起来
    let mut of = vec![u32::MAX; runs.len()];
    let mut next = vec![u32::MAX; if px_cap > 0 { runs.len() } else { 0 }];
    let mut heads: Vec<u32> = Vec::new();
    for (i, &(y, a, b)) in runs.iter().enumerate() {
        let r = root(&mut up, i as u32);
        let edge = y == 0 || y as usize == h - 1 || a == 0 || b as usize == w - 1;
        let area = (b - a + 1) as usize;
        if r as usize == i {
            of[i] = blobs.len() as u32;
            heads.push(r);
            blobs.push(Blob { x0: a, x1: b, y1: y, area, edge, last: r });
            continue;
        }
        let o = &mut blobs[of[r as usize] as usize];
        (o.x0, o.x1, o.y1, o.area, o.edge) = (o.x0.min(a), o.x1.max(b), y, o.area + area, o.edge | edge);
        if px_cap > 0 {
            next[o.last as usize] = i as u32;
        }
        o.last = i as u32;
    }
    let mut px: Vec<usize> = Vec::new();
    for (o, &head) in blobs.iter().zip(&heads).filter(|(o, _)| !o.edge) {
        px.clear();
        let mut i = head;
        while px.len() < px_cap && i != u32::MAX {
            let (y, a, b) = runs[i as usize];
            let line = y as usize * w;
            px.extend((line + a as usize..=line + b as usize).take(px_cap - px.len()));
            i = next[i as usize];
        }
        f(&Hole { x0: o.x0 as usize, y0: runs[head as usize].0 as usize, x1: o.x1 as usize, y1: o.y1 as usize, area: o.area, px: &px });
    }
}

/// 孔的凸度：从盒里离盒心最近的白点洪泛（4 邻接），面积 / 逐行白段两端点的凸包面积。
pub fn hole_solidity(data: &[u8], w: usize, bx: usize, by: usize, bw: usize, bh: usize) -> f64 {
    let mut inn = vec![0u8; bw * bh];
    let mut seed: i64 = -1;
    let mut bd = f64::INFINITY;
    let (hw, hh) = (bw as f64 / 2.0, bh as f64 / 2.0);
    for y in by..by + bh {
        for x in bx..bx + bw {
            if data[y * w + x] != 0 {
                continue;
            }
            let (dx, dy) = ((x - bx) as f64 - hw, (y - by) as f64 - hh);
            let d = dx.powi(2) + dy.powi(2);
            if d < bd {
                bd = d;
                seed = ((y - by) * bw + x - bx) as i64;
            }
        }
    }
    if seed < 0 {
        return 0.0;
    }
    let mut stack: Vec<u32> = vec![seed as u32];
    inn[seed as usize] = 1;
    let mut area = 0u32;
    let open = |q: usize, xx: usize, yy: usize, inn: &Vec<u8>| inn[q] == 0 && data[(yy + by) * w + xx + bx] == 0;
    while let Some(k) = stack.pop() {
        let k = k as usize;
        area += 1;
        let (x, y) = (k % bw, k / bw);
        if x + 1 < bw && open(k + 1, x + 1, y, &inn) {
            inn[k + 1] = 1;
            stack.push((k + 1) as u32);
        }
        if x > 0 && open(k - 1, x - 1, y, &inn) {
            inn[k - 1] = 1;
            stack.push((k - 1) as u32);
        }
        if y + 1 < bh && open(k + bw, x, y + 1, &inn) {
            inn[k + bw] = 1;
            stack.push((k + bw) as u32);
        }
        if y > 0 && open(k - bw, x, y - 1, &inn) {
            inn[k - bw] = 1;
            stack.push((k - bw) as u32);
        }
    }
    let mut pts: Vec<(i64, i64)> = Vec::new();
    for y in 0..bh {
        let (mut l, mut r) = (-1i64, -1i64);
        for x in 0..bw {
            if inn[y * bw + x] != 0 {
                if l < 0 {
                    l = x as i64;
                }
                r = x as i64;
            }
        }
        if l >= 0 {
            let y = y as i64;
            pts.extend_from_slice(&[(l, y), (r + 1, y), (l, y + 1), (r + 1, y + 1)]);
        }
    }
    pts.sort();
    let cross = |o: (i64, i64), a: (i64, i64), c: (i64, i64)| (a.0 - o.0) * (c.1 - o.1) - (a.1 - o.1) * (c.0 - o.0);
    let mut lo: Vec<(i64, i64)> = Vec::new();
    for &p in &pts {
        while lo.len() >= 2 && cross(lo[lo.len() - 2], lo[lo.len() - 1], p) <= 0 {
            lo.pop();
        }
        lo.push(p);
    }
    let mut up: Vec<(i64, i64)> = Vec::new();
    for &p in pts.iter().rev() {
        while up.len() >= 2 && cross(up[up.len() - 2], up[up.len() - 1], p) <= 0 {
            up.pop();
        }
        up.push(p);
    }
    let mut hull: Vec<(i64, i64)> = lo[..lo.len().saturating_sub(1)].to_vec();
    hull.extend_from_slice(&up[..up.len().saturating_sub(1)]);
    let mut a2: i64 = 0;
    for i in 0..hull.len() {
        let (p, q) = (hull[i], hull[(i + 1) % hull.len()]);
        a2 += p.0 * q.1 - q.0 * p.1;
    }
    area as f64 / 1f64.max(a2.abs() as f64 / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 逐像素洪泛的写法：慢，拿来对答案。
    fn by_flood(data: &[u8], w: usize, h: usize) -> Vec<(usize, usize, usize, usize, Vec<usize>)> {
        let mut seen: Vec<bool> = data.iter().map(|&v| v != 0).collect();
        let mut out = Vec::new();
        for i in 0..w * h {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            let (mut stack, mut px, mut edge) = (vec![i], Vec::new(), false);
            while let Some(c) = stack.pop() {
                px.push(c);
                let (x, y) = (c % w, c / w);
                edge |= x == 0 || y == 0 || x + 1 == w || y + 1 == h;
                let near = [(x > 0).then(|| c - 1), (x + 1 < w).then_some(c + 1), (y > 0).then(|| c.wrapping_sub(w)), (y + 1 < h).then_some(c + w)];
                for j in near.into_iter().flatten() {
                    if !std::mem::replace(&mut seen[j], true) {
                        stack.push(j);
                    }
                }
            }
            if !edge {
                px.sort_unstable();
                let xs = || px.iter().map(|c| c % w);
                out.push((xs().min().unwrap(), i / w, xs().max().unwrap(), px[px.len() - 1] / w, px));
            }
        }
        out
    }

    #[test]
    fn holes_match_flood() {
        let mut s = 7u32;
        let mut rnd = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            s >> 16
        };
        for (w, h) in [(1, 1), (1, 9), (9, 1), (3, 3), (17, 5), (40, 40), (70, 33)] {
            for ink in [10, 35, 50, 65, 90] {
                let data: Vec<u8> = (0..w * h).map(|_| (rnd() % 100 < ink) as u8).collect();
                let want = by_flood(&data, w, h);
                let mut got = Vec::new();
                for_each_hole(&data, w, h, w * h, |o| got.push((o.x0, o.y0, o.x1, o.y1, o.px.to_vec())));
                assert_eq!(got, want, "{w}x{h} 墨 {ink}%");
                // 不要像素、只要前几个像素的，盒与面积照旧
                for cap in [0, 2] {
                    let mut k = 0;
                    for_each_hole(&data, w, h, cap, |o| {
                        assert_eq!((o.x0, o.y0, o.x1, o.y1, o.area), (want[k].0, want[k].1, want[k].2, want[k].3, want[k].4.len()));
                        assert_eq!(o.px.len(), cap.min(o.area));
                        k += 1;
                    });
                    assert_eq!(k, want.len());
                }
            }
        }
    }
}
