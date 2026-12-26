//! 拼接主体（[`super::assemble_with`]）：先定全曲的量（[`Plan`]：关联表、声部数、逐系统的调号谱号、混排校准），
//! 再逐系统滚动（[`Asm`]：现行谱号调号拍号、跨行劈开的小节、跨系统的弧与房子松叶），最后合大谱表、切分谱（[`Asm::finish`]）。
//! 各步的算式与次序照原样，只是分段。
use super::*;
use crate::page::Layout;
use crate::spans::voltas::printed_numbers;
use dolce_omr_core::sheet::music::Time;
use dolce_omr_core::text::hanvariant;

/// 全曲先定下来的量（逐系统拼接只读）。
pub(super) struct Plan<'a> {
    pages: &'a [Page],
    c: &'a Constraints,
    mixed: bool,
    profs: Vec<Vec<StaffProfile>>,
    slots_all: Vec<Vec<usize>>,
    /// 声部归属拿不准的（第几个系统, 第几行）
    guesses: Vec<(usize, usize)>,
    nparts: usize,
    /// 各系统的调号读数（同系统互证后各行相同，取第一个读出来的行）。
    sys_keys: Vec<Option<(i8, bool)>>,
    /// 各系统定下来的调号。
    keys: Vec<i8>,
    /// 各声部逐系统的行首谱号读数与定下来的谱号。
    clef_reads: Vec<Vec<Option<(Clef, bool)>>>,
    clefs: Vec<Vec<Option<Clef>>>,
    calib: fuse::Calib,
    /// 全曲汉字词最多几行（拉丁词的行号接在它后面）。
    han_lines: u8,
    total_sys: usize,
    /// 框号是各系统开头自动印的小节号，不是排练号。
    bar_nos: bool,
}

fn lead_of(page: &Page, i: usize) -> f64 {
    page.attrs[i].lead_end.max(page.layout.staves[i].left)
}

impl<'a> Plan<'a> {
    pub(super) fn new(pages: &'a [Page], c: &'a Constraints) -> Plan<'a> {
        // 各系统的行配到哪几个声部；各声部逐系统的行首谱号读数顺着乐曲定下来（行首换谱号少见：孤零零一行读得不同的照前后改）
        let mixed = pages.iter().any(|p| !p.layout.bands.is_empty());
        let profs = profiles(pages);
        let nrows: usize = profs.iter().map(Vec::len).sum();
        // 关联表：给了、每个系统的行数都对得上、声部号不超过总行数（声部再多也多不过行）就照它，否则自动指派
        let (mut slots_all, mut guesses) = match &c.slots {
            Some(s) if s.len() == profs.len() && s.iter().zip(&profs).all(|(a, b)| a.len() == b.len()) && s.iter().flatten().all(|&v| v < nrows.max(1)) => {
                (s.clone(), Vec::new())
            }
            _ => auto_slots(&profs),
        };
        // 声部数：单个系统最多几行，或关联表里最大的声部号 + 1（核对视图「新声部」给的是现有最大号 + 1）
        let nparts = pages
            .iter()
            .flat_map(|p| p.layout.systems.iter().map(|s| s.staves.len()))
            .chain(slots_all.iter().flatten().map(|&v| v + 1))
            .max()
            .unwrap_or(0);
        let sys_keys: Vec<Option<(i8, bool)>> = pages
            .iter()
            .flat_map(|p| p.layout.systems.iter().map(move |sys| sys.staves.iter().filter_map(|&i| p.attrs[i].key.map(|k| (k.fifths, p.attrs[i].key_sure))).next()))
            .collect();
        // 各系统行中最后换成的调号（取第一个有行中换调号的行）：下一系统行首读数与它相同的是换调后的新调，不当孤零零的误读照前后改
        let sys_end_keys: Vec<Option<i8>> = pages
            .iter()
            .flat_map(|p| p.layout.systems.iter().map(move |sys| sys.staves.iter().find_map(|&i| p.attrs[i].changes.iter().filter_map(|c| c.attrs.key).next_back().map(|k| k.fifths))))
            .collect();
        let mut keys = settle_keys(&sys_keys, &sys_end_keys);
        for (n, k) in keys.iter_mut().enumerate() {
            if let Some(f) = c.key_at(n) {
                *k = f;
            }
        }
        let mut clef_reads: Vec<Vec<Option<(Clef, bool)>>> = vec![Vec::new(); nparts];
        // 各声部各系统行中最后换成的谱号（含行末的预告谱号）：下一系统行首读数与它相同的是换过的谱号，不当孤零零的误读照前后改
        let mut clef_ends: Vec<Vec<Option<Clef>>> = vec![Vec::new(); nparts];
        let mut sys_no = 0;
        for page in pages {
            for sys in &page.layout.systems {
                let ra: Vec<&RowAttrs> = sys.staves.iter().map(|&i| &page.attrs[i]).collect();
                // 简线混排谱里只有一行谱表的系统就是旋律，一律归第一个声部（按特征配会落到靠下的声部，各行在两个声部间来回跳）
                if mixed && slots_all[sys_no].len() == 1 {
                    slots_all[sys_no] = vec![0];
                    guesses.retain(|g| g.0 != sys_no);
                }
                for r in clef_reads.iter_mut() {
                    r.push(None);
                }
                for r in clef_ends.iter_mut() {
                    r.push(None);
                }
                for (k, &p) in slots_all[sys_no].iter().enumerate() {
                    if let Some(c) = ra[k].clef {
                        *clef_reads[p].last_mut().unwrap() = Some((c, ra[k].clef_sure));
                    }
                    if let Some(c) = ra[k].changes.iter().filter_map(|c| c.attrs.clef).next_back() {
                        *clef_ends[p].last_mut().unwrap() = Some(c);
                    }
                }
                sys_no += 1;
            }
        }
        let mut clefs: Vec<Vec<Option<Clef>>> = clef_reads.iter().map(|r| settle(r, |_, _| false)).collect();
        for (p, cs) in clefs.iter_mut().enumerate() {
            for n in 1..cs.len() {
                if let (Some((v, _)), Some(e)) = (clef_reads[p][n], clef_ends[p][n - 1]) {
                    if v == e {
                        cs[n] = Some(v);
                    }
                }
            }
        }
        for (p, cs) in clefs.iter_mut().enumerate() {
            for (n, cl) in cs.iter_mut().enumerate() {
                if let Some(f) = c.clef_at(n, p) {
                    *cl = Some(f);
                }
            }
        }
        let calib = calibrate(pages, &slots_all, &clefs, &keys);
        let han_lines = pages.iter().flat_map(|p| p.text.rows.iter()).flat_map(|r| r.lyrics.iter()).filter(|l| !l.latin).map(|l| l.number).max().unwrap_or(0);
        let total_sys: usize = pages.iter().map(|p| p.layout.systems.len()).sum();
        Plan { pages, c, mixed, profs, slots_all, guesses, nparts, sys_keys, keys, clef_reads, clefs, calib, han_lines, total_sys, bar_nos: system_numbers(pages) }
    }
}

/// 混排谱：全曲的简谱校准（横向平移、「1」的位置）。
fn calibrate(pages: &[Page], slots_all: &[Vec<usize>], clefs: &[Vec<Option<Clef>>], keys: &[i8]) -> fuse::Calib {
    let mut rows: Vec<(fuse::Ctx, &RowNotes)> = Vec::new();
    let mut n = 0;
    for page in pages {
        for sys in &page.layout.systems {
            for (k, &i) in sys.staves.iter().enumerate() {
                if let Some(jp) = page.layout.jianpu.iter().find(|r| r.staff == i) {
                    let c = clefs[slots_all[n][k]][n].unwrap_or(Clef::TREBLE);
                    rows.push((fuse::Ctx { si: i, st: &page.layout.staves[i], lead: lead_of(page, i), jp, clef: c, key: Key { fifths: keys[n] } }, &page.notes[i]));
                }
            }
            n += 1;
        }
    }
    let calib = fuse::calibrate(&rows);
    if std::env::var("OMR_MIXED_DEBUG").is_ok() {
        for (pn, page) in pages.iter().enumerate() {
            for b in &page.layout.bands {
                let n = page.layout.jianpu.iter().find(|r| r.staff == b.staff).map_or(0, |r| r.notes.len());
                eprintln!("页{} 简谱带 → 谱行{}（量自{}）y{:.0}~{:.0} 小节线{} 读出{}个音", pn + 1, b.staff, b.anchor, b.y0, b.y1, b.bars.len(), n);
            }
        }
        eprintln!("校准 {calib:?}");
    }
    calib
}

/// 逐系统拼接滚动的状态。
pub(super) struct Asm {
    parts: Vec<Part>,
    /// 各声部现行的谱号、调号。
    clef: Vec<Option<Clef>>,
    key: Vec<Option<Key>>,
    /// 现行拍号。
    time: Option<Time>,
    /// 上一个系统行末没印右线（跨行劈开的小节）。
    prev_open: bool,
    /// 上一个系统末小节的宽度（相对它那一行常见的小节宽；没有为 0）。
    prev_tail: f64,
    doubts: Vec<Doubt>,
    stats: Stats,
    fused: fuse::Stats,
    /// 各声部的弧（两端定了的）与等下一个系统接的半条。
    span_recs: Vec<Vec<SpanRec>>,
    pending: Vec<Vec<Pending>>,
    cross_spans: Vec<spans::CrossSpan>,
    /// 各声部画到行尾、还没收的房子。
    open_volta: Vec<Option<Ending>>,
    /// 各声部画到行尾、等下一个系统接着的松叶。
    open_wedge: Vec<OpenWedge>,
    /// 各声部画到行尾、没有收口的八度线。
    open_octave: Vec<OpenOctave>,
    geom: Vec<PageGeom>,
    pub(super) ids: Ids,
    systems: Vec<SystemLayout>,
    row_no: usize,
    sys_no: usize,
}

/// 一个系统拼接时的上下文（小节边界定了之后不再变）。
struct Sys<'p> {
    page: &'p Page,
    f: &'p Layout,
    pn: usize,
    si: usize,
    sys_i: usize,
    sys_key: Key,
    slots: Vec<usize>,
    rows: &'p [usize],
    ra: Vec<&'p RowAttrs>,
    bs: Vec<Bound>,
    /// 行末没印右线的半截小节。
    open: bool,
    /// 行首起始线上的反复开始（记在第一小节上）。
    lead_rep: bool,
    lead: f64,
    implicit: bool,
    count: usize,
    from: usize,
    /// 用户在这个系统改的拍号。
    forced: Option<Time>,
    bars: Vec<Bar>,
    /// 多小节休止：(系统内第几小节, 后面插几小节)。
    extra: Vec<(usize, usize)>,
    added: usize,
    head_med: f64,
}

impl Sys<'_> {
    fn bar_of(&self, x: f64) -> usize {
        self.bs.iter().filter(|b| b.x < x).count().min(self.count - 1)
    }

    /// 原第 j 小节（系统内）展开后的下标。
    fn shifted(&self, j: usize) -> usize {
        j + self.extra.iter().filter(|e| e.0 < j).map(|e| e.1).sum::<usize>()
    }

    fn lead_rect(&self, k: usize) -> Rect {
        let f = self.f;
        let s = &f.staves[self.rows[k]];
        let x1 = self.page.attrs[self.rows[k]].lead_end.max(s.left + s.space());
        Rect::new(s.left / f.up, s.top(s.left) / f.up, (x1 - s.left) / f.up, (s.bottom(s.left) - s.top(s.left)) / f.up)
    }

    /// 满拍裁决用的各小节应有时值：从这个系统起头的拍号起，行中换拍号的从那一小节起。交回本系统末的现行拍号。
    fn bar_wants(&self, mut now: Option<Time>, last_sys: bool) -> (Vec<Bar>, Option<Time>) {
        let (bs, count) = (&self.bs, self.count);
        let plain = |b: Option<&Bound>| b.is_none_or(|b| b.style == BarStyle::Regular && !b.rep_end && !b.rep_start);
        let bars = (0..count)
            .map(|j| {
                if let Some(t) = self.rows.iter().flat_map(|&i| self.page.attrs[i].changes.iter()).filter(|c| self.bar_of(c.x) == j).filter_map(|c| c.attrs.time).next() {
                    now = Some(t);
                }
                let edge = (j == 0 && (self.from == 0 || self.implicit)) || (j + 1 == count && (self.open || last_sys));
                let left = if j == 0 { None } else { bs.get(j - 1) };
                Bar { want: now.map(measure_divisions), loose: edge || !plain(bs.get(j)) || !plain(left) }
            })
            .collect();
        (bars, now)
    }

    /// 一行谱的空小节，小节线样式与反复记号先填好。
    fn row_measures(&self) -> Vec<Measure> {
        let count = self.count;
        let mut ms: Vec<Measure> = (0..count).map(|_| Measure::default()).collect();
        for j in 0..count {
            // 行末没印右线的半截小节（`bs` 里没有这一条）：GT 记不了「没印」，照普通线写
            let Some(b) = self.bs.get(j) else { continue };
            if b.style != BarStyle::Regular {
                ms[j].right = Some(b.style);
            }
            // 反复结束：点在线左，样式按细 + 粗；反复开始：点在线右，记在下一小节的左线上
            if b.rep_end {
                ms[j].repeat_end = true;
                ms[j].right = Some(BarStyle::LightHeavy);
            }
            if b.rep_start && j + 1 < count {
                ms[j + 1].repeat_start = true;
                if !b.rep_end {
                    ms[j].right = None;
                }
            }
        }
        ms
    }

    /// 谱面上什么都没印的小节（矢量路线判的，见 `RowNotes::blank`）记一个整小节休止：Guitar Pro 导出的谱空小节不印休止，
    /// 写出时空着的小节没有时值，后面的软件读成零长或报错；与多小节休止展开补的同一个记法。
    fn fill_blank(&self, ms: &mut [Measure], notes: &RowNotes) {
        for (j, m) in ms.iter_mut().enumerate() {
            let Some(b) = self.bs.get(j) else { continue };
            let x0 = if j == 0 { self.lead } else { self.bs[j - 1].x };
            let mid = (x0 + b.x) / 2.0;
            if m.events.is_empty() && notes.blank.iter().any(|&(a, z)| a <= mid && mid <= z) {
                m.events.push(Event::new(vec![], score::NoteType::Whole, 0, None));
            }
        }
    }
}

/// 小节边界：各行小节线按 x 归成一处，去掉系统起始线（交回它上面的反复开始），行末没音的不算劈开，单独一根粗线改样式。
fn edges(page: &Page, rows: &[usize], notes: &[RowNotes], last_sys: bool) -> (Vec<Bound>, bool, bool) {
    let f = &page.layout;
    let (mut bs, open) = bounds(page, rows);
    // 行首区后面紧跟的小节线（调号后才印的反复开始线等）前面一个音、一个休止都没有：是系统的起始线，不另开一个空小节；
    // 它的反复开始记在第一小节上
    let lead0 = rows.iter().map(|&i| page.attrs[i].lead_end).fold(f64::MIN, f64::max);
    let mut lead_rep = false;
    if let Some(b0) = bs.first().filter(|b| b.x - lead0 <= f.unit.space * LEAD_BAR_GAP && !b.rep_end) {
        let empty = rows.iter().all(|&i| {
            let n = &notes[i];
            !n.chords.iter().any(|c| c.x < b0.x) && !n.rests.iter().any(|r| r.x < b0.x)
        });
        if empty && bs.len() >= 2 {
            lead_rep = b0.rep_start;
            bs.remove(0);
        }
    }
    // 行末最后一条小节线之后一个音、一个休止都没有（只印着下一行的提示拍号、提示调号）：不是跨行劈开的半截小节
    let open = open
        && bs.last().is_none_or(|bl| {
            rows.iter().any(|&i| {
                let n = &notes[i];
                n.chords.iter().any(|c| c.x > bl.x) || n.rests.iter().any(|r| r.x > bl.x)
            })
        });
    // 单独一根粗线不成样式（行末收尾的线扫出来常偏粗）：全曲最后一条当终止线，后面紧跟着换调号的是粘住的双纵线（换调处照例印双纵线），其余当普通线
    let rekeyed = |x: f64| rows.iter().any(|&i| page.attrs[i].changes.iter().any(|c| c.attrs.key.is_some() && (c.x - x).abs() <= f.unit.space * BOUND_XTOL));
    let nb = bs.len();
    for (j, b) in bs.iter_mut().enumerate() {
        if b.style == BarStyle::Heavy {
            b.style = if last_sys && j + 1 == nb && !open {
                BarStyle::LightHeavy
            } else if rekeyed(b.x) {
                BarStyle::LightLight
            } else {
                BarStyle::Regular
            };
        }
    }
    (bs, open, lead_rep)
}

impl Asm {
    pub(super) fn new(plan: &Plan) -> Asm {
        let (pages, nparts) = (plan.pages, plan.nparts);
        let geom: Vec<PageGeom> = pages
            .iter()
            .enumerate()
            .map(|(pn, p)| PageGeom {
                pn: pn + 1,
                jianpu: p.layout.bands.len(),
                staves: p
                    .layout
                    .staves
                    .iter()
                    .map(|s| {
                        let cx = (s.left + s.right) / 2.0;
                        StaffGeom { line_ys: (0..5).map(|k| px(s.y_of(cx, (k * 2) as f64) / p.layout.up)).collect(), bars: Vec::new() }
                    })
                    .collect(),
            })
            .collect();
        let mut ids = Ids::new(pages);
        apply_pins(pages, &mut ids.notes, &plan.c.pins);
        apply_adds(&mut ids.notes, &plan.c.adds);
        Asm {
            parts: (0..nparts).map(|_| Part::default()).collect(),
            clef: vec![None; nparts],
            key: vec![None; nparts],
            time: None,
            prev_open: false,
            prev_tail: 0.0,
            doubts: Vec::new(),
            stats: Stats::default(),
            fused: fuse::Stats::default(),
            span_recs: (0..nparts).map(|_| Vec::new()).collect(),
            pending: (0..nparts).map(|_| Vec::new()).collect(),
            cross_spans: Vec::new(),
            open_volta: vec![None; nparts],
            open_wedge: vec![None; nparts],
            open_octave: vec![None; nparts],
            geom,
            ids,
            systems: Vec::new(),
            row_no: 0,
            sys_no: 0,
        }
    }

    /// 拼第 pn 页的第 si 个系统。
    pub(super) fn system(&mut self, plan: &Plan, pn: usize, si: usize) {
        let page = &plan.pages[pn];
        let f = &page.layout;
        let sys = &f.systems[si];
        let sys_i = self.sys_no;
        self.sys_no += 1;
        let rows = &sys.staves;
        let last_sys = pn + 1 == plan.pages.len() && si + 1 == f.systems.len();
        let (bs, open, lead_rep) = edges(page, rows, &self.ids.notes[pn], last_sys);
        let nb = bs.len();
        // 跨行劈开的小节（暂按宽度估，音符层落地后改按拍数）：上一行末小节与这一行首小节都比本行常见的小节窄、合起来不过一个半
        let lead = rows.iter().map(|&i| page.attrs[i].lead_end).fold(f64::MIN, f64::max);
        let widths: Vec<f64> = bs.windows(2).map(|w| w[1].x - w[0].x).collect();
        let med = dolce_omr_core::geom::median(&widths, 0.0);
        let first_w = bs.first().map_or(f64::MAX, |b| b.x - lead);
        let first_r = if med > 0.0 { first_w / med } else { f64::MAX };
        let implicit = self.prev_open || (self.prev_tail > 0.0 && first_r < 0.7 && self.prev_tail < 0.85 && first_r + self.prev_tail <= 1.35);
        let tail_w = if !open && nb >= 2 { bs[nb - 1].x - bs[nb - 2].x } else { 0.0 };
        let count = bs.len() + open as usize;
        let from = self.parts.first().map_or(0, |p| p.measures.len());
        let mut sc = Sys {
            page,
            f,
            pn,
            si,
            sys_i,
            sys_key: Key { fifths: plan.keys[sys_i] },
            slots: plan.slots_all[sys_i].clone(),
            rows,
            ra: rows.iter().map(|&i| &page.attrs[i]).collect(),
            bs,
            open,
            lead_rep,
            lead,
            implicit,
            count,
            from,
            forced: plan.c.time_at(sys_i),
            bars: Vec::new(),
            extra: Vec::new(),
            added: 0,
            head_med: 0.0,
        };
        // 满拍裁决：这个系统起头的拍号（本系统读到、够格的；否则沿用），行中换拍号的从那一小节起
        // 用户在这个系统改了拍号：当作读出、够格
        let read = sc.forced.or_else(|| rows.iter().filter_map(|&i| page.attrs[i].time).next());
        let votes = if sc.forced.is_some() { 2 } else { rows.iter().map(|&i| page.attrs[i].time_votes).max().unwrap_or(0) };
        let now = read.filter(|t| from == 0 || votes >= 2 || (rows.len() == 1 && t.symbol == dolce_omr_core::sheet::music::TimeSymbol::Normal)).or(self.time);
        let (bars, now) = sc.bar_wants(now, self.sys_no == plan.total_sys);
        sc.bars = bars;
        let mut sys_notes = self.fuse_rows(plan, &sc);
        sc.head_med = page_med(page);
        let (flags, st) = meter::settle_system(f, rows, &mut sys_notes, &|x| sc.bar_of(x), &sc.bars, sc.head_med);
        self.stats += st;
        // 多小节休止：第 j 小节印着 n 小节的，各声部在它后面插 n − 1 个整小节休止（GT 照展开后的小节记）
        for r in sys_notes.iter().flat_map(|rn| rn.rests.iter()).filter(|r| r.measures >= 2) {
            let j = sc.bar_of(r.x);
            match sc.extra.iter_mut().find(|e| e.0 == j) {
                Some(e) => e.1 = e.1.max(r.measures as usize - 1),
                None => sc.extra.push((j, r.measures as usize - 1)),
            }
        }
        sc.extra.sort_unstable();
        sc.added = sc.extra.iter().map(|e| e.1).sum();
        for fl in flags {
            let s = &f.staves[rows[fl.row]];
            let x0 = if fl.bar == 0 { lead } else { sc.bs[fl.bar - 1].x };
            let x1 = sc.bs.get(fl.bar).map_or(s.right, |b| b.x);
            let up = f.up;
            let at = Locus { page: pn + 1, system: sys_i, row: fl.row, measure: Some(from + sc.shifted(fl.bar)), note: None };
            self.doubts.push(Doubt::new(at, Rect::new(x0 / up, s.top(x0) / up, (x1 - x0) / up, (s.bottom(x0) - s.top(x0)) / up), fl.code).with_note(fl.note));
        }
        // 沿用来的调号、谱号（这个系统 / 这一行没读出来）
        if plan.sys_keys[sys_i].is_none() && sc.sys_key.fifths != 0 {
            self.doubts.push(Doubt::new(Locus { page: pn + 1, system: sys_i, row: 0, measure: Some(from), note: None }, sc.lead_rect(0), codes::KEY_CARRIED));
        }
        for (k, &p) in sc.slots.iter().enumerate() {
            if plan.clef_reads[p][sys_i].is_none() {
                self.doubts.push(Doubt::new(Locus { page: pn + 1, system: sys_i, row: k, measure: Some(from), note: None }, sc.lead_rect(k), codes::CLEF_CARRIED));
            }
        }
        if let Some(&(_, k)) = plan.guesses.iter().find(|g| g.0 == sys_i) {
            self.doubts.push(Doubt::new(Locus { page: pn + 1, system: sys_i, row: k, measure: Some(from), note: None }, sc.lead_rect(k), codes::PART_GUESS));
        }
        // 六线谱没读成的，一页报一处（整行休止的本来就没有品位）
        if si == 0 {
            let unread = page.layout.tabs.iter().find(|t| t.frets.is_empty() && !page.notes[t.staff].chords.is_empty()).map(|t| &t.tab).or(page.layout.stray_tabs.first());
            if let Some(r) = unread.map(|t| t.rect()) {
                let at = Locus { page: pn + 1, system: sys_i, row: 0, measure: Some(from), note: None };
                self.doubts.push(Doubt::new(at, Rect::new(r.x / f.up, r.y / f.up, r.w / f.up, r.h / f.up), codes::TAB_UNREAD));
            }
        }
        let mut used = vec![false; plan.nparts];
        let mut layout = Vec::new();
        let mut sys_anchors: Vec<Vec<Anchor>> = vec![Vec::new(); rows.len()];
        let mut sys_beats = sys_anchors.clone();
        for k in 0..rows.len() {
            used[sc.slots[k]] = true;
            let (anchors, beats, rl) = self.row(plan, &sc, k, &sys_notes[k]);
            sys_anchors[k] = anchors;
            sys_beats[k] = beats;
            layout.push(rl);
        }
        self.unprinted_parts(plan, &sc, &used);
        self.cross_arcs(&sc, &sys_anchors);
        self.cross_wedges(&sc, &sys_beats);
        // 沿用到下一系统的是本系统末的现行拍号：行首够格的读数，加上行中（小节线后）的切换（裴克经文诗歌 036 第三行 `|:` 后换 3/4，之后各行都是 3/4）
        if now.is_some() {
            self.time = now;
        }
        self.prev_open = open && !sc.bs.is_empty();
        // 末小节的宽度折成「本行常见小节宽」的倍数，留给下一行比（各行线距、疏密不同，不直接比像素）
        self.prev_tail = if med > 0.0 { tail_w / med } else { 0.0 };
        let top = f.staves[rows[0]].top(f.staves[rows[0]].left) / f.up;
        self.systems.push(SystemLayout { page: pn + 1, top, bars: count, rows: layout, staves: rows.clone() });
    }

    /// 本系统各行的音符；混排谱先照简谱行纠（音高、时值、补漏删假），再验满拍。
    fn fuse_rows(&mut self, plan: &Plan, sc: &Sys) -> Vec<RowNotes> {
        let mut sys_notes: Vec<RowNotes> = sc.rows.iter().map(|&i| self.ids.notes[sc.pn][i].clone()).collect();
        let xs: Vec<f64> = sc.bs.iter().map(|b| b.x).collect();
        let wants: Vec<Option<u32>> = sc.bars.iter().map(|b| b.want).collect();
        let loose: Vec<bool> = sc.bars.iter().map(|b| b.loose).collect();
        for (k, &i) in sc.rows.iter().enumerate() {
            if let Some(jp) = sc.f.jianpu.iter().find(|r| r.staff == i) {
                let c = plan.clefs[sc.slots[k]][sc.sys_i].unwrap_or(Clef::TREBLE);
                let cx = fuse::Ctx { si: i, st: &sc.f.staves[i], lead: lead_of(sc.page, i), jp, clef: c, key: sc.sys_key };
                self.fused += fuse::apply(&cx, &mut sys_notes[k], &xs, &wants, &loose, &plan.calib);
                fuse::attach_graces(&cx, &mut sys_notes[k], &plan.calib);
            }
        }
        sys_notes
    }

    /// 系统里第 k 行谱拼进它的声部。交回这一行的文字拍点（跨谱表的弧要用）、松叶拍点与版面摘要。
    fn row(&mut self, plan: &Plan, sc: &Sys, k: usize, notes: &RowNotes) -> (Vec<Anchor>, Vec<Anchor>, RowLayout) {
        let (f, page, pn, i, p) = (sc.f, sc.page, sc.pn, sc.rows[k], sc.slots[k]);
        let a = sc.ra[k];
        let count = sc.count;
        let mut ms = sc.row_measures();
        let (at, c, kk) = self.row_attrs(plan, sc, k);
        ms[0].attrs = at;
        let (mut anchors, mut beats, seq_len) = self.place_notes(sc, k, notes, c, kk, &mut ms);
        sc.fill_blank(&mut ms, notes);
        self.voltas(sc, k, &mut ms);
        // 线性符号：弧、松叶按 x 挂到和弦上
        anchors.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.voice.cmp(&b.voice)));
        let sp_row = f.staves[i].space();
        let arcs: Vec<(usize, &Arc)> = page.spans.arcs.iter().enumerate().filter(|(_, a)| a.staff == i && a.end_staff == i).collect();
        let here = Locus { page: pn + 1, system: sc.sys_i, row: k, measure: None, note: None };
        row_arcs(&arcs, &anchors, &ms, sc.from, sp_row, f.vector, sc.sys_i, &mut self.pending[p], &mut self.span_recs[p], &mut self.ids, here, &mut self.doubts);
        // 延长记号的拱也像弧
        let fermata = |x: f64| notes.chords.iter().map(|c| (c.x, &c.arts)).chain(notes.rests.iter().map(|r| (r.x, &r.arts))).any(|(cx, v)| (cx - x).abs() <= 1.3 * sp_row && v.contains(&dolce_omr_core::sheet::score::Art::Fermata));
        for l in page.spans.loose.iter().filter(|l| l.staff == i && !fermata(l.rect.cx())) {
            self.doubts.push(Doubt::new(Locus { measure: Some(sc.from + sc.shifted(sc.bar_of(l.rect.cx()))), ..here }, self.ids.at(l.rect).rect, codes::SLUR_LOOSE));
        }
        let octaves: Vec<_> = page.text.octaves.iter().filter(|o| o.staff == i).collect();
        row_octaves(&octaves, &anchors, &mut ms, sp_row, f.staves[i].right, sc.sys_i, &mut self.open_octave[p], &mut self.parts[p].measures, &self.ids);
        let sys_anchors = anchors.clone();
        // 吉他谱：TAB 的品位按 x 配给同一列的音
        if let Some(tr) = page.layout.tabs.iter().find(|t| t.staff == i) {
            let cols: Vec<(f64, usize, usize)> = anchors.iter().map(|a| (a.x, a.bar, a.event)).collect();
            crate::tab::fuse::pair_row(&tr.frets, &cols, &mut ms, sp_row);
        }
        let wedges: Vec<&Wedge> = page.spans.wedges.iter().filter(|w| w.staff == i).collect();
        let rests: Vec<Anchor> = beats.clone();
        beats.extend(anchors.iter().copied());
        beats.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.voice.cmp(&b.voice)));
        let bar_of = |x: f64| sc.bar_of(x);
        row_wedges(&wedges, &beats, &mut ms, &bar_of, sp_row, (lead_of(page, i), f.staves[i].right), sc.sys_i, &mut self.open_wedge[p], &mut self.parts[p].measures, &self.ids);
        let dx = SAME_ONSET * f.staves[i].space();
        let closed = close_word(&self.parts[p].measures, &anchors, &page.text.rows[i], f.staves[i].space());
        let mut row_text = std::borrow::Cow::Borrowed(closed.as_ref().unwrap_or(&page.text.rows[i]));
        // 全曲第一行谱上方是页眉区：标题字距也拉得开，认成上方歌词的不算
        if sc.sys_i == 0 && sc.rows[0] == i && row_text.lyrics.iter().any(|l| l.above) {
            row_text.to_mut().lyrics.retain(|l| !l.above);
        }
        // 续页最上面换了一首曲子：曲名与署名挂在那行谱上（首页的是页眉）
        if let Some(t) = row_text.title.clone().filter(|_| sc.sys_i > 0) {
            row_text.to_mut().marks.push(t);
        }
        attach_text(&mut ms, anchors, &rests, (i, &row_text), dx, plan.han_lines, plan.bar_nos, &bar_of, &mut self.ids);
        // 行中切换：落在哪个小节；最后一条小节线之后的（行末预告）不属于这一行
        for ch in &a.changes {
            let j = sc.bs.iter().filter(|b| b.x < ch.x).count();
            if j >= count {
                continue;
            }
            if let Some(c) = ch.attrs.clef {
                self.clef[p] = Some(c);
            }
            if let Some(k) = ch.attrs.key {
                self.key[p] = Some(k);
            }
            if j > 0 && ms[j].attrs.is_empty() && ch.x - sc.bs[j - 1].x < f.unit.space * 4.0 {
                ms[j].attrs = ch.attrs;
            } else {
                // 换在哪一刻：右边第一个音（休止）的起拍；右边没有音的（小节末印的谱号，管下一小节起）记小节末
                let es = &ms[j].events;
                let right = beats.iter().filter(|b| b.bar == j && b.x > ch.x).filter_map(|b| es.get(b.event)).map(|e| e.onset).min();
                let onset = right.unwrap_or_else(|| es.iter().map(|e| e.onset + e.divisions()).max().unwrap_or(0));
                ms[j].mid.push(Attrs { onset: (onset > 0).then_some(onset), ..ch.attrs });
            }
        }
        // 核对几何：印着的各小节（多小节休止展开之前）的右线与里面各音的框
        self.geom[pn].staves[i].bars = (0..count)
            .map(|j| BarGeom {
                right: px(sc.bs.get(j).map_or(f.staves[i].right, |b| b.x) / f.up),
                notes: ms[j].events.iter().flat_map(|e| e.src.iter()).filter_map(|h| h.src.at).map(|a| NoteGeom { bx: a.rect.into() }).collect(),
            })
            .collect();
        expand_multi_rests(&mut ms, &sc.extra, sc.from, &mut self.span_recs[p], &mut self.pending[p]);
        ms[0].new_system = true;
        ms[0].new_page = sc.si == 0 && pn > 0;
        ms[0].implicit = sc.implicit;
        ms[0].repeat_start |= sc.lead_rep;
        self.parts[p].measures.extend(ms);
        let rl = RowLayout { row: self.row_no, part: p, from: sc.from, to: sc.from + count + sc.added - 1, space: f.staves[i].space(), seq_len };
        self.row_no += 1;
        (sys_anchors, beats, rl)
    }

    /// 第 k 行第一小节的属性（谱号、调号、拍号有变才记），顺带更新现行谱号调号。交回属性与这一行行首的谱号、调号。
    fn row_attrs(&mut self, plan: &Plan, sc: &Sys, k: usize) -> (Attrs, Clef, Key) {
        let (p, a) = (sc.slots[k], sc.ra[k]);
        let first = sc.from == 0;
        let mut at = Attrs::default();
        // 谱号：整曲定下来的那个（全曲都没读出的声部按高音谱号）
        let c = plan.clefs[p][sc.sys_i].unwrap_or(Clef::TREBLE);
        if first || self.clef[p] != Some(c) {
            at.clef = Some(c);
        }
        self.clef[p] = Some(c);
        // 打击乐谱表：自己读出调号的（谱面印着）照全系统的调号，没印的记 C 调
        let kk = if a.clef.is_some_and(|c| c.sign == dolce_omr_core::sheet::music::ClefSign::Percussion) && a.key.is_none_or(|k| k.fifths == 0) { Key::default() } else { sc.sys_key };
        if first || self.key[p] != Some(kk) {
            at.key = Some(kk);
        }
        self.key[p] = Some(kk);
        // 拍号：曲首照读数；后面的系统只收「与现行不同、且同系统两行以上各自读出同一个」的（单行系统只收数字拍号）
        if let Some(t) = sc.forced.or(a.time) {
            let strong = sc.forced.is_some() || a.time_votes >= 2 || (sc.rows.len() == 1 && t.symbol == dolce_omr_core::sheet::music::TimeSymbol::Normal);
            if first || (self.time != Some(t) && strong) {
                at.time = Some(t);
            }
        }
        (at, c, kk)
    }

    /// 音：按 x 落进小节；音高按那一处现行的谱号（行首的 + x 之前的行中切换）与调号。
    /// 一行谱至多两个声部：各元素的起拍时刻与声部由本小节的时间线定（[`voices`]）。
    /// 交回文字要挂的拍点（各和弦）、松叶能多挂的拍点（休止）与这一行的拍点数。
    fn place_notes(&mut self, sc: &Sys, k: usize, notes: &RowNotes, c: Clef, kk: Key, ms: &mut [Measure]) -> (Vec<Anchor>, Vec<Anchor>, usize) {
        let (f, pn, i, a) = (sc.f, sc.pn, sc.rows[k], sc.ra[k]);
        let head_med = sc.head_med;
        let ids = &mut self.ids;
        let mut seq_len = 0;
        let dx = SAME_ONSET * f.staves[i].space();
        // 和弦与休止按 x 合成一条序列
        let mut items: Vec<(f64, Option<&Chord>, Option<&Rest>)> = notes.chords.iter().map(|c| (c.x, Some(c), None)).chain(notes.rests.iter().map(|r| (r.x, None, Some(r)))).collect();
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        // 文字要挂的拍点：这一行各和弦的 (x, 小节, 事件)
        let mut anchors: Vec<Anchor> = Vec::new();
        // 松叶能挂的拍点：和弦与休止
        let mut beats: Vec<Anchor> = Vec::new();
        // 排查残墨（`OMR_RESIDUAL`）：按 x 落进小节，记成可疑
        for r in &notes.residual {
            let j = sc.bar_of(r.x);
            let at = Locus { page: pn + 1, system: sc.sys_i, row: k, measure: Some(sc.from + sc.shifted(j)), note: None };
            let rect = ids.at(head_rect(r.x, r.y, f.staves[i].space())).rect;
            self.doubts.push(Doubt::new(at, rect, codes::INK_RESIDUAL).with_note(format!("pos {} {}", r.pos, r.what)));
        }
        let mut n0 = 0;
        while n0 < items.len() {
            let j = sc.bar_of(items[n0].0);
            let n1 = (n0..items.len()).find(|&n| sc.bar_of(items[n].0) != j).unwrap_or(items.len());
            let want = sc.bars[j].want.unwrap_or(4 * dolce_omr_core::sheet::score::DIVISIONS);
            let tl: Vec<(f64, f64, u32, Option<bool>)> = items[n0..n1]
                .iter()
                .map(|&(x, ch, rest)| match (ch, rest) {
                    (Some(c), _) => (x, c.heads.iter().map(|h| h.y).sum::<f64>() / c.heads.len() as f64, meter::chord_dur(c), c.stem.map(|s| s.up)),
                    (_, Some(r)) => (x, r.y, meter::rest_len(r, want), None),
                    _ => unreachable!(),
                })
                .collect();
            let beams: Vec<u32> = items[n0..n1].iter().map(|&(_, ch, _)| ch.filter(|c| c.beamed).map_or(0, |c| c.beam)).collect();
            let place = voices(&tl, &beams, dx);
            // 临时记号在本小节内对同一音名同一八度一直有效
            let mut held: std::collections::HashMap<(u8, i8), i8> = std::collections::HashMap::new();
            for (&(_, ch, rest), &(onset, voice)) in items[n0..n1].iter().zip(&place) {
                let Some(ch) = ch else {
                    let r = rest.unwrap();
                    let src = vec![HeadSrc { pitch: None, src: ids.src(r.rid, RidKind::Note, Rect::new(r.rect.0, r.rect.1, r.rect.2, r.rect.3)) }];
                    ms[j].events.push(Event { onset, voice, tuplet: r.tuplet, arts: r.arts.clone(), src, alts: meter::rest_menu(r), ..Event::new(vec![], r.ntype, r.dots, None) });
                    beats.push(Anchor { x: r.x, y: r.y, bar: j, event: ms[j].events.len() - 1, voice });
                    continue;
                };
                let (mut c_at, mut k_at) = (c, kk);
                for x in a.changes.iter().filter(|x| x.x < ch.x) {
                    c_at = x.attrs.clef.unwrap_or(c_at);
                    k_at = x.attrs.key.unwrap_or(k_at);
                }
                // 倚音上印的临时记号同主音一样管到小节末
                let mut grace_shown: Vec<(Pitch, i8)> = Vec::new();
                let mut gs: Vec<Vec<Pitch>> = ch.graces.iter().map(|g| g.iter().map(|&(pos, acc)| {
                    let mut p = c_at.pitch_at(pos);
                    p.alter = match acc {
                        Some(a) => {
                            held.insert((p.step, p.octave), a);
                            grace_shown.push((Pitch { alter: a, ..p }, a));
                            a
                        }
                        None => held.get(&(p.step, p.octave)).copied().unwrap_or(k_at.alter_of(p.step)),
                    };
                    p
                }).collect()).collect();
                let mut shown: Vec<(Pitch, i8)> = Vec::new();
                let mut ps: Vec<_> = ch.heads.iter().map(|h| {
                    let mut p = c_at.pitch_at(h.pos);
                    p.alter = match h.acc {
                        Some(a) => {
                            held.insert((p.step, p.octave), a);
                            shown.push((Pitch { alter: a, ..p }, a));
                            a
                        }
                        None => held.get(&(p.step, p.octave)).copied().unwrap_or(k_at.alter_of(p.step)),
                    };
                    p
                }).collect();
                // 八度线罩着的音记实际音高；临时记号按谱面的位置管（上面 `held` 用的是记谱音高）
                if let Some(o) = sc.page.text.octaves.iter().find(|o| o.staff == i && covers(o, ch.x, f.staves[i].space())) {
                    ps.iter_mut().chain(shown.iter_mut().map(|s| &mut s.0)).chain(gs.iter_mut().flatten()).chain(grace_shown.iter_mut().map(|s| &mut s.0)).for_each(|p| p.octave += o.shift);
                }
                let cross: Vec<Pitch> = ch.heads.iter().zip(&ps).filter(|(h, _)| h.cross).map(|(_, p)| *p).collect();
                let sp = f.staves[i].space();
                let mut hs: Vec<HeadSrc> = ch.heads.iter().zip(&ps).map(|(h, p)| HeadSrc { pitch: Some(*p), src: ids.src(h.rid, RidKind::Note, head_rect(h.x, h.y, sp)) }).collect();
                // 同一时刻同一声部已经有和弦的（并排两个朝向相同的干）并进去
                let ei = match ms[j].events.iter().position(|e| e.onset == onset && e.voice == voice && !e.pitches.is_empty()) {
                    Some(n) => {
                        let e = &mut ms[j].events[n];
                        e.pitches.append(&mut ps);
                        e.src.append(&mut hs);
                        e.graces.append(&mut gs);
                        e.grace_slur |= ch.grace_slur;
                        e.stem_up = None;
                        n
                    }
                    None => {
                        if meter::weak(ch, head_med) {
                            let at = Locus { page: pn + 1, system: sc.sys_i, row: k, measure: Some(sc.from + sc.shifted(j)), note: None };
                            let h = &ch.heads[0];
                            self.doubts.push(Doubt { rid: hs[0].src.rid, ..Doubt::new(at, ids.at(head_rect(h.x, h.y, sp)).rect, codes::HEAD_WEAK) });
                        }
                        ms[j].events.push(Event { onset, voice, tuplet: ch.tuplet, src: hs, graces: gs, grace_slur: ch.grace_slur, alts: meter::chord_menu(ch, head_med), beam: beam_id(pn, ch.beam), ..Event::new(ps, ch.ntype(), ch.dots, ch.stem.map(|s| s.up)) });
                        ms[j].events.len() - 1
                    }
                };
                anchors.push(Anchor { x: ch.x, y: ch.heads[0].y, bar: j, event: ei, voice });
                let e = &mut ms[j].events[ei];
                e.shown.extend(shown);
                e.grace_shown.extend(grace_shown);
                e.cross.extend(cross);
                for a in &ch.arts {
                    if !e.arts.contains(a) {
                        e.arts.push(*a);
                    }
                }
                e.pitches.sort_by_key(|p| (p.octave, p.step));
                e.pitches.dedup();
            }
            let mut ons: Vec<u32> = ms[j].events.iter().map(|e| e.onset).collect();
            ons.sort_unstable();
            ons.dedup();
            seq_len += ons.len();
            n0 = n1;
        }
        (anchors, beats, seq_len)
    }

    /// 房子：记在印着它的这一行上，罩着哪几个小节。房号先读印在横线左端下方的字（[`printed_numbers`]），
    /// 没读出来的按反复线推：前一小节以反复结束线收尾的是第 2 房；
    /// 罩着的最后一小节以反复结束线收尾的是第 1 房；都看不出、又印在行首的是第 2 房。
    /// 横线画到行尾的先不收，下一个系统行首接着的那一条是它的续段（不另起）；下一个系统没有续段的，收在上一个系统的末小节。
    fn voltas(&mut self, sc: &Sys, k: usize, ms: &mut [Measure]) {
        let (f, i, p) = (sc.f, sc.rows[k], sc.slots[k]);
        let (bs, count) = (&sc.bs, sc.count);
        let mut cont = self.open_volta[p].take();
        for v in sc.page.spans.voltas.iter().filter(|v| v.staff == i) {
            let sp = f.staves[i].space();
            let js = sc.bar_of(v.x0 + 1.5 * sp);
            let je = sc.bar_of(v.x1 - sp).max(js);
            let e = match cont.take().filter(|_| js == 0) {
                Some(e) => e,
                None => {
                    let printed = printed_numbers(&sc.page.text.bands, v, sp);
                    let guess = if js > 0 && bs[js - 1].rep_end {
                        2
                    } else if bs.get(je).is_some_and(|b| b.rep_end) {
                        1
                    } else if js == 0 {
                        2
                    } else {
                        1
                    };
                    let e = Ending { numbers: printed.unwrap_or_else(|| vec![guess]), closed: v.closed };
                    ms[js].ending_start = Some(e.clone());
                    e
                }
            };
            if je + 1 == count && v.x1 >= f.staves[i].right - VOLTA_TO_END * sp && !v.closed {
                self.open_volta[p] = Some(e);
            } else {
                ms[je].ending_stop = Some(Ending { closed: v.closed, ..e });
            }
        }
        if let (Some(e), Some(last)) = (cont, self.parts[p].measures.last_mut()) {
            last.ending_stop = Some(Ending { closed: false, ..e });
        }
    }

    /// 这一系统没印的声部照样占这么多小节。
    fn unprinted_parts(&mut self, plan: &Plan, sc: &Sys, used: &[bool]) {
        let mixed = plan.mixed;
        for (p, part) in self.parts.iter_mut().enumerate() {
            if !used[p] {
                let mut ms: Vec<Measure> = (0..sc.count + sc.added).map(|_| Measure::default()).collect();
                // 混排谱里单行系统只印旋律，别的声部这几小节各记一个全休止，曲首就没印的照样交代谱号、调号、拍号。
                // 别的谱不补：行数对不上多半是多认了假谱行，补出来的休止还得一个个删
                for m in ms.iter_mut().filter(|_| mixed) {
                    m.events.push(Event::new(vec![], dolce_omr_core::sheet::score::NoteType::Whole, 0, None));
                }
                if mixed && sc.from == 0 {
                    let c = plan.clefs[p][sc.sys_i].unwrap_or(Clef::TREBLE);
                    ms[0].attrs = Attrs { clef: Some(c), key: Some(sc.sys_key), time: sc.rows.iter().filter_map(|&i| sc.page.attrs[i].time).next(), ..Attrs::default() };
                    (self.clef[p], self.key[p]) = (Some(c), Some(sc.sys_key));
                }
                ms[0].new_system = true;
                ms[0].new_page = sc.si == 0 && sc.pn > 0;
                ms[0].implicit = sc.implicit;
                part.measures.extend(ms);
            }
        }
    }

    /// 两端落在同系统不同行谱上的弧（大谱表合并时接上）。
    fn cross_arcs(&mut self, sc: &Sys, sys_anchors: &[Vec<Anchor>]) {
        let (f, rows) = (sc.f, sc.rows);
        for (ak, arc) in sc.page.spans.arcs.iter().enumerate().filter(|(_, a)| a.staff != a.end_staff) {
            let Some(k1) = rows.iter().position(|&r| r == arc.staff) else { continue };
            let Some(k2) = rows.iter().position(|&r| r == arc.end_staff) else { continue };
            let (Some(cs), Some(ce)) = (arc.start, arc.end) else { continue };
            let sp1 = f.staves[arc.staff].space();
            let sp2 = f.staves[arc.end_staff].space();
            let Some(i1) = spans::find_anchor(&sys_anchors[k1], cs, sp1) else { continue };
            let Some(i2) = spans::find_anchor(&sys_anchors[k2], ce, sp2) else { continue };
            let (a1, a2) = (&sys_anchors[k1][i1], &sys_anchors[k2][i2]);
            let rect = spans::arc_rect(arc, (sp1 + sp2) / 2.0);
            let ids = &mut self.ids;
            self.cross_spans.push(spans::CrossSpan {
                p1: sc.slots[k1],
                m1: sc.from + sc.shifted(a1.bar),
                e1: a1.event,
                p2: sc.slots[k2],
                m2: sc.from + sc.shifted(a2.bar),
                e2: a2.event,
                graces: (cs.grace, ce.grace),
                above: arc.above,
                src: ids.src(ids.arc(ak), RidKind::Slur, rect),
            });
        }
    }

    /// 花括号括着的两行谱：松叶的起端借另一行的拍点（[`lend_beats`]）。
    fn cross_wedges(&mut self, sc: &Sys, beats: &[Vec<Anchor>]) {
        for &u in &sc.f.systems[sc.si].braces {
            for (k, o) in [(u, u + 1), (u + 1, u)] {
                let (Some(&i), Some(&po)) = (sc.rows.get(k), sc.slots.get(o)) else { continue };
                let p = sc.slots[k];
                let wedges: Vec<&Wedge> = sc.page.spans.wedges.iter().filter(|w| w.staff == i).collect();
                if wedges.is_empty() || p == po {
                    continue;
                }
                let at = |bar: usize| sc.from + sc.shifted(bar);
                let onsets: Vec<(usize, usize, u32)> = beats[o].iter().filter_map(|a| Some((a.bar, a.event, self.parts[po].measures.get(at(a.bar))?.events.get(a.event)?.onset))).collect();
                let onset = |a: &Anchor| onsets.iter().find(|t| (t.0, t.1) == (a.bar, a.event)).map(|t| t.2);
                lend_beats(&wedges, &beats[k], &beats[o], &mut self.parts[p].measures, &at, &onset, &|x| sc.bar_of(x), sc.f.staves[i].space(), &self.ids);
            }
        }
    }

    /// 全曲拼完：弧定类、行末提示记号、弱起与劈开小节、合大谱表、曲名与版面、分谱合订切开。
    pub(super) fn finish(self, plan: Plan, title: Option<String>) -> Song {
        let Asm { mut parts, span_recs, pending, cross_spans, mut doubts, stats, fused, geom, systems, .. } = self;
        let pages = plan.pages;
        let mut lone = Vec::new();
        for ((part, mut recs), left) in parts.iter_mut().zip(span_recs).zip(pending) {
            doubts.extend(left.iter().filter_map(spans::Pending::doubt));
            recs.extend(left.into_iter().filter_map(spans::Pending::settle));
            lone.push(mark_spans(part, recs));
        }
        if lone.iter().any(|l| l.whole) {
            parts.iter_mut().zip(lone).for_each(|(part, l)| l.fill(part));
        }
        drop_warning_signs(&mut parts);
        split_bars(&mut parts);
        // 花括号括着的两个槽位合成大谱表
        let pairs = grand_pairs(pages, &plan.slots_all, &plan.profs, plan.nparts);
        let (parts, slot_at) = merge(parts, &pairs, &cross_spans);
        if std::env::var("OMR_MIXED_DEBUG").is_ok() {
            eprintln!("互证 {fused:?}");
        }
        let credits = pages.first().map(|p| p.text.credits.clone()).unwrap_or_default();
        // 曲名（`<work-title>`）取页眉认出的标题；没认出才用调用方给的（命令行、编辑器给的是文件名）
        let title = credits.iter().find(|c| c.kind == Some(dolce_omr_core::text::header::CreditType::Title)).map(|c| c.text.trim().to_string()).filter(|t| !t.is_empty()).or(title);
        let vector = pages.iter().any(|p| p.layout.vector);
        let clean = !vector && pages.iter().filter(|p| p.layout.clean).count() as f64 >= pages.len() as f64 * super::CLEAN_PAGES;
        let layout = paper::source_layout(pages, &systems, &plan.slots_all, &slot_at);
        let mut score = Score { title, credits, parts, layout };
        for s in crate::tab::fuse::settle(&mut score) {
            let Some(at) = s.src.at else { continue };
            let here = |r: &RowLayout| slot_at.get(r.part).is_some_and(|x| x.0 == s.part) && (r.from..=r.to).contains(&s.measure);
            let (system, row) = systems.iter().enumerate().find_map(|(n, y)| y.rows.iter().position(here).map(|k| (n, k))).unwrap_or_default();
            // 改过的音记识别 id（用户再改就不列）；调弦说的是整个声部，不记
            let rid = s.src.rid.filter(|_| s.code == codes::TAB_PITCH);
            doubts.push(Doubt { rid, ..Doubt::new(Locus { page: at.page, system, row, measure: Some(s.measure), note: None }, at.rect, s.code) });
        }
        restore_traditional(&mut score);
        apply_texts(&mut score, &plan.c.texts);
        let mut song = Song { score, systems, pages: geom, slot_at, assignment: plan.slots_all, doubts, meter: stats, fused, vector, clean };
        let gs = partbook::groups(pages);
        if gs.len() > 1 {
            // 合订切成各份后声部的行首小节与原谱系统对不上了，照自动铺排
            song.score.layout = None;
            partbook::split(&mut song, pages, &gs);
        }
        song
    }
}

/// 一段歌词算作简体的，只在简体用的字至少这么多个。
const SIMPLE_VERSE: usize = 4;

/// 歌词通篇是繁体时，读成简体字形的零星几个字换回繁体（判据见 [`hanvariant::mostly_traditional`]）。
/// 繁简两行对照的谱（一段繁体、一段简体），简体那几段本来就是简体：
/// 一段里只在简体用的字有好几个、又明显多过只在繁体用的字，就不动它（只唱一两句的段，字少，凑巧读错一个不作数）。
fn restore_traditional(score: &mut Score) {
    let mut verses: Vec<Vec<&mut String>> = Vec::new();
    for p in &mut score.parts {
        let mut of: std::collections::BTreeMap<i64, Vec<&mut String>> = std::collections::BTreeMap::new();
        for l in p.measures.iter_mut().flat_map(|m| &mut m.events).flat_map(|e| &mut e.lyrics) {
            of.entry(i64::from(l.number)).or_default().push(&mut l.text);
        }
        verses.extend(of.into_values());
    }
    verses.retain(|v| {
        let chars = || v.iter().flat_map(|t| t.chars());
        let simp = chars().filter(|&c| hanvariant::traditional_of(c).is_some()).count();
        simp < SIMPLE_VERSE || simp <= 2 * chars().filter(|&c| hanvariant::simplified_of(c).is_some()).count()
    });
    if hanvariant::mostly_traditional(verses.iter().flatten().flat_map(|t| t.chars())) {
        for t in verses.iter_mut().flatten() {
            **t = t.chars().map(|c| hanvariant::traditional_of(c).unwrap_or(c)).collect();
        }
    }
}
