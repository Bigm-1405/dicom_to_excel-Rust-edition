//! Synthetic DICOM files for the tests and the packaging smoke tests.
//! Also compiled into `examples/make_fixtures.rs`.

#![allow(dead_code)] // Each test binary uses a part of this.

use std::path::Path;

use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_object::{FileMetaTableBuilder, InMemDicomObject};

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
    pub description: &'a str,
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
}

impl Default for Image<'_> {
    fn default() -> Self {
        Image {
            study_uid: "1.2.826.0.1.1",
            date: "20230115",
            modality: "DX",
            description: "CHEST PA",
            age: "045Y",
            dose: "1.5",
            entrance: "",
            syntax: EXPLICIT_LE,
            time: "",
            instance_number: "",
            sop_instance: "",
            event: "",
        }
    }
}

fn put(object: &mut InMemDicomObject, tag: Tag, vr: VR, value: &str) {
    if !value.is_empty() {
        object.put(DataElement::new(tag, vr, PrimitiveValue::from(value)));
    }
}

/// Write one image; empty fields are left out of the file.
pub fn write_image(path: &Path, image: &Image) {
    const SOP_CLASS: &str = "1.2.840.10008.5.1.4.1.1.1.1";
    let mut object = InMemDicomObject::new_empty();
    put(&mut object, Tag(0x0008, 0x0016), VR::UI, SOP_CLASS);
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
    put(&mut object, Tag(0x0020, 0x000D), VR::UI, image.study_uid);
    put(&mut object, Tag(0x0040, 0x8302), VR::DS, image.entrance);

    let meta = FileMetaTableBuilder::new()
        .media_storage_sop_class_uid(SOP_CLASS)
        .media_storage_sop_instance_uid("1.2.826.0.1.2")
        .transfer_syntax(image.syntax);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).expect("create the fixture folder");
    }
    object
        .with_meta(meta)
        .expect("valid file meta")
        .write_to_file(path)
        .expect("write the fixture");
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
