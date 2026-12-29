#!/usr/bin/env python3
"""Smoke-test a packaged build, as a user would get it.

    python3 tools/smoke_test.py --fixtures <folder> --version 0.1.0 -- <program> [args]

The fixtures come from `cargo run --example make_fixtures -- <folder>`. Checks
--version and --licenses, exports the fixtures in all four interface/workbook
language pairs and inspects each workbook, exports by day within a date range,
then draws the window once.
"""

import argparse
import os
import re
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

CONSOLE = {"it": "Salvato →", "en": "Saved →"}
SHEETS = {
    "it": ["Archivio Esami RX", "Riepilogo Mensile", "Note"],
    "en": ["X-Ray Exam Archive", "Monthly Summary", "Notes"],
}
DAILY = {"it": "Riepilogo Giornaliero", "en": "Daily Summary"}
FILTERED = {"it": "ESPORTAZIONE FILTRATA", "en": "FILTERED EXPORT"}
EXAMS = {
    "it": ["RX TORACE PA", "RX GINOCCHIO LL", "RX PIEDE AP"],
    "en": ["XR CHEST PA", "XR KNEE LAT", "XR FOOT AP"],
}
# The fixtures carry a patient name and ID that must never come out.
PATIENT = b"ZZSECRET"


def fail(message):
    sys.exit(f"smoke test failed: {message}")


def run(command, **environment):
    result = subprocess.run(
        command,
        capture_output=True,
        stdin=subprocess.DEVNULL,
        timeout=180,
        env={**os.environ, **environment},
    )
    out = result.stdout.decode("utf-8", "replace")
    err = result.stderr.decode("utf-8", "replace")
    if result.returncode != 0:
        fail(f"{command} exited with {result.returncode}\n{out}\n{err}")
    return out


def numbers(archive):
    """The number cells of the archive sheet: dates, as days since 30/12/1899, and doses."""
    sheet = archive.read("xl/worksheets/sheet1.xml").decode("utf-8")
    return [float(value) for value in re.findall(r'<c r="\w+" s="\d+"><v>([^<]+)</v>', sheet)]


def check_pair(program, fixtures, ui, excel, folder):
    workbook = folder / f"{ui}-{excel}.xlsx"
    out = run([*program, fixtures, "-o", str(workbook),
               "--ui-lang", ui, "--excel-lang", excel])
    if CONSOLE[ui] not in out:
        fail(f"ui={ui}: console is not in the interface language:\n{out}")
    with zipfile.ZipFile(workbook) as archive:
        parts = {name: archive.read(name) for name in archive.namelist()}
        values = numbers(archive)
    names = parts["xl/workbook.xml"].decode("utf-8")
    strings = parts["xl/sharedStrings.xml"].decode("utf-8")
    other = "en" if excel == "it" else "it"
    for sheet in SHEETS[excel]:
        if f'name="{sheet}"' not in names:
            fail(f"excel={excel}: no sheet called {sheet}")
    for exam in EXAMS[excel]:
        if exam not in strings:
            fail(f"excel={excel}: {exam} is missing")
    for exam in EXAMS[other]:
        if exam in strings:
            fail(f"excel={excel}: {exam} is in the other language")
    styles = parts["xl/styles.xml"].decode("utf-8")
    # 15/01/2023 and 1.50E-05 Gy.m2
    if 44941 not in values or not any(abs(value - 1.5e-05) < 1e-12 for value in values):
        fail(f"a date or a dose is wrong or no number: {values}")
    if "dd/mm/yyyy" not in styles or "Gy.m2" not in styles:
        fail("date or dose format changed")
    if FILTERED[excel] in strings:
        fail("a full export calls itself filtered")
    if any(PATIENT in data for data in parts.values()) or "ZZSECRET" in out:
        fail("patient data in the output")
    print(f"ok  ui={ui} excel={excel}")


def check_days(program, fixtures, excel, folder):
    workbook = folder / f"days-{excel}.xlsx"
    run([*program, fixtures, "-o", str(workbook), "--excel-lang", excel,
         "--group-by", "day", "--from", "2024-01", "--to", "2024-02"])
    with zipfile.ZipFile(workbook) as archive:
        names = archive.read("xl/workbook.xml").decode("utf-8")
        strings = archive.read("xl/sharedStrings.xml").decode("utf-8")
        values = numbers(archive)
    for sheet in [*SHEETS[excel], DAILY[excel]]:
        if f'name="{sheet}"' not in names:
            fail(f"excel={excel}: no sheet called {sheet}")
    # 10/02/2024 and 15/01/2023
    if 45332 not in values or 44941 in values:
        fail("the date range was not applied")
    if FILTERED[excel] not in strings:
        fail("a filtered export does not say so")
    print(f"ok  by day, February 2024, excel={excel}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixtures", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--gui", choices=["required", "optional", "skip"],
                        default="required")
    parser.add_argument("program", nargs="+")
    args = parser.parse_args()

    if args.version not in run([*args.program, "--version"]):
        fail(f"--version does not report {args.version}")
    if "Copyright (c) 2026 Bigm" not in run([*args.program, "--licenses"]):
        fail("--licenses does not print the licences")

    with tempfile.TemporaryDirectory() as folder:
        for ui in ("it", "en"):
            for excel in ("it", "en"):
                check_pair(args.program, args.fixtures, ui, excel, Path(folder))
        for excel in ("it", "en"):
            check_days(args.program, args.fixtures, excel, Path(folder))

    if args.gui != "skip":
        try:
            out = run([*args.program, "--gui", args.fixtures],
                      DICOM_TO_EXCEL_SMOKE_TEST="1")
            if "smoke test: window drawn" not in out:
                fail("the window closed without drawing")
            print("ok  window")
        except (SystemExit, subprocess.TimeoutExpired) as error:
            if args.gui == "required":
                raise
            # A GitHub annotation, so an ignored failure is still visible.
            print(f"::warning::the window could not be drawn here: {error}")


if __name__ == "__main__":
    main()
