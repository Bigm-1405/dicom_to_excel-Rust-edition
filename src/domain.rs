//! Domain rules, ported from `dicom_to_excel.py` and kept behaviour-compatible.
//!
//! The exam type is always computed exactly as the original does (Italian).
//! An English workbook is a relabelling of that result (see
//! [`exam_type_for`]), so both languages group studies the same way.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::i18n::{ExcelLang, Lang};

/// Modalities that produce rows. An empty modality is accepted too.
pub const XRAY_MODALITIES: [&str; 9] = ["DX", "CR", "RF", "XA", "MG", "DR", "PX", "IO", "OP"];

/// dGy·cm² → Gy·m² (DICOM tag 0018,115E is defined in dGy·cm²).
pub const DOSE_CONVERSION: f64 = 1e-5;

/// Raw values at or above this are taken to be in dGy·cm²; below it, the
/// original script assumes the vendor already wrote Gy·m².
pub const DOSE_UNIT_THRESHOLD: f64 = 0.1;

/// Below [`DOSE_UNIT_THRESHOLD`] but above this, a value is implausible as
/// Gy·m² and plausible as dGy·cm² (small extremity or neonatal exams).
pub const DOSE_AMBIGUOUS_FLOOR: f64 = 1e-3;

pub const AGE_LABELS: [&str; 4] = ["0 - 1", "1 - 16", "16 - 60", "> 60"];

/// English → Italian body parts, in the original script's order.
const BODY_PART_IT: &[(&str, &str)] = &[
    ("CERVICAL SPINE", "COLONNA CERVICALE"),
    ("THORACIC SPINE", "COLONNA DORSALE"),
    ("LUMBAR SPINE", "COLONNA LOMBARE"),
    ("LUMBOSACRAL SPINE", "COLONNA LOMBOSACRALE"),
    ("WHOLE SPINE", "COLONNA IN TOTO"),
    ("FULL SPINE", "COLONNA IN TOTO"),
    ("C SPINE", "COLONNA CERVICALE"),
    ("T SPINE", "COLONNA DORSALE"),
    ("L SPINE", "COLONNA LOMBARE"),
    ("FACIAL BONES", "OSSA FACCIALI"),
    ("NASAL BONES", "OSSA NASALI"),
    ("FOOT", "PIEDE"),
    ("FEET", "PIEDI"),
    ("HAND", "MANO"),
    ("HANDS", "MANI"),
    ("CHEST", "TORACE"),
    ("RIB", "COSTOLA"),
    ("RIBS", "COSTOLE"),
    ("SKULL", "CRANIO"),
    ("HEAD", "CRANIO"),
    ("KNEE", "GINOCCHIO"),
    ("HIP", "ANCA"),
    ("SHOULDER", "SPALLA"),
    ("ELBOW", "GOMITO"),
    ("WRIST", "POLSO"),
    ("ANKLE", "CAVIGLIA"),
    ("PELVIS", "BACINO"),
    ("ABDOMEN", "ADDOME"),
    ("FINGER", "DITO"),
    ("FINGERS", "DITA"),
    ("THUMB", "POLLICE"),
    ("TOE", "DITO PIEDE"),
    ("TOES", "DITA PIEDE"),
    ("FEMUR", "FEMORE"),
    ("TIBIA", "TIBIA"),
    ("FIBULA", "PERONE"),
    ("HUMERUS", "OMERO"),
    ("RADIUS", "RADIO"),
    ("ULNA", "ULNA"),
    ("CLAVICLE", "CLAVICOLA"),
    ("SCAPULA", "SCAPOLA"),
    ("SPINE", "COLONNA"),
    ("FOREARM", "AVAMBRACCIO"),
    ("LEG", "GAMBA"),
    ("ARM", "BRACCIO"),
    ("NECK", "COLLO"),
    ("CALCANEUS", "CALCAGNO"),
    ("PATELLA", "ROTULA"),
    ("STERNUM", "STERNO"),
    ("MANDIBLE", "MANDIBOLA"),
    ("JAW", "MANDIBOLA"),
    ("SACRUM", "SACRO"),
    ("COCCYX", "COCCIGE"),
    ("THIGH", "COSCIA"),
    ("ORBIT", "ORBITA"),
];

/// Italian → canonical English, used only for English workbooks.
const BODY_PART_EN: &[(&str, &str)] = &[
    ("COLONNA CERVICALE", "CERVICAL SPINE"),
    ("COLONNA DORSALE", "THORACIC SPINE"),
    ("COLONNA LOMBARE", "LUMBAR SPINE"),
    ("COLONNA LOMBOSACRALE", "LUMBOSACRAL SPINE"),
    ("COLONNA IN TOTO", "WHOLE SPINE"),
    ("OSSA FACCIALI", "FACIAL BONES"),
    ("OSSA NASALI", "NASAL BONES"),
    ("DITO PIEDE", "TOE"),
    ("DITA PIEDE", "TOES"),
    ("PIEDE", "FOOT"),
    ("PIEDI", "FEET"),
    ("MANO", "HAND"),
    ("MANI", "HANDS"),
    ("TORACE", "CHEST"),
    ("COSTOLA", "RIB"),
    ("COSTOLE", "RIBS"),
    ("CRANIO", "SKULL"),
    ("GINOCCHIO", "KNEE"),
    ("ANCA", "HIP"),
    ("SPALLA", "SHOULDER"),
    ("GOMITO", "ELBOW"),
    ("POLSO", "WRIST"),
    ("CAVIGLIA", "ANKLE"),
    ("BACINO", "PELVIS"),
    ("ADDOME", "ABDOMEN"),
    ("DITO", "FINGER"),
    ("DITA", "FINGERS"),
    ("POLLICE", "THUMB"),
    ("FEMORE", "FEMUR"),
    ("PERONE", "FIBULA"),
    ("OMERO", "HUMERUS"),
    ("RADIO", "RADIUS"),
    ("CLAVICOLA", "CLAVICLE"),
    ("SCAPOLA", "SCAPULA"),
    ("COLONNA", "SPINE"),
    ("AVAMBRACCIO", "FOREARM"),
    ("GAMBA", "LEG"),
    ("BRACCIO", "ARM"),
    ("COLLO", "NECK"),
    ("CALCAGNO", "CALCANEUS"),
    ("ROTULA", "PATELLA"),
    ("STERNO", "STERNUM"),
    ("MANDIBOLA", "MANDIBLE"),
    ("SACRO", "SACRUM"),
    ("COCCIGE", "COCCYX"),
    ("COSCIA", "THIGH"),
    ("ORBITA", "ORBIT"),
];

const PROJECTIONS: [&str; 11] = [
    "AP",
    "PA",
    "LAT",
    "LL",
    "RL",
    "OBL",
    "AX",
    "AXIAL",
    "OBLIQUE",
    "LATERAL",
    "TANGENTIAL",
];
const PROJECTION_SKYLINE: &str = "SKYLINE";

const STRIP_WORDS: [&str; 12] = [
    "ORTO", "ORTHO", "CLINO", "ERECT", "SUPINE", "PRONE", "GRID", "TABLE", "WALL", "BUCKY",
    "UPRIGHT", "STANDING",
];
const STRIP_WORDS_EXTRA: [&str; 2] = ["RECUMBENT", "DECUBITUS"];

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("built-in pattern is valid")
}

/// `(word-bounded pattern, replacement)`, longest source phrase first.
/// The sort is stable, matching Python's `sorted(key=len, reverse)`.
fn translation_table(pairs: &[(&str, &'static str)]) -> Vec<(Regex, &'static str)> {
    let mut sorted: Vec<&(&str, &'static str)> = pairs.iter().collect();
    sorted.sort_by_key(|(from, _)| std::cmp::Reverse(from.chars().count()));
    sorted
        .into_iter()
        .map(|(from, to)| (regex(&format!(r"\b{}\b", regex::escape(from))), *to))
        .collect()
}

static TO_ITALIAN: LazyLock<Vec<(Regex, &'static str)>> =
    LazyLock::new(|| translation_table(BODY_PART_IT));
static TO_ENGLISH: LazyLock<Vec<(Regex, &'static str)>> =
    LazyLock::new(|| translation_table(BODY_PART_EN));
static PROCESSING_SEGMENT: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^(STYLE|PROC|MENU|MODE|FILTER)[_\s\-]"));
static LAT_WORD: LazyLock<Regex> = LazyLock::new(|| regex(r"\bLAT\b"));
static LL_WORD: LazyLock<Regex> = LazyLock::new(|| regex(r"\bLL\b"));
static FOLDER_EXAM: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)^(RX|ECO|TC|RM|MX)\b"));
static FOLDER_NUMBER_PREFIX: LazyLock<Regex> = LazyLock::new(|| regex(r"^\d+[-_\s]*"));
static OSIRIX_NUMBER_PREFIX: LazyLock<Regex> = LazyLock::new(|| regex(r"^\d+[-_\s]+"));
static STARTS_WITH_RX: LazyLock<Regex> = LazyLock::new(|| regex(r"^RX\b"));
static AGE: LazyLock<Regex> = LazyLock::new(|| regex(r"^([0-9]+)([YMWDymwd])"));
static REPEATED_XR: LazyLock<Regex> = LazyLock::new(|| regex(r"^XR (?:(?:XR|X-RAY)\b ?)+"));

fn is_projection(word: &str) -> bool {
    PROJECTIONS.contains(&word) || word == PROJECTION_SKYLINE
}

fn is_strip_word(word: &str) -> bool {
    STRIP_WORDS.contains(&word) || STRIP_WORDS_EXTRA.contains(&word)
}

/// Clean a scanner description such as `FOOT/FOOT AP/STYLE_M` and translate
/// English body parts into Italian. Expects upper-case input.
pub fn clean_description(raw: &str) -> String {
    let segments: Vec<&str> = raw
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty() && !PROCESSING_SEGMENT.is_match(s))
        .collect();
    let Some(first) = segments.first() else {
        return raw.to_string();
    };

    // Prefer the first segment that pairs a body part with a projection.
    let best = segments
        .iter()
        .find(|s| {
            let words: Vec<&str> = s.split_whitespace().collect();
            words.len() > 1 && words.iter().any(|w| is_projection(w))
        })
        .unwrap_or(first);

    let mut result = (*best).to_string();
    for (pattern, italian) in TO_ITALIAN.iter() {
        result = pattern.replace_all(&result, *italian).into_owned();
    }

    let result = result
        .split_whitespace()
        .filter(|w| !is_strip_word(w))
        .collect::<Vec<_>>()
        .join(" ");

    LAT_WORD.replace_all(&result, "LL").into_owned()
}

/// Text from files or file names, made safe to print on a terminal.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// Exam name taken from the closest folder (or file) name that looks like one.
fn exam_name_from_path(path: &Path) -> Option<String> {
    path.components().rev().find_map(|part| {
        let part = part.as_os_str().to_string_lossy();
        let part = part.trim();
        FOLDER_EXAM
            .is_match(part)
            .then(|| FOLDER_NUMBER_PREFIX.replace(part, "").trim().to_string())
    })
}

/// The exam type label (`TIPO ESAME`) for one image.
///
/// `descriptions` are the candidate tags in priority order, already filtered to
/// non-empty values. Structured reports never produce a label.
pub fn build_exam_type<'a>(
    sop_class_uid: &str,
    descriptions: impl IntoIterator<Item = Option<&'a str>>,
    path: &Path,
) -> String {
    if sop_class_uid.contains(".1.1.88.") {
        return String::new();
    }

    let raw = descriptions
        .into_iter()
        .flatten()
        .next()
        .map(str::to_string)
        .or_else(|| exam_name_from_path(path))
        .unwrap_or_default();
    if raw.is_empty() {
        return String::new();
    }

    let raw = OSIRIX_NUMBER_PREFIX.replace(raw.trim(), "");
    let cleaned = clean_description(&raw.trim().to_uppercase());
    if STARTS_WITH_RX.is_match(&cleaned) {
        cleaned
    } else {
        format!("RX {cleaned}")
    }
}

/// The exam type as it appears in a workbook of the given language.
pub fn exam_type_for(italian: &str, lang: ExcelLang) -> String {
    if lang.0 == Lang::It || italian.is_empty() {
        return italian.to_string();
    }
    let mut result = italian.to_string();
    if STARTS_WITH_RX.is_match(&result) {
        result.replace_range(.."RX".len(), "XR");
    }
    for (pattern, english) in TO_ENGLISH.iter() {
        result = pattern.replace_all(&result, *english).into_owned();
    }
    let result = LL_WORD.replace_all(&result, "LAT");
    REPEATED_XR.replace(&result, "XR ").into_owned()
}

/// Age in whole years from a DICOM `AS` value (`045Y`, `018M`, `003D`).
pub fn parse_age(age: &str) -> Option<u64> {
    let caps = AGE.captures(age.trim())?;
    let value: u64 = caps[1].parse().unwrap_or(u64::MAX);
    Some(match &caps[2] {
        "Y" | "y" => value,
        "M" | "m" => value / 12,
        _ => 0,
    })
}

/// Which age column gets the `X`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgeGroup {
    Under1,
    From1To16,
    From17To60,
    Over60,
}

impl AgeGroup {
    pub fn from_age(age: u64) -> Self {
        match age {
            0 => AgeGroup::Under1,
            1..=16 => AgeGroup::From1To16,
            17..=60 => AgeGroup::From17To60,
            _ => AgeGroup::Over60,
        }
    }

    /// Index into [`AGE_LABELS`].
    pub fn column(self) -> usize {
        match self {
            AgeGroup::Under1 => 0,
            AgeGroup::From1To16 => 1,
            AgeGroup::From17To60 => 2,
            AgeGroup::Over60 => 3,
        }
    }
}

/// `YYYYMMDD` → `DD/MM/YYYY`; anything else is returned unchanged.
pub fn format_date(raw: &str) -> String {
    let raw = raw.trim();
    if raw.len() == 8 && raw.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}/{}/{}", &raw[6..8], &raw[4..6], &raw[0..4])
    } else {
        raw.to_string()
    }
}

/// Format like Python's `f"{v:.2e}"` (signed, at least two exponent digits).
fn python_exponential(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.to_string();
    }
    let rust = format!("{value:.2e}");
    let (mantissa, exponent) = rust.split_once('e').expect("LowerExp contains 'e'");
    let exponent: i32 = exponent.parse().expect("LowerExp exponent is an integer");
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}e{sign}{:02}", exponent.unsigned_abs())
}

/// Parse a raw dose string the way Python's `float()` would.
pub fn parse_dose(raw: &str) -> Option<f64> {
    raw.trim().parse::<f64>().ok()
}

/// Raw DICOM dose → `X.XXe-XX Gy.m2`, or empty when it is not a number.
pub fn format_dose(raw: &str) -> String {
    let Some(mut value) = parse_dose(raw) else {
        return String::new();
    };
    if value >= DOSE_UNIT_THRESHOLD {
        value *= DOSE_CONVERSION;
    }
    format!("{} Gy.m2", python_exponential(value))
}

/// True when the magnitude rule had to guess and could plausibly be wrong.
pub fn dose_is_ambiguous(raw: &str) -> bool {
    parse_dose(raw).is_some_and(|v| (DOSE_AMBIGUOUS_FLOOR..DOSE_UNIT_THRESHOLD).contains(&v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const IT: ExcelLang = ExcelLang(Lang::It);
    const EN: ExcelLang = ExcelLang(Lang::En);

    fn exam(descriptions: &[&str]) -> String {
        build_exam_type(
            "1.2.840.10008.5.1.4.1.1.1.1",
            descriptions.iter().map(|d| Some(*d)),
            Path::new("/data/x/IM1"),
        )
    }

    #[test]
    fn cleans_and_translates_scanner_descriptions() {
        assert_eq!(exam(&["FOOT/FOOT AP/STYLE_M"]), "RX PIEDE AP");
        assert_eq!(exam(&["chest pa erect"]), "RX TORACE PA");
        assert_eq!(exam(&["CERVICAL SPINE LAT"]), "RX COLONNA CERVICALE LL");
        assert_eq!(exam(&["FOREARM AP"]), "RX AVAMBRACCIO AP");
        assert_eq!(exam(&["TOES"]), "RX DITA PIEDE");
        assert_eq!(exam(&["0012_MANO"]), "RX MANO");
        assert_eq!(exam(&["RX TORACE"]), "RX TORACE");
    }

    #[test]
    fn processing_only_description_keeps_original_quirk() {
        // Only a processing segment: the original returns the raw text.
        assert_eq!(exam(&["STYLE_M"]), "RX STYLE_M");
        // Only strip words: the original yields "RX " with a trailing space.
        assert_eq!(exam(&["ERECT"]), "RX ");
    }

    #[test]
    fn structured_reports_have_no_exam_type() {
        let tipo = build_exam_type(
            "1.2.840.10008.5.1.4.1.1.88.67",
            [Some("CHEST")],
            Path::new("/x"),
        );
        assert_eq!(tipo, "");
    }

    #[test]
    fn falls_back_to_folder_names() {
        let path = PathBuf::from("/archive/RX 2024/0007 rx polso dx/IM0001");
        // Closest matching component wins.
        assert_eq!(
            build_exam_type("", [None, None], &PathBuf::from("/a/RX polso/IM1")),
            "RX POLSO"
        );
        // "0007 rx …" starts with a digit, so it does not match the pattern.
        assert_eq!(build_exam_type("", [None], &path), "RX 2024");
        assert_eq!(build_exam_type("", [None], Path::new("/a/b/IM1")), "");
    }

    #[test]
    fn english_workbook_relabels_the_italian_result() {
        assert_eq!(exam_type_for("RX PIEDE AP", IT), "RX PIEDE AP");
        assert_eq!(exam_type_for("RX PIEDE AP", EN), "XR FOOT AP");
        assert_eq!(
            exam_type_for("RX COLONNA CERVICALE LL", EN),
            "XR CERVICAL SPINE LAT"
        );
        assert_eq!(exam_type_for("RX DITO PIEDE", EN), "XR TOE");
        assert_eq!(exam_type_for("RX XR TORACE PA", EN), "XR CHEST PA");
        assert_eq!(exam_type_for("RX", EN), "XR");
        assert_eq!(exam_type_for("RX ", EN), "XR ");
        assert_eq!(exam_type_for("", EN), "");
    }

    #[test]
    fn every_translation_round_trips_to_a_stable_english_term() {
        for (english, italian) in BODY_PART_IT {
            let out = exam_type_for(&format!("RX {italian}"), EN);
            let back = clean_description(out.trim_start_matches("XR "));
            assert_eq!(back, *italian, "{english} -> {italian} -> {out}");
        }
    }

    #[test]
    fn ages_and_groups() {
        assert_eq!(parse_age("045Y"), Some(45));
        assert_eq!(parse_age("018M"), Some(1));
        assert_eq!(parse_age("011M"), Some(0));
        assert_eq!(parse_age("200D"), Some(0));
        assert_eq!(parse_age(""), None);
        assert_eq!(parse_age("Y45"), None);
        assert_eq!(AgeGroup::from_age(0), AgeGroup::Under1);
        assert_eq!(AgeGroup::from_age(1), AgeGroup::From1To16);
        assert_eq!(AgeGroup::from_age(16), AgeGroup::From1To16);
        assert_eq!(AgeGroup::from_age(17), AgeGroup::From17To60);
        assert_eq!(AgeGroup::from_age(60), AgeGroup::From17To60);
        assert_eq!(AgeGroup::from_age(61), AgeGroup::Over60);
    }

    #[test]
    fn dates() {
        assert_eq!(format_date("20240131"), "31/01/2024");
        assert_eq!(format_date("2024.01.31"), "2024.01.31");
        assert_eq!(format_date(" 20240131 "), "31/01/2024");
    }

    /// Expected strings were produced by CPython's `f"{v:.2e}"`.
    #[test]
    fn dose_matches_python() {
        for (raw, expected) in [
            ("1.5", "1.50e-05 Gy.m2"),
            ("0.1", "1.00e-06 Gy.m2"),
            ("0.0999", "9.99e-02 Gy.m2"),
            ("12345", "1.23e-01 Gy.m2"),
            ("0.0000123", "1.23e-05 Gy.m2"),
            ("0", "0.00e+00 Gy.m2"),
            ("-1", "-1.00e+00 Gy.m2"),
            ("2000000", "2.00e+01 Gy.m2"),
            ("1e300", "1.00e+295 Gy.m2"),
            (" 3.25 ", "3.25e-05 Gy.m2"),
            ("nan", "nan Gy.m2"),
            ("", ""),
            ("abc", ""),
            ("1.5\\2.0", ""),
        ] {
            assert_eq!(format_dose(raw), expected, "raw = {raw:?}");
        }
    }

    #[test]
    fn ambiguous_dose_window() {
        assert!(dose_is_ambiguous("0.05"));
        assert!(dose_is_ambiguous("0.001"));
        assert!(!dose_is_ambiguous("0.1"));
        assert!(!dose_is_ambiguous("0.00002"));
        assert!(!dose_is_ambiguous("x"));
    }
}
