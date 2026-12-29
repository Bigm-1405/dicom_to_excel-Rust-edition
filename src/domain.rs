//! Domain rules: which files are X-rays, how doses, ages and dates are read and written.
//!
//! What an exam is called is in [`crate::names`]. The exam type is kept in Italian; an
//! English workbook translates it (see [`exam_type_for`]), so both languages group exams
//! the same way.

use std::sync::LazyLock;

use regex::Regex;

use crate::i18n::{ExcelLang, Lang};
use crate::names::Name;

/// Modalities that produce rows. An empty modality is accepted too.
pub const XRAY_MODALITIES: [&str; 10] =
    ["DX", "CR", "RF", "XA", "MG", "DR", "PX", "IO", "RG", "DF"];

/// Modalities of other imaging procedures. A dose report of such a study is not
/// an X-ray exam.
pub const OTHER_IMAGING_MODALITIES: [&str; 5] = ["CT", "MR", "US", "NM", "PT"];

/// dGy·cm² → Gy·m².
pub const DOSE_CONVERSION: f64 = 1e-5;

/// Unit of the Image and Fluoroscopy Area Dose Product (0018,115E) in the files
/// being read. The workbook always shows Gy·m².
///
/// DICOM defines dGy·cm². Guessing the unit from one value's size (0.1 and above:
/// dGy·cm², below: Gy·m²) would turn a small dGy·cm² exposure into one 100 000
/// times too large, so one value's size never decides its unit: see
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

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("built-in pattern is valid")
}

static AGE: LazyLock<Regex> = LazyLock::new(|| regex(r"^([0-9]+)([YMWDymwd])"));

/// Text from files or file names, made safe to print on a terminal.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// The exam type as it appears in a workbook of the given language. `italian` is a name
/// as [`Name::write`] makes it.
pub fn exam_type_for(italian: &str, lang: ExcelLang) -> String {
    if lang.0 == Lang::It || italian.is_empty() {
        return italian.to_string();
    }
    Name::read(italian).write(true)
}

/// Age in whole years from a DICOM `AS` value (`045Y`, `018M`, `003D`).
pub fn parse_age(age: &str) -> Option<u64> {
    let caps = AGE.captures(age.trim())?;
    let value: u64 = caps[1].parse().unwrap_or(u64::MAX);
    Some(match &caps[2] {
        "Y" | "y" => value,
        "M" | "m" => value / 12,
        "W" | "w" => value.saturating_mul(7) / 365,
        _ => value / 365,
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

/// The years a study can be of; a year outside them is a mistake or a
/// placeholder such as "0000".
pub const YEARS: std::ops::RangeInclusive<u32> = 1850..=2199;

/// The digits of a study date that can name a day or a month: `YYYYMMDD`, or
/// `YYYYMM` where there are no more digits, with a year from [`YEARS`].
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
    (YEARS.contains(&number(0..4)?) && (1..=12).contains(&number(4..6)?) && (1..=31).contains(&day))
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

/// Three significant digits with a signed exponent of at least two digits, as
/// `8.21e-06`.
fn exponential(value: f64) -> String {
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

/// A decimal number as it may be written, with a point: "8,2" is 8.2. `None`
/// where the comma may separate thousands instead: before exactly three digits,
/// unless the number starts with 0 or has an exponent.
pub fn decimal(number: &str) -> Option<String> {
    let number = number.trim();
    let Some((whole, rest)) = number.split_once(',') else {
        return Some(number.to_string());
    };
    if whole.contains('.') || rest.contains([',', '.']) {
        return None;
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let exponent = rest[digits..].starts_with(['e', 'E']);
    (digits != 3 || whole.starts_with('0') || exponent).then(|| format!("{whole}.{rest}"))
}

/// The number in a raw dose string, spaces around it aside.
pub fn parse_dose(raw: &str) -> Option<f64> {
    raw.trim().parse::<f64>().ok()
}

/// Raw dose-area product → `X.XXe-XX Gy.m2`, or empty when it is not a number.
pub fn format_dose(raw: &str, unit: DapUnit) -> String {
    parse_dose(raw).map_or_else(String::new, |value| format_gym2(unit.in_gym2(value)))
}

/// A dose-area product in Gy·m² as the workbook writes it.
pub fn format_gym2(value: f64) -> String {
    format!("{} Gy.m2", exponential(value))
}

/// A dose report's value that an X-ray exam can hardly give: the same limits as
/// for an image. A report names its unit, but some write dGy·cm² numbers under
/// "Gy·m²", which is 100,000 times too high.
pub fn report_dose_is_suspicious(gym2: f64) -> bool {
    !(1e-8..1e-2).contains(&gym2)
}

/// Whether a dose report's value can show which unit the images are written in:
/// a value that is doubtful itself cannot.
pub fn report_dose_proves_unit(gym2: f64) -> bool {
    !report_dose_is_suspicious(gym2)
}

/// Whether the values of one device, with no dose report to go by, can only be
/// Gy·m²: at least three are possible only so, and not one only as dGy·cm². A
/// value possible in both units, or in neither, tells neither way. Three, so
/// that a stray exposure decides nothing.
pub fn only_gym2_fits<'a>(raws: impl IntoIterator<Item = &'a str>) -> bool {
    let mut telling = 0;
    for raw in raws {
        let odd_dgycm2 = dose_is_suspicious(raw, DapUnit::DGyCm2);
        if odd_dgycm2 == dose_is_suspicious(raw, DapUnit::GyM2) {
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

    const IT: ExcelLang = ExcelLang(Lang::It);
    const EN: ExcelLang = ExcelLang(Lang::En);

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
        assert_eq!(exam_type_for("", EN), "");
    }

    #[test]
    fn ages_and_groups() {
        assert_eq!(parse_age("045Y"), Some(45));
        assert_eq!(parse_age("018M"), Some(1));
        assert_eq!(parse_age("011M"), Some(0));
        assert_eq!(parse_age("200D"), Some(0));
        for (age, years) in [("364D", 0), ("365D", 1), ("052W", 0), ("053W", 1)] {
            assert_eq!(parse_age(age), Some(years), "{age}");
        }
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

    /// Three significant digits, and a signed exponent of at least two digits.
    #[test]
    fn dose_is_read_in_the_chosen_unit() {
        use DapUnit::{DGyCm2, GyM2};
        for (raw, unit, expected) in [
            ("1.5", DGyCm2, "1.50e-05 Gy.m2"),
            // Small values are not taken for Gy·m²: one value's size decides no unit.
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
