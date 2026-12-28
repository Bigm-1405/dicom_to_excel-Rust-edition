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

/// Modalities of other imaging procedures. A dose report of such a study is not
/// an X-ray exam.
pub const OTHER_IMAGING_MODALITIES: [&str; 5] = ["CT", "MR", "US", "NM", "PT"];

/// dGy·cm² → Gy·m².
pub const DOSE_CONVERSION: f64 = 1e-5;

/// Unit of the Image and Fluoroscopy Area Dose Product (0018,115E) in the files
/// being read. The workbook always shows Gy·m².
///
/// DICOM defines dGy·cm². The original script guessed per value (0.1 and above:
/// dGy·cm², below: Gy·m²), which turns a small dGy·cm² exposure into one
/// 100 000 times too large. One value's size never decides its unit here: see
/// [`DapChoice::Auto`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DapUnit {
    /// What the DICOM standard defines.
    #[default]
    DGyCm2,
    /// Some devices write the converted value.
    GyM2,
}

/// Who decides the unit. Never remembered between sessions: a unit forced once
/// must not stay in force unnoticed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum DapChoice {
    /// The program, exam by exam: from the exam's own dose report, else from
    /// those of the same device, else the DICOM standard.
    #[default]
    #[value(name = "auto")]
    Auto,
    #[value(name = "dgycm2")]
    DGyCm2,
    #[value(name = "gym2")]
    GyM2,
}

impl DapChoice {
    /// The unit forced on every exam, if one is.
    pub fn fixed(self) -> Option<DapUnit> {
        match self {
            DapChoice::Auto => None,
            DapChoice::DGyCm2 => Some(DapUnit::DGyCm2),
            DapChoice::GyM2 => Some(DapUnit::GyM2),
        }
    }
}

impl From<DapUnit> for DapChoice {
    fn from(unit: DapUnit) -> Self {
        match unit {
            DapUnit::DGyCm2 => DapChoice::DGyCm2,
            DapUnit::GyM2 => DapChoice::GyM2,
        }
    }
}

impl DapUnit {
    pub fn symbol(self) -> &'static str {
        match self {
            DapUnit::DGyCm2 => "dGy·cm²",
            DapUnit::GyM2 => "Gy·m²",
        }
    }

    pub fn other(self) -> Self {
        match self {
            DapUnit::DGyCm2 => DapUnit::GyM2,
            DapUnit::GyM2 => DapUnit::DGyCm2,
        }
    }

    /// A value written in this unit, in Gy·m².
    pub fn in_gym2(self, value: f64) -> f64 {
        match self {
            DapUnit::DGyCm2 => value * DOSE_CONVERSION,
            DapUnit::GyM2 => value,
        }
    }
}

/// How many dose-area products each exam shows, counted from the first one
/// taken. Each image has its own; they are never added up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DapValues {
    #[default]
    All,
    /// Only this many; at least one.
    First(u32),
}

impl DapValues {
    /// How many of `found` values are shown.
    pub fn shown(self, found: usize) -> usize {
        match self {
            DapValues::All => found,
            DapValues::First(n) => found.min(n.max(1) as usize),
        }
    }

    /// The limit, if it is a number.
    pub fn limit(self) -> Option<u32> {
        match self {
            DapValues::All => None,
            DapValues::First(n) => Some(n.max(1)),
        }
    }
}

/// `all`, or a number from 1.
impl std::str::FromStr for DapValues {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.eq_ignore_ascii_case("all") {
            return Ok(DapValues::All);
        }
        match text.parse() {
            Ok(n) if n >= 1 => Ok(DapValues::First(n)),
            _ => Err("expected a number from 1, or all"),
        }
    }
}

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

/// `YYYYMMDD` for a study date, also from the `YYYY.MM.DD` (or `-`, `/`) that
/// pre-DICOM equipment wrote, which as text would sort out of place. Anything
/// else is returned as it is.
pub fn day_key(raw: &str) -> String {
    let date = raw.trim();
    let b = date.as_bytes();
    let separated = b.len() == 10
        && matches!(b[4], b'.' | b'-' | b'/')
        && b[7] == b[4]
        && [0, 1, 2, 3, 5, 6, 8, 9]
            .iter()
            .all(|&i| b[i].is_ascii_digit());
    if separated {
        format!("{}{}{}", &date[..4], &date[5..7], &date[8..])
    } else {
        date.to_string()
    }
}

/// The digits of a study date that can name a day or a month: `YYYYMMDD`, or
/// `YYYYMM` where there are no more digits, with a year from 1850 to 2199.
/// `None` for anything else, such as month 13 or a run of zeros.
pub fn real_date(raw: &str) -> Option<String> {
    let date = day_key(raw);
    let digits = date.bytes().take_while(u8::is_ascii_digit).count();
    let length = match digits {
        0..6 => return None,
        6 | 7 => 6,
        _ => 8,
    };
    let number = |range: std::ops::Range<usize>| date[range].parse::<u32>().ok();
    let day = if length == 8 { number(6..8)? } else { 1 };
    ((1850..=2199).contains(&number(0..4)?)
        && (1..=12).contains(&number(4..6)?)
        && (1..=31).contains(&day))
    .then(|| date[..length].to_string())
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

/// Raw dose-area product → `X.XXe-XX Gy.m2`, or empty when it is not a number.
pub fn format_dose(raw: &str, unit: DapUnit) -> String {
    parse_dose(raw).map_or_else(String::new, |value| format_gym2(unit.in_gym2(value)))
}

/// A dose-area product in Gy·m² as the workbook writes it.
pub fn format_gym2(value: f64) -> String {
    format!("{} Gy.m2", python_exponential(value))
}

/// A dose report's value that an X-ray exam can hardly give. The report names
/// its unit, so such a value is nonsense rather than in the wrong unit.
pub fn report_dose_is_suspicious(gym2: f64) -> bool {
    !(1e-8..10.0).contains(&gym2)
}

/// Whether a dose report's value can show which unit the images are written
/// in. Stricter than [`report_dose_is_suspicious`]: a report that put dGy·cm²
/// numbers under "Gy·m²" must not decide it.
pub fn report_dose_proves_unit(gym2: f64) -> bool {
    (1e-8..1e-2).contains(&gym2)
}

/// Whether the values of one device, with no dose report to go by, can only be
/// Gy·m²: read as dGy·cm² every one would be impossibly small. At least three
/// are wanted, so that a stray exposure decides nothing. Zero and nonsense tell
/// neither way.
pub fn only_gym2_fits<'a>(raws: impl IntoIterator<Item = &'a str>) -> bool {
    let mut telling = 0;
    for raw in raws {
        let odd_dgycm2 = dose_is_suspicious(raw, DapUnit::DGyCm2);
        if odd_dgycm2 && dose_is_suspicious(raw, DapUnit::GyM2) {
            continue;
        }
        if !odd_dgycm2 {
            return false;
        }
        telling += 1;
    }
    telling >= 3
}

/// Completed years from one `YYYYMMDD` (or `YYYY.MM.DD`) date to another.
pub fn years_between(birth: &str, date: &str) -> Option<u64> {
    let number = |raw: &str| {
        let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
        (digits.len() == 8)
            .then(|| digits.parse::<u64>().ok())
            .flatten()
    };
    Some(number(date)?.checked_sub(number(birth)?)? / 10_000)
}

/// A value that an X-ray exam can hardly give in `unit`: the unit is probably
/// wrong, or the device wrote nonsense. The workbook highlights such cells.
pub fn dose_is_suspicious(raw: &str, unit: DapUnit) -> bool {
    let plausible = match unit {
        // Under 0.1 mGy·cm²: the device probably writes Gy·m².
        DapUnit::DGyCm2 => 1e-3..1e6,
        // 100 Gy·cm² or more: the device probably writes dGy·cm².
        DapUnit::GyM2 => 1e-8..1e-2,
    };
    parse_dose(raw).is_some_and(|value| !plausible.contains(&value))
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
    fn real_dates() {
        for (raw, digits) in [
            ("20240115", Some("20240115")),
            ("20240115120000", Some("20240115")),
            ("2024.01.15", Some("20240115")),
            ("202401", Some("202401")),
            ("2024011", Some("202401")),
            ("18500101", Some("18500101")),
            ("21991231", Some("21991231")),
            ("18491231", None),
            ("22000101", None),
            ("20241301", None),
            ("20240001", None),
            ("20240132", None),
            ("20240100", None),
            ("00000000", None),
            ("240115", None),
            ("15/01/2024", None),
            ("2024", None),
            ("", None),
        ] {
            assert_eq!(real_date(raw).as_deref(), digits, "{raw:?}");
        }
    }

    #[test]
    fn dates() {
        assert_eq!(format_date("20240131"), "31/01/2024");
        assert_eq!(format_date("2024.01.31"), "2024.01.31");
        assert_eq!(format_date(" 20240131 "), "31/01/2024");
    }

    /// Expected strings were produced by CPython's `f"{v:.2e}"`.
    #[test]
    fn dose_is_read_in_the_chosen_unit() {
        use DapUnit::{DGyCm2, GyM2};
        for (raw, unit, expected) in [
            ("1.5", DGyCm2, "1.50e-05 Gy.m2"),
            // The original script read these two as already being in Gy·m².
            ("0.0999", DGyCm2, "9.99e-07 Gy.m2"),
            ("0.05", DGyCm2, "5.00e-07 Gy.m2"),
            ("0.1", DGyCm2, "1.00e-06 Gy.m2"),
            ("12345", DGyCm2, "1.23e-01 Gy.m2"),
            (" 3.25 ", DGyCm2, "3.25e-05 Gy.m2"),
            ("1e300", DGyCm2, "1.00e+295 Gy.m2"),
            ("-1", DGyCm2, "-1.00e-05 Gy.m2"),
            ("0.0000123", GyM2, "1.23e-05 Gy.m2"),
            ("1.5", GyM2, "1.50e+00 Gy.m2"),
            ("0", GyM2, "0.00e+00 Gy.m2"),
            ("nan", DGyCm2, "nan Gy.m2"),
            ("", DGyCm2, ""),
            ("abc", GyM2, ""),
            ("1.5\\2.0", DGyCm2, ""),
        ] {
            assert_eq!(format_dose(raw, unit), expected, "{raw:?} {unit:?}");
        }
    }

    #[test]
    fn suspicious_doses_depend_on_the_unit() {
        use DapUnit::{DGyCm2, GyM2};
        // What a Gy·m² device writes, read as dGy·cm².
        assert!(dose_is_suspicious("0.000015", DGyCm2));
        assert!(!dose_is_suspicious("0.000015", GyM2));
        // What a dGy·cm² device writes, read as Gy·m².
        for raw in ["1.5", "0.05"] {
            assert!(!dose_is_suspicious(raw, DGyCm2), "{raw}");
            assert!(dose_is_suspicious(raw, GyM2), "{raw}");
        }
        for unit in [DGyCm2, GyM2] {
            for raw in ["0", "-3.5", "nan", "inf"] {
                assert!(dose_is_suspicious(raw, unit), "{raw} {unit:?}");
            }
            assert!(!dose_is_suspicious("", unit));
            assert!(!dose_is_suspicious("abc", unit));
        }
        // The limits.
        assert!(!dose_is_suspicious("0.001", DGyCm2));
        assert!(dose_is_suspicious("0.000999", DGyCm2));
        assert!(!dose_is_suspicious("0.00999", GyM2));
        assert!(dose_is_suspicious("0.01", GyM2));
    }

    #[test]
    fn a_dap_limit_is_all_or_a_number_from_one() {
        assert_eq!("all".parse(), Ok(DapValues::All));
        assert_eq!("All".parse(), Ok(DapValues::All));
        assert_eq!("1".parse(), Ok(DapValues::First(1)));
        assert_eq!("12".parse(), Ok(DapValues::First(12)));
        for bad in ["", "0", "-1", "1.5", "one", "4294967296"] {
            assert!(bad.parse::<DapValues>().is_err(), "{bad:?}");
        }
        assert_eq!(DapValues::All.shown(7), 7);
        assert_eq!(DapValues::First(3).shown(7), 3);
        assert_eq!(DapValues::First(9).shown(7), 7);
        assert_eq!(DapValues::default(), DapValues::All);
    }
}
