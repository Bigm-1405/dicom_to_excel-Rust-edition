# Testing

```bash
cargo test --locked
```

All test data is synthetic. Never put a real patient file in this repository;
`.gitignore` blocks `*.dcm`, `DICOMDIR` and workbooks.

## The language matrix

Program language and workbook language are independent. All four pairs are
checked at three levels.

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

## Comparison with the original program

`tools/parity_check.py` generates random archives, runs the original Python
script and this program on them, and compares the workbooks cell by cell, by
month (the original has no other grouping). The original counts no images: the
tool works out the second monthly table itself from the generated files. The dose columns differ on purpose:
one per exposure, plus values that only a dose report has. The tool works those
out itself from the generated files (images that share times and exposure ids,
files stored twice, reports written by pydicom) and puts them in the original's
workbook before comparing. The month of a date written `YYYY.MM.DD` differs too.
So does a file that lost its preamble, which only this program reads: the tool
lists those files and makes the original read them as well.
A third of the archives are read with `--dap-unit gym2`, a third with
`--dap-unit dgycm2` and a third with the unit left to the program.

```bash
pip install "pydicom>=2.4,<3" "pandas>=2,<3" "openpyxl>=3.1,<4"
```

```bash
cargo build --release
```

```bash
python3 tools/parity_check.py --reference ../dicom_to_excel/dicom_to_excel.py --binary target/release/dicom_to_excel --seeds 20
```

It is not part of the pipeline: it needs the original repository.

## By hand before a stable release

Automation does not cover these. Run them on a real machine of each system,
with a **copy** of real data.

- [ ] First launch of the downloaded file: SmartScreen / Gatekeeper steps in
      the README are still right.
- [ ] *Browse…*, *Save as…* and *Open folder* open the system dialogs.
- [ ] Dropping a folder on the window fills in the source.
- [ ] The workbook opens in Excel without a repair prompt.
- [ ] With the workbook open in Excel, export again: a timestamped copy is
      saved and the banner says so.
- [ ] Exam totals agree with the original program on the same folder (doses
      differ on purpose).
- [ ] With the right unit chosen, a few doses match the device console.
- [ ] The image counts of a few exams match the console, including a stitched
      (long-leg or full-spine) one.
- [ ] A large archive: the window stays responsive while scanning and after.
- [ ] Text is sharp on a high-DPI screen; both themes are readable.
- [ ] Linux: the AppImage starts on the oldest distribution you care about.
- [ ] macOS: access prompts appear for Desktop, Documents and external disks.
