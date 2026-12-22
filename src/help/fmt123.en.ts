// 「123 格式」帮助页的英文说明，与 fmt123.ts 一一对应（示例顺序相同；示例源码共用，只译说明）。
// 改 fmt123.ts 的说明时同步改这里。

export const INTRO_123_EN =
  "**123** is this project's **main jianpu format**: it keeps ABC notation's header fields (`X:` `T:` `K:` `M:` `w:` …) and structure, " +
  "with jianpu digits in the music body. It's plain UTF-8 text, easy to write by hand, and can carry scores converted from MusicXML, ABC, " +
  "text jianpu or image recognition without loss. The file extension is `.123`. Common notation comes first below, each with a live-rendered example.";

export const GLOSSARY_123_EN: [string, string][] = [
  ["Field", "A line such as `K:1=G`; the part before the colon is the field name. Chinese names and full-width colons work too: `调：1=G`, `标题：奇异恩典`."],
  ["Music body", "Lines that aren't fields: notes, barlines, slurs and marks. Spaces are only for readability and don't affect the score."],
  ["Lyric slot", "When lyrics are aligned syllable by syllable, each note takes one slot; visible rests `0` and grace notes don't."],
  ["`$` and `%%newpage`", "`$` is a line break on the score; for a page break, write `%%newpage` on its own line after the music line's lyrics. A music line is followed by its lyric lines."],
  ["`%` comments", "From `%` at the start of a line to its end is a comment and doesn't appear on the score."],
];

export const EXAMPLES_123_TEXT_EN: { title: string; body: string[] }[] = [
  {
    title: "File header",
    body: [
      "A file starts with fields: `X:` number, `T:` title (a second `T:` is the subtitle), `C:` credits (may repeat), `K:` key, `M:` time signature, `Q:` tempo.",
      "Write the key as movable do, `K:1=G` (ABC's `K:G` also works); `Q:1/4=76` means 76 beats per minute, used by playback and MIDI export.",
      "Footers use abcm2ps' `%%footer`: separate lines with `\\n`, and the left, center and right parts of a line with Tab (pressing Tab in the editor inserts one; to leave the editor press Esc, then Tab). A lone `-` in the left part draws a rule across the text width, e.g. `%%footer -\\n1.Note one\\n2.Note two`.",
      "The example below renders the header layout of a title page.",
    ],
  },
  {
    title: "Notes and rests",
    body: [
      "**1–7** are the scale degrees (do re mi fa so la ti) and **0** is a rest.",
      "`x` is an **invisible rest**: it takes time but isn't drawn — use it when an empty beat needs a lyric.",
    ],
  },
  {
    title: "Octaves",
    body: ["Write `'` after a digit to raise it an octave and `,` to lower it; they stack: `1''` is two octaves up."],
  },
  {
    title: "Sharps, flats and naturals",
    body: ["Write `#` **before** a digit to raise it a semitone, `b` to lower it and `n` for a natural: `#4` is fa sharp, `b7` ti flat."],
  },
  {
    title: "Duration: underlines",
    body: [
      "`_` after a digit halves it: one is an eighth note, two (`__`) a sixteenth.",
      "**Beams are grouped by beat automatically**; spaces are only for readability — `1_2_` and `1_ 2_` look the same.",
    ],
  },
  {
    title: "Duration: dots and dashes",
    body: [
      "`.` is a dot, adding half the value — often paired with an underline as `5. 6_`.",
      "`-` is an extension dash adding one beat each: `5 -` is a half note and `1 - - -` a whole note.",
    ],
  },
  {
    title: "Barlines and repeats",
    body: [
      "`|` barline, `||` double barline, `|]` final barline; `|:` and `:|` enclose the measures to repeat.",
      "To change the time signature mid-piece, write an inline field such as `[M:3/4]`.",
    ],
  },
  {
    title: "First and second endings",
    body: [
      "`[1` marks the first-time ending and `[2` the second (as in ABC). Multiple passes are written `[1,3` or `[1-3`. The Jianpu view draws volta brackets; the Projection view unrolls each pass instead.",
      "Note that `|1` is also a first ending in ABC, so leave a space when a digit follows a barline: `| 1`.",
    ],
  },
  {
    title: "Part order P:",
    body: [
      "The singing order follows the printed `|: :|` and endings by default. When a song is split into sections sung out of order (verse, chorus, verse again), use ABC's `P:`: mark where each part starts with `P:A` on its own line or inline `[P:B]`, and list the order in the header as `P:ABA`. Playback, MIDI and the Projection view all follow it.",
      "`P:A2` = AA, `P:(AB)3` = ABABAB, and they can nest; dots only separate, so the dots in `P:((AB)3.(CD)3)2` mean nothing. Without a header `P:`, the marks in the tune are just labels and the song plays straight through.",
      "**Every entry into a part starts over**: `|: :|`, endings and D.C./D.S. inside it are worked out afresh, so the second A starts from the first ending again. (The ABC standard also shows `P:A4` with four endings, one per entry. Dolce does not read it that way: all four endings play, four times over.)",
      "**Lyrics count per part**: the Nth time a part is sung it takes that part's Nth `w:` line, and repeats inside the part use up lines too. If A contains `|: :|`, one entry uses 2 lines and the next A continues from line 3. A missing line borrows the earliest line with text at that spot.",
      "`[P:B]` may sit mid-measure: from that note on, the measure belongs to the next part. Measures before the first mark play once at the start; a part left out of the order is not sung; a part named in the order but not marked in the tune is skipped with a note in the status bar. In the Projection view entering a part starts neither a new page nor a new line; to break there, end the previous part with `$` or `%%newpage`, or write the layout line `%%layout 投影 break=A`.",
      "**Save as** MusicXML, Muse, jianpu-ly, plain-text jianpu or `.jpwabc` cannot hold `P:`: you get a warning before saving, and the saved file follows the repeat signs. 123 and ABC keep it as written.",
    ],
  },
  {
    title: "Singing order %%sing",
    body: [
      "`P:` only orders the parts; repeats inside a part still apply and lyrics count per part. To fix each pass outright — which parts it sings and with which lyric line (to match existing slides, or when the repeats don't match how it is really sung) — write `%%sing` after the music: the score stays as printed and the singing order is listed separately.",
      "**One line per pass**; each pass starts a new Projection page. Each item is a part name (the sections cut by `[P:x]` marks, same as `P:`); `name@N` sings that part with its Nth `w:` line, line 1 by default.",
      "**Items are sung straight through**: `|: :|`, endings and D.C./D.S. inside a part are ignored. With `%%sing`, the header `P:` no longer applies. A song has one order, used by both the Projection view and playback.",
      "`%%sing` holds only the order; where lines and pages break and how many lines fit on a page go in a layout `%%layout` (next entry). By default the Projection view fills each pass to the page width.",
      "Unreadable items and parts with no mark in the tune are skipped with a note in the status bar. 123 and ABC can hold `%%sing`; saving as another format warns you, and the saved file follows the repeat signs.",
    ],
  },
  {
    title: "Layouts %%layout",
    body: [
      "The same music has its own layout in each of the four views — Projection, Jianpu, Staff, Mixed: how lines break, where lines and pages are forced, how many lines a page holds. Write them after the music, one per line: `%%layout name key=value …`; several lines for one layout are merged.",
      "`linebreak=` sets the line-break mode: `source` follows the `$` in the source (default for Jianpu, Staff and Mixed), `phrase` breaks by phrase, `bars:4` puts 4 measures per line, `fill` fills the page width, `auto` is the Projection default (`fill` with `%%sing`, otherwise source breaks plus the Projection view's own inference). Lines in the Layout sidebar (As in the score, By phrase, Fixed bars per line) writes this key for the current layout and leaves the `$` alone; Write these line breaks into the score turns the Jianpu view's lines into `$`.",
      "`break=A,B` forces a line break after parts A and B, `newpage=B` a page break after B (parts are cut by `[P:x]`, and marks may sit mid-measure); write `A*2` for the second time A comes up in a pass. The Projection layout also takes `pass=N` (this pass only), `rows=N` (lines per page, default 4), `pair-pages=on|off` and `no-intro=on|off`.",
      "A layout with a name of your own (a large-print one, say) needs `base=` naming the view it follows, and may set `paper=`, `note-size=` and `style=`. Playback ignores `%%layout`. Only 123 and ABC can hold it; saving as another format warns you.",
      "You can also add breaks on the score: in the Projection view click a note and press `Enter` to break the line after it (`Shift+Enter` for a page), for the clicked pass only, or with `Alt` for every pass. A break inside a part splits it with an automatic `[P:A-2]` and updates `%%sing` to match. Select the first note of a line and press Backspace (or the last note and press `Delete`) to remove a written break; a part split this way is merged back when possible.",
    ],
  },
  {
    title: "Slurs and ties",
    body: [
      "Notes inside parentheses `( … )` are joined by an arc: a **slur** across different pitches, a **tie** across the same pitch. They can nest.",
      "`~` after a note means one arc **between it and the next note**, without brackets: `2~ 3` equals `(2 3)` and can reach out of a triplet.",
    ],
  },
  {
    title: "Triplets and tuplets",
    body: [
      "`(3: … )` is a triplet; write the notes with their printed durations, and **the `)` is required**: `(3: 1_ 2_ 3_ )` is an eighth-note triplet filling one beat.",
      "Write other tuplets as `(N:`; for a non-default ratio write `(n:p:`, read as “n notes in the time of p”.",
    ],
  },
  {
    title: "Lyrics",
    body: [
      "**One lyric line per music line**: lyrics go in a `w:` line and align from the first note of the music line right above; Chinese characters can be written together, one per note.",
      "`$` ends a music line (and breaks the line on the score); a second `w:` under the same music line is the second verse.",
      "`_` extends the previous syllable to this note (a melisma) and `/` leaves the note without a syllable; punctuation joins the previous syllable and takes no slot.",
    ],
  },
  {
    title: "More lyrics: verse numbers, continuation, several characters per note",
    body: [
      "`<1.>` at the start of a verse marks the printed verse number; it takes no note slot (printed at the line start for multiple verses).",
      "A long verse can be split: continue the previous line with `+:`.",
      "To fit several characters under one note, wrap them in `{}`: `{主耶}稣`. If a verse has no words on a line, write an empty `w:` to keep its place.",
    ],
  },
  {
    title: "Chords, annotations and marks",
    body: [
      "Write a chord name **before** its note, separated by a space: `F 1 3`. Quote non-standard names: `\"N.C.\"`.",
      "**Two rows of chords**: write two chords in a row before a note; the first prints on the upper row, the second next to the note (as in ABC): `G F 1`. The lower row is the main chord and is what plays. With only an upper row, hold the lower place with `\"\"`. `G(Em)` is an alternate chord in parentheses (ABC style), printed on the same row and not played; parentheses holding extensions, as in `E7(#9)`, don't count.",
      "Annotations go in quotes with a position prefix: `\"^rit.\"` above, `\"_…\"` below. Several in a row before one note (`\"^欢快\"\"^pizz\"1`) print on separate lines, the first on top.",
      "Note marks go in `!…!` before the note, in several spellings: `!fermata!`, `!延长!` and `!yc!` are all fermatas; `!>!` and `!accent!` are accents. Dynamics: `!p!` `!mf!` `!f!`.",
    ],
  },
  {
    title: "Grace notes",
    body: ["Grace notes go in braces before the main note and take no time: `{2_}` is a sixteenth grace note, `{2}` an eighth."],
  },
  {
    title: "Line and page breaks",
    body: [
      "`$` is a line break on the score; for a page break, write `%%newpage` (a standard ABC layout directive) on its own line after the music line's lyrics; ordinary line breaks in the code don't affect the score. If the original line ends without a barline, put `$` right after that note.",
      "`I:linebreak <none>` ignores `$` and leaves line breaking to “By phrase”.",
    ],
  },
  {
    title: "Multiple voices",
    body: [
      "`V:1` `V:2` … separate voices; writing `V:n` again continues that voice, so you can interleave them line by line, each voice followed by its own lyrics.",
      "In four-part music, men's parts written an octave up get `V:3 clef=treble-8` where the voice first appears; playback and staff notation then sound and show the actual octave.",
      "Piano grand staff: one `V:` per staff; the left hand is `V:2 clef=bass part=1` (`part=` names the voice it belongs to), plus `I:score {1 2}` for the brace. Staff, mixed view and playback treat them as one part with two staves.",
    ],
  },
  {
    title: "Chords of notes",
    body: [
      "Notes sounding together with the same duration go in square brackets, **with no space after** `[`: `[13]` (like ABC's `[CEG]`). Jianpu stacks them vertically; staff notation draws a chord.",
      "The duration follows `]` and is shared: `[13]_`, `[5,1]__`, `[13] -`; each note carries its own accidental and octave marks: `[#46']`.",
      "Arcs over the whole chord work as for single notes: `[13]~ [13]`, `([13] [24])`. To tie just one note, put `~` right after it: `[1~5] [15]` ties only the 1 (a tie on the lowest note is drawn below). `!arpeggio!` is an arpeggio.",
      "`[1 …` (followed by a space) is still a first ending; brackets hold no rest `0` and no per-note durations — `[03]` or `[13_]` is reported as an error.",
    ],
  },
  {
    title: "Second voice in a measure: &",
    body: [
      "Two independent rhythms on one staff (flute 1 and 2, two percussion instruments) use ABC's `&`: it rewinds to the start of the measure, and what follows is the second voice. Jianpu prints the two side by side, one above the other, aligned by beat; staff notation draws two voices.",
      "`&` lasts until the barline — write it again in each measure that needs it; both parts must have equal length, so fill gaps with invisible rests `x`.",
      "Slurs and `~` stay with their own part and can continue across the barline into the same part of the next measure; lyrics follow the first voice.",
    ],
  },
  {
    title: "Marks for instrumental parts",
    body: [
      "Bowing `!downbow!` `!upbow!`; single-note tremolo `!/!` `!//!` `!///!` (one slash per stroke); two-note tremolo `1 !trem3!5` (on the second note; both notes have equal length, each half of the total); rehearsal mark `!rehearsal=A!`, or `!rehearsal=【A】!` when the score prints lenticular brackets. All go before the note.",
      "`Z4` is a four-measure multi-rest (as in ABC), written as a measure of its own; jianpu prints it as ├─4─┤, staff notation as an H-bar.",
      "Change clef mid-piece with the inline field `[K:clef=bass]` — clef only, the key stays; staff notation follows it.",
    ],
  },
  {
    title: "Rhythm notes (percussion)",
    body: [
      "Capital `X` is a **rhythm note**: sounded but unpitched, with durations written as for digits (lowercase `x` is an invisible rest).",
      "`X@E5` sets where it sits on the staff; several struck together are `[X@E5X@F5]`, stacked in jianpu. Without a position, staff notation draws a slash notehead.",
      "To give a pitched note an x or circle-x notehead write `!head-x!` `!head-circle-x!`; jianpu prints it as `X`.",
    ],
  },
  {
    title: "Guitar tablature",
    body: [
      "Write `tab=guitar` on the voice line (also `bass` `bass5` `ukulele` `mandolin` `violin`) and a tablature staff is added below that voice's jianpu or staff. Write the notes as usual — **no strings or frets needed**: they are worked out from the tuning and capo (each note of a chord on its own string, a small stretch, close to the previous position).",
      "Parameters: `tuning=\"D, A, D G B e\"` (ABC note names from the lowest string, at written pitch), `capo=2`, `label=\"…\"` printed under the tablature, `highest=` the highest note on the fingerboard, `tabsym=no` hides the \"TAB\" clef, `clef=tab` shows only the tablature (no staff in staff view), `tabrhythm=yes` draws rhythm on tablature-only staves. A single-voice file without `V:` uses the header directive `%%tablature guitar capo=2`.",
      "Guitar is **written an octave higher** than it sounds: without an octave clef, notes are written at written pitch and sound an octave lower; with `clef=treble-8` frets are worked out from the sounding pitch just the same.",
      "When the automatic string is not the one you want, put `!string=n!` before the note (string 1 is the thinnest); inside a chord write it before each note: `[!string=6!1!string=4!3]`.",
      "Techniques are decorations before the note: `!hammer-on!` `!pull-off!` `!slide-to!` (on the first note, joined to the next), `!slide!` (slide in from below), `!bend=full!` `!bend=1/2!` `!prebend=full!` `!release!`, `!harmonic!` `!ghost!` `!palm-mute!` `!let-ring!` `!vibrato!` `!tap!` `!stroke-down!` `!stroke-up!`; dead notes use `!head-x!`.",
      "Chord diagrams: the header line `%%chordframe G 3 2 0 0 0 3` (fret of each string from the lowest, `x` = not played, optional `first=n` `barre=n`) draws the diagram above every chord symbol of that name.",
    ],
  },
  {
    title: "Classical guitar in two voices",
    body: [
      "Classical guitar music is often a melody plus a bass line, with a `treble-8` clef and tablature without rhythm: write the bass as a second voice of the same part with `&`; frets of both voices go on the same tablature staff.",
      "`tabsym=no` hides the \"TAB\" at the start of the tablature. Staff view draws a staff plus a tablature staff, with barlines running through both.",
    ],
  },
];
