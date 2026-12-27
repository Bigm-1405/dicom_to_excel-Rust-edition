#!/usr/bin/env python3
"""Differential test: the Rust export must match the original Python export.

Generates a random OsiriX-like tree of DICOM files (several transfer syntaxes,
character sets and malformed cases), runs the original ``dicom_to_excel.py``
and the Rust binary on it, and compares the two workbooks cell by cell,
including widths, heights, merges, fills, fonts, borders and alignment.

The original script is NOT part of this repository; point --reference at a
checkout of it.

    pip install "pydicom>=2.4,<3" "pandas>=2.0,<3" "openpyxl>=3.1,<4"
    python3 tools/parity_check.py \
        --reference ../dicom_to_excel/dicom_to_excel.py \
        --binary target/release/dicom_to_excel --seeds 20

Two places where the original depends on chance are neutralised on the Python
side: os.walk order (sorted here, as the Rust version does) and pandas'
unstable sort of same-day rows (made stable).

The Rust version also differs on purpose in the dose column and in how the
monthly sheet reads odd dates, and the reference is adjusted to the same rules so
that everything else must still match:

  * the dose-area product is read in one unit, forced with --dap-unit or, for
    a third of the archives, worked out by the program; never guessed value
    by value;
  * every exposure of a study has its own dose column, in the order the images
    were taken, and values only a dose report has follow them. The expected
    values are worked out here, from the generated files, and written into the
    reference's workbook;
  * an entrance dose is not put in the dose column;
  * implausible dose cells are highlighted, the column header points to a third
    sheet of notes, and that sheet exists only in the Rust workbook;
  * a date written YYYY.MM.DD (or with - or /) counts in its month, and any
    other date without a year and month counts under ??/????;
  * a file that lost its preamble, but not its meta group, is read. The
    original is made to read those same files, which the generator lists;
  * the monthly sheet has a second table, under the first, that counts images.
    Its expected counts are worked out here, from the generated files.
"""

from __future__ import annotations

import argparse
import collections
import contextlib
import copy
import importlib.util
import io
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path

import openpyxl
import pandas as pd
import pydicom
from openpyxl.utils import get_column_letter
from pydicom.dataelem import DataElement
from pydicom.dataset import Dataset, FileDataset, FileMetaDataset
from pydicom.filebase import DicomBytesIO
from pydicom.filewriter import write_dataset, write_file_meta_info
from pydicom.sequence import Sequence

pydicom.config.settings.writing_validation_mode = pydicom.config.IGNORE
pydicom.config.settings.reading_validation_mode = pydicom.config.IGNORE

IMPLICIT_LE = "1.2.840.10008.1.2"
EXPLICIT_LE = "1.2.840.10008.1.2.1"
EXPLICIT_BE = "1.2.840.10008.1.2.2"
DEFLATED = "1.2.840.10008.1.2.1.99"
JPEG = "1.2.840.10008.1.2.4.50"
PRIVATE_SYNTAX = "1.3.6.1.4.1.99999.1"
SECONDARY_CAPTURE = "1.2.840.10008.5.1.4.1.1.7"
# Screenshots and written reports: files that are not a picture of the patient.
NOT_PICTURES = (SECONDARY_CAPTURE, "1.2.840.10008.5.1.4.1.1.88")

PATIENT_NAME = "Segretissimo^Mario"
PATIENT_ID = "ID-TOPSECRET-42"

MODALITIES = ["DX", "DX", "DX", "CR", "CR", "RF", "XA", "MG", "DR", "PX", "IO",
              "OP", "dx", "", None, "SR", "KO", "PR", "SC", "CT", "MR", "US"]
PROJECTIONS = ["AP", "PA", "LAT", "LL", "OBL", "AXIAL", "LATERAL", "SKYLINE", ""]
NOISE = ["ORTO", "ORTHO", "ERECT", "SUPINE", "GRID", "TABLE", "WALL", "BUCKY",
         "DECUBITUS", "STANDING", "2 PROIEZIONI", "DX", "SX", "BIL", ""]
ITALIAN = ["TORACE", "MANO", "PIEDE", "COLONNA LOMBARE", "BACINO", "PIÈDE",
           "ARTICOLAZIONE", "RX TORACE", "RXMANO", "COLLO PIEDE"]
AGES = ["000Y", "001Y", "016Y", "017Y", "060Y", "061Y", "045Y", "102Y",
        "006M", "018M", "200D", "010W", "abc", "45", "", None, "045Y "]


def description(rng: random.Random, body_parts: list[str]) -> str:
    kind = rng.random()
    if kind < 0.04:
        return rng.choice(["", "   ", "NONE", "none"])
    if kind < 0.10:
        return rng.choice(["ERECT", "STYLE_M", "PROC-1", "MENU 3", "0012_MANO",
                           "7 - CHEST", "/", "//FOOT//", "FOOT_AP", "A/B C",
                           "=HYPERLINK(1)", "<b>&\"'", "C SPINE", "LSPINE"])
    part = rng.choice(body_parts + ITALIAN)
    words = [part, rng.choice(PROJECTIONS), rng.choice(NOISE)]
    if rng.random() < 0.2:
        words.insert(0, rng.choice(body_parts))
    text = " ".join(w for w in words if w)
    if rng.random() < 0.3:
        text = f"{part}/{text}/STYLE_{rng.choice('MQRS')}"
    if rng.random() < 0.3:
        text = text.lower()
    if rng.random() < 0.1:
        text = f"{rng.randint(1, 9999):04d}_{text}"
    return text[:64]


def dose_text(rng: random.Random) -> str:
    kind = rng.random()
    if kind < 0.6:
        return f"{10 ** rng.uniform(-8, 4):.6g}"[:16]
    if kind < 0.75:
        return f"{rng.uniform(0, 500):.3f}"[:16]
    return rng.choice(["0", "0.1", "0.09999999", "0.001", "1e-05", "-3.5",
                       "100000", "2.5E+01", "", "NONE", " 1.5 ", "1.125"])


def make_dataset(rng, body_parts, study, syntax):
    ds = Dataset()
    charset = study["charset"]
    if charset:
        ds.SpecificCharacterSet = charset
    ds.SOPClassUID = study["sop"]
    # A screenshot among the radiographs.
    if rng.random() < 0.06:
        ds.SOPClassUID = SECONDARY_CAPTURE
    ds.SOPInstanceUID = f"1.2.826.0.1.{rng.getrandbits(60)}"
    ds.PatientName = PATIENT_NAME
    ds.PatientID = PATIENT_ID
    if study["modality"] is not None:
        ds.Modality = study["modality"]
    if study["date"] is not None and rng.random() > 0.02:
        ds.StudyDate = study["date"]
    if study["age"] is not None:
        ds.add(DataElement(0x00101010, "AS", study["age"]))
    if study["uid"] is not None:
        ds.StudyInstanceUID = study["uid"]
    ds.SeriesInstanceUID = f"1.2.826.0.2.{rng.getrandbits(60)}"
    ds.Manufacturer = rng.choice(["FUJIFILM", "AGFA", "", "Siemens"])

    tags = [(0x00181400, "LO"), (0x0008103E, "LO"), (0x00081030, "LO"),
            (0x00321060, "LO"), (0x00400254, "LO"), (0x00181030, "LO"),
            (0x00180015, "CS")]
    for tag, vr in rng.sample(tags, rng.choice([0, 1, 1, 2, 3])):
        ds.add(DataElement(tag, vr, description(rng, body_parts)))

    # Implicit VR readers parse DS values, so keep those files well formed.
    dose = dose_text(rng)
    well_formed = dose.strip() not in ("", "NONE")
    roll = rng.random()
    if roll < 0.55 and (syntax != IMPLICIT_LE or well_formed):
        vr = "DS" if well_formed else "LO"
        ds.add(DataElement(0x0018115E, vr, dose))
    elif roll < 0.62 and well_formed:
        ds.add(DataElement(0x00408302, "DS", dose))
    elif roll < 0.66:
        ds.add(DataElement(0x00400302, "US", rng.randint(0, 900)))

    # Few different times and exposure ids, so that images often share one.
    if rng.random() < 0.4:
        ds.AcquisitionTime = rng.choice(["101500", "101500", "101600", "0930"])
        if rng.random() < 0.8:
            ds.AcquisitionDate = study["date"] or "20240101"
    if rng.random() < 0.3:
        ds.ContentTime = rng.choice(["101400", "102000"])
    if rng.random() < 0.5:
        ds.InstanceNumber = str(rng.randint(1, 12))
    if rng.random() < 0.05:
        ds.add(DataElement(0x00083010, "UI", f"1.2.826.0.4.{study['index']}"))
    if rng.random() < 0.2:
        item = Dataset()
        item.CodeValue = "X"
        item.StudyDate = "19000101"
        item.SeriesDescription = "DECOY INSIDE SEQUENCE"
        ds.add(DataElement(0x00081032, "SQ", Sequence([item])))
    if rng.random() < 0.2:
        item = Dataset()
        item.CodeValue = "Y"
        private = DataElement(0x00091010, "SQ", Sequence([item]))
        private.is_undefined_length = True
        ds.add(DataElement(0x00090010, "LO", "VENDOR"))
        ds.add(private)
    return ds


def write_file(path: Path, ds: Dataset, syntax: str, rng) -> None:
    meta = FileMetaDataset()
    meta.MediaStorageSOPClassUID = ds.SOPClassUID
    meta.MediaStorageSOPInstanceUID = ds.SOPInstanceUID
    meta.TransferSyntaxUID = syntax
    meta.ImplementationClassUID = "1.2.826.0.3"

    if syntax == DEFLATED:
        head = DicomBytesIO()
        head.is_little_endian, head.is_implicit_VR = True, False
        write_file_meta_info(head, meta, enforce_standard=True)
        body = DicomBytesIO()
        body.is_little_endian, body.is_implicit_VR = True, False
        write_dataset(body, ds)
        squeeze = zlib.compressobj(wbits=-15)
        packed = squeeze.compress(body.getvalue()) + squeeze.flush()
        path.write_bytes(bytes(128) + b"DICM" + head.getvalue() + packed)
        return

    full = FileDataset(str(path), {}, file_meta=meta, preamble=bytes(128))
    full.update(ds)
    full.is_little_endian = syntax != EXPLICIT_BE
    full.is_implicit_VR = syntax == IMPLICIT_LE
    if syntax == JPEG:
        full.add(DataElement(0x7FE00010, "OB", pydicom.encaps.encapsulate([b"\xff\xd8\xff\xd9"])))
        full[0x7FE00010].is_undefined_length = True
    elif rng.random() < 0.5:
        full.add(DataElement(0x7FE00010, "OW", bytes(64)))
    full.save_as(str(path), write_like_original=False)


def make_study(rng, index):
    year = rng.choice(["2022", "2023", "2024", "2024"])
    date = f"{year}{rng.randint(1, 12):02d}{rng.randint(1, 28):02d}"
    roll = rng.random()
    if roll < 0.03:
        date = None
    elif roll < 0.05:
        date = f"{year}.01.05"
    sop = "1.2.840.10008.5.1.4.1.1.1.1"
    if rng.random() < 0.04:
        sop = "1.2.840.10008.5.1.4.1.1.88.11"
    return {
        "index": index,
        "uid": None if rng.random() < 0.05 else f"1.2.826.0.9.{index}.{rng.getrandbits(40)}",
        "date": date,
        "modality": rng.choice(MODALITIES),
        "age": rng.choice(AGES),
        "sop": sop,
        "charset": rng.choice([None, "ISO_IR 100", "ISO_IR 192"]),
    }


def generate(root: Path, rng: random.Random, studies: int, body_parts: list[str],
             headless: set[str]) -> int:
    folders = ["", "OsiriX/DATABASE.noindex/10000", "OsiriX/DATABASE.noindex/20000",
               "RX polso", "0012 RX mano", "ECO addome/sub", "b", "a", "B"]
    written = 0
    for index in range(studies):
        study = make_study(rng, index)
        syntax = rng.choice([IMPLICIT_LE, EXPLICIT_LE, EXPLICIT_LE, EXPLICIT_LE,
                             EXPLICIT_BE, DEFLATED, JPEG, PRIVATE_SYNTAX])
        for image in range(rng.choice([1, 1, 2, 3, 5])):
            folder = root / rng.choice(folders)
            folder.mkdir(parents=True, exist_ok=True)
            name = f"IM{rng.randint(0, 999999):06d}-{index}-{image}.dcm"
            path = folder / name
            write_file(path, make_dataset(rng, body_parts, study, syntax), syntax, rng)
            written += 1
            if rng.random() < 0.05:
                folder = root / rng.choice(folders)
                folder.mkdir(parents=True, exist_ok=True)
                shutil.copy(path, folder / f"copy-{name}")
                written += 1
            roll = rng.random()
            raw = path.read_bytes()
            if roll < 0.01:
                path.write_bytes(raw[132:])  # no preamble
                headless.add(os.path.normpath(path))
            elif roll < 0.02 and syntax == EXPLICIT_LE:
                # Wrong file meta group length: pydicom tolerates this.
                at = raw.index(b"\x02\x00\x00\x00UL")
                path.write_bytes(raw[: at + 8] + (7).to_bytes(4, "little") + raw[at + 12:])
            elif roll < 0.03 and syntax == EXPLICIT_LE:
                # No group length element at all.
                at = raw.index(b"\x02\x00\x00\x00UL")
                path.write_bytes(raw[:at] + raw[at + 12:])

    (root / "notes.txt").write_text("not dicom")
    (root / "empty").write_bytes(b"")
    (root / "noise.bin").write_bytes(rng.randbytes(4096))
    (root / "._resource").write_bytes(b"\x00\x05\x16\x07" + bytes(200))
    return written


@contextlib.contextmanager
def deterministic_reference():
    walk, sort_values = os.walk, pd.DataFrame.sort_values

    def sorted_walk(top, *args, **kwargs):
        for directory, folders, files in walk(top, *args, **kwargs):
            folders.sort()
            files.sort()
            yield directory, folders, files

    def stable_sort(self, *args, **kwargs):
        kwargs.setdefault("kind", "mergesort")
        return sort_values(self, *args, **kwargs)

    os.walk, pd.DataFrame.sort_values = sorted_walk, stable_sort
    try:
        yield
    finally:
        os.walk, pd.DataFrame.sort_values = walk, sort_values


@contextlib.contextmanager
def reading_headless(headless: set[str]):
    """Make pydicom, and with it the original, read the files that have no
    preamble, as the Rust version does. Every other file is read as usual."""
    dcmread = pydicom.dcmread

    def read(path, *args, **kwargs):
        if os.path.normpath(path) in headless:
            kwargs["force"] = True
        return dcmread(path, *args, **kwargs)

    pydicom.dcmread = read
    try:
        yield
    finally:
        pydicom.dcmread = dcmread


def read_studies(root: Path, reference) -> list[dict]:
    """The studies in sheet order, each with its images' doses: first taken
    first, one exposure once."""
    studies: dict[str, dict] = {}
    for directory, folders, files in os.walk(root):
        folders.sort()
        for name in sorted(files):
            try:
                ds = pydicom.dcmread(os.path.join(directory, name), stop_before_pixels=True)
            except Exception:
                continue

            def text(keyword, ds=ds):
                value = str(ds.get(keyword, "") or "").strip()
                return "" if value.upper() == "NONE" else value

            modality = text("Modality").upper()
            if modality and modality not in reference.XRAY_MODALITIES:
                continue
            uid, date = text("StudyInstanceUID"), text("StudyDate")
            key = uid or f"{date}|{text('Manufacturer')}|{name}"
            study = studies.setdefault(
                key, {"uid": uid, "date": date, "images": [], "others": []})
            raw = reference._tag(ds, (0x0018, 0x115E))
            # What tells this picture's shot from others: the irradiation, the
            # second it was taken in, the file.
            acquired = text("AcquisitionTime")
            to_the_second = len(acquired) >= 6 and any(c in "123456789" for c in acquired)
            identity = (text("IrradiationEventUID"),
                        (text("AcquisitionDate"), acquired) if to_the_second else None,
                        text("SOPInstanceUID"))
            try:
                value = float(raw)
            except ValueError:
                sop_class = text("SOPClassUID")
                screenshot = any(sop_class == c or sop_class.startswith(f"{c}.")
                                 for c in NOT_PICTURES)
                study["others"].append((identity, screenshot))
                continue
            study.setdefault("valued", []).append(identity)
            # The machine of an exam is that of its first picture with a value.
            study.setdefault("maker", text("Manufacturer"))
            number = text("InstanceNumber")
            taken = (text("AcquisitionDate") or text("ContentDate"),
                     text("AcquisitionTime") or text("ContentTime"),
                     int(number) if number.isdigit() else 0)
            if text("IrradiationEventUID"):
                exposure = ("event", text("IrradiationEventUID"), value)
            elif text("AcquisitionTime"):
                exposure = ("instant", text("AcquisitionDate"), text("AcquisitionTime"), value)
            elif text("SOPInstanceUID"):
                exposure = ("image", text("SOPInstanceUID"), value)
            else:
                exposure = ("unknown", directory, name)
            study["images"].append((taken, exposure, raw, value))
    for study in studies.values():
        seen: set = set()
        doses = []
        for _, exposure, raw, value in sorted(study["images"], key=lambda i: i[0]):
            if exposure not in seen:
                seen.add(exposure)
                doses.append((raw, value))
        study["doses"] = doses
        study["silent"] = silent_shots(study.get("valued", []), study["others"])
    return sorted((s for s in studies.values() if s["date"]), key=lambda s: s["date"])


def silent_shots(valued: list, others: list) -> int:
    """How many shots only pictures without a value show."""
    events, instants, anonymous, files = set(), set(), set(), set()

    def add(event, instant, file):
        events.update([event] if event else [])
        instants.update([instant] if instant else [])
        anonymous.update([instant] if instant and not event else [])
        files.update([file] if file else [])

    for identity in valued:
        add(*identity)
    radiographs = bool(valued) or not all(screenshot for _, screenshot in others)
    pictures = [i for i, screenshot in others if not (screenshot and radiographs)]
    count = 0
    for event, instant, file in sorted(pictures, key=lambda identity: not identity[0]):
        known = file in files or (
            event in events or instant in anonymous if event else instant in instants)
        count += not known
        add(event, instant, file)
    return count


def code(value: str, meaning: str) -> Dataset:
    item = Dataset()
    item.CodeValue, item.CodeMeaning = value, meaning
    return item


def sequence(items: list[Dataset], tag: int, rng) -> DataElement:
    element = DataElement(tag, "SQ", Sequence(items))
    element.is_undefined_length = rng.random() < 0.5
    return element


def report_item(concept, rng, children=None, number=None) -> Dataset:
    item = Dataset()
    item.ValueType = "NUM" if number is not None else "CONTAINER"
    item.add(sequence([code(*concept)], 0x0040A043, rng))
    if number is not None:
        measured = Dataset()
        measured.add(sequence([code("Gy.m2", "Gy.m2")], 0x004008EA, rng))
        measured.NumericValue = number
        item.add(sequence([measured], 0x0040A300, rng))
    else:
        item.add(sequence(children, 0x0040A730, rng))
    return item


def add_reports(root: Path, rng: random.Random, studies: list[dict], unit: str) -> int:
    """Dose reports for some studies: lines that repeat the images' doses and
    lines no image has. Returns how many files were written, and appends the
    values the reports add to each study."""
    size = 1e-5 if unit == "dgycm2" else 1.0
    written = 0
    for number, study in enumerate(studies):
        study["added"] = []
        if not study["uid"] or rng.random() > 0.35:
            continue
        shots = [value * size for _, value in study["doses"]]
        # What a picture's number would be in either unit: a line that is to be
        # a shot of its own must be none of them.
        readings = [value * scale for _, value in study["doses"] for scale in (1.0, 1e-5)]
        lines = [(f"{shot:.2e}", False) for shot in shots
                 if shot >= 0 and rng.random() < 0.7]
        for _ in range(rng.choice([0, 1, 1, 3])):
            extra = 10 ** rng.uniform(-6, -2)
            if all(abs(extra - shot) > 0.02 * max(extra, abs(shot)) for shot in readings):
                lines.append((f"{extra:.2e}", True))
        rng.shuffle(lines)
        if not lines:
            continue
        study["added"] = [f"{float(line):.2e} Gy.m2" for line, extra in lines if extra]
        # Whether the report states a dose, and one a picture has; and whether
        # that one says in which unit the machine writes.
        study["states"] = any(float(line) for line, _ in lines)
        study["repeats"] = any(float(line) for line, extra in lines if not extra)
        study["proves"] = any(1e-8 <= float(line) < 1e-2 for line, extra in lines if not extra)
        items = [report_item(("113706", "Irradiation Event X-Ray Data"), rng, children=[
                     report_item(("122130", "Dose Area Product"), rng, number=line)])
                 for line, _ in lines]
        total = report_item(("113722", "Dose Area Product Total"), rng, number="1.23e-01")
        items.append(report_item(("113702", "Accumulated X-Ray Dose Data"), rng, children=[total]))
        ds = Dataset()
        ds.SOPClassUID = "1.2.840.10008.5.1.4.1.1.88.67"
        ds.SOPInstanceUID = f"1.2.826.0.5.{number}"
        ds.PatientName, ds.PatientID = PATIENT_NAME, PATIENT_ID
        ds.Modality, ds.StudyDate = "SR", study["date"]
        ds.StudyInstanceUID = study["uid"]
        ds.add(sequence(items, 0x0040A730, rng))
        syntax = rng.choice([IMPLICIT_LE, EXPLICIT_LE, EXPLICIT_BE, DEFLATED])
        # Sometimes the same report is there twice: it must count once.
        for copy_number in range(rng.choice([1, 1, 2])):
            folder = root / rng.choice(["SR", "a/report", "OsiriX/reports"])
            folder.mkdir(parents=True, exist_ok=True)
            write_file(folder / f"SR{number:04d}-{copy_number}", ds, syntax, random.Random(1))
            written += 1
    return written


def expect_dose_columns(path: Path, studies: list[dict], format_dose) -> None:
    """Put the expected dose columns into the reference's workbook."""
    rows = [[format_dose(raw) for raw, _ in s["doses"]] + s["added"] for s in studies]
    book = openpyxl.load_workbook(path)
    sheet = book[book.sheetnames[0]]
    assert sheet.max_row == len(rows) + 2, f"{sheet.max_row - 2} rows for {len(rows)} studies"
    columns = max([1, *map(len, rows)])
    last = get_column_letter(6 + columns)
    title, header = sheet["G1"], sheet["G2"]
    cell_style = copy.copy(sheet["G3"]._style)
    for offset in range(columns):
        column = 7 + offset
        sheet.cell(2, column).value = "Gy·m²" if columns == 1 else f"Gy·m² {offset + 1}"
        sheet.cell(2, column)._style = copy.copy(header._style)
        if offset:
            sheet.cell(1, column)._style = copy.copy(title._style)
        sheet.column_dimensions[get_column_letter(column)].width = 40 if columns == 1 else 17
        for row, values in enumerate(rows, start=3):
            cell = sheet.cell(row, column)
            cell.value = values[offset] if offset < len(values) and values[offset] else None
            cell._style = copy.copy(cell_style)
    if columns > 1:
        sheet.merge_cells(f"G1:{last}1")
    sheet.auto_filter.ref = f"A2:{last}{len(rows) + 2}"
    book.save(path)


def load_reference(path: Path):
    spec = importlib.util.spec_from_file_location("reference_dicom_to_excel", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


NOTES_SHEET = "Note"
DOSE_HEADER = "DOSE DAP (vedi Note)"
HIGHLIGHT = "FFE699"


def drop_entrance_dose(reference) -> None:
    """Make the reference look at the dose-area product only."""
    original = reference._tag
    entrance = {(0x0040, 0x8302), (0x0040, 0x0302)}

    def tag(ds, *tags, default=""):
        return original(ds, *(t for t in tags if t not in entrance), default=default)

    reference._tag = tag


def readable(date: str) -> str:
    """A study date as the Rust version reads it for the monthly sheet."""
    old_style = re.fullmatch(r"([0-9]{4})([./-])([0-9]{2})\2([0-9]{2})", date)
    if old_style:
        return old_style[1] + old_style[3] + old_style[4]
    # Too short for the reference, which then says ??/????.
    return date if re.match(r"[0-9]{6}", date) else ""


def same_month_rule(reference) -> None:
    """Give the reference's monthly sheet the Rust reading of odd dates."""
    original = reference._add_summary_sheet

    def add_summary_sheet(workbook, frame):
        if "_sort_date" in frame.columns:
            frame = frame.assign(_sort_date=frame["_sort_date"].map(readable))
        original(workbook, frame)

    reference._add_summary_sheet = add_summary_sheet


def dose_formatter(unit: str, suspicious: dict[str, set[bool]]):
    """The reference's format_dose with a chosen unit; records, for each output,
    whether the Rust version should highlight it."""
    low, high = (1e-3, 1e6) if unit == "dgycm2" else (1e-8, 1e-2)

    def format_dose(raw):
        try:
            value = float(raw)
        except (ValueError, TypeError):
            return ""
        text = f"{value * (1e-5 if unit == 'dgycm2' else 1):.2e} Gy.m2"
        suspicious.setdefault(text, set()).add(not low <= value < high)
        return text

    return format_dose


def expect_image_table(path: Path, studies: list[dict]) -> int:
    """Put the expected image counts under the reference's monthly exam table.
    Returns how many images that is."""
    book = openpyxl.load_workbook(path)
    if len(book.sheetnames) < 2:
        return 0
    archive, sheet = book[book.sheetnames[0]], book[book.sheetnames[1]]
    last_row, last_column = sheet.max_row, sheet.max_column
    months = {sheet.cell(2, c).value: c for c in range(2, last_column)}
    types = {sheet.cell(r, 1).value: r for r in range(3, last_row)}
    counts: collections.Counter = collections.Counter()
    agreeing = {s.get("maker") for s in studies if s.get("proves")}
    for row, study in enumerate(studies, start=3):
        exam = archive.cell(row, 2).value
        if not exam:
            continue
        date = readable(study["date"])
        month = f"{date[4:6]}/{date[:4]}" if date else "??/????"
        values, silent, only_reported = (
            len(study["doses"]), study["silent"], len(study["added"]))
        # A report that matches no picture, from a machine whose reports never
        # have, is not added up with the pictures.
        unrelated = (values and study.get("states") and not study.get("repeats")
                     and study["maker"] not in agreeing)
        taken = (max(values + silent, only_reported) if unrelated
                 else values + max(silent, only_reported))
        counts[types[exam], months[month]] += taken
    top = last_row + 2
    for offset in range(last_row):
        source_row, row = offset + 1, top + offset
        for column in range(1, last_column + 1):
            source = sheet.cell(source_row, column)
            cell = sheet.cell(row, column)
            cell._style = copy.copy(source._style)
            if source_row == 1:
                value = "RIEPILOGO MENSILE IMMAGINI" if column == 1 else None
            elif source_row == 2 or column == 1:
                value = source.value
            else:
                value = sum(
                    n for (r, c), n in counts.items()
                    if (source_row == last_row or r == source_row)
                    and (column == last_column or c == column))
                # A total is written even when it is nothing.
                if source_row != last_row:
                    value = value or None
            cell.value = value
        sheet.row_dimensions[row].height = sheet.row_dimensions[source_row].height
    sheet.merge_cells(f"A{top}:{get_column_letter(last_column)}{top}")
    book.save(path)
    return sum(counts.values())


def rgb(color) -> str | None:
    value = getattr(color, "rgb", None)
    return value[-6:] if isinstance(value, str) else None


def style_of(cell) -> tuple:
    fill = rgb(cell.fill.fgColor) if cell.fill.patternType == "solid" else None
    border = tuple(getattr(cell.border, side).style for side in ("left", "right", "top", "bottom"))
    return (
        cell.font.name, float(cell.font.sz), bool(cell.font.b), fill, border,
        cell.alignment.horizontal, cell.alignment.vertical, bool(cell.alignment.wrapText),
    )


def widths(sheet) -> dict[int, float]:
    out = {}
    for dim in sheet.column_dimensions.values():
        if dim.width is not None and dim.min is not None:
            for column in range(dim.min, dim.max + 1):
                out[column] = round(dim.width, 2)
    return out


def compare(expected_path: Path, actual_path: Path,
            suspicious: dict[str, set[bool]]) -> list[str]:
    expected = openpyxl.load_workbook(expected_path)
    actual = openpyxl.load_workbook(actual_path)
    problems: list[str] = []
    if expected.sheetnames + [NOTES_SHEET] != actual.sheetnames:
        return [f"sheets: {expected.sheetnames} + notes != {actual.sheetnames}"]
    highlighted = 0
    archive = expected.sheetnames[0]
    expected[archive]["G1"].value = DOSE_HEADER
    for name in expected.sheetnames:
        a, b = expected[name], actual[name]
        merged_a = sorted(str(r) for r in a.merged_cells.ranges)
        merged_b = sorted(str(r) for r in b.merged_cells.ranges)
        for label, left, right in [
            ("merged", merged_a, merged_b),
            ("freeze", a.freeze_panes, b.freeze_panes),
            ("autofilter", a.auto_filter.ref, b.auto_filter.ref),
            ("size", (a.max_row, a.max_column), (b.max_row, b.max_column)),
            ("widths", widths(a), widths(b)),
        ]:
            if left != right:
                problems.append(f"{name} {label}: {left} != {right}")
        hidden = {
            (row, column)
            for r in a.merged_cells.ranges
            for row in range(r.min_row, r.max_row + 1)
            for column in range(r.min_col, r.max_col + 1)
            if (row, column) != (r.min_row, r.min_col)
        }
        for row in range(1, max(a.max_row, b.max_row) + 1):
            # 15 pt is Excel's default, which XlsxWriter leaves implicit.
            height_a = a.row_dimensions[row].height or 15.0
            height_b = b.row_dimensions[row].height or 15.0
            if abs(height_a - height_b) > 0.3:
                problems.append(f"{name} row {row} height: {height_a} != {height_b}")
            for column in range(1, max(a.max_column, b.max_column) + 1):
                left, right = a.cell(row, column), b.cell(row, column)
                if left.value != right.value:
                    problems.append(f"{name} {left.coordinate}: {left.value!r} != {right.value!r}")
                elif name == archive and column >= 7 and row >= 3:
                    # The same style apart from the fill, which marks doubt.
                    plain, marked = style_of(left), style_of(right)
                    fill = marked[3]
                    highlighted += fill == HIGHLIGHT
                    wanted = suspicious.get(right.value, {False})
                    if plain[:3] + plain[4:] != marked[:3] + marked[4:]:
                        problems.append(f"{name} {right.coordinate} style: {plain} != {marked}")
                    if fill not in {HIGHLIGHT if flag else None for flag in wanted}:
                        problems.append(f"{name} {right.coordinate} {right.value!r}: fill {fill}")
                elif (row, column) not in hidden and style_of(left) != style_of(right):
                    problems.append(f"{name} {left.coordinate} style: {style_of(left)} != {style_of(right)}")
            if len(problems) > 25:
                return problems
    notes = "\n".join(str(cell.value) for cell in actual[NOTES_SHEET]["A"])
    said = re.search(r"evidenziate in giallo.*: (\d+)\.", notes)
    if int(said.group(1) if said else 0) != highlighted:
        problems.append(f"notes say {said and said.group(1)} highlighted, found {highlighted}")
    return problems


def check_no_patient_identity(path: Path) -> list[str]:
    with zipfile.ZipFile(path) as archive:
        text = b"".join(archive.read(n) for n in archive.namelist())
    return [f"{secret} leaked into the workbook"
            for secret in (b"Segretissimo", b"TOPSECRET") if secret in text]


def run_one(seed: int, args, reference) -> tuple[list[str], int, int]:
    rng = random.Random(seed)
    unit = "gym2" if seed % 3 == 0 else "dgycm2"
    # A third of the archives leave the unit to the program: these follow the
    # standard, which it has to find out for itself.
    automatic = seed % 3 == 2
    suspicious: dict[str, set[bool]] = {}
    reference.format_dose = dose_formatter(unit, suspicious)
    work = Path(tempfile.mkdtemp(prefix=f"parity-{seed}-"))
    try:
        tree = work / "tree"
        tree.mkdir()
        body_parts = list(reference._BODY_PART_IT)
        headless: set[str] = set()
        files = generate(tree, rng, args.studies, body_parts, headless)
        with reading_headless(headless):
            studies = read_studies(tree, reference)
        files += add_reports(tree, rng, studies, unit)
        expected, actual = work / "expected.xlsx", work / "actual.xlsx"
        log = io.StringIO()
        with deterministic_reference(), reading_headless(headless), \
                contextlib.redirect_stdout(log):
            frame = reference.scan_folder(str(tree))
            reference.build_excel(frame, str(expected))
        expect_dose_columns(expected, studies, reference.format_dose)
        args.images += expect_image_table(expected, studies)
        chosen = [] if automatic else ["--dap-unit", unit]
        done = subprocess.run(
            [str(args.binary), str(tree), "--output", str(actual), *chosen],
            capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=600,
        )
        if done.returncode != 0:
            return [f"binary failed: {done.stdout}\n{done.stderr}"], files, 0
        problems = compare(expected, actual, suspicious) + check_no_patient_identity(actual)
        if "Traceback" in done.stderr or "panicked" in done.stderr:
            problems.append(done.stderr)
        args.values += sum(len(s["doses"]) + len(s["added"]) for s in studies)
        args.added += sum(len(s["added"]) for s in studies)
        args.headless += len(headless)
        if problems and args.keep:
            shutil.copytree(work, Path(args.keep) / f"seed-{seed}", dirs_exist_ok=True)
        return problems, files, len(frame)
    finally:
        shutil.rmtree(work, ignore_errors=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--seeds", type=int, default=10)
    parser.add_argument("--first-seed", type=int, default=1)
    parser.add_argument("--studies", type=int, default=150)
    parser.add_argument("--keep", help="directory to keep failing cases in")
    args = parser.parse_args()
    args.binary = args.binary.resolve()
    args.values = args.added = args.headless = args.images = 0
    reference = load_reference(args.reference.resolve())
    drop_entrance_dose(reference)
    same_month_rule(reference)

    failed, total_files, total_rows = 0, 0, 0
    for seed in range(args.first_seed, args.first_seed + args.seeds):
        problems, files, rows = run_one(seed, args, reference)
        total_files += files
        total_rows += rows
        if problems:
            failed += 1
            print(f"seed {seed}: FAIL")
            for problem in problems[:25]:
                print(f"    {problem}")
    print(f"{args.seeds - failed}/{args.seeds} seeds match "
          f"({total_files} DICOM files, {total_rows} exported rows, "
          f"{args.values} dose values of which {args.added} only in a report; "
          f"{args.headless} files without a preamble; {args.images} images counted)")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
