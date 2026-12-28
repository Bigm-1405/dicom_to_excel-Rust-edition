# DICOM to Excel — Rust edition

> [!WARNING]
> **Do not rely on the doses from v0.1.0-rc.1: they can be wrong by a factor of
> 100,000.** It takes a raw value under 0.1 as already being in Gy·m², and puts
> the entrance dose in the DAP column when there is no dose-area product. Use
> [v0.1.0-rc.2](https://github.com/Bigm-1405/dicom_to_excel-Rust-edition/releases/tag/v0.1.0-rc.2) or later and export again.
> Up to rc.4 the dose unit had to be chosen by hand; from rc.5 the program
> [works it out](#the-dose-unit).
>
> **Non affidarsi alle dosi di v0.1.0-rc.1: possono essere sbagliate di 100 000
> volte.** Un valore grezzo sotto 0,1 è considerato già in Gy·m² e, senza un
> prodotto dose-area, nella colonna DAP finisce la dose di ingresso. Usare la
> v0.1.0-rc.2 o successiva e rifare le esportazioni. Fino alla rc.4 l'unità
> della dose andava scelta a mano; dalla rc.5 la ricava il programma.

Reads the DICOM headers in an OsiriX MD study folder and writes a formatted
Excel archive of X-ray exams: one row per study, plus a summary by month or
by day. One
program with a graphical interface and a command line, for Windows, Linux and
macOS. A rewrite of [`dicom_to_excel`](https://github.com/Bigm-1405/dicom_to_excel)
by Bigm.

*Legge i metadati DICOM di una cartella OsiriX MD e produce un archivio Excel
degli esami RX. Interfaccia in italiano (predefinita) o in inglese.*

> **Not a medical device.** Read the [disclaimer](#avvertenza--disclaimer) first.

## Download

From the repository's **Releases** page:

| File | Platform |
|---|---|
| `dicom_to_excel-<tag>-x86_64-pc-windows-msvc.exe` | Windows 10/11, 64-bit. No installer. |
| `dicom_to_excel-<tag>-x86_64.AppImage` | Linux x86_64, glibc 2.28 or newer. |
| `dicom_to_excel-<tag>-aarch64-apple-darwin.zip` | macOS 11+, Apple silicon. |
| `dicom_to_excel-<tag>-x86_64-apple-darwin.zip` | macOS 11+, Intel. |

There is deliberately no universal macOS binary, no standalone Linux binary and
no install script. The SHA-256 of every file is in the release notes.

### First run

**Nothing is code-signed or notarized**, so every system warns you once.
Compare the checksum before you override the warning.

- **Windows** — SmartScreen: *More info → Run anyway*. Some antivirus products
  flag new unsigned programs. On Windows older than 11 24H2 a console window
  may flash when you double-click.
- **macOS** — unzip and open the app once; macOS refuses. Then *System
  Settings → Privacy & Security → Open Anyway*. (Since macOS 15, right-click →
  *Open* no longer gets past this.) Or, from a terminal:

  ```bash
  xattr -dr com.apple.quarantine "DICOM to Excel.app"
  ```

- **Linux** — make it executable and run it:

  ```bash
  chmod +x dicom_to_excel-*-x86_64.AppImage
  ./dicom_to_excel-*-x86_64.AppImage
  ```

  It needs X11 or Wayland, OpenGL, and `libxkbcommon-x11` (present on
  mainstream desktops). File dialogs use the desktop portal, or `zenity`.
  Without `fusermount` it unpacks itself and runs anyway; to skip the warning
  add `--appimage-extract-and-run`.

## Graphical interface

Run it with no arguments.

1. **Source & output** — choose the OsiriX folder (or drop it on the window),
   press **Scan**, choose the `.xlsx` file.
2. **Years & filters** — tick the years to export. **Exam types** opens the
   list of the names found: untick what you do not want, or type in the search
   box and press **Only those found**. **Count and filter by:
   Day / Month** sets what the summary counts and what **From / To** offer;
   leave those on *Any* to export everything in the ticked years. Leave **DAP in
   the DICOM files** on *Automatic* (see [the dose unit](#the-dose-unit)); the
   line below it says what was decided. **DAP values per exam** is *All values*
   unless you untick it and give a number. **Debug** also prints the raw tag
   values of the first *N* files.
3. **Export Excel.** If the workbook is open in another program, it is saved
   next to it as `name_<timestamp>.xlsx` and a banner says so.

The **Summary** tab lists data-quality checks above the summary table. Read
them: they tell you which numbers to distrust.

The top bar holds two independent language selectors, the light/dark switch
and **About / Disclaimer**. Theme, languages and the Day / Month choice are
remembered; folder paths, the ticked exam types, the From / To dates, the number
of DAP values and a forced dose unit are not. Every scan starts with all exam
types ticked.

## Command line

```text
dicom_to_excel [OPTIONS] [FOLDER]

  -o, --output <FILE>           default: Archivio_Esami_RX.xlsx
  -y, --year <YYYY[,YYYY]>      export only these years
      --exam <NAME>             export only this exam type; repeat for several
      --debug                   print tag values of the first DICOM files and exit
      --debug-count <N>         number of files for --debug (default 10)
      --ui-lang <it|en>         language of the program (default it)
      --excel-lang <it|en>      language of the workbook (default it)
      --dap-unit <auto|dgycm2|gym2>
                                unit of the dose in the files (default auto)
      --dap-values <N|all>      DAP values per exam, from the first (default all)
      --group-by <day|month>    count exams by month (default) or by day
      --from <DATE>             only studies from this date on (inclusive)
      --to <DATE>               only studies up to this date (inclusive)
      --gui                     open the graphical interface
      --licenses                print the licences and exit
```

```bash
dicom_to_excel "/path/to/OsiriX Data" --year 2024 --ui-lang en --excel-lang it
```

```bash
dicom_to_excel "/path/to/OsiriX Data" --from 2024-03 --to 2024-04-15 --group-by day
```

```bash
dicom_to_excel "/path/to/OsiriX Data" --exam "RX POLSO" --exam "RX POLSO SX"
```

`--exam` takes a name as the workbook writes it, in either language and any
case. A name that is not found stops the export and lists those that are.

A `<DATE>` is a month (`2024-03` or `03/2024`, meaning the whole month) or a
day (`2024-03-05` or `05/03/2024`).

With several years and no `--year`, `--from` or `--to`, it asks. When input is
not a terminal it exports all years.

On Windows use the `.exe`, on Linux the AppImage, and on macOS the binary
inside the app: `"DICOM to Excel.app/Contents/MacOS/dicom_to_excel"`.

## Two languages, chosen separately

| `--ui-lang` / `--excel-lang` | Program text | Workbook: sheets, headers, exam names |
|---|---|---|
| `it` / `it` (default) | Italian | Italian — `RX TORACE PA` |
| `it` / `en` | Italian | English — `XR CHEST PA` |
| `en` / `it` | English | Italian — `RX TORACE PA` |
| `en` / `en` | English | English — `XR CHEST PA` |

Dates are `DD/MM/YYYY` in both. English exam names are a translation of the
Italian result, so switching language never changes which studies are counted.

## What is exported

- One row per `StudyInstanceUID`, for modalities DX, CR, RF, XA, MG, DR, PX,
  IO, OP and images with no modality, and one for each exam that only a dose
  report knows of. Studies without a date are left out.
- Files that lost their DICOM preamble, with or without the file meta
  information, are read too, if they still name a SOP class or instance.
- Columns: exam date, exam type, age group (`0 - 1`, `1 - 16`, `16 - 60`,
  `> 60`), then the dose-area product in Gy·m², one column for each value of
  the exam (`Gy·m² 1`, `Gy·m² 2`, …).
- A second sheet counts exams per type and month, and under that [the images
  taken](#the-image-count).
- With **Day** (`--group-by day`), a *Riepilogo Giornaliero* / *Daily Summary*
  sheet follows it: one row per day, one column per exam type. The other sheets
  are the same either way.
- A last sheet, *Note* / *Notes*, says how the dose was read and what to check.
- **From / To** limit the whole workbook. A study whose date cannot be read is
  then left out, and the program says how many.
- A workbook that holds only some of the studies, because of the years, exam
  types or dates chosen, says so in a highlighted first line of the notes sheet.
- Exam type comes from the first non-empty of:
  `AcquisitionDeviceProcessingDescription`, `SeriesDescription`,
  `StudyDescription`, `RequestedProcedureDescription`,
  `PerformedProcedureStepDescription`, `ProtocolName`, `BodyPartExamined`,
  then a folder name.

### The image count

The monthly and daily summaries each have a second table, with the same rows and
columns as the first, that counts **images taken**:

- every picture saved, whether or not it carries a DAP value;
- and every shot that only the device's dose report lists.

Each shot counts once. Copies of a file, and second renderings of one
irradiation or of one instant, are merged; screenshots saved next to radiographs
are not counted. A report figure that no picture has is taken to be another
shot (a picture without a value may be that very figure, so those two are not
added up). From a device whose reports have never agreed with its pictures,
report and pictures are not added up either. In fluoroscopy every irradiation the
report lists counts, screening included. A picture the device builds from other
shots, such as a long-leg or full-spine composite, cannot always be told from a
shot and may count as one.

An exam known only from a report with a total and no single shots has no count:
the notes sheet names it. The count does not change with the dose unit or with
`--dap-values`. Check an exam whose report disagrees with its pictures on the
console: its count may be wrong too.

### The DAP values of an exam

- **Every image's value** (`0018,115E`), in the order the images were taken
  (acquisition date and time, then instance number). They are never added up.
- **One exposure is listed once**: images that share an irradiation event, or
  the same acquisition time and value, or are one image stored twice.
- **Values that only the device's dose report has** are listed too. The report
  is a DICOM structured report (SR) in the same folder, matched to the images by
  `StudyInstanceUID`. A report value that an image already holds is not listed
  again: the two agree to half a percent, or to the digits the report writes.
  A value with no image is placed by its start time, or after the others if the
  report gives none.
- **An exam with no saved image at all** gets a row from its report, named from
  `Acquisition Protocol` or the study description.
- **A value kept in a list inside an image file** (such as the Exposure Dose
  Sequence) is used only when the usual field is empty or zero and the listed
  values agree. Values listed for source or referenced images are not used. The
  notes sheet names the exams.
- **Nothing is calculated or estimated.** A value comes from a dose field or
  from a dose report, where it may also be written in words (`Dose Area Product:
  8.2e-06 Gy.m2`).
- **Exam totals in a report are not listed**: each column is a single exposure.
- **A report value that cannot be read**, because its unit or wording is
  unknown, is not dropped silently: the program names the file and the notes
  sheet says values are missing.
- **`--dap-values N`**, or the field in the window, keeps the first N of each
  exam. A workbook with values left out says so at the top of the notes sheet.
- After a scan the program says how many reports it read, how many values no
  image has and how many exams have no image at all.

### The dose unit

DICOM defines `0018,115E` in dGy·cm², but some devices write Gy·m² there (the
original script names Fujifilm CALNEO), and reading one as the other is wrong by
a factor of **100,000**. A dose report names its own unit, so by default
(*Automatic*) the program decides exam by exam, in this order:

1. **The exam's own dose report**: the unit in which the images agree with it.
2. **The same device's other reports**, for an exam without one, if they all
   agree. A device is its manufacturer, model, station name and serial number.
3. **The size of the numbers**, only for a device that no report speaks for, and
   only if every one of at least three values is impossibly small as dGy·cm²:
   it is then read as Gy·m². The program says so: check one on the console.
4. **The DICOM standard**, dGy·cm².

The notes sheet counts how many exams were decided each way. A unit can be
forced on every exam in the window or with `--dap-unit dgycm2|gym2`; the choice
is not remembered. The workbook is always in Gy·m².

### Verify these before you trust the numbers

The application flags the affected studies where it can.

- **Exams whose report matches none of their images** are counted by the
  program and named on the notes sheet (date and exam type).
- **The same shot in two rows** (the same irradiation or image identifier, or
  the same time and value; for images, on the same device) is told on the notes
  sheet with the row numbers. Nothing is removed: an exam saved twice counts its dose twice until
  you delete one. Images that carry no time and no common identifier cannot be
  matched.
- **Exams with no DAP value** are named.
- **What was left out** is counted: unreadable files and folders, truncated
  files (used in part), and files that carry a DAP but are not X-ray images.
- **Values an X-ray exam can hardly give** are highlighted in yellow: under
  0.001 read as dGy·cm², 0.01 or more read as Gy·m², and zero or negative
  values. The highlight does not catch every mistake.
- **Check a few exams against the device.** Dose reports are read as the DICOM
  standard describes them and tested with generated files, not with yours. Look
  first at exams with a value that no image has, and at exams with no image at
  all: a report filed under another study identifier than its images appears as
  a second row.

These behaviours of the original program are kept:

- **`--year` with no matching year exports every year**, after a warning.
- **The folder-name fallback can mislabel.** A study with no description takes
  its name from a parent folder that looks like an exam.

### Deliberate differences from the original

- Every exposure of a study has its own column. The original showed the first
  one it found.
- Dose reports are read. The original skips them.
- Files without the DICOM header are read. The original skips them.
- A dose kept in a list inside the file is used when the usual field is empty or
  zero. The original ignores it.
- The summaries also count images, in a table under the exam counts.
- A date written `YYYY.MM.DD` is counted in its month; the original makes a
  column such as `.0/2024`. A date with no readable year and month is counted
  under `??/????`.
- The dose unit is not guessed number by number (see [the dose
  unit](#the-dose-unit)). The original takes each value under 0.1 as already
  being in Gy·m², which turns a small dGy·cm² exposure into one 100,000 times
  too large.
- An entrance dose (`0040,8302`, `0040,0302`) is never put in the DAP column.
  The original used it when there was no dose-area product.
- Doubtful dose cells are highlighted, and a sheet of notes is added.
- Text from files is always written as text. The original turns a value such
  as `=1+1` into a live Excel formula.
- Control characters and piped input no longer crash the program.
- A file cut short keeps the values that are complete; a half-read value is
  dropped and the file is reported.
- Files are processed in name order, so results do not depend on the disk.

## Privacy

Everything runs on your computer; the program makes no network connections.
It reads only DICOM headers, never pixel data, and writes no patient name or
ID to the workbook. **The debug output can contain identifying folder and file
names**: do not share it.

## Build from source

Rust is pinned in `rust-toolchain.toml`; `rustup` installs it on first use.

```bash
cargo test --locked
```

```bash
cargo run --release --locked
```

On Linux no development packages are needed. Packaging is described in
[docs/RELEASING.md](docs/RELEASING.md), tests in [docs/TESTING.md](docs/TESTING.md).

## Platform notes

- **`x86_64-apple-darwin` is a Rust Tier 2 target** (since Rust 1.90): it is
  guaranteed to build, not to pass its tests. The release pipeline therefore
  runs the whole test suite on a real Intel runner.
- **Intel macOS is ending.** macOS 26 is Apple's last release for Intel Macs.
  If GitHub withdraws the `macos-26-intel` runner, the Intel download can be
  cross-compiled on Apple silicon, but no longer tested on Intel hardware.
- **Runner cost.** In a private repository, Actions minutes are billed and
  macOS minutes cost about ten times Linux ones. A full run builds four
  platforms, two of them macOS. Check GitHub's current pricing.
- **Linux glibc.** The binary is linked against glibc 2.28 (RHEL 8, Debian 10,
  Ubuntu 20.04 and newer) and the pipeline fails if that floor rises.

## Repository layout

```text
.cargo/config.toml              static C runtime for Windows builds
.github/
  workflows/release.yml         build, test, package and publish
  release-notes.md              text of each release
.gitattributes, .gitignore
AppDir/
  AppRun                        AppImage entry point
  dicom_to_excel.desktop
  .DirIcon, dicom_to_excel.png
  usr/bin/.gitkeep              the release binary is copied here when packaging
  usr/share/icons/hicolor/256x256/apps/dicom_to_excel.png
assets/
  icon.png, icon.ico, AppIcon.icns
docs/
  RELEASING.md, TESTING.md
examples/
  make_fixtures.rs              synthetic DICOM files for smoke tests
packaging/
  linux/build-appimage.sh, requirements-zigbuild.txt
  macos/build-app.sh, Info.plist
src/
  main.rs, lib.rs               entry point
  cli.rs                        command line
  dicom_read.rs, scan.rs        header reader and folder walk
  dose_report.rs                the device's dose reports (DICOM SR)
  domain.rs, summary.rs         exam names, dose, age, summaries, dates
  excel.rs                      workbook and locked-file fallback
  i18n.rs                       every string, in both languages
  debug_dump.rs, licenses.rs, platform.rs
  gui/mod.rs                    window start-up
  gui/app.rs                    layout and state
  gui/table.rs                  summary table
  gui/theme.rs, about.rs, worker.rs
tests/
  cli.rs, gui.rs, reports.rs, units.rs, finding.rs, images.rs,
  robustness.rs, common/mod.rs
tools/
  smoke_test.py                 checks a packaged download
  check_licenses.py             notices cover every shipped crate
  parity_check.py               comparison with the original program
  make_icons.py                 regenerates assets/
about.toml, about.hbs           licence notice generator settings
build.rs                        Windows icon, version and manifest
Cargo.toml, Cargo.lock, rust-toolchain.toml
LICENSE, README.md, THIRD_PARTY_LICENSES.txt
```

## Credits and licence

Original program, domain rules and translations: **Bigm**,
[`dicom_to_excel`](https://github.com/Bigm-1405/dicom_to_excel). MIT licence,
see [LICENSE](LICENSE). Dependency licences are in
[THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt) and inside every download
(`--licenses`, or *About → Licenses*).

## AVVERTENZA / Disclaimer

The original text, verbatim:

### 1. Non Approvato Medicalmente
Questo programma **non e approvato** da alcun ente medico, agenzia regolatoria o autorita sanitaria. **Non e** un programma medico certificato e **non deve** essere utilizzato per diagnosi cliniche, trattamenti o qualsiasi decisione medica. Utilizzalo solo per scopi informativi, educativi o di ricerca.

### 2. Nessuna Responsabilita
Bigm non si assume **alcuna responsabilita** per qualsiasi uso, uso improprio, danni, errori o conseguenze derivanti dall'uso di questo programma. Questo software e fornito **"cosi com'e"**, senza garanzie di alcun tipo, esplicite o implicite. Utilizzalo a tuo rischio.

### 3. Credito Obbligatorio per la Ripubblicazione
Se ripubblichi, condividi, ridistribuisci o sviluppi a partire da questo programma, **devi attribuire il giusto credito** a Bigm. La ripubblicazione **senza credito non e consentita**.

### English translation

1. **Not medically approved.** This program is not approved by any medical
   body, regulator or health authority. It is not certified medical software
   and must not be used for clinical diagnosis, treatment or any medical
   decision. Use it only for information, education or research.
2. **No liability.** Bigm accepts no liability for any use, misuse, damage,
   error or consequence arising from this program. It is provided "as is",
   without warranty of any kind. Use it at your own risk.
3. **Credit required when republishing.** If you republish, share,
   redistribute or build on this program you must credit Bigm. Republishing
   without credit is not allowed.
