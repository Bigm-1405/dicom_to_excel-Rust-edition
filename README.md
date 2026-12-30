# DICOM to Excel — Rust edition

Reads the DICOM headers in an OsiriX MD study folder and writes a formatted
Excel archive of X-ray exams: one row for each exam and projection, plus a
summary by month or by day. One program with a graphical interface and a
command line, for Windows, Linux and macOS. A rewrite of [`dicom_to_excel`](https://github.com/Bigm-1405/dicom_to_excel)
by Bigm.

*Legge i metadati DICOM di una cartella OsiriX MD e produce un archivio Excel
degli esami RX. Interfaccia in italiano (predefinita) o in inglese.*

**An earlier version (rc.7 at the latest) was tested with real data from one
archive. Doses, counts and exam names have been worked out differently since:
check a few exams on the console.**
*Una versione precedente (al più tardi la rc.7) è stata provata con dati reali
di un archivio. Da allora il calcolo di dosi, conteggi e nomi degli esami è
cambiato: controllare qualche esame sulla console.*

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
  mainstream desktops). File dialogs use the desktop portal, or `zenity`. If
  the window cannot open, the program prints why; it also shows a dialog box
  with it if `zenity` is installed.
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
   next to it as `name_<timestamp>.xlsx` and a banner says so. Closing the
   window while a workbook is being written waits until it is saved.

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
      --from <DATE>             only exams from this date on (inclusive)
      --to <DATE>               only exams up to this date (inclusive)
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
`--year` takes years of the archive. One that it does not have is named and
left out; if none of the years is there, nothing is written.

A `<DATE>` is a month (`2024-03` or `03/2024`, meaning the whole month) or a
day (`2024-03-05` or `05/03/2024`).

With several years and no `--year`, `--from` or `--to`, it asks. When input is
not a terminal it exports all years.

On Windows use the `.exe`, on Linux the AppImage, and on macOS the binary
inside the app: `"DICOM to Excel.app/Contents/MacOS/dicom_to_excel"`.

A script can tell from the exit code whether the file it asked for was written:

| Exit code | Meaning |
|---|---|
| 0 | The workbook was written |
| 1 | No workbook was written |
| 2 | Wrong arguments, among them an `--exam` name, or `--year` years, that the archive does not have. No workbook was written |
| 3 | The workbook was written under another name, because the file was locked. The console names it |

`--debug`, `--licenses`, `--help` and `--version` write no workbook and end
with 0.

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

- Rows are made for the modalities DX, CR, RF, XA, MG, DR, PX, IO, RG, DF and
  images with no modality, and for exams that only a dose report knows of. Other
  files, photographs of the eye (OP) among them, are no exams: the program says
  how many it skipped, by modality.
- A study has [one row for each exam and projection](#exam-type-and-rows).
  Files without a `StudyInstanceUID` are grouped by series, or else by folder,
  date and manufacturer, and the notes sheet counts them.
- Left out, and counted on the notes sheet: studies without a date, and dose
  reports of studies with CT, MR, ultrasound or nuclear medicine images and no
  radiograph.
- Columns: exam date, exam type, age group (`0 - 1`, `1 - 16`, `16 - 60`,
  `> 60`), then the dose-area product in Gy·m², one column for each value of
  the row (`Gy·m² 1`, `Gy·m² 2`, …). Doses are numbers and dates are dates, so
  a column can be added up and the sheet sorted; what cannot be one stays
  text.
- The age group comes from the age that the files state (days and weeks count),
  or else from the date of birth, if the files that give one agree and it makes
  the age 120 at most. If the files of a study disagree on the date or the age
  group, what most radiographs say is used, and the notes sheet names the exam.
- A second sheet counts exams per type and month, and under that [the images
  taken](#the-image-count).
- With **Day** (`--group-by day`), a *Riepilogo Giornaliero* / *Daily Summary*
  sheet follows it: one row per day, one column per exam type. The other sheets
  are the same either way.
- A last sheet, *Note* / *Notes*, says how the dose was read and what to check.
- **From / To** limit the whole workbook. An exam whose date cannot be read is
  then left out, and the program says how many.
- A workbook that holds only some of the exams, because of the years, exam
  types or dates chosen, says so in a highlighted first line of the notes sheet.

### Exam type and rows

A **study** is one `StudyInstanceUID`, as a rule one visit. It has **one row
for each name** that its pictures give: each body part, side and projection. A
chest in two projections is a row `RX TORACE PA` and a row `RX TORACE LL`, each
with its own values, and counts once under each in the summaries.

- **The name** is `RX` (`XR` in English) with body part, side and projection,
  such as `RX MANO SX AP`. The words that devices use for one thing count as
  one: `CHEST LAT`, `THORAX LATERAL` and `TORACE LL` are all `RX TORACE LL`.
- **It is read from** `AcquisitionDeviceProcessingDescription`,
  `SeriesDescription`, `StudyDescription`, `RequestedProcedureDescription`,
  `PerformedProcedureStepDescription` and `ProtocolName`. The first that names a
  known body part counts. If none does, the first that says anything counts:
  the descriptions, then `BodyPartExamined`, the processing description last.
- **The projection** of a picture comes from its own processing or series
  description, from the `Acquisition Protocol` of its line in the dose report,
  from `ViewPosition`, from `ProtocolName`, or from a picture of the same shot
  that has no dose. Where these disagree, the one that tells the pictures of the
  study apart counts. A projection that only the descriptions of the whole study
  state holds for all its pictures, unless one of them states another. It is
  never taken over from a neighbouring picture.
- **A value that only the dose report has** goes on the row that its line names.
  One that names no projection goes on the study's only row of that body part,
  if there is just one, and otherwise on a row without a projection.
- **A study stays on one row** where the files do not tell which value is whose:
  the only value is a total on a screenshot; the lines of the dose report cannot
  be matched to the pictures with certainty; a report line and a picture without
  a value may be one shot or two; or nothing names a body part that the program
  knows. That row lists all the values, without a projection if the pictures
  state more than one. If they show different body parts, it is named after the
  earliest one, and the notes sheet says so.
- A description such as `KNEE RIGHT/KNEE LEFT` is one exam of both sides,
  `RX GINOCCHIO DX/SX`; pictures that name their own side have their own rows.
  Several body parts are joined with `+`.
- Radiographs decide the name; without one that has a name, the other pictures,
  then the dose reports. Words that the program does not know stay in the name
  as they are. An exam without a description is `RX (senza descrizione)` (`XR
  (no description)`). The names of folders and files are never used.

### The image count

The monthly and daily summaries each have a second table, with the same rows and
columns as the first, that counts **images taken**:

- every picture saved, whether or not it carries a DAP value;
- and every shot that only the device's dose report lists.

Each shot counts once. Copies of a file, and second renderings of one
irradiation or of one instant, are merged; screenshots and other files that are
not radiographs are not counted beside radiographs. A report figure that no
picture has is taken to be another shot (a picture without a value may be that
very figure, so those two are not added up). From a device whose reports have
never agreed with its pictures, report and pictures are not added up either. In
fluoroscopy every irradiation the report lists counts, screening included. A
picture that the device builds from several shots, such as a long-leg or
full-spine composite, is not counted if it names their irradiations and each of
these has a picture of its own. One that does not may count as a shot.

An exam known only from a report with a total and no single shots has no count:
the notes sheet names it. The count does not change with the dose unit or with
`--dap-values`. Check an exam whose report disagrees with its pictures on the
console: its count may be wrong too.

### The DAP values of an exam

- **Every image's value** (`0018,115E`), in the order the images were taken
  (acquisition date and time, then instance number). They are never added up.
  A screenshot, composite or other file that is not a radiograph gives a value
  only if no radiograph of the exam has one and the dose report does not list
  the shots. A screenshot that states more than the report's shots add up to is
  then named on the notes sheet, as the report may lack some.
- **One exposure is listed once.** Two images are one exposure if they are one
  image stored twice, name the same irradiation and differ by rounding at most,
  or were taken in the same second with the same value (two that name different
  irradiations stay two). Equal values that nothing tells apart are listed
  twice, and the notes sheet names the exam.
- **Values that only the device's dose report has** are listed too. The report
  is a DICOM structured report (SR) with the same `StudyInstanceUID`. A report
  value belongs to an image if both name the same irradiation, if they were
  taken in the same second, or if the two agree but for their precision. A
  value with no image is placed by its start time, or after the others if the
  report gives none.
- **Where an image and its report line give two values**, the image's is listed
  and the notes sheet says so. In two cases the report's value of the shot is
  listed instead: the image states zero, or its value includes the fluoroscopy
  before the shot.
- **An exam with no saved image at all** gets its rows from its report, named
  from `Acquisition Protocol` or the report's descriptions.
- **A value kept in a list inside an image file** (such as the Exposure Dose
  Sequence) is used only when the usual field is empty or zero and the listed
  values agree. Values listed for source or referenced images are not used. The
  notes sheet names the exams.
- **Nothing is calculated or estimated.** A value comes from a dose field or
  from a dose report, where it may also be written in words (`Dose Area Product:
  8.2e-06 Gy.m2`).
- **Sums are not listed**: figures that the report names total, cumulative,
  accumulated, study or exam (in English or Italian), or keeps with its
  accumulated dose data. Each column is a single exposure.
- **A report value that cannot be read**, because its unit or wording is
  unknown, is not dropped silently: the program names the file and the notes
  sheet says values are missing. A report that names no study cannot be listed
  with its exam; it is counted and named too.
- **`--dap-values N`**, or the field in the window, keeps the first N of each
  exam. A workbook with values left out says so at the top of the notes sheet.
- After a scan the program says how many reports it read, how many values no
  image has and how many exams have no image at all.

### The dose unit

DICOM defines `0018,115E` in dGy·cm², but some devices write Gy·m² there
(Fujifilm CALNEO, for one), and reading one as the other is wrong by a factor
of **100,000**. A dose report names its own unit, so by default (*Automatic*)
the program decides picture by picture, in this order:

1. **The exam's own dose report**: the unit in which the images agree with it.
2. **The same device's other reports**, for an exam without one, if they all
   agree. A device is its manufacturer, model, station name and serial number.
   Files that name none of the last three may come from any device, so other
   exams' reports do not speak for them.
3. **The size of the numbers**, only for a device that no report speaks for:
   at least three of its values are possible only in Gy·m², and none only in
   dGy·cm². The program says so: check one on the console.
4. **The DICOM standard**, dGy·cm².

A report may show Gy·m² where the program cannot tell that an exam's values are
in it: the device's reports show both units, or the files do not name the device
and step 3 does not settle it. Such an exam is read by the standard, its values
are highlighted and the notes sheet names it.

A device may also write a third unit, such as cGy·cm². If its pictures and its
dose reports differ by the same power of ten (10, 100 and so on) in every
comparison, all its exams are highlighted and named, also those without a
report. A picture is compared with a report line where the irradiation
identifier or the second ties them, or where an exam has only one of each. One
agreement clears the device. A device that never writes a dose report cannot be
checked this way, nor can one that its files do not name.

The notes sheet counts how many exams were decided each way. A unit can be
forced on every exam in the window or with `--dap-unit dgycm2|gym2`; the choice
is not remembered. The workbook is always in Gy·m².

### Verify these before you trust the numbers

The application flags the affected exams where it can.

- **The projection a value is under** is what the files say. If a device
  writes `TORACE PA` on both pictures of a chest and nothing says otherwise, the
  lateral is listed as PA; if it writes no projection, the name has none. Check
  an exam taken in two projections, from each device, against the console.
- **Exams whose report matches none of their images** are counted by the
  program and named on the notes sheet (date and exam type).
- **Exams whose pictures and dose report do not agree** are named there too:
  one exposure with two different values, or one that may be listed twice.
- **The same shot in two rows** (the same value with the same irradiation or
  image identifier, or taken at the same time; for images, on the same device;
  or a report line and a picture with the same irradiation identifier) is told
  on the notes sheet with the row numbers. Nothing is removed: an exam
  saved twice counts its dose twice until you delete one. Images that carry no
  time and no common identifier cannot be matched.
- **Exams with no DAP value**, and exams with fewer values than images, are
  named.
- **What was left out** is counted: unreadable files and folders, truncated
  files (used in part), links that were not followed, exams without a date, and
  files that carry a DAP but are not X-ray images.
- **Values an X-ray exam can hardly give** are highlighted in yellow: under
  0.001 or from 1,000,000 read as dGy·cm², under 1e-8 or from 0.01 read as
  Gy·m², and zero or negative values. A report's value is highlighted under 1e-8
  Gy·m² or from 0.01 Gy·m². The highlight does not catch every mistake.
- **Check a few exams against the device.** Dose reports are read as the DICOM
  standard describes them. The program is tested with generated files; only an
  earlier version (rc.7 at the latest) was tested with real data, from one
  archive, and other devices can write their files differently. Check at least
  one exam of each device, number and unit. Look first at exams with a value
  that no image has, and at exams with no image at all: a report filed under
  another study identifier than its images appears as a second row, and the two
  are named only if both carry the irradiation identifier.

## How files are read

- Files without the DICOM header are read, with or without the file meta
  information, if they still name a SOP class or instance. Empty or blank files
  with `.dcm`, `.dicom`, `.ima` or a digit in their name count as unreadable.
- Links to folders outside the chosen folder, or to nothing, are not followed,
  and the trash folders of a disk below it (`.Trashes`, `.Trash`,
  `$RECYCLE.BIN`, `.Trash-*`) are not read. The program says how many of each.
- A dose kept in a list inside the file is used when the usual field is empty
  or zero. Values a file stores as unknown (`UN`) are read too.
- An entrance dose (`0040,8302`, `0040,0302`) is never put in the DAP columns.
- A dose written with a decimal comma (`8,2`) is read. What is not a number (a
  unit in the value, two values, `1,234`) is not guessed: the exam is named.
- Text from files is always written as text, never as a formula.
- A file cut short keeps the values that are complete; a half-read value is
  dropped and the file is reported.
- `2024.02.10` counts in its month. A date with no readable year and month is
  counted under `??/????`.
- Results do not depend on the names or the order of the files.

## Privacy

Everything runs on your computer; the program makes no network connections. It
reads only DICOM headers, never pixel data, and takes no patient name or ID
into the workbook. Exam types come from free text: if someone typed a patient's
name into the description of an exam, it appears in the workbook. The date of
birth is read only to find the age group of an exam whose files state no age;
it is never written or shown. **The debug output, and the unreadable files and
links that the program lists by path, can hold identifying folder and file
names**: do not share them.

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
.cargo/audit.toml               accepted security advisories, with reasons
.github/
  workflows/release.yml         build, test, package and publish
  workflows/audit.yml           checks the dependencies for advisories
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
  names.rs, matching.rs         exam names; report lines and images
  rows.rs                       one row for each name a study gives
  domain.rs, summary.rs         dose, age, dates, summaries
  excel.rs                      workbook and locked-file fallback
  i18n.rs                       every string, in both languages
  debug_dump.rs, licenses.rs, platform.rs
  gui/mod.rs                    window start-up
  gui/app.rs                    layout and state
  gui/table.rs                  summary table
  gui/theme.rs, about.rs, worker.rs
tests/
  cli.rs, gui.rs, reports.rs, units.rs, finding.rs, images.rs,
  robustness.rs, audit_findings.rs, views.rs, common/mod.rs,
  audit_support/mod.rs
  simulation.rs                 random exams with a known truth
tools/
  smoke_test.py                 checks a packaged download
  check_licenses.py             notices cover every shipped crate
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
