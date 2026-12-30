# Testing

```bash
cargo test --locked
```

All test data is synthetic. Never put a real patient file in this repository;
`.gitignore` blocks `*.dcm`, `DICOMDIR` and workbooks.

## The language matrix

Program language and workbook language are independent. All four pairs are
checked at four levels.

| `ui_lang` / `excel_lang` | Console and window | Sheet names | Exam names |
|---|---|---|---|
| `it` / `it` | Italian | `Archivio Esami RX`, `Riepilogo Mensile` | `RX TORACE PA` |
| `it` / `en` | Italian | `X-Ray Exam Archive`, `Monthly Summary` | `XR CHEST PA` |
| `en` / `it` | English | `Archivio Esami RX`, `Riepilogo Mensile` | `RX TORACE PA` |
| `en` / `en` | English | `X-Ray Exam Archive`, `Monthly Summary` | `XR CHEST PA` |

| Level | Where | What it drives |
|---|---|---|
| Command line | `tests/cli.rs`, `language_matrix`, `daily_grouping_language_matrix` | the program, then reads the workbook |
| Workbook | `tests/images.rs` | the image counts, on files with shots saved twice, without a value or only in a report |
| Window | `tests/gui.rs`, `language_matrix` | the real window, headless, by its labels |
| Packaged download | `tools/smoke_test.py` | the AppImage, `.exe` and app bundles |

Grouping by day adds *Riepilogo Giornaliero* / *Daily Summary* after the
monthly sheet and must leave the other sheets as they were. The packaged
download is also exported by day within a date range.

## Pre-release check on three systems

Every pull request and every push to `main` or a `release/**` branch runs this
without publishing. The last job, `All checks passed`, fails unless every one
of the others succeeded.

| Check | Linux | Windows | macOS arm64 | macOS Intel |
|---|:-:|:-:|:-:|:-:|
| Lints with warnings denied | ✔ | ✔ | ✔ | ✔ |
| All tests | ✔ | ✔ | ✔ | ✔ |
| Release build | glibc 2.28 | MSVC | bundle | bundle |
| Packaged download: four language pairs | ✔ | ✔ | ✔ | ✔ |
| Packaged download draws its window | required | required | required | required |

Format and licence notices are checked on Linux only. A release is not
published unless the window opens on all four: if a hosted runner ever loses
its graphics adapter, the run fails and says so.

## The simulation

`tests/simulation.rs` plays X-ray rooms with their habits and faults: values
rounded to a few digits, screening, composite pictures, dose screens, copies,
missing times and identifiers, reports of every shape. It writes their files,
scans them and compares every row with what really happened. It fails if more
than one exam in two hundred is wrong and neither the notes sheet nor a
highlight says so, or if renaming the files and folders changes anything.

A second run gives each exam two projections, written in the ways rooms write
them, and fails if a value stands beside the other projection.

`cargo test` runs 400 archives. For a longer run:

```bash
RUNS=4000 cargo test --release --locked --test simulation -- --nocapture
```

## By hand before a stable release

Automation does not cover these. Run them on a real machine of each system,
with a **copy** of real data.

- [ ] First launch of the downloaded file: SmartScreen / Gatekeeper steps in
      the README are still right.
- [ ] *Browse…*, *Save as…* and *Open folder* open the system dialogs.
- [ ] Dropping a folder on the window fills in the source.
- [ ] The workbook opens in Excel without a repair prompt. Dose cells show
      numbers with their unit, a sum over a dose column works, and the archive
      sorts by date.
- [ ] With the workbook open in Excel, export again: a timestamped copy is
      saved and the banner says so.
- [ ] The exam totals of one month agree with the department's own records,
      such as the RIS.
- [ ] With the right unit chosen, a few doses match the device console.
- [ ] For an exam in two projections from each device, each row's projection
      and value match the console.
- [ ] The image counts of a few exams match the console. Choose exams from each
      device, a stitched one (long-leg or full-spine), a fluoroscopy one and one
      that has only a dose report.
- [ ] After a change to how doses, counts or names are worked out: export a
      copy of real data with the last release and with this one, and check a few
      exams of each kind of difference on the console. The two workbooks hold
      real exams: keep them in the department.
- [ ] A large archive: the window stays responsive while scanning and after.
- [ ] Text is sharp on a high-DPI screen; both themes are readable.
- [ ] Linux: the AppImage starts on the oldest distribution you care about.
- [ ] macOS: access prompts appear for Desktop, Documents and external disks.
