//! Localization with two independent languages.
//!
//! [`UiLang`] drives every string the program shows (GUI and CLI messages).
//! [`ExcelLang`] drives the workbook contents. They are distinct types, so
//! passing one where the other is expected does not compile.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::domain::{DapChoice, DapUnit};
use crate::scan::AutoUnits;
use crate::scan::FromReports;

/// A supported language. Italian is the default everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    It,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::It => "it",
            Lang::En => "en",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "it" => Some(Lang::It),
            "en" => Some(Lang::En),
            _ => None,
        }
    }
}

/// Language of the program interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiLang(pub Lang);

/// Language of the exported workbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExcelLang(pub Lang);

/// Fixed labels written into the workbook.
pub struct ExcelText {
    pub sheet_archive: &'static str,
    pub sheet_summary: &'static str,
    pub sheet_daily: &'static str,
    pub title_archive: &'static str,
    pub group_age: &'static str,
    pub group_dose: &'static str,
    pub col_date: &'static str,
    pub col_type: &'static str,
    pub summary_title: &'static str,
    pub daily_title: &'static str,
    /// Titles of the second table of each summary, which counts images.
    pub images_title: &'static str,
    pub daily_images_title: &'static str,
    /// An exam that nothing names.
    pub no_type: &'static str,
    pub total: &'static str,
    pub sheet_notes: &'static str,
    pub notes_title: &'static str,
    pub note_not_medical: &'static str,
    pub note_unit_dgycm2: &'static str,
    pub note_unit_gym2: &'static str,
    pub note_values: &'static str,
    pub note_images: &'static str,
    pub note_entrance: &'static str,
}

const EXCEL_IT: ExcelText = ExcelText {
    sheet_archive: "Archivio Esami RX",
    sheet_summary: "Riepilogo Mensile",
    sheet_daily: "Riepilogo Giornaliero",
    title_archive: "ARCHIVIO ESAMI RX",
    group_age: "ETA'",
    group_dose: "DOSE DAP (vedi Note)",
    col_date: "DATA ESAME",
    col_type: "TIPO ESAME",
    summary_title: "RIEPILOGO MENSILE ESAMI",
    daily_title: "RIEPILOGO GIORNALIERO ESAMI",
    images_title: "RIEPILOGO MENSILE IMMAGINI",
    daily_images_title: "RIEPILOGO GIORNALIERO IMMAGINI",
    no_type: "(senza tipo)",
    total: "TOTALE",
    sheet_notes: "Note",
    notes_title: "NOTE: LEGGERE PRIMA DI USARE I DATI",
    note_not_medical: "Questo programma non è un dispositivo medico e non è approvato per diagnosi, trattamenti o decisioni cliniche. Prima di usare un valore, controllarlo sulla console dell'apparecchio.",
    note_unit_dgycm2: "Dose: il prodotto dose-area del tag DICOM (0018,115E) è stato letto in dGy·cm², come previsto dallo standard, e convertito in Gy·m² (× 0,00001). Se l'apparecchio scrive già in Gy·m², i valori di questo file sono 100 000 volte troppo bassi: esportare di nuovo scegliendo Gy·m².",
    note_unit_gym2: "Dose: il prodotto dose-area del tag DICOM (0018,115E) è stato letto come già espresso in Gy·m², senza conversione, per scelta di chi ha esportato. Lo standard DICOM prevede dGy·cm²: se l'apparecchio segue lo standard, i valori di questo file sono 100 000 volte troppo alti.",
    note_values: "Ogni riga riporta un DAP per ogni immagine che ne contiene uno, nell'ordine in cui le immagini sono state acquisite. I valori non vengono sommati. La stessa esposizione salvata due volte compare una sola volta. Compaiono anche i valori presenti solo nel report di dose dell'apparecchio, senza immagine salvata. I totali per esame indicati nel report non sono riportati. Gli esami diversi di una stessa visita, per esempio due proiezioni, hanno una riga ciascuno; se i file non dicono quale valore sia di quale, restano su una sola riga.",
    note_images: "Numero di immagini (seconda tabella dei riepiloghi): si conta ogni scatto, sia quelli di cui è salvata l'immagine, con o senza DAP, sia quelli che risultano solo dal report di dose. La stessa immagine salvata due volte conta una sola volta.",
    note_entrance: "La dose di ingresso (Entrance Dose) non è un prodotto dose-area e non è riportata.",
};

const EXCEL_EN: ExcelText = ExcelText {
    sheet_archive: "X-Ray Exam Archive",
    sheet_summary: "Monthly Summary",
    sheet_daily: "Daily Summary",
    title_archive: "X-RAY EXAM ARCHIVE",
    group_age: "AGE",
    group_dose: "DAP DOSE (see Notes)",
    col_date: "EXAM DATE",
    col_type: "EXAM TYPE",
    summary_title: "MONTHLY EXAM SUMMARY",
    daily_title: "DAILY EXAM SUMMARY",
    images_title: "MONTHLY IMAGE SUMMARY",
    daily_images_title: "DAILY IMAGE SUMMARY",
    no_type: "(no type)",
    total: "TOTAL",
    sheet_notes: "Notes",
    notes_title: "NOTES: READ BEFORE USING THE DATA",
    note_not_medical: "This program is not a medical device and is not approved for diagnosis, treatment or clinical decisions. Check a value on the device console before using it.",
    note_unit_dgycm2: "Dose: the dose-area product in DICOM tag (0018,115E) was read as dGy·cm², as the standard defines it, and converted to Gy·m² (× 0.00001). If your device already writes Gy·m², the values in this file are 100,000 times too low: export again with Gy·m² selected.",
    note_unit_gym2: "Dose: the dose-area product in DICOM tag (0018,115E) was read as already being in Gy·m², with no conversion, as chosen by whoever exported. The DICOM standard defines dGy·cm²: if your device follows it, the values in this file are 100,000 times too high.",
    note_values: "Each row shows one DAP for every image that has one, in the order the images were taken. The values are not added up. One exposure stored twice is listed once. Values that only the device's dose report has, with no saved image, are listed too. The exam totals a report states are not. The different exams of one visit, such as two projections, have a row each; where the files do not tell which value is whose, they stay on one row.",
    note_images: "Number of images (second table of each summary): every shot is counted, those whose picture is saved, with or without a DAP value, and those only the dose report lists. One picture saved twice counts once.",
    note_entrance: "An entrance dose is not a dose-area product and is not reported.",
};

impl ExcelLang {
    pub fn text(self) -> &'static ExcelText {
        match self.0 {
            Lang::It => &EXCEL_IT,
            Lang::En => &EXCEL_EN,
        }
    }

    /// Starts the notes of a workbook that does not hold every study.
    pub fn note_filtered(self, kept: usize, found: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "ESPORTAZIONE FILTRATA: questo file contiene solo {kept} dei {found} esami trovati."
            ),
            Lang::En => {
                format!("FILTERED EXPORT: this file holds only {kept} of the {found} exams found.")
            }
        }
    }

    pub fn note_filtered_years(self, years: &str) -> String {
        match self.0 {
            Lang::It => format!("Anni: {years}."),
            Lang::En => format!("Years: {years}."),
        }
    }

    /// Ends of the date range as people read them; at least one is given.
    pub fn note_filtered_dates(self, from: Option<&str>, to: Option<&str>) -> String {
        match (self.0, from, to) {
            (Lang::It, Some(from), Some(to)) => format!("Periodo: da {from} a {to}."),
            (Lang::It, Some(from), None) => format!("Periodo: da {from} in poi."),
            (Lang::It, None, Some(to)) => format!("Periodo: fino a {to}."),
            (Lang::En, Some(from), Some(to)) => format!("Dates: from {from} to {to}."),
            (Lang::En, Some(from), None) => format!("Dates: from {from} on."),
            (Lang::En, None, Some(to)) => format!("Dates: up to {to}."),
            (_, None, None) => String::new(),
        }
    }

    pub fn note_filtered_undated(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!("Esclusi perché la data non è leggibile: {n}."),
            Lang::En => format!("Left out because their date cannot be read: {n}."),
        }
    }

    /// The exam types chosen for a filtered workbook.
    pub fn note_filtered_types(self, names: &str) -> String {
        match self.0 {
            Lang::It => format!("Solo questi tipi di esame: {names}."),
            Lang::En => format!("Only these exam types: {names}."),
        }
    }

    /// Exams that the image count cannot include.
    pub fn note_no_image_count(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: esami di cui non si conosce il numero di immagini (solo un report di dose senza i singoli scatti), non contati nella tabella delle immagini: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: exams whose number of images is unknown (only a dose report that does not list the single shots), left out of the image table: {studies} ({named})."
            ),
        }
    }

    /// Says that `studies` have more values than the `shown` in the sheet.
    pub fn note_first_values(self, shown: usize, studies: usize) -> String {
        match (self.0, shown) {
            (Lang::It, 1) => format!(
                "DOSI NON MOSTRATE: di ogni esame è riportato solo il primo valore DAP. Esami che ne hanno altri: {studies}."
            ),
            (Lang::It, _) => format!(
                "DOSI NON MOSTRATE: di ogni esame sono riportati solo i primi {shown} valori DAP. Esami che ne hanno altri: {studies}."
            ),
            (Lang::En, 1) => format!(
                "DOSES LEFT OUT: only the first DAP value of each exam is shown. Exams with more: {studies}."
            ),
            (Lang::En, _) => format!(
                "DOSES LEFT OUT: only the first {shown} DAP values of each exam are shown. Exams with more: {studies}."
            ),
        }
    }

    pub fn note_from_reports(self, values: usize, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Valori presi dai report di dose, senza immagine salvata: {values} (esami: {studies})."
            ),
            Lang::En => format!(
                "Values taken from dose reports, with no saved image: {values} (exams: {studies})."
            ),
        }
    }

    /// Which unit automatic mode read the images' values in, and on what
    /// grounds.
    pub fn note_unit_auto(self, units: &AutoUnits) -> String {
        if units.dgycm2 + units.gym2 == 0 {
            return match self.0 {
                Lang::It => {
                    "Dose: nessuna immagine di questi esami riporta un DAP diverso da zero (tag 0018,115E)."
                }
                Lang::En => {
                    "Dose: no image of these exams holds a DAP other than zero (tag 0018,115E)."
                }
            }
            .to_string();
        }
        let listed = |parts: &[(usize, &str, &str)]| {
            parts
                .iter()
                .filter(|(n, _, _)| *n > 0)
                .map(|(n, it, en)| match self.0 {
                    Lang::It => format!("{it}: {n}"),
                    Lang::En => format!("{en}: {n}"),
                })
                .collect::<Vec<_>>()
                .join("; ")
        };
        let read = listed(&[
            (
                units.dgycm2,
                "letti in dGy·cm² (standard DICOM)",
                "read as dGy·cm² (the DICOM standard)",
            ),
            (
                units.gym2,
                "letti come già in Gy·m²",
                "read as already in Gy·m²",
            ),
        ]);
        let why = listed(&[
            (
                units.by_report,
                "dal report di dose dell'esame",
                "by the exam's own dose report",
            ),
            (
                units.by_device,
                "dai report di altri esami dello stesso apparecchio",
                "by the reports of other exams from the same device",
            ),
            (
                units.by_size,
                "dalla sola grandezza dei numeri",
                "by the size of the numbers alone",
            ),
            (
                units.by_standard,
                "senza alcuna conferma, dallo standard DICOM",
                "with nothing to confirm it, by the DICOM standard",
            ),
        ]);
        match self.0 {
            Lang::It => format!(
                "Dose: l'unità del tag DICOM (0018,115E) è stata scelta automaticamente, esame per esame; tutti i valori sono scritti in Gy·m². Esami {read}. Come è stata scelta: {why}."
            ),
            Lang::En => format!(
                "Dose: the unit of DICOM tag (0018,115E) was chosen automatically, exam by exam; every value is written in Gy·m². Exams {read}. How it was chosen: {why}."
            ),
        }
    }

    /// `named` tells which exams they are.
    pub fn note_unit_uncertain(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: per alcuni esami l'unità non è certa: report di dose di altri esami, dello stesso apparecchio o di uno che i file non identificano, mostrano l'altra unità. Sono letti secondo lo standard DICOM (dGy·cm²) e le dosi prese dalle immagini sono evidenziate. Controllarle. Esami: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: the unit of some exams is not certain: dose reports of other exams, from the same device or from one the files do not name, show the other unit. They are read by the DICOM standard (dGy·cm²) and the doses taken from their images are highlighted. Check them. Exams: {studies} ({named})."
            ),
        }
    }

    pub fn note_size_guess(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: per alcuni esami l'unità Gy·m² è stata dedotta solo dalla grandezza dei numeri, troppo piccoli per essere dGy·cm², senza alcun report di dose che la confermi. Controllarne almeno uno sulla console. Esami: {studies}."
            ),
            Lang::En => format!(
                "ATTENTION: for some exams the unit Gy·m² was inferred from the size of the numbers alone, too small to be dGy·cm², with no dose report to confirm it. Check at least one on the console. Exams: {studies}."
            ),
        }
    }

    /// `named` tells which exams they are.
    pub fn note_report_disagrees(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: il report di dose di alcuni esami non corrisponde a nessuna delle loro immagini salvate. Controllarli sulla console, anche per il numero di immagini. Esami: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: the dose report of some exams matches none of their saved images. Check them on the console, their number of images too. Exams: {studies} ({named})."
            ),
        }
    }

    /// `times` is the factor, `high` whether the values read are above it.
    pub fn note_device_factor(self, times: u64, high: bool, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => {
                let which = if high { "alti" } else { "bassi" };
                format!(
                    "ATTENZIONE: i valori sulle immagini di un apparecchio e quelli dei suoi report di dose differiscono di un fattore {times} ovunque si possano confrontare. L'apparecchio può scrivere un'unità diversa da quella letta qui: i valori di questi esami possono essere {times} volte troppo {which}. Controllarli sulla console. Esami: {studies} ({named})."
                )
            }
            Lang::En => {
                let which = if high { "high" } else { "low" };
                format!(
                    "ATTENTION: the values on a device's pictures and in its dose reports differ by a factor of {times} wherever they can be compared. The device may write another unit than the one read here: the values of these exams may be {times} times too {which}. Check them on the console. Exams: {studies} ({named})."
                )
            }
        }
    }

    /// `rows` lists the groups of rows that hold one another's shots.
    pub fn note_shared_shots(self, rows: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: alcune righe contengono lo stesso scatto (stesso identificativo, oppure stesso istante e stesso valore). Un esame salvato due volte, o un report archiviato sotto un altro studio, conta due volte dose e immagini: controllare. Righe: {rows}."
            ),
            Lang::En => format!(
                "ATTENTION: some rows hold the same shot (by its identifier, or by its exact time and value). An exam saved twice, or a report filed under another study, counts its dose and images twice: check them. Rows: {rows}."
            ),
        }
    }

    /// `named` tells which exams they are.
    pub fn note_contradictory(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: in alcuni esami i file indicano date o fasce d'età diverse, quindi qualcuno è sbagliato. È usata la data, o la fascia, indicata dalla maggior parte delle radiografie. Controllarli: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: the files of some exams give different dates or age groups, so some of them are wrong. The date or group that most radiographs give is used. Check them: {studies} ({named})."
            ),
        }
    }

    /// `named` tells which exams they are.
    pub fn note_report_conflict(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: in alcuni esami le immagini e il report di dose non concordano: la stessa esposizione ha due valori diversi, può essere elencata due volte, oppure una schermata riporta più dose di quanta ne sommino gli scatti del report. Controllarli. Esami: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: in some exams the pictures and the dose report do not agree: one exposure has two different values, may be listed twice, or a screenshot states more dose than the report's shots add up to. Check them. Exams: {studies} ({named})."
            ),
        }
    }

    /// `named` tells which exams they are.
    pub fn note_equal_doses(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: in alcuni esami ci sono dosi uguali che nulla distingue: possono essere due esposizioni o la stessa salvata due volte. Sono elencate entrambe. Esami: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: some exams have equal doses that nothing tells apart: they may be two exposures or one saved twice. Both are listed. Exams: {studies} ({named})."
            ),
        }
    }

    /// `named` tells which exams they are.
    pub fn note_mixed_names(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: in alcuni esami le immagini descrivono cose diverse (per esempio torace e ginocchio), quindi un solo tipo non le descrive tutte. L'esame prende il nome dalla prima immagine: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: in some exams the pictures are described as different things (such as a chest and a knee), so one type cannot describe them all. The exam is named after the earliest picture: {studies} ({named})."
            ),
        }
    }

    pub fn note_other_procedure_reports(self, reports: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "Report di dose in tutta la cartella di studi con immagini TC, RM, ecografiche o di medicina nucleare e senza radiografie, non inclusi: {reports}."
            ),
            Lang::En => format!(
                "Dose reports in the whole folder of studies with CT, MR, ultrasound or nuclear medicine images and no radiograph, not included: {reports}."
            ),
        }
    }

    pub fn note_no_daily_sheet(self, names: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: riepilogo giornaliero non creato: un foglio non può avere una colonna per ciascuno dei {names} nomi di esame."
            ),
            Lang::En => format!(
                "ATTENTION: no daily summary: a sheet cannot hold a column for each of {names} exam names."
            ),
        }
    }

    pub fn note_no_date(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: esami senza data d'esame in tutta la cartella, non inclusi: {studies}."
            ),
            Lang::En => format!(
                "ATTENTION: exams without an exam date in the whole folder, left out: {studies}."
            ),
        }
    }

    pub fn note_no_uid(self, files: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: file senza identificativo dello studio (StudyInstanceUID) in tutta la cartella, raggruppati per serie oppure per cartella, data e produttore: {files}. Controllare che ogni riga sia un solo esame."
            ),
            Lang::En => format!(
                "ATTENTION: files without a study identifier (StudyInstanceUID) in the whole folder, grouped by series, or else by folder, date and manufacturer: {files}. Check that each row is one exam."
            ),
        }
    }

    pub fn note_no_dose(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: esami senza alcun valore DAP registrato (assente, zero o discordante), da controllare sulla console: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: exams with no recorded DAP value (missing, zero or contradictory), to be checked on the console: {studies} ({named})."
            ),
        }
    }

    /// `named` tells which exams they are.
    pub fn note_missing_doses(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: esami con meno valori DAP delle immagini acquisite, perché manca il valore di qualche immagine, da controllare sulla console: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: exams with fewer DAP values than images taken, because the value of some image is missing, to be checked on the console: {studies} ({named})."
            ),
        }
    }

    pub fn note_nested_dose(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: esami con un valore preso da un elenco interno al file, perché il campo consueto era vuoto o zero. Controllarli sulla console: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: exams with a value taken from a list inside the file, because the usual field was empty or zero. Check them on the console: {studies} ({named})."
            ),
        }
    }

    pub fn note_other_with_dose(self, files: u64, dates: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: file in tutta la cartella che non sono immagini radiografiche ma contengono un DAP, non inclusi: {files} (date: {dates})."
            ),
            Lang::En => format!(
                "ATTENTION: files in the whole folder that are not X-ray images but carry a DAP, not included: {files} (dates: {dates})."
            ),
        }
    }

    pub fn note_unreadable_files(self, n: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: file illeggibili (vuoti, bloccati, corrotti o non supportati) in tutta la cartella, non inclusi: {n}."
            ),
            Lang::En => format!(
                "ATTENTION: unreadable files (empty, locked, corrupt or unsupported) in the whole folder, left out: {n}."
            ),
        }
    }

    pub fn note_unreadable_dirs(self, n: u64) -> String {
        match self.0 {
            Lang::It => {
                format!(
                    "ATTENZIONE: cartelle non leggibili (permessi?) in tutta la cartella, non incluse: {n}."
                )
            }
            Lang::En => {
                format!(
                    "ATTENTION: folders that could not be read (permissions?) in the whole folder, left out: {n}."
                )
            }
        }
    }

    pub fn note_links(self, n: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: collegamenti in tutta la cartella che portano fuori da essa o a nulla, non seguiti: {n}. Gli esami che stanno oltre mancano."
            ),
            Lang::En => format!(
                "ATTENTION: links in the whole folder that lead out of it or to nothing, not followed: {n}. Exams behind them are missing."
            ),
        }
    }

    pub fn note_truncated_files(self, n: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: file DICOM troncati (copia interrotta?) in tutta la cartella, usati solo in parte: {n}."
            ),
            Lang::En => {
                format!(
                    "ATTENTION: truncated DICOM files (interrupted copy?) in the whole folder, used only in part: {n}."
                )
            }
        }
    }

    /// The dose reports say the images of `doubted` studies are not in the
    /// `unit` chosen, and those of `confirmed` studies are.
    pub fn note_unit_doubt(self, doubted: usize, confirmed: usize, unit: DapUnit) -> String {
        let (chosen, other) = (unit.symbol(), unit.other().symbol());
        match (self.0, confirmed) {
            (Lang::It, 0) => format!(
                "ATTENZIONE: in alcuni esami il report di dose concorda con le immagini solo leggendole in {other}. L'unità scelta ({chosen}) è probabilmente sbagliata: esportare di nuovo. Esami: {doubted}."
            ),
            (Lang::It, _) => format!(
                "ATTENZIONE: questa cartella mescola le unità. Esami il cui report di dose concorda con le immagini solo in {other}: {doubted}; solo in {chosen}: {confirmed}. Nessuna scelta vale per tutti: controllare le celle evidenziate."
            ),
            (Lang::En, 0) => format!(
                "ATTENTION: in some exams the dose report agrees with the images only if they are read in {other}. The chosen unit ({chosen}) is probably wrong: export again. Exams: {doubted}."
            ),
            (Lang::En, _) => format!(
                "ATTENTION: this folder mixes units. Exams whose dose report agrees with the images only in {other}: {doubted}; only in {chosen}: {confirmed}. No single choice fits all: check the highlighted cells."
            ),
        }
    }

    pub fn note_unread_reports(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: il report di dose di alcuni esami contiene valori che non è stato possibile leggere, quindi mancano in questo file. Esami: {studies}."
            ),
            Lang::En => format!(
                "ATTENTION: the dose report of some exams holds values that could not be read, so they are missing from this file. Exams: {studies}."
            ),
        }
    }

    pub fn note_unplaced_reports(self, files: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: alcuni report di dose non indicano di quale esame sono, quindi i loro valori mancano in questo file. Report in tutta la cartella: {files}."
            ),
            Lang::En => format!(
                "ATTENTION: some dose reports do not say which exam they are of, so their values are missing from this file. Reports in the whole folder: {files}."
            ),
        }
    }

    /// `named` tells which exams they are.
    pub fn note_unreadable_dose(self, studies: usize, named: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "ATTENZIONE: alcuni esami hanno un'immagine il cui valore DAP non è un numero leggibile, quindi quel valore manca in questo file. Controllarli sulla console. Esami: {studies} ({named})."
            ),
            Lang::En => format!(
                "ATTENTION: some exams have an image whose DAP value is not a readable number, so that value is missing from this file. Check them on the console. Exams: {studies} ({named})."
            ),
        }
    }

    pub fn note_report_only(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami senza alcuna immagine salvata, riportati dal solo report di dose: {n}."
            ),
            Lang::En => format!(
                "Exams with no saved image at all, listed from their dose report alone: {n}."
            ),
        }
    }

    pub fn note_entrance_only(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!("Esami con la sola dose di ingresso, lasciati senza dose: {n}."),
            Lang::En => format!("Exams with only an entrance dose, left without a dose: {n}."),
        }
    }

    pub fn note_suspicious_doses(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Celle di dose implausibili in questa unità, evidenziate in giallo e da controllare: {n}. Una somma delle dosi le include."
            ),
            Lang::En => format!(
                "Dose cells implausible in this unit, highlighted in yellow and to be checked: {n}. A sum of the doses includes them."
            ),
        }
    }

    pub fn note_created_with(self, version: &str) -> String {
        match self.0 {
            Lang::It => format!("Creato con DICOM to Excel, edizione Rust {version}."),
            Lang::En => format!("Created with DICOM to Excel, Rust edition {version}."),
        }
    }
}

macro_rules! ui_strings {
    ($($name:ident: $it:expr, $en:expr;)*) => {
        impl UiLang {
            $(
                pub fn $name(self) -> &'static str {
                    match self.0 {
                        Lang::It => $it,
                        Lang::En => $en,
                    }
                }
            )*
        }

        /// Every fixed interface string, used by the glyph coverage test.
        pub fn all_fixed_ui_strings() -> Vec<&'static str> {
            vec![$($it, $en),*]
        }
    };
}

ui_strings! {
    app_title: "DICOM → Excel", "DICOM → Excel";
    app_subtitle: "Utilità Archivio Clinico", "Clinical Archive Utility";
    label_ui_lang: "UI:", "UI:";
    label_excel_lang: "Excel:", "Excel:";
    theme_light: "☀ Chiaro", "☀ Light";
    theme_dark: "🌙 Scuro", "🌙 Dark";
    theme_hover: "Passa al tema chiaro / scuro", "Switch between light and dark theme";
    about_button: "Info / Avvertenza", "About / Disclaimer";

    card_source: "Origine e destinazione", "Source & Output";
    label_source: "Cartella OsiriX", "OsiriX folder";
    hint_source: "Sfoglia o incolla il percorso della cartella", "Browse or paste the folder path";
    browse: "Sfoglia…", "Browse…";
    scan: "Scansiona", "Scan";
    label_output: "File Excel", "Output .xlsx";
    save_as: "Salva come…", "Save as…";
    open_folder: "Apri cartella", "Open folder";
    pick_source_title: "Seleziona la cartella OsiriX", "Select the OsiriX folder";
    pick_output_title: "Salva il file Excel", "Save the Excel file";

    card_years: "Anni e filtri", "Years & Filters";
    years_empty: "Nessuna scansione: premi «Scansiona».", "Nothing scanned yet: press “Scan”.";
    select_all: "Tutti", "All";
    select_none: "Nessuno", "None";
    debug: "Debug", "Debug";
    debug_count: "Numero file Debug", "Debug count";
    debug_hint:
        "Durante la scansione mostra i tag dei primi N file DICOM",
        "While scanning, list the tags of the first N DICOM files";
    dap_unit_label: "DAP nei file DICOM:", "DAP in the DICOM files:";
    dap_auto: "Automatico", "Automatic";
    dap_unit_hint:
        "Unità in cui l'apparecchio scrive il tag (0018,115E). «Automatico» la ricava esame per esame dal report di dose; senza, usa quella dello stesso apparecchio o lo standard DICOM (dGy·cm²). Il file Excel è sempre in Gy·m².",
        "Unit in which the device writes tag (0018,115E). “Automatic” works it out exam by exam from the dose report; without one it uses that of the same device, or the DICOM standard (dGy·cm²). The workbook is always in Gy·m².";

    dap_values_label: "Valori DAP per esame:", "DAP values per exam:";
    dap_values_all: "Tutti i valori", "All values";
    dap_values_hint:
        "Quanti valori DAP scrivere per ogni esame, contando dal primo acquisito. Ogni valore ha la sua colonna; non vengono sommati.",
        "How many DAP values to write for each exam, counting from the first one taken. Each value has its own column; they are not added up.";

    export_excel: "Esporta Excel", "Export Excel";
    cancel: "Annulla", "Cancel";
    scanning: "Scansione in corso…", "Scanning…";
    exporting: "Esportazione in corso…", "Exporting…";
    closing_after_export:
        "Esportazione in corso: la finestra si chiude quando il file è salvato.",
        "Exporting: the window closes when the file is saved.";
    select_year_hint: "Seleziona almeno un anno", "Select at least one year";
    scan_first_hint: "Prima scansiona una cartella", "Scan a folder first";
    overwrite_question: "Il file esiste già. Sovrascriverlo?", "The file already exists. Overwrite it?";
    overwrite: "Sovrascrivi", "Overwrite";
    dismiss: "Chiudi", "Dismiss";

    tab_summary: "Riepilogo", "Summary";
    tab_logs: "Registro", "Logs";
    tab_debug: "Output Debug", "Debug output";
    copy: "Copia", "Copy";
    clear: "Svuota", "Clear";
    summary_empty:
        "Scansiona una cartella per vedere il riepilogo.",
        "Scan a folder to see the summary.";
    summary_nothing_selected: "Nessun anno selezionato.", "No year selected.";
    by_month: "Esami per mese", "Exams per month";
    by_day: "Esami per giorno", "Exams per day";
    images_by_month: "Immagini per mese", "Images per month";
    images_by_day: "Immagini per giorno", "Images per day";
    types_search: "Cerca un esame…", "Search exams…";
    types_all: "Tutti gli esami", "All exams";
    types_none: "Nessun esame", "No exams";
    types_no_match: "Nessun tipo di esame corrisponde.", "No exam type matches.";
    types_none_ticked: "Nessun tipo di esame spuntato.", "No exam type is ticked.";
    filters_empty: "Nessun esame con questi filtri.", "No exam matches these filters.";
    no_type: "(senza tipo)", "(no type)";
    range_from: "Da:", "From:";
    range_to: "A:", "To:";
    range_any: "Qualsiasi", "Any";
    range_hint:
        "Mesi o giorni, secondo «Conta e filtra per». Si aggiunge alla scelta degli anni.",
        "Months or days, following “Count and filter by”. Applies on top of the year choice.";
    range_empty: "Nessun esame nelle date scelte", "No exams in the chosen dates";
    range_reversed: "La data iniziale è successiva a quella finale.", "The start date is after the end date.";
    group_by_label: "Conta e filtra per:", "Count and filter by:";
    group_day: "Giorno", "Day";
    group_month: "Mese", "Month";
    group_by_hint:
        "Riepilogo e date «Da / A» per giorno o per mese. Con «Giorno» il file Excel ha anche il foglio giornaliero.",
        "Summary and From / To dates by day or by month. “Day” also adds a daily sheet to the workbook.";
    col_exam_date: "DATA ESAME", "EXAM DATE";
    by_age: "Fasce d'età", "Age groups";
    unknown_age: "Sconosciuta", "Unknown";
    col_exam_type: "TIPO ESAME", "EXAM TYPE";
    col_total: "TOTALE", "TOTAL";
    col_images: "IMMAGINI", "IMAGES";
    data_quality: "Controlli sulla qualità dei dati", "Data quality checks";
    debug_empty: "Attiva «Debug» e scansiona.", "Enable “Debug” and scan.";
    debug_privacy:
        "L'output di debug può contenere dati identificativi (nomi di cartelle e file). Non condividerlo.",
        "Debug output can contain identifying data (folder and file names). Do not share it.";

    no_studies: "Nessuno studio DICOM valido trovato.", "No valid DICOM studies found.";
    no_studies_tip:
        "Suggerimento: usa la modalità Debug per ispezionare i tag.",
        "Tip: use Debug mode to inspect the tag contents.";
    scan_cancelled: "Scansione annullata.", "Scan cancelled.";
    worker_failed:
        "L'operazione si è interrotta in modo imprevisto.",
        "The operation stopped unexpectedly.";
    source_changed:
        "Cartella cambiata: scansiona di nuovo prima di esportare.",
        "Folder changed: scan again before exporting.";

    about_title: "Informazioni e avvertenza", "About & Disclaimer";
    about_description:
        "Estrae i metadati DICOM da una cartella OsiriX e produce un archivio Excel degli esami radiografici, una riga per esame.",
        "Reads DICOM metadata from an OsiriX folder and builds an Excel archive of X-ray exams, one row per exam.";
    about_based_on:
        "Edizione Rust di dicom_to_excel di Bigm. Licenza MIT © 2026 Bigm.",
        "Rust edition of dicom_to_excel by Bigm. MIT License © 2026 Bigm.";
    about_privacy:
        "Funziona completamente offline: nessun dato lascia il computer. Nomi e ID dei pazienti non vengono mai salvati né esportati.",
        "Works fully offline: no data leaves this computer. Patient names and IDs are never stored or exported.";
    about_translation_note:
        "",
        "English translation; the Italian original is authoritative.";
    disclaimer_heading: "AVVERTENZA", "DISCLAIMER";
    disclaimer_1_title: "1. Non Approvato Medicalmente", "1. Not Medically Approved";
    disclaimer_1_body:
        "Questo programma non è approvato da alcun ente medico, agenzia regolatoria o autorità sanitaria. Non è un programma medico certificato e non deve essere utilizzato per diagnosi cliniche, trattamenti o qualsiasi decisione medica. Utilizzalo solo per scopi informativi, educativi o di ricerca.",
        "This program is not approved by any medical body, regulatory agency or health authority. It is not a certified medical program and must not be used for clinical diagnosis, treatment or any medical decision. Use it only for informational, educational or research purposes.";
    disclaimer_2_title: "2. Nessuna Responsabilità", "2. No Liability";
    disclaimer_2_body:
        "Bigm non si assume alcuna responsabilità per qualsiasi uso, uso improprio, danni, errori o conseguenze derivanti dall'uso di questo programma. Questo software è fornito \"così com'è\", senza garanzie di alcun tipo, esplicite o implicite. Utilizzalo a tuo rischio.",
        "Bigm accepts no responsibility for any use, misuse, damage, error or consequence arising from the use of this program. This software is provided \"as is\", without warranty of any kind, express or implied. Use it at your own risk.";
    disclaimer_3_title: "3. Credito Obbligatorio per la Ripubblicazione", "3. Credit Required for Redistribution";
    disclaimer_3_body:
        "Se ripubblichi, condividi, ridistribuisci o sviluppi a partire da questo programma, devi attribuire il giusto credito a Bigm. La ripubblicazione senza credito non è consentita.",
        "If you republish, share, redistribute or build upon this program, you must give proper credit to Bigm. Republication without credit is not permitted.";
    close: "Chiudi", "Close";

    cli_about:
        "Estrae i metadati DICOM da una cartella OsiriX → archivio Excel degli esami RX",
        "Extract DICOM metadata from an OsiriX folder → X-ray exam Excel archive";
    cli_help_folder: "Cartella radice degli studi OsiriX MD", "Root folder of the OsiriX MD studies";
    cli_help_output: "File Excel di output", "Output Excel file";
    cli_help_year:
        "Esporta solo questi anni, separati da virgola (es. 2024 o 2023,2024)",
        "Export only these years, comma-separated (e.g. 2024 or 2023,2024)";
    cli_help_exam:
        "Esporta solo questo tipo di esame (ripetibile, per più tipi)",
        "Export only this exam type (repeat for several types)";
    cli_help_debug:
        "Mostra i tag dei primi file DICOM ed esce",
        "Print the tag values of the first DICOM files and exit";
    cli_help_debug_count: "Numero di file per --debug", "Number of files for --debug";
    cli_help_ui_lang: "Lingua dell'interfaccia", "Interface language";
    cli_help_excel_lang: "Lingua del file Excel", "Excel workbook language";
    cli_help_dap_unit:
        "Unità del DAP nei file DICOM: auto (predefinita, ricavata dai report di dose), dgycm2 o gym2",
        "Unit of the DAP in the DICOM files: auto (default, worked out from the dose reports), dgycm2 or gym2";
    cli_help_dap_values:
        "Quanti valori DAP per esame, dal primo acquisito: un numero o all (tutti, predefinito)",
        "How many DAP values per exam, from the first taken: a number or all (default)";
    cli_help_from:
        "Solo gli esami da questa data, compresa (AAAA-MM o AAAA-MM-GG)",
        "Only exams from this date on, inclusive (YYYY-MM or YYYY-MM-DD)";
    cli_help_to:
        "Solo gli esami fino a questa data, compresa (AAAA-MM o AAAA-MM-GG)",
        "Only exams up to this date, inclusive (YYYY-MM or YYYY-MM-DD)";
    cli_help_group_by:
        "Riepilogo per month (mese, predefinito) o day (giorno, che aggiunge un foglio Excel)",
        "Summary by month (default) or day (which also adds a workbook sheet)";
    cli_help_gui: "Apre l'interfaccia grafica", "Open the graphical interface";
    cli_help_licenses: "Mostra le licenze ed esce", "Print the licenses and exit";
    about_licenses: "Licenze", "Licenses";
    cli_help_help: "Mostra l'aiuto", "Print help";
    cli_help_version: "Mostra la versione", "Print version";
    cli_footer:
        "Senza argomenti si apre l'interfaccia grafica.\nGli errori di sintassi degli argomenti sono in inglese.",
        "Run without arguments to open the graphical interface.\nArgument syntax errors are reported in English.";
    cli_usage_heading: "Uso", "Usage";
    cli_arguments_heading: "Argomenti", "Arguments";
    cli_options_heading: "Opzioni", "Options";
    cli_building: "Creazione del file Excel…", "Building the Excel file…";
    cli_aborted: "Operazione annullata.", "Aborted.";
    cli_non_interactive:
        "Input non interattivo: esporto tutti gli anni (usa --year per filtrare).",
        "Non-interactive input: exporting every year (use --year to filter).";
    cli_no_studies_after_filter:
        "Nessun esame rimasto dopo i filtri per anno e data.",
        "No exams left after the year and date filters.";
    cli_folder_required:
        "Indica la cartella OsiriX (oppure usa --gui).",
        "Give the OsiriX folder (or use --gui).";
    cli_missing_value: "<assente>", "<missing>";
}

fn plural(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}

impl UiLang {
    pub fn exams_count(self, n: usize) -> String {
        let word = match self.0 {
            Lang::It => plural(n, "esame", "esami"),
            Lang::En => plural(n, "exam", "exams"),
        };
        format!("{n} {word}")
    }

    /// Heading of the list of exam types.
    pub fn types_title(self, ticked: usize, all: usize) -> String {
        match (self.0, ticked == all) {
            (Lang::It, true) => format!("Tipi di esame: tutti ({all})"),
            (Lang::It, false) => format!("Tipi di esame: {ticked} di {all}"),
            (Lang::En, true) => format!("Exam types: all ({all})"),
            (Lang::En, false) => format!("Exam types: {ticked} of {all}"),
        }
    }

    /// Ticks what the search shows and unticks the rest.
    pub fn types_only_found(self, found: usize) -> String {
        match self.0 {
            Lang::It => format!("Solo i trovati ({found})"),
            Lang::En => format!("Only those found ({found})"),
        }
    }

    pub fn selection_count(self, selected: usize, total: usize) -> String {
        match self.0 {
            Lang::It => format!("{selected} esami selezionati su {total}"),
            Lang::En => format!("{selected} of {total} exams selected"),
        }
    }

    pub fn progress(self, done: u64, total: u64, studies: usize, skipped: u64) -> String {
        match self.0 {
            Lang::It => {
                format!("{done}/{total} file, {studies} studi, {skipped} file non RX esclusi")
            }
            Lang::En => {
                format!(
                    "{done}/{total} files, {studies} studies, {skipped} non-X-ray files skipped"
                )
            }
        }
    }

    pub fn scanning_path(self, path: &str) -> String {
        match self.0 {
            Lang::It => format!("Scansione: {path}"),
            Lang::En => format!("Scanning: {path}"),
        }
    }

    pub fn scan_done(self, files: u64, studies: usize, skipped: u64, secs: f64) -> String {
        match self.0 {
            Lang::It => format!(
                "Scansione completata: {files} file | {studies} studi | {skipped} file non RX esclusi | {secs:.1}s"
            ),
            Lang::En => format!(
                "Scan done: {files} files | {studies} studies | {skipped} non-X-ray files skipped | {secs:.1}s"
            ),
        }
    }

    /// What the dose reports of a scan added.
    /// `counts` by modality; the empty name stands for the rest.
    pub fn skipped_modalities(self, counts: &BTreeMap<String, u64>) -> String {
        let others = match self.0 {
            Lang::It => "altre",
            Lang::En => "others",
        };
        let mut counts: Vec<(&String, &u64)> = counts.iter().collect();
        // The most common first, the rest last.
        counts.sort_by_key(|(name, n)| (name.is_empty(), std::cmp::Reverse(**n)));
        let list: Vec<String> = counts
            .into_iter()
            .map(|(name, n)| {
                let name = if name.is_empty() { others } else { name };
                format!("{name} {n}")
            })
            .collect();
        let list = list.join(", ");
        match self.0 {
            Lang::It => format!("File esclusi per modalità: {list}."),
            Lang::En => format!("Skipped files by modality: {list}."),
        }
    }

    pub fn dose_reports(self, files: u64, added: FromReports, report_only: usize) -> String {
        let FromReports { values, studies } = added;
        match self.0 {
            Lang::It => format!(
                "Report di dose letti: {files} | valori senza immagine salvata: {values} (esami: {studies}) | esami senza alcuna immagine: {report_only}"
            ),
            Lang::En => format!(
                "Dose reports read: {files} | values with no saved image: {values} (exams: {studies}) | exams with no image at all: {report_only}"
            ),
        }
    }

    pub fn checks_to_review(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Attenzione: controlli sulla qualità dei dati da verificare: {n} (vedi Riepilogo)."
            ),
            Lang::En => {
                format!("Attention: data quality checks to review: {n} (see Summary).")
            }
        }
    }

    pub fn exporting_studies(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!("Esportazione di {}…", self.exams_count(n)),
            Lang::En => format!("Exporting {}…", self.exams_count(n)),
        }
    }

    pub fn saved(self, path: &str, rows: usize) -> String {
        match self.0 {
            Lang::It => format!("Salvato → {path}  ({rows} righe)"),
            Lang::En => format!("Saved → {path}  ({rows} rows)"),
        }
    }

    pub fn locked(self, requested: &str, cause: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "Impossibile scrivere «{requested}»: file bloccato o aperto in un altro programma ({cause})."
            ),
            Lang::En => format!(
                "Cannot write “{requested}”: the file is locked or open in another program ({cause})."
            ),
        }
    }

    pub fn saved_alternate(self, actual: &str, rows: usize) -> String {
        match self.0 {
            Lang::It => format!("Salvato su percorso alternativo → {actual}  ({rows} righe)"),
            Lang::En => format!("Saved to an alternate path → {actual}  ({rows} rows)"),
        }
    }

    pub fn not_a_folder(self, path: &str) -> String {
        match self.0 {
            Lang::It => format!("«{path}» non è una cartella valida."),
            Lang::En => format!("“{path}” is not a valid folder."),
        }
    }

    pub fn error(self, detail: &str) -> String {
        match self.0 {
            Lang::It => format!("Errore: {detail}"),
            Lang::En => format!("Error: {detail}"),
        }
    }

    pub fn refuse_dicom_overwrite(self, path: &str) -> String {
        match self.0 {
            Lang::It => format!("«{path}» è un file DICOM: non verrà sovrascritto."),
            Lang::En => format!("“{path}” is a DICOM file and will not be overwritten."),
        }
    }

    pub fn output_is_folder(self, path: &str) -> String {
        match self.0 {
            Lang::It => format!("«{path}» è una cartella, non un file."),
            Lang::En => format!("“{path}” is a folder, not a file."),
        }
    }

    pub fn output_not_a_file(self, path: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "«{path}» non è un file normale (una pipe o un dispositivo): non verrà sovrascritto."
            ),
            Lang::En => format!(
                "“{path}” is not a regular file (a pipe or a device) and will not be overwritten."
            ),
        }
    }

    pub fn open_folder_failed(self, detail: &str) -> String {
        match self.0 {
            Lang::It => format!("Impossibile aprire la cartella: {detail}"),
            Lang::En => format!("Could not open the folder: {detail}"),
        }
    }

    pub fn version_line(self, version: &str) -> String {
        match self.0 {
            Lang::It => format!("Versione {version}"),
            Lang::En => format!("Version {version}"),
        }
    }

    // ── Data quality warnings ────────────────────────────────────────

    pub fn warn_unreadable_files(self, n: u64) -> String {
        match self.0 {
            Lang::It => {
                format!(
                    "File illeggibili (vuoti, bloccati, corrotti o non supportati), non inclusi: {n}."
                )
            }
            Lang::En => {
                format!("Unreadable files (empty, locked, corrupt or unsupported), left out: {n}.")
            }
        }
    }

    pub fn warn_links(self, n: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "Collegamenti non seguiti, perché portano fuori dalla cartella scelta o a nulla: {n}. Ciò che sta oltre non è stato letto."
            ),
            Lang::En => format!(
                "Links not followed, because they lead out of the chosen folder or to nothing: {n}. What lies behind them was not read."
            ),
        }
    }

    pub fn warn_trash(self, n: u64) -> String {
        match self.0 {
            Lang::It => format!("File nel cestino del disco, non letti: {n}."),
            Lang::En => format!("Files in the trash of the disk, not read: {n}."),
        }
    }

    pub fn warn_truncated_files(self, n: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "File DICOM troncati (copia interrotta?): {n}. Usati solo i dati presenti prima dell'interruzione."
            ),
            Lang::En => format!(
                "Truncated DICOM files (interrupted copy?): {n}. Only the data before the cut was used."
            ),
        }
    }

    pub fn warn_unreadable_dirs(self, n: u64) -> String {
        match self.0 {
            Lang::It => format!("Cartelle non leggibili (permessi?): {n}."),
            Lang::En => format!("Folders that could not be read (permissions?): {n}."),
        }
    }

    pub fn warn_no_date(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!("Studi esclusi perché senza data d'esame: {n}."),
            Lang::En => format!("Studies left out because they have no exam date: {n}."),
        }
    }

    pub fn warn_no_type(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami senza descrizione: {n}. Archivio e riepiloghi li mostrano come tipo a sé."
            ),
            Lang::En => format!(
                "Exams without a description: {n}. Archive and summaries show them as a type of their own."
            ),
        }
    }

    pub fn warn_no_uid(self, n: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "File senza StudyInstanceUID, raggruppati per serie oppure per cartella, data e produttore: {n}."
            ),
            Lang::En => format!(
                "Files without StudyInstanceUID, grouped by series, or else by folder, date and manufacturer: {n}."
            ),
        }
    }

    pub fn warn_contradictory(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami i cui file indicano date o fasce d'età diverse: {studies}. Controllarli (elenco nelle note del file Excel)."
            ),
            Lang::En => format!(
                "Exams whose files give different dates or age groups: {studies}. Check them (listed in the workbook's notes)."
            ),
        }
    }

    pub fn warn_other_procedure_reports(self, reports: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "Report di dose di studi TC, RM, ecografici o di medicina nucleare, non inclusi: {reports}."
            ),
            Lang::En => format!(
                "Dose reports of CT, MR, ultrasound or nuclear medicine studies, left out: {reports}."
            ),
        }
    }

    /// `studies` have more values than the `limit` asked for.
    pub fn warn_more_values(self, studies: usize, limit: u32) -> String {
        match (self.0, limit) {
            (Lang::It, 1) => {
                format!("Esami con più di un valore DAP: {studies}. Viene esportato solo il primo.")
            }
            (Lang::It, _) => format!(
                "Esami con più di {limit} valori DAP: {studies}. Vengono esportati solo i primi {limit}."
            ),
            (Lang::En, 1) => format!(
                "Exams with more than one DAP value: {studies}. Only the first is exported."
            ),
            (Lang::En, _) => format!(
                "Exams with more than {limit} DAP values: {studies}. Only the first {limit} are exported."
            ),
        }
    }

    /// "dGy·cm² per 134 esami (confermati dal report di dose: 129)".
    fn auto_units(self, units: &AutoUnits) -> String {
        let read: Vec<String> = [(DapUnit::DGyCm2, units.dgycm2), (DapUnit::GyM2, units.gym2)]
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|(unit, n)| {
                let unit = unit.symbol();
                match (self.0, n) {
                    (Lang::It, 1) => format!("{unit} per 1 esame"),
                    (Lang::It, _) => format!("{unit} per {n} esami"),
                    (Lang::En, 1) => format!("{unit} for 1 exam"),
                    (Lang::En, _) => format!("{unit} for {n} exams"),
                }
            })
            .collect();
        if read.is_empty() {
            return match self.0 {
                Lang::It => "nessuna immagine riporta un DAP diverso da zero",
                Lang::En => "no image holds a DAP other than zero",
            }
            .to_string();
        }
        let read = read.join(", ");
        let proven = units.by_report;
        match self.0 {
            Lang::It => format!("{read} (confermati dal report di dose: {proven})"),
            Lang::En => format!("{read} (confirmed by the dose report: {proven})"),
        }
    }

    /// Said next to the unit choice once a folder is scanned.
    pub fn window_auto_units(self, units: &AutoUnits) -> String {
        format!("{}: {}.", self.dap_auto(), self.auto_units(units))
    }

    pub fn warn_size_guess(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami letti in Gy·m² solo perché i numeri sono troppo piccoli per essere dGy·cm²: {studies}. Controllarne almeno uno sulla console."
            ),
            Lang::En => format!(
                "Exams read as Gy·m² only because their numbers are too small to be dGy·cm²: {studies}. Check at least one on the console."
            ),
        }
    }

    pub fn warn_unit_uncertain(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami con unità non certa, perché i report di dose mostrano anche l'altra: {studies}. Le loro dosi sono evidenziate: controllarle sulla console."
            ),
            Lang::En => format!(
                "Exams whose unit is not certain, as dose reports show the other one too: {studies}. Their doses are highlighted: check them on the console."
            ),
        }
    }

    pub fn warn_report_disagrees(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami il cui report di dose non corrisponde a nessuna immagine: {studies}. Controllarli sulla console (elenco nelle note del file Excel)."
            ),
            Lang::En => format!(
                "Exams whose dose report matches none of their images: {studies}. Check them on the console (listed in the workbook's notes)."
            ),
        }
    }

    pub fn warn_device_factor(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami di un apparecchio i cui valori differiscono dai suoi report di dose di un fattore costante: {studies}. Controllarli sulla console (elenco nelle note del file Excel)."
            ),
            Lang::En => format!(
                "Exams of a device whose values differ from its dose reports by a constant factor: {studies}. Check them on the console (listed in the workbook's notes)."
            ),
        }
    }

    pub fn warn_shared_shots(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami che contengono lo stesso scatto di un altro (salvati due volte?): {studies}. Le righe sono indicate nelle note del file Excel."
            ),
            Lang::En => format!(
                "Exams that hold the same shot as another (saved twice?): {studies}. The workbook's notes give the rows."
            ),
        }
    }

    pub fn warn_no_dose(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami senza alcun valore DAP registrato: {studies}. Controllarli sulla console (elenco nelle note del file Excel)."
            ),
            Lang::En => format!(
                "Exams with no recorded DAP value: {studies}. Check them on the console (listed in the workbook's notes)."
            ),
        }
    }

    pub fn warn_nested_dose(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami con un valore preso da un elenco interno al file: {studies}. Controllarli sulla console (elenco nelle note del file Excel)."
            ),
            Lang::En => format!(
                "Exams with a value taken from a list inside the file: {studies}. Check them on the console (listed in the workbook's notes)."
            ),
        }
    }

    pub fn warn_other_with_dose(self, files: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "File che non sono immagini radiografiche ma contengono un DAP, non inclusi: {files}."
            ),
            Lang::En => {
                format!("Files that are not X-ray images but carry a DAP, left out: {files}.")
            }
        }
    }

    pub fn warn_unit_doubt(self, doubted: usize, confirmed: usize, unit: DapUnit) -> String {
        let (chosen, other) = (unit.symbol(), unit.other().symbol());
        match (self.0, confirmed) {
            (Lang::It, 0) => format!(
                "Esami il cui report di dose concorda con le immagini solo in {other}: {doubted}. L'unità DAP scelta ({chosen}) è probabilmente sbagliata."
            ),
            (Lang::It, _) => format!(
                "La cartella mescola le unità DAP. Esami che concordano con il report solo in {other}: {doubted}; solo in {chosen}: {confirmed}. Controllare le celle evidenziate."
            ),
            (Lang::En, 0) => format!(
                "Exams whose dose report agrees with the images only in {other}: {doubted}. The chosen DAP unit ({chosen}) is probably wrong."
            ),
            (Lang::En, _) => format!(
                "This folder mixes DAP units. Exams that agree with their report only in {other}: {doubted}; only in {chosen}: {confirmed}. Check the highlighted cells."
            ),
        }
    }

    pub fn warn_unreadable_dose(self, studies: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami con un valore DAP sull'immagine che non è un numero leggibile: {studies}. Quel valore manca: controllarli sulla console."
            ),
            Lang::En => format!(
                "Exams with a DAP value on an image that is not a readable number: {studies}. That value is missing: check them on the console."
            ),
        }
    }

    pub fn warn_unread_reports(self, files: u64) -> String {
        match self.0 {
            Lang::It => format!(
                "Report di dose con valori che non è stato possibile leggere (unità o dicitura sconosciuta, o nessun esame indicato): {files}"
            ),
            Lang::En => format!(
                "Dose reports with values that could not be read (unit or wording not understood, or no exam named): {files}"
            ),
        }
    }

    pub fn warn_entrance_only(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!(
                "Esami con la sola dose di ingresso (Entrance Dose): {n}. Non è un prodotto dose-area, quindi la dose resta vuota."
            ),
            Lang::En => format!(
                "Exams with only an entrance dose: {n}. It is not a dose-area product, so their dose is left empty."
            ),
        }
    }

    pub fn warn_suspicious_dose(self, n: usize, choice: impl Into<DapChoice>) -> String {
        let Some(unit) = choice.into().fixed() else {
            return match self.0 {
                Lang::It => {
                    format!("Esami con un DAP implausibile: {n}. Controllare sulla console.")
                }
                Lang::En => {
                    format!("Exams with an implausible DAP: {n}. Check them on the console.")
                }
            };
        };
        let read_as = unit.symbol();
        match (self.0, unit) {
            (Lang::It, DapUnit::DGyCm2) => format!(
                "Esami con un DAP implausibile se letto in {read_as}: {n}. Se l'apparecchio scrive già in Gy·m², scegliere quell'unità. Controllare sulla console."
            ),
            (Lang::It, DapUnit::GyM2) => format!(
                "Esami con un DAP implausibile se letto in {read_as}: {n}. Se l'apparecchio scrive in dGy·cm² (standard DICOM), scegliere quell'unità. Controllare sulla console."
            ),
            (Lang::En, DapUnit::DGyCm2) => format!(
                "Exams with a DAP that is implausible read as {read_as}: {n}. If your device already writes Gy·m², choose that unit. Check on the console."
            ),
            (Lang::En, DapUnit::GyM2) => format!(
                "Exams with a DAP that is implausible read as {read_as}: {n}. If your device writes dGy·cm² (the DICOM standard), choose that unit. Check on the console."
            ),
        }
    }

    // ── CLI-only ─────────────────────────────────────────────────────

    /// `units` says what automatic mode did with the exams being exported.
    pub fn cli_dap_unit(self, choice: impl Into<DapChoice>, units: &AutoUnits) -> String {
        let Some(unit) = choice.into().fixed() else {
            let read = self.auto_units(units);
            return match self.0 {
                Lang::It => format!(
                    "Unità DAP scelta automaticamente: {read}. Si forza con --dap-unit dgycm2|gym2."
                ),
                Lang::En => format!(
                    "DAP unit chosen automatically: {read}. Force one with --dap-unit dgycm2|gym2."
                ),
            };
        };
        let read_as = unit.symbol();
        match self.0 {
            Lang::It => format!(
                "DAP nei file letto in {read_as}. Si cambia con --dap-unit auto|dgycm2|gym2."
            ),
            Lang::En => format!(
                "DAP in the files read as {read_as}. Change with --dap-unit auto|dgycm2|gym2."
            ),
        }
    }

    pub fn cli_progress(self, files: u64, studies: usize, skipped: u64) -> String {
        match self.0 {
            Lang::It => {
                format!("  … {files} file, {studies} studi, {skipped} file non RX esclusi")
            }
            Lang::En => {
                format!("  … {files} files, {studies} studies, {skipped} non-X-ray files skipped")
            }
        }
    }

    pub fn cli_years_found(self) -> &'static str {
        match self.0 {
            Lang::It => "Anni trovati nei dati:",
            Lang::En => "Years found in the data:",
        }
    }

    pub fn cli_year_prompt(self, example_one: &str, example_many: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "Inserisci anno/i da esportare (es. {example_one} o {example_many}), oppure premi Invio per tutti: "
            ),
            Lang::En => format!(
                "Enter the year(s) to export (e.g. {example_one} or {example_many}), or press Enter for all: "
            ),
        }
    }

    pub fn cli_years_not_found(self, invalid: &str, available: &str) -> String {
        match self.0 {
            Lang::It => format!("Non trovati: {invalid}. Anni disponibili: {available}"),
            Lang::En => format!("Not found: {invalid}. Available years: {available}"),
        }
    }

    pub fn cli_unknown_exam(self, unknown: &str, available: &str) -> String {
        match self.0 {
            Lang::It => format!(
                "Tipo di esame non trovato: {unknown}. Non ho scritto nessun file. Tipi presenti: {available}"
            ),
            Lang::En => format!(
                "Exam type not found: {unknown}. No file was written. Types found: {available}"
            ),
        }
    }

    pub fn cli_selected_types(self, n: usize, types: &str) -> String {
        match self.0 {
            Lang::It => format!("{} dei tipi: {types}.", self.exams_count(n)),
            Lang::En => format!("{} of type(s): {types}.", self.exams_count(n)),
        }
    }

    pub fn cli_image_count_by_month(self) -> &'static str {
        match self.0 {
            Lang::It => "Conteggio immagini per mese:",
            Lang::En => "Image count by month:",
        }
    }

    pub fn cli_no_matching_years(self) -> &'static str {
        match self.0 {
            Lang::It => "Nessun anno corrispondente: non ho scritto nessun file.",
            Lang::En => "No matching years: no file was written.",
        }
    }

    pub fn cli_exporting_all(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!("Esporto tutti: {}.", self.exams_count(n)),
            Lang::En => format!("Exporting all: {}.", self.exams_count(n)),
        }
    }

    pub fn cli_selected_years(self, n: usize, years: &str) -> String {
        match self.0 {
            Lang::It => format!("{} per gli anni: {years}.", self.exams_count(n)),
            Lang::En => format!("{} for year(s): {years}.", self.exams_count(n)),
        }
    }

    pub fn undated_left_out(self, n: usize) -> String {
        match self.0 {
            Lang::It => {
                format!("Esami senza una data utilizzabile, esclusi dall'intervallo: {n}")
            }
            Lang::En => format!("Exams without a usable date, left out by the date range: {n}"),
        }
    }

    pub fn cli_bad_date(self, text: &str) -> String {
        match self.0 {
            Lang::It => format!("Data non valida: {text}. Usare AAAA-MM o AAAA-MM-GG."),
            Lang::En => format!("Not a date: {text}. Use YYYY-MM or YYYY-MM-DD."),
        }
    }

    /// `from` and `to` are dates, or "…" for an open end.
    pub fn cli_in_range(self, n: usize, from: &str, to: &str) -> String {
        match self.0 {
            Lang::It => format!("{} nelle date: {from} – {to}.", self.exams_count(n)),
            Lang::En => format!("{} dated: {from} – {to}.", self.exams_count(n)),
        }
    }

    pub fn cli_summary_title(self, n: usize) -> String {
        match self.0 {
            Lang::It => format!("Riepilogo: {n} esami esportati"),
            Lang::En => format!("Summary: {n} exams exported"),
        }
    }

    pub fn cli_exam_count_by_month(self) -> &'static str {
        match self.0 {
            Lang::It => "Conteggio esami per mese:",
            Lang::En => "Exam count by month:",
        }
    }

    pub fn cli_exam_count_by_day(self) -> &'static str {
        match self.0 {
            Lang::It => "Conteggio esami per giorno:",
            Lang::En => "Exam count by day:",
        }
    }

    pub fn cli_by_age(self) -> &'static str {
        match self.0 {
            Lang::It => "Per fascia d'età:",
            Lang::En => "By age group:",
        }
    }

    pub fn debug_header(self, n: u32, root: &str) -> String {
        match self.0 {
            Lang::It => format!("DEBUG – primi {n} file DICOM validi in: {root}"),
            Lang::En => format!("DEBUG – first {n} valid DICOM files in: {root}"),
        }
    }

    pub fn debug_file(self, index: u32, name: &str, folder: &str) -> String {
        match self.0 {
            Lang::It => format!("File n. {index}: {name}  (cartella: {folder})"),
            Lang::En => format!("File #{index}: {name}  (folder: {folder})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_italian() {
        assert_eq!(UiLang::default().0, Lang::It);
        assert_eq!(ExcelLang::default().0, Lang::It);
    }

    #[test]
    fn parse_language_codes() {
        assert_eq!(Lang::parse("IT"), Some(Lang::It));
        assert_eq!(Lang::parse("en"), Some(Lang::En));
        assert_eq!(Lang::parse("fr"), None);
    }

    #[test]
    fn excel_sheet_names_are_valid_for_excel() {
        for lang in [ExcelLang(Lang::It), ExcelLang(Lang::En)] {
            let t = lang.text();
            for name in [
                t.sheet_archive,
                t.sheet_summary,
                t.sheet_daily,
                t.sheet_notes,
            ] {
                assert!(name.chars().count() <= 31, "{name}");
                assert!(
                    !name.contains(['[', ']', ':', '*', '?', '/', '\\']),
                    "{name}"
                );
            }
        }
    }
}
