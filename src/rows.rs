//! Which of a study's pictures and report lines make which row of the sheet: one row for each name that the exam
//! gives, so that a value stands beside its projection.
//!
//! Nothing is guessed. A projection comes from the picture's own tags or its report line, never from its neighbours.
//! The caller keeps a study on one row where its values cannot be told apart.

use crate::dose_report::{MAX_PAIRS, ReportDose};
use crate::matching::{self, Pictured, evidence};
use crate::names::{self, Label, Name, SOURCES, Stated};

/// A line of a report is that of a picture without a value if they are this close in time, in seconds, and no other
/// picture is as close.
const SAME_SHOT: u32 = 5;

/// Whose a listed value is: a picture's, also where the report's figure is listed for it, or that of a line of the
/// report alone.
#[derive(Clone, Copy)]
pub(crate) enum Member {
    Image(usize),
    Line(usize),
}

/// One picture, as sorting needs it.
pub(crate) struct Picture<'a> {
    pub label: &'a Label,
    /// Irradiation Event UID, and when it was taken.
    pub event: &'a str,
    pub taken: (&'a str, &'a str),
}

/// What of a study is sorted into rows.
pub(crate) struct Sorted<'a> {
    /// The pictures with a value, and those without one, first taken first.
    pub images: Vec<Picture<'a>>,
    pub silent: Vec<Picture<'a>>,
    /// The lines of its dose reports.
    pub lines: &'a [ReportDose],
    /// For each picture with a value: its line, the line whose value is listed instead of its own, and what matching
    /// saw of it.
    pub line_of: &'a [Option<usize>],
    pub instead: &'a [Option<usize>],
    pub pictured: &'a [Pictured<'a>],
    /// The order in which the values are listed.
    pub order: &'a [Member],
    /// What the study as a whole is called, and what its descriptions state.
    pub name: &'a Name,
    pub general: &'a Stated,
}

/// The rows of a study.
pub(crate) struct Rows {
    /// Each row's name, in the order of the sheet.
    pub names: Vec<Name>,
    /// The row of each picture with a value, of each without one, and of each line of the report.
    pub images: Vec<usize>,
    pub silent: Vec<usize>,
    pub lines: Vec<usize>,
    /// The study was not sorted: all of it is on one row.
    pub whole: bool,
}

/// The projections that the pictures of a study state, those with a value first, each with its line of the report.
fn stated(study: &Sorted, line_of_silent: &[Option<usize>]) -> Vec<[Option<usize>; SOURCES]> {
    let lines = study.line_of.iter().chain(line_of_silent);
    (study.images.iter().chain(&study.silent))
        .zip(lines)
        .map(|(picture, &line)| {
            picture
                .label
                .views(line.map_or("", |r| &study.lines[r].protocol))
        })
        .collect()
}

impl Rows {
    /// The study on one row, as it is called: without its projection, if a picture of it states another.
    pub(crate) fn whole(study: &Sorted) -> Rows {
        let mut name = study.name.clone();
        let views = stated(study, &vec![None; study.silent.len()]);
        let weight = names::weight(&views);
        let contradicted = (study.images.iter().chain(&study.silent))
            .map(|picture| picture.label.name("", &weight))
            .chain(
                (study.lines.iter()).map(|line| Label::of_line(&line.protocol).name("", &weight)),
            )
            .any(|stated| stated.has_view() && !name.same_view(&stated));
        if name.has_view() && contradicted {
            name.drop_view();
        }
        Rows {
            names: vec![name],
            images: vec![0; study.images.len()],
            silent: vec![0; study.silent.len()],
            lines: vec![0; study.lines.len()],
            whole: true,
        }
    }
}

/// Whether nothing speaks as much for another pairing as for line `r` being that of the picture `of`, which counts
/// the pictures with a value first. Another that would change nothing does not count: the same value under the same
/// name.
fn certain(study: &Sorted, own: &[Name], of: usize, r: usize) -> bool {
    let images = study.images.len();
    let seen = |picture: usize| match picture.checked_sub(images) {
        None => {
            let seen = &study.pictured[picture];
            (seen.value, evidence(&study.lines[r], seen))
        }
        Some(silent) => {
            let silent = &study.silent[silent];
            let seen = Pictured {
                value: 0.0,
                step: 0.0,
                taken: silent.taken,
                event: silent.event,
            };
            (0.0, evidence(&study.lines[r], &seen))
        }
    };
    let (value, Some(weight)) = seen(of) else {
        return false;
    };
    let picture = |line: &ReportDose| {
        if of < images {
            evidence(line, &study.pictured[of])
        } else {
            let silent = &study.silent[of - images];
            let seen = Pictured {
                value: 0.0,
                step: 0.0,
                taken: silent.taken,
                event: silent.event,
            };
            evidence(line, &seen)
        }
    };
    let other_picture = (0..own.len()).filter(|&other| other != of).any(|other| {
        let (theirs, speaks) = seen(other);
        speaks >= Some(weight) && (theirs != value || own[other].row_key() != own[of].row_key())
    });
    let line = &study.lines[r];
    let other_line = study.lines.iter().enumerate().any(|(t, other)| {
        t != r
            && picture(other) >= Some(weight)
            && (other.value != line.value || other.protocol != line.protocol)
    });
    !other_picture && !other_line
}

/// The picture without a value that each of the lines `alone` belongs to, if one can be told: by the irradiation they
/// name, or else by the only picture taken at that moment.
fn tie(study: &Sorted, alone: &[usize]) -> Vec<Option<usize>> {
    let mut tied = vec![None; study.lines.len()];
    // A made-up study must not keep the program busy.
    if alone.len().saturating_mul(study.silent.len()) > MAX_PAIRS {
        return tied;
    }
    let mut taken = vec![false; study.silent.len()];
    for &r in alone {
        let line = &study.lines[r];
        let free: Vec<usize> = (0..study.silent.len()).filter(|&j| !taken[j]).collect();
        let named = free
            .iter()
            .find(|&&j| !line.event.is_empty() && line.event == study.silent[j].event);
        let found = named.copied().or_else(|| {
            let mut near = free.iter().copied().filter(|&j| {
                let other = &study.silent[j];
                let pictured = Pictured {
                    value: 0.0,
                    step: 0.0,
                    taken: other.taken,
                    event: other.event,
                };
                // Two that name different irradiations are two shots.
                (line.event.is_empty() || other.event.is_empty())
                    && matching::apart(&line.started, &pictured)
                        .is_some_and(|seconds| seconds <= SAME_SHOT)
            });
            near.next().filter(|_| near.next().is_none())
        });
        if let Some(j) = found {
            (taken[j], tied[r]) = (true, Some(j));
        }
    }
    tied
}

/// Sorts a study into one row for each name.
pub(crate) fn split(study: &Sorted) -> Rows {
    let (images, silent) = (study.images.len(), study.silent.len());
    let mut member_of_line: Vec<Option<usize>> = vec![None; study.lines.len()];
    for (i, line) in study.line_of.iter().enumerate() {
        if let Some(r) = *line {
            member_of_line[r] = Some(i);
        }
    }
    let alone: Vec<usize> = (0..study.lines.len())
        .filter(|&r| member_of_line[r].is_none())
        .collect();
    let mut line_of_silent = vec![None; silent];
    for (r, picture) in tie(study, &alone).into_iter().enumerate() {
        if let Some(j) = picture {
            member_of_line[r] = Some(images + j);
            line_of_silent[j] = Some(r);
        }
    }

    // The members of the rows: the pictures with a value, those without one, then the lines that no picture has.
    let protocol = |line: Option<usize>| line.map_or("", |r| study.lines[r].protocol.as_str());
    let weight = names::weight(&stated(study, &line_of_silent));
    let mut names: Vec<Name> = study
        .images
        .iter()
        .chain(&study.silent)
        .zip(study.line_of.iter().chain(&line_of_silent))
        .map(|(picture, &line)| picture.label.name(protocol(line), &weight))
        .collect();
    for r in 0..study.lines.len() {
        if member_of_line[r].is_none() {
            member_of_line[r] = Some(names.len());
            names.push(Label::of_line(&study.lines[r].protocol).name("", &weight));
        }
    }
    let first_line = images + silent;
    // A pair of a picture and a line may put a value on a row. Where matching had to choose, nothing is split.
    let own: Vec<Name> = study
        .images
        .iter()
        .chain(&study.silent)
        .map(|picture| picture.label.name("", &weight))
        .collect();
    let paired = study
        .line_of
        .iter()
        .enumerate()
        .filter_map(|(i, line)| line.map(|r| (i, r)));
    let tied =
        (line_of_silent.iter().enumerate()).filter_map(|(j, line)| line.map(|r| (images + j, r)));
    for (picture, r) in paired.chain(tied) {
        let said = Label::of_line(&study.lines[r].protocol).name("", &weight);
        let name = &names[picture];
        // Nothing is at stake where the picture states its name and value itself, and the line says nothing else.
        let at_stake = if picture < images {
            study.instead[picture] == Some(r)
                || own[picture].row_key() != name.row_key()
                || !said.is_empty() && !said.says_no_more(name)
        } else {
            said.row_key() != name.row_key()
        };
        if at_stake && !certain(study, &own, picture, r) {
            return Rows::whole(study);
        }
    }
    names::settle(&mut names, study.general, study.name);
    // Words that no table knows do not say that two pictures are two exams.
    if !names.iter().any(Name::is_known) {
        return Rows::whole(study);
    }

    // The rows in the order in which their values are listed, then those with pictures alone.
    let in_order = study
        .order
        .iter()
        .filter_map(|member| match *member {
            Member::Image(i) => Some(i),
            Member::Line(r) => member_of_line[r],
        })
        .chain(0..names.len());
    let keys: Vec<Name> = names.iter().map(Name::row_key).collect();
    let mut rows: Vec<&Name> = Vec::new();
    let mut row_of = vec![usize::MAX; names.len()];
    for member in in_order {
        if row_of[member] == usize::MAX {
            let found = rows.iter().position(|&row| *row == keys[member]);
            row_of[member] = found.unwrap_or_else(|| {
                rows.push(&keys[member]);
                rows.len() - 1
            });
        }
    }

    // Which rows have a member of the kind asked for.
    let has = |row: usize, kind: &dyn Fn(usize) -> bool| {
        (0..names.len()).any(|member| row_of[member] == row && kind(member))
    };
    let line = |member: usize| {
        member >= first_line || member >= images && line_of_silent[member - images].is_some()
    };
    let mut has_value: Vec<bool> = (0..rows.len())
        .map(|row| has(row, &|member| member < images || line(member)))
        .collect();
    let mut moved: Vec<usize> = (0..rows.len()).collect();

    // A row of nothing but report lines that no picture has, with no projection told: if only one other row could be
    // theirs, their values go there, as a shot that was taken again does.
    let untold: Vec<usize> = (0..rows.len())
        .filter(|&row| !rows[row].has_view() && !has(row, &|member| member < first_line))
        .collect();
    for &row in &untold {
        let mut homes = (0..rows.len())
            .filter(|&other| !untold.contains(&other) && rows[row].may_be_of(rows[other]));
        if let (Some(home), None) = (homes.next(), homes.next()) {
            (moved[row], has_value[home]) = (home, true);
        }
    }

    // A picture without a value may be the very one of a report line that no picture has. So a row of such pictures
    // goes to a row of such lines that says no more than it does, and one that states no projection either joins a row
    // that has a value.
    let lines_only: Vec<usize> = (0..rows.len())
        .filter(|&row| moved[row] == row && !has(row, &|member| member < first_line))
        .collect();
    // Lines that nothing names, beside pictures that no line is tied to: nothing tells which shots are which.
    if silent > line_of_silent.iter().flatten().count()
        && lines_only.iter().any(|&row| !rows[row].is_known())
    {
        return Rows::whole(study);
    }
    for row in 0..rows.len() {
        if has_value[row] {
            continue;
        }
        let into = (lines_only.iter().copied())
            .find(|&other| rows[other].says_no_more(rows[row]))
            .or_else(|| {
                (0..rows.len())
                    .filter(|&other| other != row && rows[row].may_be_of(rows[other]))
                    .find(|&other| has_value[other] && moved[other] == other)
                    .filter(|_| !rows[row].has_view())
            });
        if let Some(other) = into {
            moved[row] = other;
        }
    }
    // A line that no picture has may be the shot of a picture without a value. On two rows it would count twice.
    let untied: Vec<usize> = (0..silent)
        .filter(|&j| line_of_silent[j].is_none())
        .collect();
    let lines = names.len() - first_line;
    let counted_twice = untied.len().saturating_mul(lines) > MAX_PAIRS
        || untied.iter().any(|&j| {
            let picture = images + j;
            (first_line..names.len()).any(|line| {
                moved[row_of[line]] != moved[row_of[picture]]
                    && names[line].may_be_one_shot(&names[picture])
            })
        });
    if counted_twice {
        return Rows::whole(study);
    }
    let kept: Vec<usize> = (0..rows.len()).filter(|&row| moved[row] == row).collect();
    // A row is named by its own members, not by those moved into it, which say less or something else.
    let named = kept
        .iter()
        .map(|&row| {
            let members: Vec<Name> = (0..names.len())
                .filter(|&member| row_of[member] == row)
                .map(|member| names[member].clone())
                .collect();
            names::of_exam(&members).0
        })
        .collect();
    let row_of: Vec<usize> = row_of
        .iter()
        .map(|&row| {
            kept.iter()
                .position(|&kept| kept == moved[row])
                .unwrap_or(0)
        })
        .collect();
    Rows {
        names: named,
        images: row_of[..images].to_vec(),
        silent: row_of[images..first_line].to_vec(),
        lines: member_of_line
            .iter()
            .map(|member| member.map_or(0, |member| row_of[member]))
            .collect(),
        whole: false,
    }
}
