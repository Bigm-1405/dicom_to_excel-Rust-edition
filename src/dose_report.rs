//! The device's dose report, a DICOM structured report (SR). It states the
//! dose-area product of each exposure, also of exposures of which no image was
//! saved.
//!
//! Only the dose figures, their times and the protocol name are collected.

use std::path::Path;
use std::sync::LazyLock;

use dicom_core::header::DataElementHeader;
use dicom_core::{PrimitiveValue, Tag, VR};
use dicom_dictionary_std::tags;
use dicom_parser::dataset::DataToken;
use regex::Regex;

use crate::dicom_read::{
    DicomHeader, MAX_TEXT, ReadError, Visitor, cut, read_data_set, unknown_text,
};
use crate::{domain, matching};

/// The SOP Class UIDs of all structured reports start like this.
const REPORT_CLASSES: &str = "1.2.840.10008.5.1.4.1.1.88.";
/// The class of an X-Ray Radiation Dose report.
const XRAY_DOSE_REPORT: &str = "1.2.840.10008.5.1.4.1.1.88.67";

/// Concept name code (DCM) of one exposure's dose-area product.
const CODE_DOSE: &str = "122130";
/// Of the exam's total.
const CODE_TOTAL: &str = "113722";
/// Of the container of an exam's accumulated doses.
const CODE_ACCUMULATED: &str = "113702";
/// Of DateTime Started.
const CODE_STARTED: &str = "111526";
/// Of Acquisition Protocol.
const CODE_PROTOCOL: &str = "125203";
/// Of Irradiation Event UID.
const CODE_EVENT: &str = "113769";

/// Bounds for a crafted file.
const MAX_DEPTH: usize = 64;
const MAX_DOSES: usize = 10_000;
const MAX_TEXTS: usize = 1_000;
/// The characters of one text that are looked at.
const MAX_REPORT_TEXT: usize = 100_000;

/// The elements whose text the report's tree is read from.
const TREE_TAGS: [Tag; 6] = [
    tags::DATE_TIME,
    tags::TEXT_VALUE,
    tags::UID,
    tags::CODE_VALUE,
    tags::CODE_MEANING,
    tags::NUMERIC_VALUE,
];
/// A DICOM identifier holds no more than 64 characters.
const MAX_EVENT: usize = 100;

/// The units a dose-area product comes in, and their size in Gy·m².
const UNITS: [(&str, f64); 20] = [
    ("gy.m2", 1.0),
    ("gym2", 1.0),
    ("mgy.m2", 1e-3),
    ("mgym2", 1e-3),
    ("ugy.m2", 1e-6),
    ("ugym2", 1e-6),
    ("gy.cm2", 1e-4),
    ("gycm2", 1e-4),
    ("dgy.cm2", 1e-5),
    ("dgycm2", 1e-5),
    ("cgy.cm2", 1e-6),
    ("cgycm2", 1e-6),
    ("mgy.cm2", 1e-7),
    ("mgycm2", 1e-7),
    ("ugy.cm2", 1e-10),
    ("ugycm2", 1e-10),
    ("dgy.m2", 1e-1),
    ("dgym2", 1e-1),
    ("cgy.m2", 1e-2),
    ("cgym2", 1e-2),
];

/// The name of a dose-area product in a sentence.
static NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)dose\W{0,3}area\W{0,3}product|kerma\W{0,3}area\W{0,3}product",
        r"|prodotto\s+dose\W{0,3}area|\bdap\b|\bkap\b",
    ))
    .expect("a valid pattern")
});

/// A number with the unit of a dose-area product: "8.2e-06 Gy.m2".
static FIGURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(\.?[0-9]+(?:[.,][0-9]+)*(?:e[+-]?[0-9]+)?)\s*",
        r"((?:[mcdu\x{b5}\x{3bc}]\s?)?gy\s?[.·*]?\s?c?m\s?\^?\s?[2²])",
    ))
    .expect("a valid pattern")
});

/// What may stand between two figures that one name introduces.
static AND: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*[,;]?\s*(?:(?:and|e)\s+)?$").expect("a valid pattern"));

/// What follows the unit of a rate: "/s", " s-1", " per second".
static PER_TIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(?:\s*/|\s*[.·*]?\s*(?:s|min|h)\s*\^?\s*-\s*1",
        r"|\s+per\s+(?:s|sec|second|min|minute|h|hour)\b)",
    ))
    .expect("a valid pattern")
});

/// A word for a sum just before a name or a figure: "Total: 3.5e-05 Gy.m2".
static SUM_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:total|totale|cumulative|accumulated)\b[ \t:=(\-]{0,3}$")
        .expect("a valid pattern")
});

/// The most bytes between a name and its figure.
const MAX_GAP: usize = 30;

/// Date and time, as `YYYYMMDD` and `HHMMSS.FFFFFF`.
pub type Moment = (String, String);

/// One exposure's dose-area product, as a report states it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportDose {
    /// In Gy·m²: a report names its unit, so nothing has to be chosen.
    pub value: f64,
    /// How many significant digits the report wrote.
    pub digits: usize,
    /// The worth of its last digit, in Gy·m².
    pub step: f64,
    /// When the exposure started, if the report says.
    pub started: Option<Moment>,
    /// Irradiation Event UID, empty if the report names none.
    pub event: String,
    /// Its Acquisition Protocol, which names this one exposure; empty if the
    /// report names none.
    pub protocol: String,
}

impl ReportDose {
    /// Whether an image's value, in Gy·m², is written like this one, to the
    /// digits the report wrote.
    pub(crate) fn writes(&self, image: f64) -> bool {
        let written = |v: f64| format!("{v:.*e}", self.digits.saturating_sub(1));
        self.digits >= 2
            && (self.value - image).abs() <= 0.06 * self.value
            && written(image) == written(self.value)
    }

    /// Whether an image's value agrees with this one to half a percent.
    pub(crate) fn near(&self, image: f64) -> bool {
        (self.value - image).abs() <= 0.005 * self.value.abs().max(image.abs())
    }
}

/// What one report says.
#[derive(Debug, Default)]
pub struct DoseReport {
    /// One entry for each exposure, in the report's order.
    pub doses: Vec<ReportDose>,
    /// Exam totals found. A total is a sum and is never listed as a value.
    pub totals: usize,
    /// An exposure's value is there but its unit or wording is not understood.
    pub unread: bool,
    /// The first Acquisition Protocol, which names the exam.
    pub protocol: String,
    /// The file ends early; only what came before the cut is here.
    pub truncated: bool,
    /// It has a list of content items.
    pub content: bool,
}

impl DoseReport {
    /// Whether the file is cut short. An X-ray dose report always has content,
    /// so one without any was cut before it.
    pub fn is_cut(&self, header: &DicomHeader) -> bool {
        self.truncated
            || !self.content && header.value(tags::SOP_CLASS_UID) == Some(XRAY_DOSE_REPORT)
    }

    /// Whether this report says anything about a dose-area product.
    pub fn has_dose(&self) -> bool {
        !self.doses.is_empty() || self.totals > 0 || self.unread
    }
}

pub fn is_structured_report(header: &DicomHeader) -> bool {
    header
        .value(tags::SOP_CLASS_UID)
        .is_some_and(|class| class.starts_with(REPORT_CLASSES))
        || header
            .value(tags::MODALITY)
            .is_some_and(|modality| modality.eq_ignore_ascii_case("SR"))
}

pub fn read_dose_report(path: &Path) -> Result<DoseReport, ReadError> {
    let mut collector = Collector::new();
    let truncated = read_data_set(path, &mut collector)?.truncated;
    if collector.too_deep {
        return Err(ReadError::Unreadable("nested too deeply".to_string()));
    }
    Ok(DoseReport {
        truncated,
        ..collector.finish()
    })
}

/// The most pairs of values that are compared for one exam. No real one comes
/// near it; a made-up one must not keep the program busy for minutes.
pub const MAX_PAIRS: usize = 250_000;

/// Add one report's doses to those of the study's other reports. A dose that
/// two reports state is one exposure (the same report sent again, or one sent
/// by two programs); one that a report states twice is two.
///
/// Returns false, leaving the report out, if that would take too many
/// comparisons.
pub fn add_report(all: &mut Vec<ReportDose>, doses: Vec<ReportDose>) -> bool {
    if all.len().saturating_mul(doses.len()) > MAX_PAIRS {
        return false;
    }
    let earlier = all.len();
    let mut counted = vec![false; earlier];
    for dose in doses {
        // Figures that are the same before figures that are equal but for rounding.
        let found = (0..2).find_map(|rank| {
            (0..earlier).find(|&i| !counted[i] && same_exposure(&all[i], &dose) == Some(rank))
        });
        let Some(i) = found else {
            all.push(dose);
            continue;
        };
        counted[i] = true;
        let kept = &mut all[i];
        if kept.started.is_none() || (clock(kept).is_none() && clock(&dose).is_some()) {
            kept.started = dose.started;
        }
        if kept.event.is_empty() {
            kept.event = dose.event;
        }
        if kept.protocol.is_empty() {
            kept.protocol = dose.protocol;
        }
        if dose.digits > kept.digits {
            (kept.value, kept.digits, kept.step) = (dose.value, dose.digits, dose.step);
        }
    }
    true
}

/// Whether two lines of different reports are of one exposure: 0 if nothing sets
/// them apart, 1 if their values differ by rounding only.
///
/// The identifier of the irradiation decides where both name one. Else the same
/// second with values equal but for rounding; with a start time missing, values
/// equal but for the arithmetic.
fn same_exposure(a: &ReportDose, b: &ReportDose) -> Option<u8> {
    if !a.event.is_empty() && !b.event.is_empty() {
        return (a.event == b.event).then_some(0);
    }
    if let (Some((day_a, _)), Some((day_b, _))) = (&a.started, &b.started)
        && day_a != day_b
    {
        return None;
    }
    let equal = (a.value - b.value).abs() <= 1e-9 * a.value.max(b.value);
    let (Some(at_a), Some(at_b)) = (clock(a), clock(b)) else {
        return equal.then_some(0);
    };
    // Where one says less than the second, they are compared as far as it says.
    let length = at_a.len().min(at_b.len());
    if at_a[..length] != at_b[..length] {
        None
    } else if equal {
        Some(0)
    } else {
        (length == 6 && matching::close(a.value, a.step, b.value, b.step)).then_some(1)
    }
}

/// The time of day, to the second at most. `None` for no time, and for the
/// zeros that stand for "unknown".
fn clock(dose: &ReportDose) -> Option<&str> {
    let (_, time) = dose.started.as_ref()?;
    let digits = time.bytes().take_while(u8::is_ascii_digit).count();
    let at = &time[..digits.min(6)];
    at.bytes().any(|b| matches!(b, b'1'..=b'9')).then_some(at)
}

/// A unit as `UNITS` writes it: in lower case, without spaces and carets, and
/// without the punctuation that may follow it, as in "Gy.m2)".
fn plain_unit(unit: &str) -> String {
    let unit: String = unit
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '^' | ' '))
        .map(|c| match c {
            '\u{b5}' | '\u{3bc}' => 'u',
            '²' => '2',
            '·' | '*' => '.',
            other => other,
        })
        .collect();
    unit.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '/')
        .to_string()
}

/// Whether the unit is one per time, as of a dose rate: "uGy.m2/s".
fn is_rate(unit: &str) -> bool {
    let unit = plain_unit(unit);
    unit.contains('/')
        || ["s-1", "min-1", "h-1"]
            .iter()
            .any(|per| unit.ends_with(per))
}

/// A number and its unit as a dose, if both make sense. The whole unit counts:
/// what only begins like a known one is another unit.
fn dose(number: &str, unit: &str) -> Option<ReportDose> {
    let unit = plain_unit(unit);
    let (_, size) = UNITS.iter().find(|(name, _)| *name == unit)?;
    let number = domain::decimal(number)?;
    let value = number.parse::<f64>().ok()? * size;
    let step = matching::last_place(&number) * size;
    let digits = number
        .split(['e', 'E'])
        .next()?
        .chars()
        .filter(char::is_ascii_digit)
        .skip_while(|c| *c == '0')
        .count()
        // A double holds no more, and formatting with a huge number panics.
        .min(17);
    (value.is_finite() && value >= 0.0).then_some(ReportDose {
        value,
        digits,
        step,
        started: None,
        event: String::new(),
        protocol: String::new(),
    })
}

/// What a piece of text states.
struct Words {
    /// The figures that a name introduces, each with whether it is a total.
    doses: Vec<(bool, ReportDose)>,
    /// It holds a figure of a dose-area product that could not be read.
    unread: bool,
}

/// The end of `text`: enough to hold the words before what follows it.
fn tail(text: &str) -> &str {
    let mut from = text.len().saturating_sub(60);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    &text[from..]
}

/// Read the figures of dose-area products from a text. A figure is read if a
/// name introduces it, or if only a comma or "and" parts it from one that does.
/// Any other figure with such a unit, unless it is a rate or a sum, means that
/// not all of the text was read.
fn read_words(text: &str) -> Words {
    struct Figure<'a> {
        start: usize,
        end: usize,
        number: &'a str,
        unit: &'a str,
        /// Nothing is left to do with it.
        done: bool,
    }
    let mut figures: Vec<Figure> = FIGURE
        .captures_iter(text)
        .filter_map(|found| {
            let (whole, number, unit) = (found.get(0)?, found.get(1)?, found.get(2)?);
            let after = &text[whole.end()..];
            let rate = PER_TIME.is_match(after);
            // "Gy.m2x" and "Gy.m2.K" are other units.
            let mut next = after.chars();
            let (first, second) = (next.next(), next.next());
            let other = first.is_some_and(char::is_alphanumeric)
                || (first == Some('.') && second.is_some_and(char::is_alphabetic));
            (rate || !other).then_some(Figure {
                start: whole.start(),
                end: whole.end(),
                number: number.as_str(),
                unit: unit.as_str(),
                done: rate,
            })
        })
        .collect();
    let mut doses = Vec::new();
    let mut free = 0;
    for name in NAME.find_iter(text) {
        let mut i = free + figures[free..].partition_point(|figure| figure.start < name.end());
        let Some(first) = figures.get(i) else {
            break;
        };
        let gap = &text[name.end()..first.start];
        if gap.len() > MAX_GAP || gap.contains(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let before = tail(&text[..name.start()]);
        let ends = |c: char| ".;,:!?\n\r".contains(c) || c.is_ascii_digit();
        let sentence = before.rsplit(ends).next().unwrap_or(before);
        let total = SUM_BEFORE.is_match(before) || names_a_total(sentence) || names_a_total(gap);
        loop {
            let figure = &mut figures[i];
            if !figure.done
                && let Some(dose) = dose(figure.number, figure.unit)
            {
                doses.push((total, dose));
                figure.done = true;
            }
            let end = figure.end;
            match figures.get(i + 1) {
                Some(next) if AND.is_match(&text[end..next.start]) => i += 1,
                _ => break,
            }
        }
        free = i + 1;
    }
    // A sum said without the name is still known for one.
    let unread = figures
        .iter()
        .any(|figure| !figure.done && !SUM_BEFORE.is_match(tail(&text[..figure.start])))
        || (figures.is_empty() && gives_a_figure(text));
    Words { doses, unread }
}

/// Words of a name that say its figure is a sum, not one exposure.
const TOTAL_WORDS: [&str; 11] = [
    "total",
    "totale",
    "cumulative",
    "cumulativo",
    "cumulativa",
    "complessivo",
    "complessiva",
    "accumulated",
    "study",
    "exam",
    "examination",
];

/// Whether a concept's name is one of a dose-area product.
fn names_a_dap(name: &str) -> bool {
    const NAMES: [&str; 4] = [
        "dose area product",
        "kerma area product",
        "prodotto dose area",
        "prodotto kerma area",
    ];
    let name = name.to_lowercase().replace('-', " ");
    NAMES.iter().any(|known| name.contains(known))
        || name
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word == "dap" || word == "kap")
}

/// Whether a concept's name says that its figures are sums.
fn names_a_total(name: &str) -> bool {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    words
        .iter()
        .any(|word| TOTAL_WORDS.contains(&word.as_str()))
        || words
            .windows(2)
            .any(|pair| pair[0] == "all" && pair[1] == "exposures")
}

/// Whether text names a dose-area product and then gives a figure.
fn gives_a_figure(text: &str) -> bool {
    text.to_lowercase()
        .split_once("dose area product")
        .is_some_and(|(_, after)| after.chars().any(|c| c.is_ascii_digit()))
}

/// A `DT` value, without its time zone.
pub(crate) fn moment(value: &str) -> Option<Moment> {
    let local = value.split(['+', '-']).next()?;
    // Longer than `YYYYMMDDHHMMSS.FFFFFF` is no date and time.
    if local.len() > 21 {
        return None;
    }
    let date = local.get(..8)?;
    date.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| (date.to_string(), trimmed(&local[8..])))
}

/// A time of day without the zeros that a fraction of a second ends in.
pub(crate) fn trimmed(time: &str) -> String {
    match time.split_once('.') {
        Some(_) => time.trim_end_matches('0').trim_end_matches('.').to_string(),
        None => time.to_string(),
    }
}

/// One content item of the report's tree.
#[derive(Default)]
struct Item {
    /// Its concept name.
    code: String,
    meaning: String,
    number: String,
    unit: String,
    datetime: String,
    text: String,
    uid: String,
    /// The DateTime Started of one of its children.
    started: Option<Moment>,
    /// The Irradiation Event UID of one of its children.
    event: String,
    /// The Acquisition Protocol of one of its children.
    protocol: String,
    /// Figures stated here or below, each with whether it is a total.
    found: Vec<(bool, ReportDose)>,
    /// An exposure's value here or below is not understood.
    unread: bool,
}

/// Walks the content tree of a report.
struct Collector {
    /// Open sequences, outermost first.
    sequences: Vec<Tag>,
    /// Open content items; the first is the document itself.
    items: Vec<Item>,
    /// The tag whose value comes next.
    pending: Option<Tag>,
    /// Text that mentions a dose, for reports that only say it in words.
    texts: Vec<String>,
    report: DoseReport,
    any_value: bool,
    too_deep: bool,
}

impl Collector {
    fn new() -> Self {
        Collector {
            sequences: Vec::new(),
            items: vec![Item::default()],
            pending: None,
            texts: Vec::new(),
            report: DoseReport::default(),
            any_value: false,
            too_deep: false,
        }
    }

    fn value(&mut self, tag: Tag, value: &PrimitiveValue) {
        let text = match value {
            PrimitiveValue::Str(_) | PrimitiveValue::Strs(_) => value.to_str(),
            // Stored as `UN` by software that does not know the tag.
            PrimitiveValue::U8(bytes) if TREE_TAGS.contains(&tag) => {
                unknown_text(bytes, MAX_REPORT_TEXT)
            }
            _ => return,
        };
        let full = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        // A damaged or hostile text of millions of characters is not read whole;
        // if it speaks of a dose-area product, what it says is lost.
        let text = cut(full, MAX_REPORT_TEXT);
        self.report.unread |= text.len() < full.len() && names_a_dap(text);
        self.any_value = true;
        let may_state_a_dose =
            || text.to_ascii_lowercase().contains("dose") || FIGURE.is_match(text);
        if self.texts.len() < MAX_TEXTS && may_state_a_dose() {
            self.texts.push(text.to_string());
        }

        let mut outwards = self.sequences.iter().rev().copied();
        let (inner, outer) = (outwards.next(), outwards.next());
        let Some(item) = self.items.last_mut() else {
            return;
        };
        // Whether the innermost sequence belongs to a content item itself.
        let own = matches!(outer, None | Some(tags::CONTENT_SEQUENCE));
        let field = match (inner, tag) {
            (None | Some(tags::CONTENT_SEQUENCE), tags::DATE_TIME) => &mut item.datetime,
            (None | Some(tags::CONTENT_SEQUENCE), tags::TEXT_VALUE) => &mut item.text,
            (None | Some(tags::CONTENT_SEQUENCE), tags::UID) => &mut item.uid,
            (Some(tags::CONCEPT_NAME_CODE_SEQUENCE), tags::CODE_VALUE) if own => &mut item.code,
            (Some(tags::CONCEPT_NAME_CODE_SEQUENCE), tags::CODE_MEANING) if own => {
                &mut item.meaning
            }
            (Some(tags::MEASURED_VALUE_SEQUENCE), tags::NUMERIC_VALUE) => &mut item.number,
            (Some(tags::MEASUREMENT_UNITS_CODE_SEQUENCE), tags::CODE_VALUE)
                if outer == Some(tags::MEASURED_VALUE_SEQUENCE) =>
            {
                &mut item.unit
            }
            _ => return,
        };
        *field = text.to_string();
    }

    /// Take what the innermost content item says and hand it to its parent.
    fn close_item(&mut self) {
        if self.items.len() < 2 {
            return;
        }
        let Some(mut item) = self.items.pop() else {
            return;
        };
        let Some(parent) = self.items.last_mut() else {
            return;
        };
        let meaning = item.meaning.to_lowercase();
        let named = item.code == CODE_DOSE || item.code == CODE_TOTAL || names_a_dap(&meaning);
        let total = item.code == CODE_TOTAL || names_a_total(&meaning);
        if !item.number.is_empty() {
            // The unit alone says what a number is, whatever it is called. A
            // rate is no dose.
            if !is_rate(&item.unit) {
                let stated = dose(&item.number, &item.unit);
                item.unread |= named && !total && stated.is_none();
                item.found.extend(stated.map(|dose| (total, dose)));
            }
        } else if named && !item.text.is_empty() {
            let words = read_words(&format!("dose area product {}", item.text));
            let figure = item.text.chars().any(|c| c.is_ascii_digit());
            item.unread |= !total && (words.unread || figure && words.doses.is_empty());
            let stated = words.doses.into_iter();
            item.found
                .extend(stated.map(|(sum, dose)| (total || sum, dose)));
        } else if item.code == CODE_STARTED || meaning == "datetime started" {
            parent.started = moment(&item.datetime);
        } else if item.code == CODE_EVENT || meaning == "irradiation event uid" {
            if item.uid.len() <= MAX_EVENT {
                parent.event = std::mem::take(&mut item.uid);
            }
        } else if item.code == CODE_PROTOCOL || meaning == "acquisition protocol" {
            parent.protocol = cut(&item.text, MAX_TEXT).to_string();
            if self.report.protocol.is_empty() {
                self.report.protocol.clone_from(&parent.protocol);
            }
        }
        // The container of accumulated data holds nothing but sums, whatever
        // they are called; one that cannot be read loses no exposure.
        if item.code == CODE_ACCUMULATED || meaning.contains("accumulated") {
            for (total, _) in &mut item.found {
                *total = true;
            }
            item.unread = false;
        }
        parent.unread |= item.unread;
        if let Some(started) = &item.started {
            for (_, dose) in &mut item.found {
                dose.started.get_or_insert_with(|| started.clone());
            }
        }
        if !item.event.is_empty() {
            for (_, dose) in &mut item.found {
                if dose.event.is_empty() {
                    dose.event.clone_from(&item.event);
                }
            }
        }
        if !item.protocol.is_empty() {
            for (_, dose) in &mut item.found {
                if dose.protocol.is_empty() {
                    dose.protocol.clone_from(&item.protocol);
                }
            }
        }
        if parent.found.len() < MAX_DOSES {
            parent.found.append(&mut item.found);
        }
    }

    fn finish(mut self) -> DoseReport {
        // A file that ends early leaves items open.
        while self.items.len() > 1 {
            self.close_item();
        }
        let root = self.items.pop().unwrap_or_default();
        self.report.unread |= root.unread;
        let mut stated = root.found;
        if stated.is_empty() && !self.report.unread {
            for text in &self.texts {
                let words = read_words(text);
                stated.extend(words.doses);
                self.report.unread |= words.unread;
            }
        }
        for (total, dose) in stated.into_iter().take(MAX_DOSES) {
            if total {
                self.report.totals += 1;
            } else {
                self.report.doses.push(dose);
            }
        }
        self.report
    }
}

impl Visitor for Collector {
    fn token(&mut self, token: DataToken) -> bool {
        match token {
            // Nothing a report says comes after here, and it may be large.
            DataToken::ElementHeader(element) if element.tag.group() >= 0x7FE0 => return false,
            DataToken::ElementHeader(element) => self.pending = Some(element.tag),
            DataToken::SequenceStart { tag, .. } => {
                if self.sequences.len() >= MAX_DEPTH {
                    self.too_deep = true;
                    return false;
                }
                self.report.content |= self.sequences.is_empty() && tag == tags::CONTENT_SEQUENCE;
                self.sequences.push(tag);
                self.pending = None;
            }
            DataToken::SequenceEnd => {
                self.sequences.pop();
            }
            DataToken::ItemStart { .. } => {
                if self.sequences.last() == Some(&tags::CONTENT_SEQUENCE) {
                    self.items.push(Item::default());
                }
            }
            DataToken::ItemEnd => {
                if self.sequences.last() == Some(&tags::CONTENT_SEQUENCE) {
                    self.close_item();
                }
            }
            DataToken::PrimitiveValue(value) => {
                if let Some(tag) = self.pending.take() {
                    self.value(tag, &value);
                }
            }
            DataToken::PixelSequenceStart => return false,
            _ => {}
        }
        true
    }

    fn has_values(&self) -> bool {
        self.any_value
    }

    fn needs(&self, header: &DataElementHeader) -> bool {
        // Any text may state a dose; what is binary states none, unless it is
        // one of the tree's elements stored as `UN`.
        !matches!(
            header.vr,
            VR::OB | VR::OW | VR::OF | VR::OD | VR::OL | VR::OV | VR::UN
        ) || TREE_TAGS.contains(&header.tag)
            || header.tag == tags::SPECIFIC_CHARACTER_SET
    }

    fn reset(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matching::{Pictured, Source};

    /// `matching::listing` for images of which only value and time are known,
    /// once the unit has been chosen.
    fn listing(images: &[(f64, (&str, &str))], report: &[ReportDose]) -> Vec<Source> {
        let images: Vec<Pictured> = images
            .iter()
            .map(|&(value, taken)| Pictured {
                value,
                step: 0.0,
                taken,
                event: "",
            })
            .collect();
        matching::listing(&images, report, true)
    }

    fn gym2(value: f64, started: Option<&str>) -> ReportDose {
        ReportDose {
            value,
            digits: 3,
            step: value / 100.0,
            started: started.map(|time| ("20240101".to_string(), time.to_string())),
            event: String::new(),
            protocol: String::new(),
        }
    }

    #[test]
    fn units_and_written_digits() {
        for (number, unit, value, digits) in [
            ("8.2e-06", "Gy.m2", 8.2e-6, 2),
            ("0.0000082", "Gy.m2", 8.2e-6, 2),
            ("9.40e-06", "Gy·m²", 9.4e-6, 3),
            ("0,82", "dGy.cm2", 8.2e-6, 2),
            (".82", "dGy.cm2", 8.2e-6, 2),
            ("82", "mGy.cm2", 8.2e-6, 2),
            ("8.2", "uGy.m2", 8.2e-6, 2),
            ("8.2", "µGy·m²", 8.2e-6, 2),
            ("0.0082", "mGy.m2", 8.2e-6, 2),
            ("0.082", "Gy.cm2", 8.2e-6, 2),
        ] {
            let stated = dose(number, unit).unwrap_or_else(|| panic!("{number} {unit}"));
            assert!((stated.value - value).abs() < 1e-12, "{number} {unit}");
            assert_eq!(stated.digits, digits, "{number} {unit}");
        }
        for (number, unit) in [
            ("1", "mGy"),
            ("1", ""),
            ("x", "Gy.m2"),
            ("-1", "Gy.m2"),
            ("inf", "Gy.m2"),
            ("nan", "Gy.m2"),
        ] {
            assert_eq!(dose(number, unit), None, "{number} {unit}");
        }
    }

    #[test]
    fn figures_in_words() {
        let text = "Dose Area Product: 8.2e-06 Gy.m2\r\nDose Area Product Total: 1.6e-05 Gy.m2\n\
                    Total Dose Area Product = 0,5 dGy.cm2; dose area product 3 mGy";
        let found: Vec<_> = read_words(text)
            .doses
            .into_iter()
            .map(|(total, dose)| (total, format!("{:.2e}", dose.value)))
            .collect();
        assert_eq!(
            found,
            [
                (false, "8.20e-6".to_string()),
                (true, "1.60e-5".to_string()),
                (true, "5.00e-6".to_string()),
            ]
        );
        let short = read_words("DOSE AREA PRODUCT .82 dGy.cm2");
        let (_, short) = &short.doses[0];
        assert!((short.value - 8.2e-6).abs() < 1e-12);
    }

    #[test]
    fn a_report_dose_stands_for_one_image_at_most() {
        let none = ("", "");
        let images = [(8.213e-6, none), (8.213e-6, none), (9.4e-6, none)];
        // Twice the same dose: two of the two images, nothing added.
        let report = [gym2(8.2e-6, None), gym2(8.2e-6, None)];
        assert_eq!(listing(&images, &report).len(), 3);
        // Three times: one exposure was not saved.
        let report = [gym2(8.2e-6, None), gym2(8.2e-6, None), gym2(8.2e-6, None)];
        let listed = listing(&images, &report);
        assert_eq!(listed.len(), 4);
        assert_eq!(listed[3], Source::Report(2));
        // Close but not the same is another exposure.
        let report = [gym2(8.4e-6, None)];
        assert_eq!(listing(&images, &report)[3], Source::Report(0));
        // Written with two digits, it still finds its image.
        let coarse = ReportDose {
            digits: 2,
            ..gym2(1.1e-5, None)
        };
        assert_eq!(listing(&[(1.14e-5, none)], &[coarse]), [Source::Image(0)]);
        // "1.4" twice and "1.45" once, images of 1.40 and 1.447: the dose with
        // no image is a "1.4".
        let coarse = ReportDose {
            digits: 2,
            ..gym2(1.4e-5, None)
        };
        let report = [coarse.clone(), coarse, gym2(1.45e-5, None)];
        let images = [(1.4e-5, none), (1.4471e-5, none)];
        assert_eq!(
            listing(&images, &report),
            [Source::Image(0), Source::Image(1), Source::Report(1)]
        );
    }

    #[test]
    fn a_dose_without_an_image_takes_its_place_in_time() {
        let images = [
            (1e-5, ("20240101", "100000")),
            (3e-5, ("20240101", "100200")),
        ];
        let report = [
            gym2(4e-5, Some("100300")),
            gym2(2e-5, Some("100100")),
            gym2(5e-6, Some("095900")),
            gym2(6e-6, None),
        ];
        use Source::{Image, Report};
        assert_eq!(
            listing(&images, &report),
            [
                Report(2),
                Image(0),
                Report(1),
                Image(1),
                Report(0),
                Report(3)
            ]
        );
        // With no times on the images, the report's extras go to the end.
        let images = [(1e-5, ("", ""))];
        assert_eq!(listing(&images, &report[1..2]), [Image(0), Report(0)]);
    }

    #[test]
    fn a_report_sent_twice_adds_nothing() {
        let first = vec![gym2(1e-5, None), gym2(1e-5, None)];
        let mut all = Vec::new();
        add_report(&mut all, first.clone());
        add_report(&mut all, first.clone());
        assert_eq!(all.len(), 2);
        // A later one with one more.
        let mut later = first;
        later.push(gym2(2e-5, None));
        add_report(&mut all, later);
        assert_eq!(all.len(), 3);
    }
}
