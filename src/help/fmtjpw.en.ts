// 帮助「JPWABC 格式」的英文说明，与 fmtjpw.ts 按次序对应。

export const INTRO_JPW_EN =
  "`.jpwabc` is the **plain-text jianpu format** used by JP-Word; it describes a score in sections: `.Title` (header), `.Voice` (melody, required), `.Words` (lyrics) and so on; each section header is on its own line and starts with `.`. Common notation comes first below, each with a live-rendered example.";

export const GLOSSARY_JPW_EN: [string, string][] = [
  ["Degrees 1–7", "Jianpu writes the seven notes do re mi fa so la ti as the digits 1234567; `0` is a rest (silence)."],
  ["Octave dots", "Small dots above or below a note: each dot above raises it an octave, each dot below lowers it an octave."],
  ["Underlines", "Short lines **under** a note: one halves its duration (an eighth note), two halve it again (a sixteenth)."],
  ["Extension dashes", "Dashes `-` **to the right** of a note, each adding one beat."],
  ["Dot", "A small dot `.` to the right of a note adds half its value (a dotted quarter = quarter + eighth)."],
  ["Barline / time signature", "`|` separates measures; a time signature such as `4/4` means four beats per measure with a quarter note as the beat."],
  ["Key", "E.g. `1=C` means do is sung as C, setting the pitch reference for the whole piece."],
  ["Slur / tie", "Arcs between notes: across different pitches it's a slur (legato); across the same pitch it's a tie (joining two notes into one long note)."],
];

/** 记谱法各节的标题与说明，与 fmtjpw.ts 的 EXAMPLES_JPW 顺序一一对应（示例谱码共用）。 */
export const EXAMPLES_JPW_TEXT_EN: { title: string; body: string[] }[] = [
  {
    title: "Notes and rests",
    body: [
      "Jianpu writes the seven degrees (do re mi fa so la ti) as **1–7**, and **0** is a **rest** (no sound on that beat).",
      "Spaces between notes are optional.",
    ],
  },
  {
    title: "Octaves (octave dots)",
    body: [
      "**Octave dots**: a `'` (apostrophe) puts a dot **above** the note, raising it an octave; a `,` (comma) puts a dot **below**, lowering it an octave. Two marks mean two octaves.",
      "In the source they go **after** the digit: `1'` is high do and `1,` is low do.",
    ],
  },
  {
    title: "Sharps and flats",
    body: [
      "Put `#` **before** a digit to raise it a semitone and `b` to lower it.",
      "For example `#4` is fa sharp and `b7` is ti flat.",
    ],
  },
  {
    title: "Duration: underlines and sixteenths",
    body: [
      "**Underlines** (`_` under the note) halve the duration: one `_` is an eighth note, two `__` a sixteenth.",
      "Adjacent short notes are beamed together automatically.",
    ],
  },
  {
    title: "Duration: dots and extension dashes",
    body: [
      "A **dot** `.` (to the right of the note) adds half its value: `5.` is a dotted quarter, often paired with an underline as `5. 5_` (dotted rhythm).",
      "Each **extension dash** `-` adds one beat: `5-` is a half note and `5---` a whole note.",
    ],
  },
  {
    title: "Barlines, time signature and key",
    body: [
      "`|` is a **barline** separating measures. The **time signature** and **key** go in `KeyAndMeters` in the `.Title` section, written `{part=key,meter}`, e.g. `{1=G,3/4}`.",
      "The time signature can also change mid-`.Voice` by simply writing a mark like `3/4`.",
    ],
  },
  {
    title: "Repeat signs",
    body: [
      "Repeat signs make a passage play twice: `|:` starts the repeat and `:|` ends it.",
      "`||` is a double barline (section end) and `|]` is the final barline.",
      "`.jpwabc` follows JP-Word's look: repeat signs and barline styles **aren't drawn** on the score, but playback and the Projection view still repeat by them.",
    ],
  },
  {
    title: "Singing order (.Repeat section)",
    body: [
      "`|:` `:|` and first/second endings in `.Voice` are only **printed marks**; the actual order — and which verse is sung each time — comes from the `.Repeat` section. Importing MusicXML, recognizing an image or opening ABC fills it in automatically, so you rarely write it by hand; edit it when you need precise control.",
      "One entry per line, `startMeasure-endMeasureVverse` (measures count from 1). Entries are sung in order and a range may appear more than once. The example sings measures 1–4 twice — verse 1 then verse 2 — and then measures 5–8.",
      "Add `P` after the verse number to **turn the page after this pass** (for separating verses and chorus): `1-4V1P`.",
      "Endpoints can point at notes: a start of `11.2` enters at the **2nd note** of measure 11 (handy for long notes ending across lines); an end of `11.1` stops after the **1st note** of measure 11.",
      "Entries can also be comma-separated on one line: `1-4V1,1-4V2` is the same as two lines.",
    ],
  },
  {
    title: "Slurs and ties",
    body: [
      "Arcs between notes: across **different** pitches it's a **slur** (legato, one breath); across the **same** pitch it's a **tie** (joining two notes into one longer note).",
      "In the source, wrap the notes in parentheses `( ... )`.",
    ],
  },
  {
    title: "Fermata",
    body: [
      "Write `{YanYin}` **before** a note to add a **fermata** (the “◠” above it), meaning the note may be held freely.",
    ],
  },
  {
    title: "Lyrics",
    body: [
      "Lyrics go in the `.Words` section. The prefix `W1@1,1:` means verse 1, aligned from the 1st note of measure 1.",
      "Each character **maps to one note by default**; `/` means **no new character** on that note (a melisma). Write further verses as `W2`, `W3`…",
    ],
  },
  {
    title: "Title information",
    body: [
      "The `.Title` section holds the header: `Title` is the title (centered at the top), `WordsByAndMusicBy` the credits (`{lyricist,composer}`), and `KeyAndMeters` the key and time signature.",
      "`Expression` holds tempo and expression: `{♩=76}` means 76 beats per minute, or write an expression text. Playback and MIDI export follow `{♩=…}` (♩=90 if absent); the speed control next to Play scales it (×0.5–×2).",
      "JP-Word itself stores the note symbol as the letter `J` (displayed as ♩ by the music font); both spellings are read, so tempos from JP-Word files are kept.",
      "The example below renders the header layout of a title page.",
    ],
  },
];
