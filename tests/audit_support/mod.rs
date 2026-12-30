//! Helpers for the tests in tests/audit_findings.rs.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use calamine::{Data, Reader, Xlsx};
use dicom_core::value::DataSetSequence;
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_object::{FileMetaTableBuilder, InMemDicomObject};
use dicom_to_excel::domain::{AGE_LABELS, DapChoice, DapValues};
use dicom_to_excel::excel::build_workbook;
use dicom_to_excel::i18n::{ExcelLang, Lang, UiLang};
use dicom_to_excel::scan::{ScanResult, StudyRecord, scan};
use dicom_to_excel::summary::{Period, Selection};

use crate::common::{Image, Report, write_image, write_report};

/// A temporary source folder.
pub struct Folder(tempfile::TempDir);

impl Folder {
    pub fn new() -> Self {
        Folder(tempfile::tempdir().unwrap())
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    pub fn image(&self, name: &str, image: Image) -> &Self {
        write_image(&self.path(name), &image);
        self
    }

    pub fn report(&self, name: &str, report: Report) -> &Self {
        write_report(&self.path(name), &report);
        self
    }

    /// Reopen a file written above, change its data set and save it again.
    pub fn edit(&self, name: &str, change: impl FnOnce(&mut InMemDicomObject)) -> &Self {
        let mut file = dicom_object::open_file(self.path(name)).unwrap();
        change(&mut file);
        file.write_to_file(self.path(name)).unwrap();
        self
    }

    /// A structured report with this content tree, dated 15/01/2023.
    pub fn sr(
        &self,
        name: &str,
        class: &str,
        study_uid: &str,
        content: Vec<InMemDicomObject>,
    ) -> &Self {
        let mut object = InMemDicomObject::from_element_iter([
            words(Tag(0x0008, 0x0016), VR::UI, class),
            words(Tag(0x0008, 0x0020), VR::DA, "20230115"),
            words(Tag(0x0008, 0x0060), VR::CS, "SR"),
            words(Tag(0x0008, 0x1030), VR::LO, "CHEST"),
            words(Tag(0x0010, 0x1010), VR::AS, "045Y"),
        ]);
        if !study_uid.is_empty() {
            object.put(words(Tag(0x0020, 0x000D), VR::UI, study_uid));
        }
        object.put(seq(Tag(0x0040, 0xA730), content));
        std::fs::create_dir_all(self.path(name).parent().unwrap()).unwrap();
        let meta = FileMetaTableBuilder::new()
            .media_storage_sop_class_uid(class)
            .media_storage_sop_instance_uid("1.2.826.0.1.3")
            .transfer_syntax("1.2.840.10008.1.2.1");
        object
            .with_meta(meta)
            .unwrap()
            .write_to_file(self.path(name))
            .unwrap();
        self
    }

    pub fn scan(&self) -> ScanResult {
        scan(self.0.path(), &AtomicBool::new(false), &mut |_| {}).unwrap()
    }
}

pub const XRAY_DOSE_SR: &str = "1.2.840.10008.5.1.4.1.1.88.67";
pub const BASIC_TEXT_SR: &str = "1.2.840.10008.5.1.4.1.1.88.11";
/// Default study of `Image` and `Report` in tests/common.
pub const STUDY: &str = "1.2.826.0.1.1";

pub fn words(tag: Tag, vr: VR, value: &str) -> DataElement<InMemDicomObject> {
    DataElement::new(tag, vr, PrimitiveValue::from(value))
}

pub fn seq(tag: Tag, items: Vec<InMemDicomObject>) -> DataElement<InMemDicomObject> {
    DataElement::new(tag, VR::SQ, DataSetSequence::from(items))
}

fn code(value: &str, meaning: &str) -> InMemDicomObject {
    InMemDicomObject::from_element_iter([
        words(Tag(0x0008, 0x0100), VR::SH, value),
        words(Tag(0x0008, 0x0104), VR::LO, meaning),
    ])
}

/// One content item of a report: a concept (code, meaning) and what it holds.
fn item(
    kind: &str,
    concept: (&str, &str),
    more: DataElement<InMemDicomObject>,
) -> InMemDicomObject {
    InMemDicomObject::from_element_iter([
        words(Tag(0x0040, 0xA040), VR::CS, kind),
        seq(Tag(0x0040, 0xA043), vec![code(concept.0, concept.1)]),
        more,
    ])
}

pub fn number(concept: (&str, &str), value: &str, unit: &str) -> InMemDicomObject {
    let measured = InMemDicomObject::from_element_iter([
        seq(Tag(0x0040, 0x08EA), vec![code(unit, unit)]),
        words(Tag(0x0040, 0xA30A), VR::DS, value),
    ]);
    item("NUM", concept, seq(Tag(0x0040, 0xA300), vec![measured]))
}

pub fn text(concept: (&str, &str), value: &str) -> InMemDicomObject {
    item("TEXT", concept, words(Tag(0x0040, 0xA160), VR::UT, value))
}

pub fn event_uid(value: &str) -> InMemDicomObject {
    let concept = ("113769", "Irradiation Event UID");
    item("UIDREF", concept, words(Tag(0x0040, 0xA124), VR::UI, value))
}

/// `moment` is YYYYMMDDHHMMSS.
pub fn started(moment: &str) -> InMemDicomObject {
    let concept = ("111526", "DateTime Started");
    item(
        "DATETIME",
        concept,
        words(Tag(0x0040, 0xA120), VR::DT, moment),
    )
}

pub fn container(concept: (&str, &str), children: Vec<InMemDicomObject>) -> InMemDicomObject {
    item("CONTAINER", concept, seq(Tag(0x0040, 0xA730), children))
}

pub const DAP: (&str, &str) = ("122130", "Dose Area Product");
pub const EVENT: (&str, &str) = ("113706", "Irradiation Event X-Ray Data");
pub const ACCUMULATED: (&str, &str) = ("113702", "Accumulated X-Ray Dose Data");

/// The dose cells of an exam's row, as the workbook shows them, in Gy·m².
pub fn doses(record: &StudyRecord) -> Vec<String> {
    record
        .daps(record.unit_for(DapChoice::Auto))
        .iter()
        .map(|dap| {
            let mut cell = dap.cell.replace(" Gy.m2", "");
            if dap.from_report {
                cell.push_str(" (report)");
            }
            if dap.suspicious {
                cell.push_str(" HIGHLIGHTED");
            }
            cell
        })
        .collect()
}

/// Every exam as one line: date, exam type, age group, doses, images taken.
pub fn rows(result: &ScanResult) -> Vec<String> {
    let line = |r: &StudyRecord| {
        let age = r.age.map_or("no age", |group| AGE_LABELS[group.column()]);
        let doses = doses(r).join(", ");
        let (date, exam, images) = (&r.date, &r.exam_type, r.images_taken);
        format!("{date} | {exam} | {age} | {doses} | images {images}")
    };
    result.records.iter().map(line).collect()
}

/// What an exam is called whose pictures have these descriptions, the earliest first.
pub fn named(pictures: &[&str]) -> String {
    let exam = Folder::new();
    for (n, description) in pictures.iter().enumerate() {
        let time = &format!("1015{n:02}");
        exam.image(
            &format!("IM{n}"),
            Image {
                description,
                time,
                ..Image::default()
            },
        );
    }
    exam.scan().records[0].exam_type.clone()
}

/// The names of the rows of an exam whose pictures have these descriptions, the earliest first.
pub fn row_names(pictures: &[&str]) -> Vec<String> {
    let exam = Folder::new();
    for (n, description) in pictures.iter().enumerate() {
        let time = &format!("1015{n:02}");
        exam.image(
            &format!("IM{n}"),
            Image {
                description,
                time,
                ..Image::default()
            },
        );
    }
    let records = exam.scan().records;
    records.into_iter().map(|record| record.exam_type).collect()
}

pub type Sheets = Vec<(String, Vec<Vec<String>>)>;

/// The workbook of a whole scan, read back: sheet name and rows of cells.
pub fn workbook(result: &ScanResult, lang: Lang) -> Sheets {
    let records: Vec<_> = result.records.iter().collect();
    let selection = Selection {
        found: records.len(),
        ..Selection::default()
    };
    let bytes = build_workbook(
        &records,
        &result.report,
        ExcelLang(lang),
        DapChoice::Auto,
        DapValues::All,
        Period::Day,
        &selection,
    )
    .expect("the workbook is built");
    read_back(bytes)
}

pub fn read_back(bytes: Vec<u8>) -> Sheets {
    let mut book: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes)).unwrap();
    // Dates and doses on the first sheet are given as the cells show them.
    let cell = |sheet: usize, c: &Data| match c {
        Data::Empty => String::new(),
        Data::Float(dose) if sheet == 0 => dicom_to_excel::domain::format_gym2(*dose),
        Data::DateTime(day) if sheet == 0 => {
            let (year, month, day, ..) = day.to_ymd_hms_milli();
            format!("{day:02}/{month:02}/{year}")
        }
        other => other.to_string(),
    };
    let names = book.sheet_names().into_iter().enumerate();
    names
        .map(|(sheet, name)| {
            let range = book.worksheet_range(&name).unwrap();
            let rows = range
                .rows()
                .map(|r| r.iter().map(|c| cell(sheet, c)).collect())
                .collect();
            (name, rows)
        })
        .collect()
}

/// The text of the workbook's last sheet, in English.
pub fn notes(result: &ScanResult) -> String {
    let (_, rows) = workbook(result, Lang::En).pop().unwrap();
    rows.concat().join("\n")
}

/// What the console and the window say after the scan.
pub fn warnings(result: &ScanResult) -> String {
    let said = result.report.warnings(UiLang(Lang::En), DapChoice::Auto);
    said.join("\n")
}
