//! Random exams with a known truth. The test plays X-ray rooms with their habits and faults: rounded values,
//! screening, composite pictures, dose screens, copies, missing times and identifiers, reports of every shape. It
//! writes the files such a room would write, scans them and compares every row with what really happened. It also
//! renames every file and folder and scans again: no name may decide anything.
//!
//! RUNS=4000 makes more archives (the default is 400). SHOW=10 prints ten exams that are wrong without a hint.
//! KEEP=/a/folder leaves the archives there.
mod audit_support;
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use audit_support::*;
use common::{Image, SECONDARY_CAPTURE};
use dicom_core::{Tag, VR};
use dicom_to_excel::domain::AgeGroup;

/// The exams: description and age in the files, then the name and the age group in the workbook.
const EXAMS: [(&str, &str, &str, AgeGroup); 6] = [
    ("CHEST PA", "045Y", "RX TORACE PA", AgeGroup::From17To60),
    ("MANO SX AP", "009Y", "RX MANO SX AP", AgeGroup::From1To16),
    ("PELVIS", "007M", "RX BACINO", AgeGroup::Under1),
    (
        "CERVICAL SPINE LAT",
        "081Y",
        "RX COLONNA CERVICALE LL",
        AgeGroup::Over60,
    ),
    (
        "KNEE/KNEE LAT/STYLE_M",
        "017Y",
        "RX GINOCCHIO LL",
        AgeGroup::From17To60,
    ),
    (
        "CLISMA OPACO",
        "060Y",
        "RX CLISMA OPACO",
        AgeGroup::From17To60,
    ),
];

/// Exams of two projections: description, the two, age, then the name and the age group in the workbook.
const VIEW_EXAMS: [(&str, [&str; 2], &str, &str, AgeGroup); 3] = [
    (
        "CHEST",
        ["PA", "LL"],
        "045Y",
        "RX TORACE",
        AgeGroup::From17To60,
    ),
    (
        "MANO SX",
        ["AP", "OBL"],
        "009Y",
        "RX MANO SX",
        AgeGroup::From1To16,
    ),
    (
        "KNEE",
        ["AP", "LL"],
        "081Y",
        "RX GINOCCHIO",
        AgeGroup::Over60,
    ),
];

/// Where a room writes the projection of a shot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Views {
    /// Every exam has one name, which says all there is.
    OfTheExam,
    Series,
    ViewPosition,
    ReportOnly,
    Nowhere,
    /// Every picture's series description names the first projection, and ViewPosition tells the truth.
    Shared,
}

/// A small random generator: every run makes the same archives.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

/// How one room writes its files.
#[derive(Debug)]
struct Room {
    number: usize,
    /// Images in Gy·m2 with so many digits, or else in dGy·cm2 with so many decimals.
    gym2: bool,
    digits: usize,
    decimals: usize,
    /// 0 to 2: to the second, without or with a fraction. 3: only to the minute. 4: zeros. 5: none.
    image_time: usize,
    image_events: bool,
    /// An image's value includes the screening before it, as the standard defines.
    includes_screening: bool,
    named: bool,
    composites: bool,
    /// 0: none. 1: a dose screen saved as a picture. 2: the same, with the exam's dose in the tag.
    screenshot: usize,
    /// How many exams of a hundred have a dose report, and how it writes a value.
    reports: usize,
    report_digits: usize,
    report_unit: (&'static str, f64),
    /// 0 to 2: to the second, plain, with a fraction, with a time zone. 3: none.
    report_time: usize,
    report_events: bool,
    /// 0: one report. 1: after each shot a longer one. 2: one for each shot. 3: the same report twice.
    report_style: usize,
    shuffled: bool,
    /// Seconds between the clock of the images and that of the reports.
    shift: i64,
    views: Views,
}

impl Room {
    fn new(number: usize, dice: &mut Dice) -> Room {
        let units = [
            ("Gy.m2", 1.0),
            ("dGy.cm2", 1e-5),
            ("mGy.cm2", 1e-7),
            ("uGy.m2", 1e-6),
            ("cGy.cm2", 1e-6),
        ];
        let mut room = Room {
            number,
            gym2: dice.chance(30),
            digits: 2 + dice.below(4),
            decimals: 1 + dice.below(4),
            image_time: if dice.chance(70) {
                dice.below(3)
            } else {
                3 + dice.below(3)
            },
            image_events: dice.chance(60),
            includes_screening: dice.chance(50),
            named: dice.chance(80),
            composites: dice.chance(20),
            screenshot: if dice.chance(20) {
                1 + dice.below(2)
            } else {
                0
            },
            reports: [0, 50, 100][dice.below(3)],
            report_digits: 2 + dice.below(5),
            report_unit: units[dice.below(5)],
            report_time: if dice.chance(80) { dice.below(3) } else { 3 },
            report_events: dice.chance(60),
            report_style: dice.below(4),
            shuffled: dice.chance(20),
            shift: [0, 0, 0, 1, 2, 5, -1][dice.below(7)],
            views: Views::OfTheExam,
        };
        // The standard asks for both. Without either, nobody can tell two reports from one that was sent twice.
        room.report_events |= room.report_time == 3;
        room
    }

    /// A dose in Gy·m2 as this room writes it into an image.
    fn write(&self, dose: f64) -> String {
        if self.gym2 {
            scientific(dose, self.digits)
        } else {
            format!("{:.*}", self.decimals, dose * 1e5)
        }
    }

    fn exam(&self, exam: usize) -> (&'static str, &'static str, &'static str, AgeGroup) {
        if self.views == Views::OfTheExam {
            return EXAMS[(self.number + exam) % EXAMS.len()];
        }
        let (description, _, age, name, group) = self.view_exam(exam);
        (description, age, name, group)
    }

    fn view_exam(
        &self,
        exam: usize,
    ) -> (
        &'static str,
        [&'static str; 2],
        &'static str,
        &'static str,
        AgeGroup,
    ) {
        VIEW_EXAMS[(self.number + exam) % VIEW_EXAMS.len()]
    }

    /// The description of a shot with the projection `view`, or of the exam.
    fn described(&self, exam: usize, view: usize, says: Views) -> String {
        let (description, ..) = self.exam(exam);
        if self.views == says && says != Views::OfTheExam {
            format!("{description} {}", self.view_exam(exam).1[view])
        } else {
            description.to_string()
        }
    }

    fn device(&self) -> [&'static str; 4] {
        if self.named {
            ["ACME", "ROOM", "R1", "1"]
        } else {
            ["ACME", "", "", ""]
        }
    }
}

/// One exposure, as it happened.
#[derive(Clone)]
struct Shot {
    /// In Gy·m2.
    dose: f64,
    /// Seconds since midnight.
    at: i64,
    /// Fluoroscopy: no image is saved.
    screening: bool,
    saved: bool,
    /// The image has a value.
    dosed: bool,
    /// Further pictures of the same shot.
    copies: usize,
    event: String,
    /// The value on its image, in Gy·m2.
    written: Option<f64>,
    /// Which of the exam's two projections it is.
    view: usize,
}

fn scientific(value: f64, digits: usize) -> String {
    format!("{value:.*e}", digits - 1)
}

fn clock(seconds: i64) -> String {
    format!(
        "{:02}{:02}{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// What happens to one patient.
fn shots(dice: &mut Dice, exam: usize) -> Vec<Shot> {
    let fluoroscopy = dice.chance(25);
    let mut shots: Vec<Shot> = Vec::new();
    let mut at = 36_000 + dice.below(3000) as i64;
    for n in 0..1 + dice.below(5) {
        at += if dice.chance(85) {
            10 + dice.below(120) as i64
        } else {
            1 + dice.below(4) as i64
        };
        // Fixed settings give equal doses. The others lie between 1e-7 and 1e-3 Gy·m2.
        let dose = if !shots.is_empty() && dice.chance(30) {
            shots[dice.below(shots.len())].dose
        } else {
            1e-7 * 1e4f64.powf(dice.below(1_000_000) as f64 / 1e6)
        };
        let screening = fluoroscopy && dice.chance(40);
        shots.push(Shot {
            dose,
            at,
            screening,
            saved: !screening && dice.chance(88),
            dosed: dice.chance(92),
            copies: if dice.chance(12) {
                1 + dice.below(2)
            } else {
                0
            },
            event: format!("1.9.{exam}.{n}"),
            written: None,
            view: 0,
        });
    }
    if !shots.iter().any(|shot| shot.saved) {
        let one = dice.below(shots.len());
        (shots[one].saved, shots[one].screening) = (true, false);
    }
    shots
}

/// Write one exam. Returns what happened, and whether there is a dose report.
fn write_exam(dice: &mut Dice, room: &Room, folder: &Folder, exam: usize) -> (Vec<Shot>, bool) {
    let mut shots = shots(dice, exam);
    if room.views != Views::OfTheExam {
        for shot in &mut shots {
            shot.view = dice.below(2);
        }
    }
    let (date, study) = (format!("202301{}", 10 + exam), format!("1.5.{exam}"));
    let (description, age, ..) = room.exam(exam);
    let mut files = 0;
    let mut save = |picture: Image| {
        files += 1;
        let number = files.to_string();
        let described = match picture.description {
            "" => description,
            own => own,
        };
        let picture = Image {
            study_uid: &study,
            date: &date,
            description: described,
            age,
            instance_number: &number,
            device: room.device(),
            ..picture
        };
        folder.image(&format!("{exam}/IM{files:03}"), picture);
    };

    let mut screened = 0.0;
    for (n, shot) in shots.iter_mut().enumerate() {
        if shot.screening {
            screened += shot.dose;
            continue;
        }
        let shown = shot.dose
            + if room.includes_screening {
                screened
            } else {
                0.0
            };
        screened = 0.0;
        if !shot.saved {
            continue;
        }
        let dose = if shot.dosed {
            room.write(shown)
        } else {
            String::new()
        };
        shot.written = dose
            .parse::<f64>()
            .ok()
            .map(|value| if room.gym2 { value } else { value * 1e-5 });
        let time = match room.image_time {
            0 => clock(shot.at),
            1 => clock(shot.at) + ".000",
            2 => format!("{}.{}", clock(shot.at), 100 + dice.below(800)),
            3 => clock(shot.at)[..4].to_string(),
            4 => "000000".to_string(),
            _ => String::new(),
        };
        let event = if room.image_events {
            shot.event.as_str()
        } else {
            ""
        };
        let own = match room.views {
            Views::Shared => format!("{description} {}", room.view_exam(exam).1[0]),
            _ => room.described(exam, shot.view, Views::Series),
        };
        let position = if matches!(room.views, Views::ViewPosition | Views::Shared) {
            room.view_exam(exam).1[shot.view]
        } else {
            ""
        };
        for copy in 0..=shot.copies {
            let instance = format!("1.6.{exam}.{n}.{copy}");
            save(Image {
                description: &own,
                view: position,
                dose: &dose,
                time: &time,
                event,
                sop_instance: &instance,
                ..Image::default()
            });
        }
    }

    // A picture that the device makes of the first two shots, with the sum of their doses.
    let two: Vec<&Shot> = shots
        .iter()
        .filter(|shot| shot.written.is_some())
        .take(2)
        .collect();
    if room.composites && room.image_events && two.len() == 2 && dice.chance(40) {
        let dose = room.write(two[0].written.unwrap() + two[1].written.unwrap());
        let (time, event) = (
            clock(two[1].at + 1),
            format!("{}\\{}", two[0].event, two[1].event),
        );
        let instance = format!("1.6.{exam}.98");
        save(Image {
            description: "",
            dose: &dose,
            time: &time,
            event: &event,
            sop_instance: &instance,
            ..Image::default()
        });
    }
    if room.screenshot > 0 && !two.is_empty() && dice.chance(50) {
        let all = room.write(shots.iter().map(|shot| shot.dose).sum());
        let dose = if room.screenshot == 2 {
            all.as_str()
        } else {
            ""
        };
        let instance = format!("1.6.{exam}.99");
        save(Image {
            description: "",
            dose,
            class: SECONDARY_CAPTURE,
            sop_instance: &instance,
            ..Image::default()
        });
    }

    let reported = dice.chance(room.reports);
    if reported {
        let sets: Vec<Vec<Shot>> = match room.report_style {
            0 => vec![shots.clone()],
            1 => (1..=shots.len()).map(|n| shots[..n].to_vec()).collect(),
            2 => shots.iter().map(|shot| vec![shot.clone()]).collect(),
            _ => vec![shots.clone(), shots.clone()],
        };
        for (n, mut set) in sets.into_iter().enumerate() {
            if room.shuffled {
                let start = dice.below(set.len());
                set.rotate_left(start);
            }
            let file = format!("{exam}/SR{n}");
            write_dose_report(room, folder, exam, &file, &study, &date, &set);
            folder.edit(&file, |object| {
                object.put(words(Tag(0x0008, 0x1030), VR::LO, description));
                object.put(words(Tag(0x0010, 0x1010), VR::AS, age));
            });
        }
    }
    (shots, reported)
}

fn write_dose_report(
    room: &Room,
    folder: &Folder,
    exam: usize,
    file: &str,
    study: &str,
    date: &str,
    shots: &[Shot],
) {
    let (unit, size) = room.report_unit;
    let value = |dose: f64| scientific(dose / size, room.report_digits);
    let total = number(
        ("113722", "Dose Area Product Total"),
        &value(shots.iter().map(|shot| shot.dose).sum()),
        unit,
    );
    let mut content = vec![container(ACCUMULATED, vec![total])];
    for shot in shots {
        let mut line = vec![number(DAP, &value(shot.dose), unit)];
        let moment = format!("{date}{}", clock(shot.at + room.shift));
        if room.report_time < 3 {
            line.push(started(&(moment + ["", ".000", "+0100"][room.report_time])));
        }
        if room.report_events {
            line.push(event_uid(&shot.event));
        }
        if room.views == Views::ReportOnly {
            let protocol = room.described(exam, shot.view, Views::ReportOnly);
            line.push(text(("125203", "Acquisition Protocol"), &protocol));
        }
        content.push(container(EVENT, line));
    }
    folder.sr(file, XRAY_DOSE_SR, study, content);
    folder.edit(file, |object| {
        object.put(words(Tag(0x0008, 0x0020), VR::DA, date));
    });
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.06 * a.max(b)
}

/// Find a place in `truth` for every listed value (`can`: where it fits), moving others if needed.
fn place(
    value: usize,
    can: &[Vec<usize>],
    tried: &mut Vec<usize>,
    taken: &mut BTreeMap<usize, usize>,
) -> bool {
    for &spot in &can[value] {
        if tried.contains(&spot) {
            continue;
        }
        tried.push(spot);
        if taken
            .get(&spot)
            .copied()
            .is_none_or(|other| place(other, can, tried, taken))
        {
            taken.insert(spot, value);
            return true;
        }
    }
    false
}

/// What is wrong with a row, if anything.
fn fault(shots: &[Shot], reported: bool, listed: &[f64], images: usize) -> Option<&'static str> {
    // Without a report nobody can know of a shot that left no picture.
    let known: Vec<&Shot> = shots.iter().filter(|shot| shot.saved || reported).collect();
    // A shot may be listed with the value of its image or that of the report.
    let truth: Vec<Vec<f64>> = known
        .iter()
        .map(|shot| {
            shot.written
                .into_iter()
                .chain(reported.then_some(shot.dose))
                .collect::<Vec<_>>()
        })
        .filter(|values| !values.is_empty())
        .collect();
    let fits = |value: f64, factor: f64| {
        let same = |may: &f64| close(may * factor, value);
        (0..truth.len())
            .filter(|&n| truth[n].iter().any(same))
            .collect::<Vec<usize>>()
    };
    let can: Vec<Vec<usize>> = listed.iter().map(|&value| fits(value, 1.0)).collect();
    let mut taken = BTreeMap::new();
    let lost: Vec<f64> = (0..listed.len())
        .filter(|&n| !place(n, &can, &mut Vec::new(), &mut taken))
        .map(|n| listed[n])
        .collect();
    let free = |spots: Vec<usize>| spots.iter().any(|spot| !taken.contains_key(spot));
    if lost
        .iter()
        .any(|&value| free(fits(value, 1e5)) || free(fits(value, 1e-5)))
    {
        return Some("a value in the wrong unit");
    }
    match listed.len().cmp(&truth.len()) {
        std::cmp::Ordering::Greater => Some("too many doses"),
        std::cmp::Ordering::Less => Some("too few doses"),
        std::cmp::Ordering::Equal if !lost.is_empty() => Some("a wrong value"),
        std::cmp::Ordering::Equal => (images != known.len()).then_some("a wrong number of images"),
    }
}

/// Every file and folder gets a random name, so that another one comes first.
fn rename_all(folder: &Path, dice: &mut Dice) {
    let entries: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    for (n, path) in entries.iter().enumerate() {
        if path.is_dir() {
            rename_all(path, dice);
        }
        let name = format!("x{:04}-{n}", dice.below(10_000));
        std::fs::rename(path, path.with_file_name(name)).unwrap();
    }
}

fn keep(archive: &Folder, target: &Path) {
    for exam in std::fs::read_dir(archive.path("")).unwrap().flatten() {
        let folder = target.join(exam.file_name());
        std::fs::create_dir_all(&folder).unwrap();
        for file in std::fs::read_dir(exam.path()).unwrap().flatten() {
            std::fs::copy(file.path(), folder.join(file.file_name())).unwrap();
        }
    }
}

#[test]
fn simulated_exams_are_right_or_named() {
    let setting = |name: &str, otherwise: u64| {
        std::env::var(name).map_or(otherwise, |value| value.parse().unwrap())
    };
    let mut show = setting("SHOW", 0);
    let (mut exams, mut named) = (0, 0);
    // For each fault: how many exams without a hint, and how many with one.
    let mut faults: BTreeMap<&str, [usize; 2]> = BTreeMap::new();
    for seed in 1..=setting("RUNS", 400) {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (room, folder) = (Room::new(seed as usize, &mut dice), Folder::new());
        let happened: Vec<_> = (0..1 + dice.below(4))
            .map(|exam| write_exam(&mut dice, &room, &folder, exam))
            .collect();
        if let Ok(kept) = std::env::var("KEEP") {
            keep(&folder, &Path::new(&kept).join(format!("{seed:04}")));
        }
        let result = folder.scan();
        let notes = notes(&result);
        rename_all(&folder.path(""), &mut Dice(seed ^ 0x5555_5555));
        assert_eq!(
            folder.scan().records,
            result.records,
            "archive {seed} changed when its files were renamed"
        );
        for (exam, (shots, reported)) in happened.iter().enumerate() {
            exams += 1;
            let date = format!("{}/01/2023", 10 + exam);
            let rows: Vec<_> = result
                .records
                .iter()
                .filter(|record| record.date == date)
                .collect();
            assert_eq!(
                rows.len(),
                1,
                "archive {seed}: {:#?}",
                audit_support::rows(&result)
            );
            let (.., name, age) = room.exam(exam);
            assert_eq!(
                (rows[0].exam_type.as_str(), rows[0].age),
                (name, Some(age)),
                "archive {seed}, exam {exam}"
            );
            let cells = doses(rows[0]);
            let listed: Vec<f64> = cells
                .iter()
                .map(|cell| cell.split(' ').next().unwrap().parse().unwrap())
                .collect();
            // The user is told if the notes name the exam, or if a value is highlighted.
            let in_notes = notes.contains(&date);
            let told = in_notes || cells.iter().any(|cell| cell.contains("HIGHLIGHTED"));
            let Some(fault) = fault(shots, *reported, &listed, rows[0].images_taken) else {
                named += usize::from(in_notes);
                continue;
            };
            faults.entry(fault).or_default()[usize::from(told)] += 1;
            if !told && show > 0 {
                show -= 1;
                println!("\narchive {seed}, exam {exam}: {fault}\n{room:?}");
                for Shot {
                    dose,
                    at,
                    screening,
                    saved,
                    copies,
                    written,
                    ..
                } in shots
                {
                    let kind = if *screening { "screening" } else { "shot" };
                    println!(
                        "  {} {kind} {dose:.3e}, saved {saved}, image says {written:?}, copies {copies}",
                        clock(*at)
                    );
                }
                println!(
                    "  report: {reported}; listed: {cells:?}, images {}",
                    rows[0].images_taken
                );
            }
        }
    }
    let silent: usize = faults.values().map(|[silent, _]| silent).sum();
    let told: usize = faults.values().map(|[_, told]| told).sum();
    println!(
        "\n{exams} exams; wrong without a hint {silent}, wrong with a hint {told}; right, but in the notes {named}"
    );
    for (fault, [silent, told]) in &faults {
        println!("  {fault}: {silent} without a hint, {told} with one");
    }
    // At most one exam in two hundred may be wrong without a word.
    assert!(
        silent * 200 <= exams,
        "{silent} of {exams} exams are wrong, and nothing says so: {faults:?}"
    );
}

/// The same rooms, but the shots of an exam are of two projections, which a room writes in the series description, in
/// ViewPosition, in its dose report alone, or nowhere; or it writes one in every description and the truth in
/// ViewPosition. Every value must be listed once, and none beside the other
/// projection.
#[test]
fn simulated_projections_never_take_each_others_values() {
    let runs: u64 = std::env::var("RUNS").map_or(400, |value| value.parse().unwrap());
    let (mut exams, mut split, mut strays) = (0, 0, 0);
    let mut faults: BTreeMap<&str, [usize; 2]> = BTreeMap::new();
    let mut wrong_view = Vec::new();
    for seed in 1..=runs {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (mut room, folder) = (Room::new(seed as usize, &mut dice), Folder::new());
        let kinds = [
            Views::Series,
            Views::ViewPosition,
            Views::ReportOnly,
            Views::Nowhere,
            Views::Shared,
        ];
        room.views = kinds[(seed / 3) as usize % kinds.len()];
        let happened: Vec<_> = (0..1 + dice.below(4))
            .map(|exam| write_exam(&mut dice, &room, &folder, exam))
            .collect();
        if let Ok(kept) = std::env::var("KEEP") {
            keep(&folder, &Path::new(&kept).join(format!("v{seed:04}")));
        }
        let result = folder.scan();
        let notes = notes(&result);
        rename_all(&folder.path(""), &mut Dice(seed ^ 0x5555_5555));
        assert_eq!(
            folder.scan().records,
            result.records,
            "archive {seed} changed when its files were renamed"
        );
        for (exam, (shots, reported)) in happened.iter().enumerate() {
            exams += 1;
            let date = format!("{}/01/2023", 10 + exam);
            let rows: Vec<_> = (result.records.iter())
                .filter(|record| record.date == date)
                .collect();
            let (_, views, _, name, age) = room.view_exam(exam);
            // A description that all pictures share can only be seen through where they are of two projections.
            let saved: BTreeSet<usize> = (shots.iter())
                .filter(|shot| shot.saved)
                .map(|shot| shot.view)
                .collect();
            let unknowable = room.views == Views::Shared && saved.len() < 2;
            let all = || audit_support::rows(&result);
            assert!(!rows.is_empty(), "archive {seed}: {:#?}", all());
            split += usize::from(rows.len() > 1);
            let (mut listed, mut images, mut highlighted) = (Vec::new(), 0, false);
            let viewed = |row: &&dicom_to_excel::scan::StudyRecord| {
                views
                    .iter()
                    .position(|&view| row.exam_type == format!("{name} {view}"))
            };
            for row in &rows {
                let view = viewed(row);
                assert!(
                    (view.is_some() || row.exam_type == name) && row.age == Some(age),
                    "archive {seed}, exam {exam}: {:#?}",
                    all()
                );
                assert!(
                    room.views != Views::Nowhere || view.is_none() && rows.len() == 1,
                    "archive {seed}, exam {exam}: nothing says a projection: {:#?}",
                    all()
                );
                images += row.images_taken;
                for cell in doses(row) {
                    let value: f64 = cell.split(' ').next().unwrap().parse().unwrap();
                    highlighted |= cell.contains("HIGHLIGHTED");
                    listed.push(value);
                    let Some(view) = view.filter(|_| !unknowable) else {
                        continue;
                    };
                    let of = |wanted: bool| {
                        shots.iter().any(|shot| {
                            // Screening is no picture of any projection: its value may stand with one.
                            (shot.view == view) == wanted
                                && (wanted || !shot.screening)
                                && (shot.saved || *reported)
                                && shot
                                    .written
                                    .into_iter()
                                    .chain(reported.then_some(shot.dose))
                                    .any(|truth| close(truth, value))
                        })
                    };
                    if !of(true) && of(false) {
                        // A line of the report that names no projection goes with the only one there is.
                        let only = rows.iter().filter(|row| viewed(row).is_some()).count() == 1;
                        if cell.contains("(report)") && only && room.views != Views::ReportOnly {
                            strays += 1;
                        } else {
                            wrong_view
                                .push(format!("archive {seed}, exam {exam}: {cell} {room:?}"));
                        }
                    }
                }
            }
            if let Some(fault) = fault(shots, *reported, &listed, images) {
                faults.entry(fault).or_default()
                    [usize::from(notes.contains(&date) || highlighted)] += 1;
            }
        }
    }
    let silent: usize = faults.values().map(|[silent, _]| silent).sum();
    println!(
        "\n{exams} exams, {split} split into rows; {strays} values of a report alone under the only projection"
    );
    for (fault, [silent, told]) in &faults {
        println!("  {fault}: {silent} without a hint, {told} with one");
    }
    assert!(
        wrong_view.is_empty(),
        "{} values beside another projection: {:#?}",
        wrong_view.len(),
        &wrong_view[..wrong_view.len().min(5)]
    );
    assert!(
        silent * 200 <= exams,
        "{silent} of {exams} exams are wrong, and nothing says so: {faults:?}"
    );
    // The test is worth nothing if the rows are never split.
    assert!(split * 8 > exams, "{split} of {exams}");
}
