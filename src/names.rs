//! What an exam is called: one name for each kind of exam, whatever words the devices use.
//!
//! `of_file` reads one file, `of_exam` joins the files of an exam, `Name::write` makes the text of the workbook.

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use regex::{Captures, Regex};

/// Body parts: the Italian name, the English one, other words for it, and words that mean both sides.
/// "-" there: nobody has two of it. These rows come first: a name lists its parts in this order, and a word such as
/// HEAD in FIBULA HEAD must stand beside the bone when the name is read again.
const PARTS: &[[&str; 4]] = &[
    ["TORACE", "CHEST", "THORAX", "-"],
    ["STERNO", "STERNUM", "", "-"],
    ["ADDOME", "ABDOMEN", "", "-"],
    ["CRANIO", "SKULL", "HEAD", "-"],
    ["OSSA FACCIALI", "FACIAL BONES", "MASSICCIO FACCIALE", "-"],
    ["OSSA NASALI", "NASAL BONES", "NASAL BONE", "-"],
    ["SENI PARANASALI", "PARANASAL SINUSES", "SINUSES", "-"],
    ["MANDIBOLA", "MANDIBLE", "JAW", "-"],
    ["COLLO", "NECK", "", "-"],
    [
        "COLONNA CERVICALE",
        "CERVICAL SPINE",
        "CERVICALE|CERVICAL|RACHIDE CERVICALE|SPINE CERVICAL|C SPINE|CSPINE|CERV SPINE|SPINE CERV|COLONNA CERV|\
         RACHIDE CERV",
        "-",
    ],
    [
        "COLONNA DORSALE",
        "THORACIC SPINE",
        "DORSALE|RACHIDE DORSALE|COLONNA TORACICA|RACHIDE TORACICO|SPINE THORACIC|DORSAL SPINE|T SPINE|TSPINE|D SPINE|\
         THOR SPINE|SPINE THOR|COLONNA DORS|RACHIDE DORS",
        "-",
    ],
    [
        "COLONNA DORSOLOMBARE",
        "THORACOLUMBAR SPINE",
        "DORSOLOMBARE|DORSO LOMBARE|RACHIDE DORSOLOMBARE|COLONNA DORSO LOMBARE|RACHIDE DORSO LOMBARE|\
         THORACO LUMBAR SPINE|DORSOLUMBAR SPINE|TL SPINE|T L SPINE",
        "-",
    ],
    [
        "COLONNA LOMBARE",
        "LUMBAR SPINE",
        "LOMBARE|LUMBAR|RACHIDE LOMBARE|SPINE LUMBAR|L SPINE|LSPINE|LUMB SPINE|SPINE LUMB|COLONNA LOMB|RACHIDE LOMB",
        "-",
    ],
    [
        "COLONNA LOMBOSACRALE",
        "LUMBOSACRAL SPINE",
        "LOMBOSACRALE|LUMBOSACRAL|RACHIDE LOMBOSACRALE|COLONNA LOMBO SACRALE|RACHIDE LOMBO SACRALE|SPINE LUMBOSACRAL|\
         LUMBO SACRAL SPINE|COLONNA L S|RACHIDE L S|COLONNA LS|RACHIDE LS|L S SPINE|LS SPINE|LSSPINE",
        "-",
    ],
    [
        "COLONNA IN TOTO",
        "WHOLE SPINE",
        "FULL SPINE|ENTIRE SPINE|RACHIDE IN TOTO",
        "-",
    ],
    ["COLONNA", "SPINE", "RACHIDE", "-"],
    ["SACRO", "SACRUM", "", "-"],
    ["COCCIGE", "COCCYX", "", "-"],
    ["BACINO", "PELVIS", "", "-"],
    ["COSTOLE", "RIBS", "RIB|COSTOLA|COSTA|COSTE", ""],
    ["CLAVICOLA", "CLAVICLE", "", "CLAVICOLE|CLAVICLES"],
    ["SCAPOLA", "SCAPULA", "", "SCAPOLE|SCAPULAE"],
    [
        "MAMMELLA",
        "BREAST",
        "MAMMOGRAFIA|MAMMOGRAPHY",
        "MAMMELLE|BREASTS",
    ],
    ["ORBITA", "ORBIT", "", "ORBITE|ORBITS"],
    ["ANCA", "HIP", "", "ANCHE|HIPS"],
    [
        "TESTA FEMORE",
        "FEMORAL HEAD",
        "TESTA FEMORALE|FEMUR HEAD|HEAD FEMUR",
        "",
    ],
    [
        "COLLO FEMORE",
        "FEMORAL NECK",
        "COLLO FEMORALE|FEMUR NECK|NECK FEMUR",
        "",
    ],
    ["FEMORE", "FEMUR", "", "FEMORI|FEMURS"],
    ["COSCIA", "THIGH", "", "COSCE|THIGHS"],
    ["GINOCCHIO", "KNEE", "", "GINOCCHIA|GINOCCHI|KNEES"],
    ["ROTULA", "PATELLA", "", "ROTULE|PATELLAE"],
    ["GAMBA", "LEG", "LOWER LEG", "GAMBE|LEGS"],
    ["TIBIA", "TIBIA", "TIB", "TIBIE|TIBIAS"],
    ["PERONE", "FIBULA", "FIB", "PERONI|FIBULAS"],
    ["CAVIGLIA", "ANKLE", "", "CAVIGLIE|ANKLES"],
    ["COLLO PIEDE", "INSTEP", "", ""],
    ["CALCAGNO", "CALCANEUS", "HEEL", "CALCAGNI|HEELS"],
    ["PIEDE", "FOOT", "", "PIEDI|FEET"],
    ["DITO PIEDE", "TOE", "TOES|DITA PIEDE", "DITA PIEDI"],
    ["SPALLA", "SHOULDER", "", "SPALLE|SHOULDERS"],
    [
        "TESTA OMERO",
        "HUMERAL HEAD",
        "TESTA OMERALE|HUMERUS HEAD|HEAD HUMERUS",
        "",
    ],
    ["OMERO", "HUMERUS", "", "OMERI"],
    ["BRACCIO", "ARM", "UPPER ARM", "BRACCIA|ARMS"],
    ["GOMITO", "ELBOW", "", "GOMITI|ELBOWS"],
    [
        "CAPITELLO RADIALE",
        "RADIAL HEAD",
        "RADIUS HEAD|HEAD RADIUS",
        "",
    ],
    ["AVAMBRACCIO", "FOREARM", "", "AVAMBRACCI|FOREARMS"],
    ["RADIO", "RADIUS", "", ""],
    ["ULNA", "ULNA", "", "ULNE"],
    ["POLSO", "WRIST", "", "POLSI|WRISTS"],
    ["MANO", "HAND", "", "MANI|HANDS"],
    ["POLLICE", "THUMB", "", "POLLICI|THUMBS"],
    [
        "DITO",
        "FINGER",
        "FINGERS|DITA|DITO MANO|DITA MANO",
        "DITA MANI",
    ],
];

const SIDES: &[[&str; 3]] = &[
    ["DX", "RIGHT", "RT|DESTRO|DESTRA"],
    ["SX", "LEFT", "LT|SIN|SINISTRO|SINISTRA"],
];
/// The same two sides, in one letter.
const LETTERS: [&str; 2] = ["R", "L"];
const BOTH: &str = "BOTH|BILATERAL|BILATERALE|BILATERALI|BILAT|BIL";

const VIEWS: &[[&str; 3]] = &[
    ["AP", "AP", "A P"],
    ["PA", "PA", "P A"],
    ["LL", "LAT", "LATERAL|LATERALE|RL|L L|LATERO LATERALE"],
    ["OBL", "OBL", "OBLIQUE|OBLIQUA|OBLIQUO"],
    ["AX", "AX", "AXIAL|ASSIALE|SKYLINE"],
    ["TANGENZIALE", "TANGENTIAL", ""],
    ["CC", "CC", ""],
    ["MLO", "MLO", ""],
    // The text itself says that there are several.
    [
        SEVERAL,
        SEVERAL,
        "PROIEZIONI|PROJECTIONS|VIEWS|DUE PROIEZIONI|TRE PROIEZIONI|TWO VIEWS|THREE VIEWS|\
                       2P|3P|4P|2 P|3 P|4 P|2V|3V|4V|2 V|3 V|4 V",
    ],
];
const SEVERAL: &str = "?";

/// How the patient stood or lay, what the picture was taken with, and words that say nothing.
const IGNORED: &str = "ORTO|ORTHO|ORTOSTATISMO|CLINO|CLINOSTATISMO|ERECT|SUPINE|SUPINO|PRONE|PRONO|UPRIGHT|STANDING|\
                       RECUMBENT|DECUBITUS|DORSAL DECUBITUS|DECUBITO DORSALE|IN PIEDI|IN|GRID|TABLE|WALL|BUCKY|C ARM|\
                       RX|XR|XRAY|X RAY|CR|DR|RADIOGRAFIA|RADIOGRAPHY|PROIEZIONE|PROJECTION|VIEW|JOINT|ARTICOLAZIONE|STANDARD|ROUTINE|GENERAL|\
                       SENZA DESCRIZIONE|NO DESCRIPTION";
/// Left out before anything is looked up, as in TESTA DEL FEMORE.
const LINKS: [&str; 8] = ["DEL", "DELLO", "DELLA", "DELL", "DEI", "DELLE", "DI", "OF"];
/// Between two things. No phrase reaches from one to the other: COLLO E FEMORE is no COLLO FEMORE.
const AND: [&str; 3] = ["E", "ED", "AND"];
/// These are one thing, although there is a slash.
static ABBREVIATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(L/S|L/L|A/P|P/A|T/L)\b").expect("built-in pattern is valid"));
/// C/SPINE, L/SPINE and so on: the slash is part of the level of the spine.
static SPINE_LEVEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(C|T|L|D|LS|TL)/SPINE\b").expect("built-in pattern is valid"));
/// HAND(S) is HAND: a plural, and no second word.
static PLURAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\p{L}{3,})\(E?S\)").expect("built-in pattern is valid"));
/// In DX HAND LEFT, DX is the kind of device.
static DEVICE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^DX\b(.*\b(RIGHT|LEFT|RT|LT)\b)").expect("built-in pattern is valid")
});
/// A part of a description that begins so is about the processing of the picture, such as STYLE_M.
const PROCESSING: [&str; 5] = ["STYLE", "PROC", "MENU", "MODE", "FILTER"];

fn is_number(word: &str) -> bool {
    word.bytes().all(|b| b.is_ascii_digit())
}

/// The number of a series, a finger or a picture.
fn is_numbering(word: &str) -> bool {
    is_number(word) || ["I", "II", "III", "IV", "V"].contains(&word)
}

#[derive(Clone, Copy)]
enum Meaning {
    Part(usize),
    BothOf(usize),
    Side(usize),
    Letter(usize),
    Both,
    View(usize),
    Nothing,
}

static MEANINGS: LazyLock<HashMap<&str, Meaning>> = LazyLock::new(|| {
    let mut all = HashMap::new();
    let mut add = |words: &'static str, meaning: Meaning| {
        all.extend(
            words
                .split('|')
                .filter(|word| !word.is_empty())
                .map(|word| (word, meaning)),
        );
    };
    for (n, [italian, english, others, both]) in PARTS.iter().enumerate() {
        for words in [italian, english, others] {
            add(words, Meaning::Part(n));
        }
        add(both.trim_matches('-'), Meaning::BothOf(n));
    }
    for (n, names) in SIDES.iter().enumerate() {
        names.iter().for_each(|words| add(words, Meaning::Side(n)));
        add(LETTERS[n], Meaning::Letter(n));
    }
    for (n, names) in VIEWS.iter().enumerate() {
        names.iter().for_each(|words| add(words, Meaning::View(n)));
    }
    add(BOTH, Meaning::Both);
    add(IGNORED, Meaning::Nothing);
    all
});

/// What a description says. The numbers are rows of the tables.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name {
    parts: BTreeSet<usize>,
    /// Words that no table has.
    others: Vec<String>,
    sides: BTreeSet<usize>,
    views: BTreeSet<usize>,
}

impl Name {
    pub fn read(text: &str) -> Name {
        let text = text.to_uppercase();
        let text = PLURAL.replace_all(&text, "$1");
        let text = text.replace('_', " ").replace(['+', '&'], " E ");
        let text = ABBREVIATION.replace_all(&text, |found: &Captures| found[0].replace('/', ""));
        let text = SPINE_LEVEL.replace_all(&text, "$1 SPINE");
        let text = DEVICE.replace(&text, "$1");
        let mut name = Name::default();
        let mut letters = BTreeSet::new();
        for part in text.split('/') {
            let words = part.split(|c: char| !c.is_alphanumeric());
            // RXTORACE.
            let mut words: Vec<&str> = words
                .map(|w| w.strip_prefix("RX").filter(|w| w.len() > 2).unwrap_or(w))
                .collect();
            words.retain(|word| !word.is_empty() && !LINKS.contains(word));
            if words.first().is_some_and(|word| PROCESSING.contains(word)) {
                continue;
            }
            let group = if name.is_known() {
                0
            } else {
                name.others.len()
            };
            words
                .split(|word| AND.contains(word))
                .for_each(|words| name.add(words.to_vec(), &mut letters));
            // Some devices write the group first: LOWER EXTREMITY/ANKLE LAT is an ankle.
            if name.is_known() {
                name.others.drain(..group);
            }
        }
        // SPINE/CERVICAL SPINE is one thing.
        if name
            .parts
            .iter()
            .filter(|&&n| PARTS[n][0].starts_with("COLONNA"))
            .count()
            > 1
        {
            name.parts.retain(|&n| PARTS[n][0] != "COLONNA");
        }
        if !name.has_sides() {
            name.sides.clear();
        } else if name.sides.is_empty() || letters.is_subset(&name.sides) {
            name.sides.extend(letters);
        } else {
            // In GOMITO DX L nobody can say what the L means. It stays as it is.
            name.others.extend(
                letters
                    .difference(&name.sides)
                    .map(|&n| LETTERS[n].to_string()),
            );
        }
        // The number of a series, a finger or a picture does not make another kind of exam.
        if name.is_known() {
            name.others.retain(|word| !is_numbering(word));
        } else if name.others.len() > 1
            && is_number(&name.others[0])
            && text.starts_with(&name.others[0])
        {
            name.others.remove(0);
        }
        name
    }

    /// Adds words between which there is neither a slash nor an AND.
    fn add(&mut self, mut words: Vec<&str>, letters: &mut BTreeSet<usize>) {
        // PIEDE DX V DITO is a toe, as V DITO PIEDE DX is.
        let limb = words
            .iter()
            .position(|word| ["PIEDE", "PIEDI", "MANO", "MANI"].contains(word));
        if let Some(limb) =
            limb.filter(|_| words.iter().any(|word| ["DITO", "DITA"].contains(word)))
        {
            let limb = words.remove(limb);
            let finger = words
                .iter()
                .position(|word| ["DITO", "DITA"].contains(word))
                .unwrap_or(0);
            words.insert(finger + 1, limb);
        }
        let mut found: Vec<(String, Option<Meaning>)> = Vec::new();
        let mut rest = &words[..];
        while !rest.is_empty() {
            // CERVICAL SPINE before SPINE.
            let known = (1..=rest.len().min(4))
                .rev()
                .map(|n| (n, MEANINGS.get(rest[..n].join(" ").as_str())));
            let (n, meaning) = { known }
                .find(|(_, meaning)| meaning.is_some())
                .unwrap_or((1, None));
            found.push((rest[..n].join(" "), meaning.copied()));
            rest = &rest[n..];
        }
        let limb = found.iter().any(|(_, meaning)| {
            matches!(meaning, Some(Meaning::Part(n) | Meaning::BothOf(n)) if PARTS[*n][3] != "-")
        });
        let unknown = found
            .iter()
            .any(|(text, meaning)| meaning.is_none() && !is_numbering(text));
        for (text, meaning) in found {
            // The neck of a bone is no neck and its head no skull. DORSALE may be the back of a hand.
            let doubtful = match text.as_str() {
                "HEAD" | "NECK" | "COLLO" => limb || unknown,
                "CERVICAL" | "CERVICALE" | "DORSALE" => limb,
                _ => false,
            };
            // In NECK/NECK SOFT TISSUE the first one has said it.
            let said = matches!(meaning, Some(Meaning::Part(n)) if self.parts.contains(&n));
            match meaning.filter(|_| !doubtful || said) {
                Some(Meaning::Part(n)) => {
                    self.parts.insert(n);
                }
                Some(Meaning::BothOf(n)) => {
                    self.parts.insert(n);
                    self.sides = BTreeSet::from([0, 1]);
                }
                Some(Meaning::Side(n)) => {
                    self.sides.insert(n);
                }
                Some(Meaning::Letter(n)) => {
                    letters.insert(n);
                }
                Some(Meaning::Both) => self.sides = BTreeSet::from([0, 1]),
                Some(Meaning::View(n)) => {
                    self.views.insert(n);
                }
                Some(Meaning::Nothing) => {}
                None if self.others.contains(&text) => {}
                None => self.others.push(text),
            }
        }
    }

    /// Nobody has two chests: in CHEST L LAT the L belongs to the projection.
    fn has_sides(&self) -> bool {
        !self.is_known() || self.parts.iter().any(|&n| PARTS[n][3] != "-")
    }

    /// Whether it names a body part of the table.
    pub fn is_known(&self) -> bool {
        !self.parts.is_empty()
    }

    /// Whether it says nothing about the exam. A side or a projection alone does not.
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty() && self.others.is_empty()
    }

    /// RX TIBIA + PERONE DX AP, or in English XR TIBIA + FIBULA RIGHT AP.
    pub fn write(&self, english: bool) -> String {
        if self.is_empty() {
            return if english {
                "XR (no description)"
            } else {
                "RX (senza descrizione)"
            }
            .to_string();
        }
        let column = usize::from(english);
        let list = |rows: &BTreeSet<usize>, table: &[[&'static str; 3]], sign: &str| {
            rows.iter()
                .map(|&n| table[n][column])
                .collect::<Vec<_>>()
                .join(sign)
        };
        let parts: Vec<&str> = self.parts.iter().map(|&n| PARTS[n][column]).collect();
        let view = if self.views.len() == 1 {
            list(&self.views, VIEWS, "")
        } else {
            String::new()
        };
        // After COLLO, unknown words would take it for one of them (COLLO OMERO) when the
        // name is read again. A "+" keeps them apart.
        let last_is_collo = self.parts.last().is_some_and(|&n| PARTS[n][0] == "COLLO");
        let plus = if last_is_collo && !self.others.is_empty() {
            "+"
        } else {
            ""
        };
        let words = [
            ["RX", "XR"][column].to_string(),
            parts.join(" + "),
            plus.to_string(),
            self.others.join(" "),
            list(&self.sides, SIDES, "/"),
            view.replace(SEVERAL, ""),
        ];
        words
            .into_iter()
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// What one tag says.
fn read_tag(text: Option<&str>) -> Name {
    // The standard allows 64 characters. A crafted file may hold far more.
    Name::read(&text.unwrap_or("").chars().take(200).collect::<String>())
}

/// The name that one file gives its exam. `texts` are its description tags as `DESCRIPTION_TAGS` lists them: how the
/// picture was processed, then the descriptions of series, study and so on, and last the body part.
pub fn of_file(texts: &[Option<&str>]) -> Name {
    let names: Vec<Name> = texts.iter().map(|&text| read_tag(text)).collect();
    let [processing, descriptions @ .., body_part] = names.as_slice() else {
        return Name::default();
    };
    let known = std::iter::once(processing)
        .chain(descriptions)
        .find(|name| name.is_known());
    // CLISMA OPACO says more than the body part ABDOMEN. Unknown words about the processing say least.
    let mut others = descriptions
        .iter()
        .chain([body_part, processing])
        .filter(|name| !name.is_empty());
    known.or_else(|| others.next()).cloned().unwrap_or_default()
}

/// The name of an exam, from the names that its pictures give it, the earliest first: what they have in common. The
/// second value says that they have nothing in common. Then the earliest one names the exam, without its projection.
pub fn of_exam(names: &[Name]) -> (Name, bool) {
    let known = names.iter().any(Name::is_known);
    let names: Vec<&Name> = names
        .iter()
        .filter(|name| !name.is_empty() && name.is_known() == known)
        .collect();
    let Some(first) = names.first() else {
        return (Name::default(), false);
    };
    let mut exam = (*first).clone();
    exam.parts
        .retain(|part| names.iter().all(|name| name.parts.contains(part)));
    exam.others
        .retain(|word| names.iter().all(|name| name.others.contains(word)));
    if exam.is_empty() || exam.is_known() != known {
        exam = (*first).clone();
        exam.views.clear();
        return (exam, true);
    }
    exam.sides = names
        .iter()
        .flat_map(|name| name.sides.iter().copied())
        .filter(|_| exam.has_sides())
        .collect();
    if names.iter().any(|name| name.views != first.views) {
        exam.views.clear();
    }
    (exam, false)
}

/// The one entry of a set, if it has just one.
fn only(set: &BTreeSet<usize>) -> Option<usize> {
    set.first().copied().filter(|_| set.len() == 1)
}

/// The projections and sides that descriptions state. Two that differ settle nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Stated {
    views: BTreeSet<usize>,
    sides: BTreeSet<usize>,
}

impl Stated {
    /// What `name` states of the exam called `of`: nothing if it speaks of another body part. A side that stands
    /// alone is not taken: DX is also a kind of device.
    fn by(name: &Name, of: &Name) -> Stated {
        if of.is_known() && name.is_known() && name.parts.is_disjoint(&of.parts) {
            return Stated::default();
        }
        let has_context = name.is_known() || !name.views.is_empty();
        Stated {
            views: name.views.clone(),
            sides: name.sides.iter().copied().filter(|_| has_context).collect(),
        }
    }

    pub(crate) fn add(&mut self, other: &Stated) {
        self.views.extend(&other.views);
        self.sides.extend(&other.sides);
    }

    fn view(&self) -> Option<usize> {
        only(&self.views).filter(|&n| VIEWS[n][0] != SEVERAL)
    }
}

/// What ViewPosition states. It holds codes such as AP, PA, LL, RL or LLO.
fn view_position(text: &str) -> Stated {
    let code = text.trim().to_uppercase();
    // Left and right lateral oblique.
    let name = read_tag(Some(match code.as_str() {
        "LLO" | "RLO" => "OBL",
        other => other,
    }));
    Stated {
        views: name.views,
        sides: BTreeSet::new(),
    }
}

/// What the tags of one picture say of its exam, for sorting a study into rows.
#[derive(Debug, Clone, Default)]
pub(crate) struct Label {
    /// What `of_file` makes of them.
    name: Name,
    /// What the descriptions of the picture itself state: of its processing and its series.
    own: Stated,
    /// Of its ViewPosition.
    position: Stated,
    /// Of its ProtocolName.
    protocol: Stated,
    /// What pictures of the same shot without a value state.
    twins: Stated,
}

/// The label of a picture, from its description tags and its ViewPosition.
pub(crate) fn label(texts: &[Option<&str>; 7], position: Option<&str>) -> Label {
    let name = of_file(texts);
    let [processing, series, _, _, _, protocol, _] = *texts;
    let stated = |text| Stated::by(&read_tag(text), &name);
    let mut own = stated(processing);
    own.add(&stated(series));
    let protocol = stated(protocol);
    Label {
        position: view_position(position.unwrap_or("")),
        own,
        protocol,
        name,
        twins: Stated::default(),
    }
}

/// What the descriptions of the whole study state: of the study, the requested and the performed procedure.
pub(crate) fn study_wide(texts: &[Option<&str>; 7]) -> Stated {
    let name = of_file(texts);
    let [_, _, study, requested, performed, _, _] = *texts;
    let mut stated = Stated::default();
    for text in [study, requested, performed] {
        stated.add(&Stated::by(&read_tag(text), &name));
    }
    stated
}

impl Label {
    /// The label of a line of a dose report that no picture has, from its Acquisition Protocol.
    pub(crate) fn of_line(protocol: &str) -> Label {
        let name = read_tag(Some(protocol));
        Label {
            own: Stated::by(&name, &name),
            name,
            ..Label::default()
        }
    }

    /// Adds what another file of the same shot says. The result is the same whichever comes first.
    pub(crate) fn add(&mut self, other: &Label) {
        let rank = |name: &Name| (!name.is_known(), name.is_empty(), name.clone());
        if rank(&other.name) < rank(&self.name) {
            self.name.clone_from(&other.name);
        }
        self.own.add(&other.own);
        self.position.add(&other.position);
        self.protocol.add(&other.protocol);
    }

    /// Adds what a picture without a value says of the same shot. What this one states itself stays.
    pub(crate) fn fill(&mut self, twin: &Label) {
        if !self.name.is_known() && twin.name.is_known() {
            self.name.clone_from(&twin.name);
        }
        if !twin.name.is_known() || twin.name.parts == self.name.parts {
            self.twins.add(&twin.own);
            self.twins.add(&twin.position);
        }
    }

    /// The projection that each field of this picture states: its own descriptions, its line of the dose report (`line`
    /// is that one's Acquisition Protocol), its ViewPosition, its ProtocolName, and pictures without a value of the
    /// same shot.
    pub(crate) fn views(&self, line: &str) -> [Option<usize>; SOURCES] {
        let line = read_tag(Some(line));
        let line = Stated::by(
            &line,
            if self.name.is_known() {
                &self.name
            } else {
                &line
            },
        );
        [
            self.own.view(),
            line.view(),
            self.position.view(),
            self.protocol.view(),
            self.twins.view(),
        ]
    }

    /// The name of this one picture. Of the fields that state a projection, the first in `weight` is believed. What
    /// only the descriptions of the whole study state is left to [`settle`].
    pub(crate) fn name(&self, line: &str, weight: &[usize; SOURCES]) -> Name {
        let views = self.views(line);
        let line = read_tag(Some(line));
        let mut name = if !self.name.is_known() && line.is_known() {
            line.clone()
        } else {
            self.name.clone()
        };
        name.views.clear();
        if let Some(view) = weight.iter().find_map(|&field| views[field]) {
            name.views = BTreeSet::from([view]);
        }
        let line = Stated::by(&line, &name);
        let fields = [
            &self.own,
            &line,
            &self.position,
            &self.protocol,
            &self.twins,
        ];
        if name.has_sides()
            && let Some(side) = fields.iter().find_map(|field| only(&field.sides))
        {
            name.sides = BTreeSet::from([side]);
        }
        name
    }
}

/// The fields of a picture that can state its projection.
pub(crate) const SOURCES: usize = 5;

/// Which field to believe where they disagree: the one that tells the most pictures of the study apart. A projection
/// that one field states alike for several pictures and no other for any is likely that of the visit, not of one
/// picture. Where this is even, the order of [`Label::views`] stands.
pub(crate) fn weight(views: &[[Option<usize>; SOURCES]]) -> [usize; SOURCES] {
    let mut order = std::array::from_fn(|field| field);
    order.sort_by_key(|&field| {
        let stated: Vec<usize> = views.iter().filter_map(|picture| picture[field]).collect();
        let different = stated.iter().collect::<BTreeSet<_>>().len();
        let shared = different == 1 && stated.len() > 1;
        std::cmp::Reverse((different, !shared))
    });
    order
}

/// Gives the names of one study's pictures what the study as a whole settles.
///
/// A name without a body part takes the study's, if it has just one. A name without a side takes the one side that
/// the other names of its body part and the study's descriptions state. The projection that the study's descriptions
/// state holds for every picture, unless one of them states another: then it says nothing of the rest.
pub(crate) fn settle(names: &mut [Name], general: &Stated, study: &Name) {
    let mut parts: Vec<BTreeSet<usize>> = names
        .iter()
        .filter(|name| name.is_known())
        .map(|name| name.parts.clone())
        .collect();
    parts.sort();
    parts.dedup();
    for name in names.iter_mut().filter(|name| !name.is_known()) {
        match parts.as_slice() {
            [one] => name.parts.clone_from(one),
            // No picture says more than the study's name does. What the picture states itself stays.
            [] if name.is_empty() => {
                let own = std::mem::replace(name, study.clone());
                if own.has_view() {
                    name.views = own.views;
                }
                if !own.sides.is_empty() {
                    name.sides = own.sides;
                }
            }
            _ => {}
        }
    }
    for part in &parts {
        let mut sides = general.sides.clone();
        sides.extend(
            names
                .iter()
                .filter(|name| name.parts == *part)
                .filter_map(|name| only(&name.sides)),
        );
        if let Some(side) = only(&sides) {
            for name in names.iter_mut() {
                if name.parts == *part && name.sides.is_empty() && name.has_sides() {
                    name.sides.insert(side);
                }
            }
        }
    }
    // What the descriptions of the whole study state holds for every picture, unless one of them says otherwise.
    if parts.len() <= 1
        && let Some(view) = general.view()
        && (names.iter()).all(|name| !name.has_view() || only(&name.views) == Some(view))
    {
        for name in names.iter_mut() {
            name.views = BTreeSet::from([view]);
        }
    }
}

impl Name {
    /// Whether it states one projection.
    pub(crate) fn has_view(&self) -> bool {
        only(&self.views).is_some_and(|n| VIEWS[n][0] != SEVERAL)
    }

    /// Whether the two state the same projection.
    pub(crate) fn same_view(&self, other: &Name) -> bool {
        self.views == other.views
    }

    pub(crate) fn drop_view(&mut self) {
        self.views.clear();
    }

    /// What sets a row apart: the body parts, the sides and the projection; of an exam that no table knows, its words.
    pub(crate) fn row_key(&self) -> Name {
        let mut key = self.clone();
        if key.is_known() {
            key.others.clear();
        }
        if !key.has_view() {
            key.views.clear();
        }
        key
    }

    /// Whether this says nothing that `other` does not: the same body parts, and no other side or projection.
    pub(crate) fn says_no_more(&self, other: &Name) -> bool {
        self.may_be_of(other) && (!self.has_view() || self.views == other.views)
    }

    /// Whether two names can be of one shot: the same body parts, and no two sides or projections that differ.
    pub(crate) fn may_be_one_shot(&self, other: &Name) -> bool {
        self.parts == other.parts
            && (self.sides.is_empty() || other.sides.is_empty() || self.sides == other.sides)
            && (!self.has_view() || !other.has_view() || self.views == other.views)
    }

    /// Whether this may be a shot of `other`: the same body parts, and the same side if this one states a side.
    pub(crate) fn may_be_of(&self, other: &Name) -> bool {
        self.parts == other.parts && (self.sides.is_empty() || self.sides == other.sides)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The English workbook is a translation of the Italian name, so nothing may be lost on the way.
    #[test]
    fn a_name_is_read_back_as_it_was_written() {
        let texts = |table: &[[&'static str; 3]]| {
            table
                .iter()
                .map(|row| row[0])
                .chain([""])
                .collect::<Vec<_>>()
        };
        for (n, one) in PARTS.iter().enumerate() {
            for two in &PARTS[n..] {
                for side in texts(SIDES).into_iter().chain(["DX/SX"]) {
                    for view in texts(&VIEWS[..VIEWS.len() - 1]) {
                        let name = Name::read(&format!("{}/{} {side} {view}", one[0], two[0]));
                        let [italian, english] = [name.write(false), name.write(true)];
                        assert!(
                            italian.contains(one[0]) && italian.contains(two[0]),
                            "{one:?} {two:?} {italian}"
                        );
                        assert_eq!(
                            [Name::read(&italian), Name::read(&english)],
                            [name.clone(), name],
                            "{italian}"
                        );
                        // Words that no table has are not translated, but stay.
                        let text = format!("{}/{} SOTTO CARICO {side} {view}", one[0], two[0]);
                        let italian = Name::read(&text).write(false);
                        assert!(italian.contains("SOTTO CARICO"), "{italian}");
                        assert_eq!(Name::read(&italian).write(false), italian);
                    }
                }
            }
        }
        assert!(PARTS.is_sorted_by_key(|row| row[3] != "-"));
        assert_eq!(Name::read(&Name::default().write(true)), Name::default());
        assert_eq!(Name::read(&Name::default().write(false)), Name::default());
    }

    #[test]
    fn no_word_stands_for_two_things() {
        let tables = PARTS
            .iter()
            .flatten()
            .chain(SIDES.iter().flatten())
            .chain(VIEWS.iter().flatten());
        let mut words: Vec<&str> = tables
            .chain([&BOTH, &IGNORED])
            .chain(&LETTERS)
            .flat_map(|words| words.split('|'))
            .collect();
        words.retain(|word| !["", "-"].contains(word));
        let mut seen = HashMap::new();
        for word in words {
            *seen.entry(word).or_insert(0) += 1;
        }
        // Written the same in both languages.
        for word in [
            "ULNA", "TIBIA", "AP", "PA", "OBL", "AX", "CC", "MLO", SEVERAL,
        ] {
            assert_eq!(seen.remove(word), Some(2), "{word}");
        }
        seen.retain(|_, count| *count > 1);
        assert!(seen.is_empty(), "{seen:?}");
    }
}
