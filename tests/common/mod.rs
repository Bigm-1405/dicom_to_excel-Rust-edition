//! Synthetic DICOM files for the tests and the packaging smoke tests.
//! Also compiled into `examples/make_fixtures.rs`.

#![allow(dead_code)] // Each test binary uses a part of this.

use std::path::Path;

use dicom_core::value::DataSetSequence;
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_object::{FileMetaTableBuilder, InMemDicomObject};
use dicom_transfer_syntax_registry::entries;

pub const EXPLICIT_LE: &str = "1.2.840.10008.1.2.1";
pub const IMPLICIT_LE: &str = "1.2.840.10008.1.2";
pub const DEFLATED: &str = "1.2.840.10008.1.2.1.99";
pub const BIG_ENDIAN: &str = "1.2.840.10008.1.2.2";

/// Patient identity written into every file; it must never come out again.
pub const PATIENT_NAME: &str = "ZZSECRET^PATIENT";
pub const PATIENT_ID: &str = "ZZSECRET-ID-42";

#[derive(Clone, Copy)]
pub struct Image<'a> {
    pub study_uid: &'a str,
    pub date: &'a str,
    pub modality: &'a str,
    /// SOP Class UID.
    pub class: &'a str,
    pub description: &'a str,
    /// ViewPosition.
    pub view: &'a str,
    pub age: &'a str,
    /// Image and Fluoroscopy Area Dose Product.
    pub dose: &'a str,
    /// Entrance Dose in mGy, which is not a dose-area product.
    pub entrance: &'a str,
    pub syntax: &'a str,
    /// Acquisition Time, on the study date.
    pub time: &'a str,
    pub instance_number: &'a str,
    pub sop_instance: &'a str,
    /// Irradiation Event UID.
    pub event: &'a str,
    /// Manufacturer, model, station name and serial number.
    pub device: [&'a str; 4],
    /// Doses stored inside sequences: the sequence's tag and the value, one
    /// item each.
    pub nested: &'a [(Tag, &'a str)],
}

impl Default for Image<'_> {
    fn default() -> Self {
        Image {
            study_uid: "1.2.826.0.1.1",
            date: "20230115",
            modality: "DX",
            class: IMAGE_CLASS,
            description: "CHEST PA",
            view: "",
            age: "045Y",
            dose: "1.5",
            entrance: "",
            syntax: EXPLICIT_LE,
            time: "",
            instance_number: "",
            sop_instance: "",
            event: "",
            device: [""; 4],
            nested: &[],
        }
    }
}

fn put(object: &mut InMemDicomObject, tag: Tag, vr: VR, value: &str) {
    if !value.is_empty() {
        object.put(DataElement::new(tag, vr, PrimitiveValue::from(value)));
    }
}

const IMAGE_CLASS: &str = "1.2.840.10008.5.1.4.1.1.1.1";
/// A screenshot, or a scan of film.
pub const SECONDARY_CAPTURE: &str = "1.2.840.10008.5.1.4.1.1.7";

/// The data set of one image; empty fields are left out.
fn image_object(image: &Image) -> InMemDicomObject {
    let mut object = InMemDicomObject::new_empty();
    put(&mut object, Tag(0x0008, 0x0016), VR::UI, image.class);
    put(&mut object, Tag(0x0008, 0x0018), VR::UI, image.sop_instance);
    if !image.time.is_empty() {
        put(&mut object, Tag(0x0008, 0x0022), VR::DA, image.date);
    }
    put(&mut object, Tag(0x0008, 0x0032), VR::TM, image.time);
    put(&mut object, Tag(0x0008, 0x3010), VR::UI, image.event);
    put(
        &mut object,
        Tag(0x0020, 0x0013),
        VR::IS,
        image.instance_number,
    );
    put(&mut object, Tag(0x0008, 0x0020), VR::DA, image.date);
    put(&mut object, Tag(0x0008, 0x0060), VR::CS, image.modality);
    put(&mut object, Tag(0x0008, 0x103E), VR::LO, image.description);
    put(&mut object, Tag(0x0010, 0x0010), VR::PN, PATIENT_NAME);
    put(&mut object, Tag(0x0010, 0x0020), VR::LO, PATIENT_ID);
    put(&mut object, Tag(0x0010, 0x1010), VR::AS, image.age);
    put(&mut object, Tag(0x0018, 0x115E), VR::DS, image.dose);
    put(&mut object, Tag(0x0018, 0x5101), VR::CS, image.view);
    let [manufacturer, model, station, serial] = image.device;
    put(&mut object, Tag(0x0008, 0x0070), VR::LO, manufacturer);
    put(&mut object, Tag(0x0008, 0x1010), VR::SH, station);
    put(&mut object, Tag(0x0008, 0x1090), VR::LO, model);
    put(&mut object, Tag(0x0018, 0x1000), VR::LO, serial);
    put(&mut object, Tag(0x0020, 0x000D), VR::UI, image.study_uid);
    put(&mut object, Tag(0x0040, 0x8302), VR::DS, image.entrance);
    let mut tags: Vec<Tag> = image.nested.iter().map(|(tag, _)| *tag).collect();
    tags.dedup();
    for tag in tags {
        let items = image
            .nested
            .iter()
            .filter(|(of, _)| *of == tag)
            .map(|(_, dose)| {
                let mut item = InMemDicomObject::new_empty();
                put(&mut item, Tag(0x0018, 0x115E), VR::DS, dose);
                item
            })
            .collect();
        sequence(&mut object, tag, items);
    }
    object
}

fn make_folder(path: &Path) {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).expect("create the fixture folder");
    }
}

/// Write one image as a DICOM file.
pub fn write_image(path: &Path, image: &Image) {
    let meta = FileMetaTableBuilder::new()
        .media_storage_sop_class_uid(image.class)
        .media_storage_sop_instance_uid("1.2.826.0.1.2")
        .transfer_syntax(image.syntax);
    make_folder(path);
    image_object(image)
        .with_meta(meta)
        .expect("valid file meta")
        .write_to_file(path)
        .expect("write the fixture");
}

/// The same image as careless software writes it: the data set alone, with no
/// preamble and no meta group. Implicit VR, or else explicit.
pub fn write_bare(path: &Path, image: &Image) {
    let syntax = if image.syntax == IMPLICIT_LE {
        entries::IMPLICIT_VR_LITTLE_ENDIAN.erased()
    } else {
        entries::EXPLICIT_VR_LITTLE_ENDIAN.erased()
    };
    let mut bytes = Vec::new();
    image_object(image)
        .write_dataset_with_ts(&mut bytes, &syntax)
        .expect("encode the data set");
    make_folder(path);
    std::fs::write(path, bytes).expect("write the fixture");
}

/// Three X-ray studies over two years (one with two images), one CT study and
/// a text file.
pub fn sample_tree(root: &Path) {
    let chest = Image::default();
    write_image(&root.join("1/IM0001"), &chest);
    write_image(&root.join("1/IM0002"), &chest);
    write_image(
        &root.join("2/IM0003"),
        &Image {
            study_uid: "1.2.826.0.1.2",
            date: "20240210",
            modality: "CR",
            description: "KNEE LAT",
            age: "008Y",
            dose: "0.5",
            syntax: IMPLICIT_LE,
            ..chest
        },
    );
    write_image(
        &root.join("3/IM0004"),
        &Image {
            study_uid: "1.2.826.0.1.3",
            date: "20240305",
            description: "FOOT AP",
            age: "072Y",
            dose: "",
            syntax: DEFLATED,
            ..chest
        },
    );
    write_image(
        &root.join("4/IM0005"),
        &Image {
            study_uid: "1.2.826.0.1.4",
            date: "20240306",
            modality: "CT",
            description: "HEAD",
            syntax: BIG_ENDIAN,
            ..chest
        },
    );
    std::fs::write(root.join("notes.txt"), "not DICOM").expect("write the text file");
}

/// X-Ray Radiation Dose SR.
const REPORT_CLASS: &str = "1.2.840.10008.5.1.4.1.1.88.67";

/// How a report writes its figures.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Measured values in the content tree, as the standard defines.
    Numbers,
    /// Text items.
    Text,
    /// Sentences in a comment, with no coded dose item at all.
    Words,
}

#[derive(Clone, Copy)]
pub struct Report<'a> {
    pub study_uid: &'a str,
    pub date: &'a str,
    pub birth_date: &'a str,
    pub age: &'a str,
    pub study_description: &'a str,
    /// Acquisition Protocol of every exposure.
    pub protocol: &'a str,
    /// One exposure each: the number and, if told, when it started.
    pub doses: &'a [(&'a str, &'a str)],
    /// Exam totals.
    pub totals: &'a [&'a str],
    pub unit: &'a str,
    pub form: Form,
    pub syntax: &'a str,
}

impl Default for Report<'_> {
    fn default() -> Self {
        Report {
            study_uid: "1.2.826.0.1.1",
            date: "20230115",
            birth_date: "",
            age: "045Y",
            study_description: "",
            protocol: "",
            doses: &[],
            totals: &[],
            unit: "Gy.m2",
            form: Form::Numbers,
            syntax: EXPLICIT_LE,
        }
    }
}

fn sequence(object: &mut InMemDicomObject, tag: Tag, items: Vec<InMemDicomObject>) {
    object.put(DataElement::new(
        tag,
        VR::SQ,
        DataSetSequence::<InMemDicomObject>::from(items),
    ));
}

fn code(value: &str, meaning: &str) -> InMemDicomObject {
    let mut item = InMemDicomObject::new_empty();
    put(&mut item, Tag(0x0008, 0x0100), VR::SH, value);
    put(&mut item, Tag(0x0008, 0x0104), VR::LO, meaning);
    item
}

fn content(value_type: &str, concept: (&str, &str)) -> InMemDicomObject {
    let mut item = InMemDicomObject::new_empty();
    put(&mut item, Tag(0x0040, 0xA040), VR::CS, value_type);
    sequence(
        &mut item,
        Tag(0x0040, 0xA043),
        vec![code(concept.0, concept.1)],
    );
    item
}

fn figure(report: &Report, concept: (&str, &str), number: &str) -> InMemDicomObject {
    if report.form == Form::Text {
        let mut item = content("TEXT", concept);
        let text = format!("{number} {}", report.unit);
        put(&mut item, Tag(0x0040, 0xA160), VR::UT, &text);
        return item;
    }
    let mut item = content("NUM", concept);
    let mut measured = InMemDicomObject::new_empty();
    sequence(
        &mut measured,
        Tag(0x0040, 0x08EA),
        vec![code(report.unit, "unit")],
    );
    put(&mut measured, Tag(0x0040, 0xA30A), VR::DS, number);
    sequence(&mut item, Tag(0x0040, 0xA300), vec![measured]);
    item
}

/// Write a dose report; empty fields are left out of the file.
pub fn write_report(path: &Path, report: &Report) {
    let mut items = Vec::new();
    let mut words = String::new();
    for (number, started) in report.doses {
        if report.form == Form::Words {
            words.push_str(&format!("Dose Area Product: {number} {}\r\n", report.unit));
            continue;
        }
        let mut parts = Vec::new();
        if !report.protocol.is_empty() {
            let mut name = content("TEXT", ("125203", "Acquisition Protocol"));
            put(&mut name, Tag(0x0040, 0xA160), VR::UT, report.protocol);
            parts.push(name);
        }
        // The dose before the time: neither order may matter.
        parts.push(figure(report, ("122130", "Dose Area Product"), number));
        if !started.is_empty() {
            let mut when = content("DATETIME", ("111526", "DateTime Started"));
            let value = format!("{}{started}", report.date);
            put(&mut when, Tag(0x0040, 0xA120), VR::DT, &value);
            parts.push(when);
        }
        let mut event = content("CONTAINER", ("113706", "Irradiation Event X-Ray Data"));
        sequence(&mut event, Tag(0x0040, 0xA730), parts);
        items.push(event);
    }
    for number in report.totals {
        if report.form == Form::Words {
            words.push_str(&format!(
                "Dose Area Product Total: {number} {}\r\n",
                report.unit
            ));
            continue;
        }
        let total = figure(report, ("113722", "Dose Area Product Total"), number);
        let mut all = content("CONTAINER", ("113702", "Accumulated X-Ray Dose Data"));
        sequence(&mut all, Tag(0x0040, 0xA730), vec![total]);
        items.push(all);
    }
    if !words.is_empty() {
        let mut comment = content("TEXT", ("121106", "Comment"));
        put(&mut comment, Tag(0x0040, 0xA160), VR::UT, &words);
        items.push(comment);
    }

    let mut object = InMemDicomObject::new_empty();
    put(&mut object, Tag(0x0008, 0x0016), VR::UI, REPORT_CLASS);
    put(&mut object, Tag(0x0008, 0x0020), VR::DA, report.date);
    put(&mut object, Tag(0x0008, 0x0060), VR::CS, "SR");
    put(
        &mut object,
        Tag(0x0008, 0x1030),
        VR::LO,
        report.study_description,
    );
    put(
        &mut object,
        Tag(0x0008, 0x103E),
        VR::LO,
        "X-Ray Radiation Dose Report",
    );
    put(&mut object, Tag(0x0010, 0x0010), VR::PN, PATIENT_NAME);
    put(&mut object, Tag(0x0010, 0x0020), VR::LO, PATIENT_ID);
    put(&mut object, Tag(0x0010, 0x0030), VR::DA, report.birth_date);
    put(&mut object, Tag(0x0010, 0x1010), VR::AS, report.age);
    put(&mut object, Tag(0x0020, 0x000D), VR::UI, report.study_uid);
    sequence(
        &mut object,
        Tag(0x0040, 0xA043),
        vec![code("113701", "X-Ray Radiation Dose Report")],
    );
    sequence(&mut object, Tag(0x0040, 0xA730), items);

    let meta = FileMetaTableBuilder::new()
        .media_storage_sop_class_uid(REPORT_CLASS)
        .media_storage_sop_instance_uid("1.2.826.0.1.3")
        .transfer_syntax(report.syntax);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).expect("create the fixture folder");
    }
    object
        .with_meta(meta)
        .expect("valid file meta")
        .write_to_file(path)
        .expect("write the fixture");
}
