//! **成像**：原图 → 识别用的二值图。阈值、放大、补笔按本页量到的谱表定，所以放在五线谱路线里、要先找一遍谱表。
//!
//! 1 位原图直接取位；灰度 / 彩色走 Sauvola，再按谱表情况：
//! - 线距小、线又细：放大一倍再二值化（低分辨率细线页的调号、谱号碎成三五像素的小块，放大后在阈值那一步就成形）；
//! - 一行谱都找不出：逐档放松阈值重来（谱线印得淡的页），到找得出为止；
//! - 细线扫描件：松阈值图里的纵向长游程（小节线、符干）并回原图——整页换松阈值会让谱线变粗、谱号糊掉；
//! - 个别谱行淡：松阈值图里细而长的横向游程（谱线、加线）只补原图的断口，补完多找出谱行、或那一行沿线有墨的列明显变多才留；
//! - 符头印成中灰、或拿网点 / 细线网纹印成的：把头里的白填实（[`fill_gray_holes`]、[`fill_screened`]）；
//! - 网点 / 网纹 / 水印：见 [`super::texture`]。
//!
//! 不做几何变换（不推平、不纠斜）：弯、斜的谱线由谱表曲线处理，交出的坐标对得回原页面。
use super::texture::clean_texture;
use crate::frame::staves::find_staves;
use dolce_omr_core::image::Binary;
use dolce_omr_core::pixel::ccl::connected_components;
use dolce_omr_core::pixel::contour::for_each_hole;
use dolce_omr_core::pixel::morph::ellipse_open;
use dolce_omr_core::pixel::texture::merge_horizontal;
use dolce_omr_core::sheet::{Staff, Unit};
use dolce_omr_core::source::raster::{fix_polarity, Binarizer, SourceImage};

/// 标准阈值档。
const K: f64 = 0.5;
/// 标准档找不出谱行时依次再试的几档。
const K_RETRY: [f64; 3] = [0.35, 0.2, 0.1];
/// 松阈值档（补竖笔、补淡谱线共用一张）：页白 250 时阈值约 208（标准档约 144）。
const K_FAINT: f64 = 0.2;
/// 线距（像素）小于这个数、且线宽 / 线距低于 `UPSCALE_THIN` 的，放大一倍再二值化。
const UPSCALE_SPACE: f64 = 14.0;
/// 线宽本来就粗（墨粗）的放大反倒把谱号、符头糊成一片，只放细线的。
const UPSCALE_THIN: f64 = 0.22;
/// 原分辨率量的线宽不准（浅灰底上淡线两侧的灰边也算成墨），放大一倍再量一次，过这道更严的闸也放大。
const UPSCALE_RECHECK: f64 = 0.16;
/// 线宽 / 线距低于这个数算细线扫描件（补竖笔）。
const FAINT_RATIO: f64 = 0.06;
/// 从松阈值图里取回的竖笔，纵向游程至少几格（小节线 4 格、符干 3 格；谱线、字的竖笔短得多）。
const VERT_RUN: f64 = 1.5;
/// 补淡谱线取的横向游程至少几格。
const LINE_RUN: f64 = 3.0;
/// 补线后一行谱沿线有墨的列占比至少涨这么多，才把这一行的谱表带换成补过线的像素。
const FAINT_GAIN: f64 = 0.15;

/// 灰墨填实：内腔最大多少平方线距（二分音符头的内腔约半格见方，附近的灰度才说得清是墨是纸）；
/// 内腔灰度在墨与纸之间的位置低于正中就算墨。
const HOLLOW_AREA: f64 = 0.8;
const HOLLOW_GRAY: f64 = 0.5;
/// 内腔的灰度取这一分位（从暗到亮）：低分辨率页上二分音符的小内腔糊成灰的，但中间最亮、向边上渐暗，灰墨则整片一样灰。
const HOLLOW_BRIGHT: f64 = 0.9;
/// 本页够格的内腔里灰的占到这么多才填：灰墨是整页的印刷特征（占 2%~7%），零星一两块灰的多半是糊了的二分音符。
const HOLLOW_PAGE: f64 = 0.02;
/// 小于这么多平方线距的内腔是针孔，归 [`super::texture`]。
const HOLLOW_MIN: f64 = 0.03;
/// 网纹填实（[`fill_screened`]）：抹平用的方窗半径（相对线距），比网纹的间距大、比二分音符头的内腔小。
const SCREEN_BLUR: f64 = 0.1;
/// 抹平后墨量过这么多算实的：网纹印的头约一半是墨。
const SCREEN_INK: f64 = 0.35;
/// 容得下这么大的椭圆（横、纵半径，相对线距）才像符头：谱线、符干、符杠、字的笔画都容不下。
const SCREEN_RX: f64 = 0.35;
const SCREEN_RY: f64 = 0.28;
/// 宽过这么多线距的不填：两层符杠之间的缝抹平后也是实的，但横着长；差二度并排的两个头也只有两格多。
const SCREEN_WIDE: f64 = 2.2;
/// 待填的白块周边挨着纸白的比例最多这么多：网纹的白点让墨围着，头与谱线、邻头之间的楔形缝朝外开着口，
/// 填了头就成了方块，上下两条线上各认出一个头。
const SCREEN_OPEN: f64 = 0.2;
/// 符头大小的块里待填的白多过这个比例，算有白点的。
const SCREEN_SPOT: f64 = 0.02;
/// 本页有白点的块占到这么多才填：头印得实的页，能填的只剩休止符的凹口、字的笔画间，填了休止就认不出。
/// 合唱谱语料里头印得实的页都在三成以下，网纹印的多在四成半以上。
const SCREEN_PAGE: f64 = 0.45;

/// 一页成像的结果。
#[derive(Clone)]
pub struct Imaged {
    /// 识别用的二值图（1 = 墨）。
    pub bin: Binary,
    /// 相对原图的放大倍数。
    pub up: usize,
    /// 松阈值档（只灰度 / 彩色页有；与 `bin` 同尺寸）。
    pub soft: Option<Binary>,
    /// 补过竖笔（细线扫描件）。
    pub faint: bool,
    /// 网点率（没有谱表时 0）。
    pub halftone: f64,
    /// 在 `bin` 上找到的谱表。
    pub staves: Option<(Unit, Vec<Staff>)>,
}

fn count(f: &Option<(Unit, Vec<Staff>)>) -> usize {
    f.as_ref().map_or(0, |(_, s)| s.len())
}

/// 放大后有谱行比原分辨率那行短出 `UPSCALE_SHORTER` 格以上（淡线放大后断得更碎，左端退过谱号、调号、拍号到第一个音；
/// 只差两三格的是首行左端读法不同，不算）。两边谱行数一样才比，按次序配。
const UPSCALE_SHORTER: f64 = 6.0;
fn shorter(one: &Option<(Unit, Vec<Staff>)>, big: &Option<(Unit, Vec<Staff>)>) -> bool {
    let (Some((u, a)), Some((_, b))) = (one, big) else { return false };
    a.len() == b.len() && a.iter().zip(b).any(|(p, q)| (q.left / 2.0 - p.left).max(p.right - q.right / 2.0) > u.space * UPSCALE_SHORTER)
}

/// 一页原图成像。
pub fn image_page(src: &SourceImage) -> Imaged {
    let mut bz = Binarizer::new(src);
    if src.kind.one_bit() {
        let mut bin = bz.binarize(&[K], 1).remove(0);
        fix_polarity(&mut bin);
        let mut found = find_staves(&bin);
        let mut halftone = None;
        if let Some((u, s)) = &found {
            halftone = clean_texture(&mut bin, s, true);
            fill_screened(&mut bin, None, u.space);
            found = find_staves(&bin);
        }
        return Imaged { bin, up: 1, soft: None, faint: false, halftone: halftone.unwrap_or(0.0), staves: found };
    }
    // 某档阈值的 (二值图, 松档, 放大倍数, 谱表)；`pre`：原分辨率这档的二值图与松档已经算好（还没校极性）
    let build = |bz: &mut Binarizer, k: f64, pre: Option<(Binary, Binary)>| -> (Binary, Binary, usize, Option<(Unit, Vec<Staff>)>) {
        let finish = |mut bin: Binary, mut soft: Binary, up: usize| {
            if fix_polarity(&mut bin) {
                fix_polarity(&mut soft);
            }
            let f = find_staves(&bin);
            (bin, soft, up, f)
        };
        let pair = |bz: &mut Binarizer, up: usize| {
            let mut v = bz.binarize(&[k, K_FAINT], up);
            let soft = v.pop().unwrap();
            let bin = v.pop().unwrap();
            finish(bin, soft, up)
        };
        let one = match pre {
            Some((bin, soft)) => finish(bin, soft, 1),
            None => pair(bz, 1),
        };
        let Some((u, _)) = &one.3 else { return one };
        if u.space >= UPSCALE_SPACE {
            return one;
        }
        let thin = u.thick / u.space < UPSCALE_THIN;
        let space1 = u.space;
        let big = pair(bz, 2);
        if std::env::var("OMR_STAFF_DEBUG").is_ok() {
            let ext = |f: &Option<(Unit, Vec<Staff>)>| f.as_ref().map(|(_, s)| s.iter().map(|s| (s.left as i64, s.right as i64)).collect::<Vec<_>>());
            eprintln!("放大前 {:?}\n放大后 {:?}", ext(&one.3), ext(&big.3));
        }
        // 放大后找到的谱行比原分辨率少的不放大（扫描件淡线放大后有一行断成几截凑不够列，整行丢）
        let ok = count(&big.3) >= count(&one.3) && !shorter(&one.3, &big.3) && big.3.as_ref().is_some_and(|(u2, _)| thin || u2.thick / (space1 * 2.0) < UPSCALE_RECHECK);
        if ok {
            big
        } else {
            one
        }
    };
    let mut got = build(&mut bz, K, None);
    // 一行谱都找不出来的，逐档放松阈值重来；只在一行都找不出时才换（松一档能多找出谱行就换，会在歌词带、底纹里多出假谱行）。
    // 几档原分辨率的二值图一趟算出（局部均值、方差各档共用，只差最后一比；简谱页走到这里，大图每档省一遍整页统计）
    if count(&got.3) == 0 {
        let mut ks: Vec<f64> = K_RETRY.to_vec();
        ks.push(K_FAINT);
        let mut pre = bz.binarize(&ks, 1);
        let soft = pre.pop().unwrap();
        for (k2, bin) in K_RETRY.into_iter().zip(pre) {
            let g2 = build(&mut bz, k2, Some((bin, soft.clone())));
            if count(&g2.3) > 0 {
                got = g2;
                break;
            }
        }
    }
    let (mut bin, soft, up, mut found) = got;
    if let Some((u, _)) = &found {
        if fill_gray_holes(&mut bin, bz.gray(up), u.space) > 0 {
            found = find_staves(&bin);
        }
    }
    let mut faint = false;
    if let Some((u, _)) = &found {
        if u.thick / u.space < FAINT_RATIO {
            merge_vertical(&mut bin, &soft, (u.space * VERT_RUN).round() as usize);
            faint = true;
            found = find_staves(&bin);
        }
    }
    let mut halftone = None;
    if let Some((u, s)) = &found {
        halftone = clean_texture(&mut bin, s, true);
        fill_screened(&mut bin, Some(bz.gray(up)), u.space);
        found = find_staves(&bin);
    }
    // 淡谱线补回
    if let Some((u, staves)) = &found {
        let mut trial = bin.clone();
        merge_horizontal(&mut trial.data, &soft.data, bin.w, bin.h, (u.space * LINE_RUN).round() as usize, ((u.thick * 2.0).round() as usize).max(2), (u.thick.round() as i64).max(1));
        let tf = find_staves(&trial);
        if std::env::var("OMR_STAFF_DEBUG").is_ok() {
            eprintln!("补线前左端 {:?}", staves.iter().map(|s| s.left as i64).collect::<Vec<_>>());
            eprintln!("补线后左端 {:?}", tf.as_ref().map(|(_, s)| s.iter().map(|s| s.left as i64).collect::<Vec<_>>()));
        }
        if count(&tf) > staves.len() {
            bin = trial;
            found = tf;
        } else if merge_faint_staves(&mut bin, &trial, staves, u) {
            found = find_staves(&bin);
        }
    }
    // 头一回没找着谱表的，补完淡谱线再试一次——只补针孔，不去网（低分辨率细线页的谱线断成点，会虚抬网点率）
    if halftone.is_none() {
        if let Some((_, s)) = &found {
            halftone = clean_texture(&mut bin, s, false);
            found = find_staves(&bin);
        }
    }
    Imaged { bin, up, soft: Some(soft), faint, halftone: halftone.unwrap_or(0.0), staves: found }
}

/// 灰墨填实的笔画（符头印成中灰、边上深）：局部阈值在宽一些的灰块中间取白，实心头成了环。
/// 被墨围死、不大过头的内腔（`HOLLOW_AREA` 平方线距）的白块，灰度离周围的墨比离周围的纸近的（`HOLLOW_GRAY`），填成墨。回填了几块。
fn fill_gray_holes(bin: &mut Binary, gray: &[u8], space: f64) -> usize {
    let (w, h) = (bin.w, bin.h);
    let cap = (HOLLOW_AREA * space * space) as usize;
    let pad = space.round() as usize;
    let mut fill: Vec<usize> = Vec::new();
    let (mut n, mut all) = (0, 0);
    for_each_hole(&bin.data, w, h, cap, |o| {
        if o.area > cap || (o.area as f64) < HOLLOW_MIN * space * space {
            return;
        }
        all += 1;
        let mut lum: Vec<u8> = o.px.iter().map(|&i| gray[i]).collect();
        lum.sort_unstable();
        let inside = lum[((lum.len() - 1) as f64 * HOLLOW_BRIGHT) as usize] as f64;
        let (x0, x1, y0, y1) = (o.x0.saturating_sub(pad), (o.x1 + pad).min(w - 1), o.y0.saturating_sub(pad), (o.y1 + pad).min(h - 1));
        let around = |ink: u8| median_of((y0..=y1).flat_map(|y| (x0..=x1).map(move |x| y * w + x)).filter(|&i| bin.data[i] == ink).map(|i| gray[i]));
        let (black, white) = (around(1), around(0));
        if (inside - black) / (white - black).max(1.0) < HOLLOW_GRAY {
            fill.extend_from_slice(o.px);
            n += 1;
        }
    });
    if (n as f64) < HOLLOW_PAGE * all as f64 {
        return 0;
    }
    for i in fill {
        bin.data[i] = 1;
    }
    n
}

/// 拿网点或细线网纹印成的实心头（1 位扫描件里最常见）：头里黑白相间，按「满不满」量的种子框、模板都够不着。
/// 把墨量在小窗里抹平，抹平后够黑、又容得下一个符头的地方，里头的白填成墨。
///
/// 只在头多半印花了的页上做（`SCREEN_PAGE`）。放在 [`clean_texture`] 之后：先填了头，整页的针孔占比就低过它的门槛，符杠、谱线上的针孔反而没人补。
fn fill_screened(bin: &mut Binary, gray: Option<&[u8]>, space: f64) {
    let (w, h) = (bin.w, bin.h);
    let r = ((space * SCREEN_BLUR).round() as usize).max(1);
    // 每个像素的墨量 0~255：灰度页按本页墨、纸的中位灰度归一，1 位页就是墨点
    let amount: Vec<u8> = match gray {
        None => bin.data.iter().map(|&v| if v != 0 { 255 } else { 0 }).collect(),
        Some(g) => {
            // 墨、纸各数一份灰度直方图，一趟数完；换算按灰度查表
            let mut c = [[0usize; 256]; 2];
            for (&b, &v) in bin.data.iter().zip(g) {
                c[(b != 0) as usize][v as usize] += 1;
            }
            let (black, white) = (median_count(&c[1]), median_count(&c[0]));
            let to: [u8; 256] = std::array::from_fn(|v| ((white - v as f64) / (white - black).max(1.0) * 255.0).clamp(0.0, 255.0) as u8);
            g.iter().map(|&v| to[v as usize]).collect()
        }
    };
    let mean = box_mean(&amount, w, h, r);
    let solid: Vec<u8> = bin.data.iter().zip(&mean).map(|(&b, &m)| (b != 0 || m as f64 > SCREEN_INK * 255.0) as u8).collect();
    let open = ellipse_open(&solid, w, h, (space * SCREEN_RX).round() as i32, (space * SCREEN_RY).round() as i32);
    let mut blobs = vec![0i32; w * h];
    let flat = connected_components(&open, w, h, 0.0, &mut blobs);
    let narrow: Vec<bool> = flat.as_chunks::<8>().0.iter().map(|c| c[3] <= space * SCREEN_WIDE).collect();
    // 待填的白，连成块，逐块数周边挨着纸白的有多少
    let want: Vec<u8> = blobs.iter().zip(&bin.data).map(|(&l, &b)| (l > 0 && b == 0 && narrow[l as usize - 1]) as u8).collect();
    let mut labels = vec![0i32; w * h];
    let flat = connected_components(&want, w, h, 0.0, &mut labels);
    let mut rim = vec![(0u32, 0u32); flat.as_chunks::<8>().0.len()];
    for i in (0..w * h).filter(|&i| want[i] != 0) {
        let (x, y) = (i % w, i / w);
        let (all, white) = &mut rim[labels[i] as usize - 1];
        let near = [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)];
        for j in near.into_iter().flatten().filter(|&j| want[j] == 0) {
            *all += 1;
            *white += (bin.data[j] == 0) as u32;
        }
    }
    let fill: Vec<usize> = (0..w * h)
        .filter(|&i| want[i] != 0 && {
            let (all, white) = rim[labels[i] as usize - 1];
            white as f64 <= SCREEN_OPEN * all as f64
        })
        .collect();
    // 本页是不是这么印的：符头大小的块里，有白可填的占多少
    let mut heads = vec![(0u32, 0u32); narrow.len()];
    for &l in blobs.iter().filter(|&&l| l > 0) {
        heads[l as usize - 1].0 += 1;
    }
    for &i in &fill {
        heads[blobs[i] as usize - 1].1 += 1;
    }
    let of = heads.iter().zip(&narrow).filter(|(_, &n)| n).map(|(c, _)| c);
    let (n, spotty) = of.fold((0u32, 0u32), |(n, k), &(all, white)| (n + 1, k + (white as f64 > SCREEN_SPOT * all as f64) as u32));
    if (spotty as f64) < SCREEN_PAGE * n as f64 {
        return;
    }
    for i in fill {
        bin.data[i] = 1;
    }
}
/// 方窗（半径 `r`）均值，窗出页边的部分不算。
fn box_mean(a: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut row = vec![0u32; w * h];
    for (src, dst) in a.chunks_exact(w).zip(row.chunks_exact_mut(w)) {
        let mut sum: u32 = src[..r.min(w)].iter().map(|&v| v as u32).sum();
        for x in 0..w {
            if x + r < w {
                sum += src[x + r] as u32;
            }
            if x > r {
                sum -= src[x - r - 1] as u32;
            }
            dst[x] = sum / ((x + r).min(w - 1) - x.saturating_sub(r) + 1) as u32;
        }
    }
    let mut col = vec![0u32; w];
    for y in 0..r.min(h) {
        for x in 0..w {
            col[x] += row[y * w + x];
        }
    }
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let n = ((y + r).min(h - 1) - y.saturating_sub(r) + 1) as u32;
        for x in 0..w {
            if y + r < h {
                col[x] += row[(y + r) * w + x];
            }
            if y > r {
                col[x] -= row[(y - r - 1) * w + x];
            }
            out[y * w + x] = (col[x] / n) as u8;
        }
    }
    out
}

fn median_of(it: impl Iterator<Item = u8>) -> f64 {
    let mut c = [0usize; 256];
    for v in it {
        c[v as usize] += 1;
    }
    median_count(&c)
}

/// 灰度直方图的中位。
fn median_count(c: &[usize; 256]) -> f64 {
    let n: usize = c.iter().sum();
    let mut k = 0;
    c.iter().position(|&m| { k += m; k * 2 >= n.max(1) }).unwrap_or(0) as f64
}

/// 把 `soft` 里纵向游程不短于 `min_run` 的像素并进 `bin`。
fn merge_vertical(bin: &mut Binary, soft: &Binary, min_run: usize) {
    let (w, h) = (bin.w, bin.h);
    for x in 0..w {
        let mut y = 0;
        while y < h {
            if soft.data[y * w + x] == 0 {
                y += 1;
                continue;
            }
            let mut e = y;
            while e + 1 < h && soft.data[(e + 1) * w + x] != 0 {
                e += 1;
            }
            if e - y + 1 >= min_run {
                for k in y..=e {
                    bin.data[k * w + x] = 1;
                }
            }
            y = e + 1;
        }
    }
}

/// 只有个别谱行淡：补线前后谱行数一样，可那一行的线是残的。逐行量补线前后沿线有墨的列占比（隔列量，五条线合算），
/// 涨过 `FAINT_GAIN` 的那几行只换它的谱表带（上下各让一格）。回有没有换。
fn merge_faint_staves(bin: &mut Binary, trial: &Binary, staves: &[Staff], u: &Unit) -> bool {
    let tol = ((u.thick / 2.0).round() as i64).max(1);
    let cover = |img: &Binary, s: &Staff| {
        let (mut hit, mut all) = (0usize, 0usize);
        for k in 0..5 {
            let mut x = s.left.max(0.0) as usize;
            while x <= (s.right as usize).min(img.w - 1) {
                let y0 = s.line_y(k, x as f64).round() as i64;
                all += 1;
                if (y0 - tol..=y0 + tol).any(|y| img.ink(x as i64, y)) {
                    hit += 1;
                }
                x += 2;
            }
        }
        if all > 0 {
            hit as f64 / all as f64
        } else {
            1.0
        }
    };
    let mut changed = false;
    for s in staves.iter().filter(|s| !s.one_line) {
        if cover(trial, s) - cover(bin, s) < FAINT_GAIN {
            continue;
        }
        changed = true;
        let sp = s.space();
        let x0 = (s.left - sp).round().max(0.0) as usize;
        let x1 = ((s.right + sp).round() as usize).min(bin.w - 1);
        for x in x0..=x1 {
            let y0 = (s.top(x as f64) - sp).round().max(0.0) as usize;
            let y1 = ((s.bottom(x as f64) + sp).round() as usize).min(bin.h - 1);
            for y in y0..=y1 {
                bin.data[y * bin.w + x] = trial.data[y * bin.w + x];
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 线距 20 的纸上一个头大小的椭圆（中心 40,40），`ink` 说椭圆里哪些像素是墨。
    fn head(ink: impl Fn(usize, usize) -> bool) -> Binary {
        let (w, h) = (80, 80);
        let inside = |x: usize, y: usize| ((x as f64 - 40.0) / 12.0).powi(2) + ((y as f64 - 40.0) / 9.5).powi(2) <= 1.0;
        let data = (0..w * h).map(|i| (inside(i % w, i / w) && ink(i % w, i / w)) as u8).collect();
        Binary { data, w, h }
    }

    #[test]
    fn 网纹印的头填实_空心头不动() {
        let full = head(|_, _| true).data.iter().filter(|&&v| v != 0).count();
        let mut striped = head(|x, y| (x + y) % 3 != 0);
        fill_screened(&mut striped, None, 20.0);
        assert!(striped.data.iter().filter(|&&v| v != 0).count() as f64 > 0.93 * full as f64);
        let ring = head(|x, y| ((x as f64 - 40.0) / 8.0).powi(2) + ((y as f64 - 40.0) / 5.5).powi(2) > 1.0);
        let mut b = head(|x, y| ring.data[y * 80 + x] != 0);
        fill_screened(&mut b, None, 20.0);
        assert_eq!(b.data, ring.data);
    }

    #[test]
    fn 灰墨的内腔填成墨_纸白的内腔留着() {
        let hole = |x: usize, y: usize| (35..45).contains(&x) && (37..43).contains(&y);
        for (g, filled) in [(90u8, true), (230, false)] {
            let mut b = head(|x, y| !hole(x, y));
            let gray: Vec<u8> = (0..80 * 80).map(|i| if hole(i % 80, i / 80) { g } else if b.data[i] != 0 { 40 } else { 240 }).collect();
            assert_eq!(fill_gray_holes(&mut b, &gray, 20.0) > 0, filled);
            assert_eq!(b.data[40 * 80 + 40] != 0, filled);
        }
    }
}
