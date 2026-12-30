//! DICOM → Excel: Rust edition of Bigm's `dicom_to_excel`.

pub mod cli;
pub mod debug_dump;
pub mod dicom_read;
pub mod domain;
pub mod dose_report;
pub mod excel;
pub mod gui;
pub mod i18n;
pub mod licenses;
pub mod matching;
pub mod names;
pub mod platform;
mod rows;
pub mod scan;
pub mod summary;
