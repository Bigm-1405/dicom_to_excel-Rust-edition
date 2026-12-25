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
| Command line | `tests/cli.rs`, `language_matrix` | the program, then reads the workbook |
| Window | `tests/gui.rs`, `language_matrix` | the real window, headless, by its labels |
| Packaged download | `tools/smoke_test.py` | the AppImage, `.exe` and app bundles |

## Pre-release check on three systems

A push to a `claude/**` or `release/**` branch runs this without publishing.

| Check | Linux | Windows | macOS arm64 | macOS Intel |
|---|:-:|:-:|:-:|:-:|
| Lints with warnings denied | ✔ | ✔ | ✔ | ✔ |
| All tests | ✔ | ✔ | ✔ | ✔ |
| Release build | glibc 2.28 | MSVC | bundle | bundle |
| Packaged download: four language pairs | ✔ | ✔ | ✔ | ✔ |
| Packaged download draws its window | required | warning only | warning only | warning only |

Format and licence notices are checked on Linux only. The window check is a
warning on Windows and macOS because hosted runners may have no usable
graphics adapter; look for the warning in the run summary.

## Comparison with the original program

`tools/parity_check.py` generates random archives, runs the original Python
script and this program on them, and compares the workbooks cell by cell.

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
- [ ] Totals agree with the original program on the same folder.
- [ ] A large archive: the window stays responsive while scanning and after.
- [ ] Text is sharp on a high-DPI screen; both themes are readable.
- [ ] Linux: the AppImage starts on the oldest distribution you care about.
- [ ] macOS: access prompts appear for Desktop, Documents and external disks.
