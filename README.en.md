# Dolce: Jianpu, Staff Notation & Guitar Tab Editor, Sheet Music Recognition (OMR) & Typesetting

[中文](README.md) | **English**

> **Dolce** (悦谱) is an open-source editor and typesetter for **jianpu** (Chinese numbered musical notation) and
> staff notation, with guitar tablature and Guitar Pro import / export: write, recognize, typeset, play back and export scores — in the browser with nothing to install, or as a Windows / macOS desktop app.

[![Release](https://img.shields.io/github/v/release/lodebar2026/dolce?display_name=tag)](https://github.com/lodebar2026/dolce/releases)
[![Live demo](https://img.shields.io/badge/%F0%9F%8C%90%20Live%20demo-online-2b6cb0)](https://lodebar2026.github.io/dolce/en/)
![Platform](https://img.shields.io/badge/platform-Web%20%7C%20macOS%20%7C%20Windows-555)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

**What is jianpu?** Jianpu is the numbered notation widely used in China and across East Asia, especially for
hymnals, choir books and folk songs. The digits `1`–`7` stand for the scale degrees do–ti, with `0` for a rest.
Dots above or below a digit shift it by an octave, underlines halve the duration, and dashes extend it by a beat.
Lyrics sit directly under the notes.

## Quick start

| | Where | Notes |
| :-: | --- | --- |
| 🌐 | **[Live demo](https://lodebar2026.github.io/dolce/en/)** | Runs in the browser, nothing to install |
| 🍎 | **[macOS download](https://github.com/lodebar2026/dolce/releases/latest)** (`.dmg`, Apple Silicon) | If macOS says the app "is damaged", see [below](#install) |
| 🪟 | **[Windows download](https://github.com/lodebar2026/dolce/releases/latest)** (`x64-setup.exe`) | Installer for Windows 10/11 x64 |

The interface is available in **English and Chinese**: it follows your browser language and can be switched any time in **Settings → Language**. English landing page: <https://lodebar2026.github.io/dolce/en/>.

![A recognized staff-notation hymn side by side with its source image](docs/screenshot-en.png)

<sub>A four-part hymn (<i>Holy, Holy, Holy</i>, public-domain score from the Open Hymnal Project) as it appears right after recognition: the source image on the left, the recognized score in the middle, and the spots worth checking listed on the right; selecting a note boxes it on both.</sub>

## Features

**Editing**
- **Three sections: Edit, Layout, Export.** The tool row, symbol library and shortcuts adapt to jianpu, staff and guitar
  scores (digits are scale degrees in jianpu, durations in staff notation, frets in tablature). Light and dark themes
  follow the system, and it works on phones. You can also start a **new** jianpu, staff or guitar score.
- **Edit on the score, or open Source** and the score is re-typeset as you type. These text formats are
  supported, each with syntax highlighting and diagnostics:
  - **123**, the project's own jianpu format (see below)
  - **JP-Word `.jpwabc`**
  - **Plain-text jianpu scripts**: the *Fanqie* (番茄简谱) script language and the *Shigeben* (诗歌本) text score,
    which the Shigeben app calls a "dynamic score"
  - **ABC notation**
  - **jianpu-ly `.jly`**, upstream jianpu-ly's text scores, which it typesets as LilyPond
  - **Muse `.jcx`**, the script format of the Muse score editor (an ABC dialect)
- **Visual editing.** Select, insert and change notes and marks directly on the score: scale degree or note name, step / semitone / octave, accidentals,
  duration, extension dashes, barlines, slurs and ties, fermatas, accents, and line and page breaks. You can use
  the keyboard, the tool row, a context menu or a searchable symbol library, in the jianpu, staff and mixed views alike. Every edit is
  written back to the source text and shares one undo history with the code editor. Key bindings follow common
  notation software (↑↓ diatonic step, Alt+↑↓ semitone, Ctrl/⌘+↑↓ octave).
- **Measure operations.** Insert, append and delete measures, merge or split them, change key, time signature and
  tempo, and set barline styles, endings (voltas) and jump marks.
- Lyric entry syllable by syllable (Space moves to the next note; typed Chinese characters are spread one per
  note), chord symbols, text and dynamics; tuplets; copy and paste (rewritten by scale degree across formats) and
  `R` to repeat a selection; jump by measure or to a measure number; transpose the whole piece or a selection.
- **Selection readout.** Shows the part, measure and beat, pitch name and scale degree, and duration of the
  selected element.
- **Parts (left panel, choral scores).** Add, remove, reorder and rename parts, set clefs and transposing instruments,
  set up stringed instruments (tuning, capo, staff / tab / both),
  split a closed score into separate parts (by voice or by chord) or merge them back, copy lyrics between parts,
  hide parts in the staff and mixed views; mute, solo (for part practice) and per-part volume for playback; choose
  which part supplies the jianpu melody and lyrics.
- **Guitar tablature.** Staff + tab, tab only, or jianpu + tab, with chord diagrams; strings and frets are worked out
  from the tuning and capo, with the common techniques (hammer-on / pull-off, slides, bends, harmonics, strums…).
  Type frets with the digit keys and change strings with Alt+↑/↓ on the score, toggle techniques from the context
  menu; in 123 / ABC write `tab=guitar` on a voice, and MusicXML guitar scores are read and written.
- **Two-way navigation.** Clicking a note or lyric jumps to its place in the source, and the reverse. Measures
  whose beats don't add up to the time signature are outlined in red.
- **Simplified ↔ Traditional Chinese conversion** covers lyrics, titles and credits and leaves the music code
  untouched.
- **English and Chinese interface**, including the in-app Help; switch without reloading.

**Optical music recognition (local, offline)**
- **Jianpu recognition.** Drop in a photo, screenshot or scanned PDF of a jianpu score and it is recognized into
  123. The result includes notes, durations, lyrics aligned syllable by syllable, and the title, credits and key.
  Four-part scores are split into their voices. Everything runs locally in the browser or desktop app, and
  images are never uploaded.
- **Straight to the result, next to the original.** Pick an image and the recognized score appears beside it. Compare
  side by side (left / right or top / bottom, with selection linked both ways) or overlay the result on the image; you
  can edit and play back in either, and the overlay marks changed, deleted and inserted notes in place.
- **To-check list.** Measures whose beats don't add up, uncertain notes and syllables, and AI suggestions are listed on
  the right. Click one to jump there and see the original enlarged, or step through with `F8`. Fixed items disappear on
  their own; mark the rest as correct. You can save or export without finishing the list.
- **Fixing recognition, the score-scanner way.** Move dynamics, text, lyric syllables and slur ends with `Alt+←/→`
  or by **dragging them onto another note** (a whole run of offset lyrics is one step); re-read pitches in place after
  correcting a misread **clef or key**; `Shift+G` selects a beamed group to add or remove a beam level; `Alt`+click the
  source image to **add a missed note or barline**; right-click a staff in the staff overlay to **merge or split systems**,
  with your edits put back note by note after the rebuild.
- **Source pages.** If a photo is crooked or the notation type was misjudged, reorder, add, remove, rotate (90°) or crop
  the images or change the type in the left panel, then recognize again. If recognition fails you stay on the original
  image with the reason, and can adjust it and retry.
- **Staff-notation recognition.** Staff PDFs with an intact text layer, as well as scanned or photographed staff
  images and PDFs, are recognized into MusicXML, which opens in the staff and mixed views and can be edited on the
  score. The source is shown as **ABC** by default (grand staves, chords and multiple voices included; anything ABC
  can't hold switches to 123 etc. with a notice), and the format menu above the source switches between ABC, 123, the
  jianpu formats and the MusicXML original at any time without re-recognizing; compare-with-original keeps working in
  every format. Dropped images are routed to jianpu or staff recognition automatically (by looking for five-line staves),
  or you can choose explicitly. If staves are assigned to the wrong parts, fix the mapping in the Parts panel and
  the score is rebuilt without re-recognizing.
- **AI review (desktop, optional, off by default).** Once you pick an AI agent in Settings (Claude, Gemini or a custom
  ACP command), uncertain spots in staff recognition (clef / key / time at line starts, measures with wrong beats,
  lyric characters; for jianpu, lyric characters) are cropped from the source image and sent to it. Its answers are only suggestions: they are marked
  with blue boxes in compare-with-original, and you accept or reject each one. A suggestion is offered only after it
  passes the recognizer's own checks. When this is on, crops of the source image are sent to the chosen agent.
- **Handwritten jianpu (AI, desktop and command line).** The AI agent you picked transcribes handwritten jianpu from the
  whole page image; syntax, beats and lyric alignment are checked before the score opens in the editor, and it can be saved
  in any supported format. Uncertain spots join the review list, and clicking a note shows its place in the original.
  When you drop an image that looks handwritten, Dolce offers to transcribe it and waits for your click (Settings can make
  this automatic). The **whole page image** is sent to the chosen agent. Command line:
  `dolce omr image.jpg --kind=hand --llm=claude`.
- **Guitar score recognition (staff + tab).** Only tablature printed under a standard staff is read; **tab-only images and
  PDFs are not recognized yet** (a Guitar Pro file can be opened directly). The fret numbers on the TAB are matched to the staff
  notes column by column, so strings and frets come out with the notes (the TAB wins when the two disagree on pitch),
  and the tuning (Drop D and the like) and written octave are inferred from the whole score.
- **Command-line recognition.** `dolce omr images-or-PDFs… -f format -o out` batch-recognizes jianpu and staff
  images and PDFs into text notation, 123, ABC, MusicXML and the other formats, with the same recognizer and writers
  as the editor. For jianpu, `-l lyrics.txt` cross-checks against the song's lyric text (look-alike characters are
  corrected, dropped ones filled in, and the rest reported); when writing 123 it also generates section marks and `%%sing` from the lyrics' singing order. `--hanzi=s2t|t2s` converts the result to Traditional or Simplified Chinese. The `dolce-cli-<version>-<platform>` packages on the
  releases page (macOS arm64, Windows x64, Linux x64) run as-is, without Node.
- **Hymnal splitting.** `dolce split book.pdf -o songs/` turns a paged jianpu hymnal (scanned PDF or a
  folder of page images) into one `number title.jpg` per song: pages holding several songs are cut at the titles,
  songs running over pages are joined into one image with page numbers removed and system spacing kept even, and
  the result is checked against the book's own table of contents for missing or duplicate numbers.
  Outlined vector PDFs come out as PNG (`--dpi` sets the resolution), and `--recognize` then recognizes each song
  from the book's vector objects (`-f` picks the format, MusicXML by default).
- **Command-line conversion & export.** `dolce convert scores… -f format -o out` batch-converts between
  123, ABC, jcx, JPWABC, text notation, jianpu-ly, MusicXML, MXL, MIDI and Guitar Pro (reads GP3–GP8, writes `.gp5` / `.gp`), and exports standard **MIDI**
  (expanded in singing order with part names and per-verse lyrics) as well as typeset **vector PDF, PNG, SVG, and vector PPTX** (`--view=jianpu|expanded|staff|mixed`, `--paper`, `--style` (layer an extra .ss style sheet), `--dpi`, etc.). `--hanzi=s2t|t2s` converts between Simplified and Traditional Chinese along the way.

**Typesetting**
- **Four views:**
  - *Projection*: repeats and verses are unrolled pass by pass, one verse per slide, for projection. In 123 files a `%%sing` order can pin down, pass by pass, which sections appear and with which verse; pasting the lyrics written out in singing order generates the sections and sing order automatically (other formats are converted to 123 first).
  - *Jianpu*: laid out as printed, with verses stacked under the notes, for print.
  - *Staff*: Western staff notation.
  - *Mixed*: staff notation with a jianpu layer on top.
- **Layouts** (`%%layout` in 123 / ABC, modelled on Dorico's layouts): each view keeps its own line-break mode (as written, by phrase,
  N bars per line, or filled), rows per page and its own line and page breaks. Breaks refer to sections and may fall mid-bar; in Projection
  they can apply to one pass only. Select a note on the score and press `Enter` / `Shift+Enter` to add a line or page break (a section is split
  automatically when needed); Backspace at the start of a line removes it. Custom layouts (e.g. a large-print edition based on one view, with
  its own paper and note size) are picked from the drop-down next to the view buttons.
- **Phrase-aware re-layout.** Lines are re-broken using lyric punctuation and musical cues (fermatas, final
  barlines, long notes, rests, slurs), or with a fixed number of bars per line (pickup bar not counted, existing
  page breaks kept). The original line breaks can be restored with one click.
- **Paper and styling.** Each layout keeps its own paper, orientation, margins, sizes and colors; changes apply at once
  and can be reset one by one. A `.ss` style sheet placed in a songbook's folder is picked up automatically by the
  desktop app and keeps fonts, colors and layout consistent across the whole book.

**Playback**
- The score plays at its marked tempo, with a cursor that follows along. You can pause, drag the progress bar,
  click a note to continue from there, set the speed from ×0.5 to ×2, and adjust per-voice volume.
- Loop the selected passage (or the whole piece), and turn on a metronome that clicks every beat.

**Save, Save As and Export**
- **Save** writes back to the original format.
- **Save As** converts between 123, JPWABC, ABC, Muse `.jcx` and the plain-text formats. Anything the target format can't hold
  is listed before you confirm.
- A recognized score is saved as a **recognition project** (`.dolce`): the source images, the recognition result
  and the score being edited, all in one file. Reopen it to carry on proofreading against the source image without
  recognizing again.
- **Autosave.** Unsaved changes are kept as a local draft after a few seconds; after an unexpected close or reload
  you are offered to restore it. With unsaved changes, opening another file, loading the sample, recognizing a new image
  or closing the window asks first.
- **Export** depends on the view:
  - Score image as laid out: **vector PPTX** in the Projection view; every other view (Jianpu, Staff / Mixed, recognition proofing) gives **PNG** on long-image paper or **PDF** on paged paper.
  - Also **MIDI**, **MusicXML** and (outside Staff / Mixed) **jianpu-ly text** (`.jly`).
  - Exported MIDI carries the lyrics, verse by verse in singing order, so it can go straight into a
    singing-voice synthesizer (e.g. X Studio).

## The 123 format

123 is the project's **primary jianpu format**: a **jianpu dialect of ABC notation**.

- **Borrowed from ABC:** the header fields (`X:` `T:` `K:` `M:` `w:` …), repeats, endings, multiple voices and
  play order.
- **Replaced:** the note body uses jianpu digits instead of ABC letters.
- **Why it works well:** it is plain UTF-8 text that is easy to write by hand, and it holds scores converted from
  MusicXML, ABC, the plain-text formats and OMR without loss.

```
X:1
T:Amazing Grace
C:Words John Newton
K:1=F
M:3/4
Q:1/4=76
5, | 1 - 3_ 1_ | 3 - 2 | 1 - 6, | 5, - $
w:A-ma-zing_ grace, how sweet the sound
5, | 1 - 3_ 1_ | 3 - 2 | 5 - - | 5 - |]
w:That saved a_ wretch like me!_
```

In the lyrics, CJK characters take one note each and need no spaces. Latin words are split into syllables with `-`
(`A-ma-zing`), and `_` holds a syllable over the next note.

- Full specification (in Chinese): [docs/格式/123格式.md](docs/格式/123格式.md)
- In the app, **Help → Format reference** walks through each construct with live-rendered examples.

## Supported formats

| Format | Extensions | Open | Edit | Save / Save As | Notes |
| --- | --- | :-: | :-: | :-: | --- |
| 123 | `.123` | ✅ | ✅ | ✅ | Primary jianpu format |
| JP-Word | `.jpwabc` | ✅ | ✅ | ✅ | Opens and saves files JP-Word can read |
| Plain-text jianpu | `.jps` `.pu` `.fq` `.txt` | ✅ | ✅ | ✅ | Fanqie and Shigeben dialects, detected automatically |
| ABC | `.abc` | ✅ | ✅ | ✅ | Voices, repeats, endings, chords, ornaments… |
| MusicXML | `.xml` `.musicxml` | ✅ | ✅ (directly on the score) | ✅ | Notes, measures, lyrics and titles can be edited on the score in every view; opened as ABC source by default (Settings can pick 123 etc. or keep MusicXML), and the format menu switches back to the original |
| MIDI | `.mid` `.midi` | Quantized to notation | — | — | Standard MIDI files (Type 0/1): pick a grid on opening (1/16 and triplets, best fit per beat; or 1/16, 1/32) and take key and meter from the file or set them; one part per track and channel, keeping chords, voices, ties across bar lines and the first tempo, then converted to an editing format as set for opening MusicXML. Tempo changes are flattened; pedal, controllers, pitch bends and percussion are not transcribed; velocities are not kept |
| Guitar Pro | `.gp3` `.gp4` `.gp5` `.gpx` `.gp` | Converted to notation | — | Save As `.gp5` / `.gp` | GP3 through GP8: one part per track; guitars, basses and the like get tablature (tuning, capo, string and fret per note), keeping voices, tuplets, grace notes, repeats and endings, section markers, chord diagrams, lyrics, tempo and dynamics, and techniques such as hammer-ons and pull-offs, slides, bends, harmonics, dead notes and strums; then converted to an editing format as set for opening MusicXML. Percussion tracks and mixer / sound settings are not transcribed. Saving as GP5 / GP7 writes vocal, piano and other parts as tracks too (piano as two), and lists what Guitar Pro can't hold (slurs, octave lines, headers and footers, singing order…) for confirmation first |
| Image / PDF | `.png` `.jpg` `.webp` `.pdf` | OMR | — | — | Jianpu images and scanned PDFs; staff PDFs, scanned or photographed staff notation |
| jianpu-ly | `.jly` | ✅ | ✅ | ✅ (Save; use Export to write `.jly`, Save As does not offer it) | Upstream [jianpu-ly](https://github.com/ssb22/jianpu-ly) text scores: opened and edited as jianpu — notes, durations, octaves, accidentals, marks, lyrics and line breaks can be changed on the score (measures and chord names in the source); export hands the file to the upstream preprocessor for LilyPond (`.ly`) |
| Muse jianpu | `.jcx` | ✅ | ✅ | ✅ | Muse score editor scripts (an ABC dialect): reads files from old and new Muse versions (GBK / BIG5 / UTF-8) and saves GBK files that both can open, so recognition can output Muse jianpu directly (click-to-compare with the source image still works) and the checked score can be handed to Muse. Only jianpu and staff tracks are read |
| Recognition project | `.dolce` | ✅ | ✅ | ✅ | Source images + recognition result + the score being edited; reopens without recognizing again |

## Install

- **Web** (no install): <https://lodebar2026.github.io/dolce/en/>
- **macOS** (Apple Silicon, `Dolce_<version>_aarch64.dmg`) and **Windows** (x64,
  `Dolce_<version>_x64-setup.exe`): [latest release](https://github.com/lodebar2026/dolce/releases/latest)
- **"Dolce is damaged" on macOS?** The app is not signed with an Apple developer certificate. Move it to
  Applications, then run this once in Terminal:

  ```
  xattr -cr /Applications/Dolce.app
  ```

  More details (in Chinese) are in [docs/macOS-打不开.md](docs/macOS-打不开.md).

## Development

The developer docs are in Chinese:
- Tech stack, build commands, layering and module map: [docs/架构.md](docs/架构.md)
- Requirements and per-module pages: [docs/](docs/)

Regression scripts and test corpora are not part of this repository.

## Acknowledgements

- [open-fanqie](https://github.com/Linho1219/open-fanqie) (MIT): a third-party open-source parser and renderer
  for Fanqie jianpu scripts. The script spec is at <https://fqdoc.linho.cc/>.
- The [ABC notation standard](https://abcnotation.com/wiki/abc:standard:v2.1): the basis for the fields and
  structure of the 123 format.
- [Bravura / SMuFL](https://github.com/steinbergmedia/bravura) (Steinberg, SIL OFL): music font and glyph metadata.
- [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) (Apache-2.0): recognition models for digits and lyrics
  in OMR, run with [ONNX Runtime](https://github.com/microsoft/onnxruntime) (via [ort](https://github.com/pykeio/ort)) on desktop
  and the command line, and with [tract](https://github.com/sonos/tract) on the web.
- [PDFium](https://pdfium.googlesource.com/pdfium/) (prebuilt by [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries),
  bound through [pdfium-render](https://github.com/ajrcarey/pdfium-render)): reading PDFs for OMR.
- Editor, desktop shell and build: [CodeMirror 6](https://codemirror.net/), [Tauri 2](https://tauri.app/),
  [Vite](https://vite.dev/) and [TypeScript](https://www.typescriptlang.org/).
- Libraries:
  - [opencc-js](https://github.com/nk2028/opencc-js): Simplified/Traditional conversion
  - [smplr](https://github.com/danigb/smplr): playback sampler
  - [FluidR3 GM](https://github.com/gleitz/midi-js-soundfonts): the piano sound used for playback (CC BY 3.0)
  - [fflate](https://github.com/101arrowz/fflate): OMR project packaging
- PDF export: [krilla](https://github.com/LaurenzV/krilla) (PDF writing), [rustybuzz](https://github.com/harfbuzz/rustybuzz) (shaping) and [fontdb](https://github.com/RazrFalcon/fontdb) (system fonts).

## License

The code is licensed under MIT (see [LICENSE](LICENSE)). The bundled Bravura font is licensed under the SIL OFL
(see `public/redist`), and the bundled piano sound (FluidR3 GM) under CC BY 3.0
(see `public/redist/soundfont/LICENSE.txt`). Third-party dependencies are licensed under their own terms.
