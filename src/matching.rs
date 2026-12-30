//! Which line of the dose report belongs to which image, and when two figures
//! are one exposure written with different precision.
//!
//! Everything about pairs is in Gy·m², so the unit of the images has been chosen
//! before.

use crate::dose_report::{Moment, ReportDose};

/// One image of an exam. [`listing`] takes them first taken first.
pub struct Pictured<'a> {
    pub value: f64,
    /// One unit of the last digit that the image writes.
    pub step: f64,
    /// Date and time.
    pub taken: (&'a str, &'a str),
    /// Irradiation Event UID.
    pub event: &'a str,
}

/// Where a listed value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The image at this position.
    Image(usize),
    /// The line of the report at this position, instead of the image that it
    /// belongs to.
    Instead(usize),
    /// The line of the report at this position, which no image has.
    Report(usize),
}

/// One unit of the last digit written: 0.01 for "0.80", 1e-8 for "8.21e-06", 1
/// for "20".
pub fn last_place(number: &str) -> f64 {
    let (figure, exponent) = number
        .trim()
        .split_once(['e', 'E'])
        .unwrap_or((number.trim(), "0"));
    let decimals = figure
        .split_once('.')
        .map_or(0, |(_, decimals)| decimals.len());
    10f64.powi(exponent.parse::<i32>().unwrap_or(0).clamp(-400, 400) - decimals.min(400) as i32)
}

/// How far rounding can move a value: half a unit of the last digit, at most 6 %.
///
/// `settled`: the unit of the images is known. Then a small value may be off by
/// up to half a dGy·cm², because "0.0" can stand for 0.03. While the unit is open
/// that is not allowed: read in Gy·m², a zero would agree with everything.
fn rounding(step: f64, value: f64, settled: bool) -> f64 {
    let most = 0.06 * value;
    (0.5001 * step).min(if settled { most.max(0.5001e-5) } else { most })
}

/// Whether two values can be one number, written with different precision.
pub fn close(a: f64, step_a: f64, b: f64, step_b: f64) -> bool {
    (a - b).abs() <= rounding(step_a.max(step_b), a.max(b), false)
}

/// From the strictest to the loosest: as the report writes it; within half a
/// percent; equal but for rounding.
fn agrees(rule: usize, line: &ReportDose, image: &Pictured, settled: bool) -> bool {
    match rule {
        0 => line.writes(image.value),
        1 => line.near(image.value),
        _ => {
            let most = rounding(
                line.step.max(image.step),
                line.value.max(image.value),
                settled,
            );
            (line.value - image.value).abs() <= most
        }
    }
}

/// More pedal presses than that before one shot are not looked at.
const MAX_SCREENING: usize = 100;

/// Whether the image's value is that of its shot, the line at `at` in `order`,
/// and of one or more lines right before it: the screening.
///
/// Ask this only if a time or an identifier ties the image to the line. Among
/// many lines some always add up to any value.
fn with_screening(
    report: &[ReportDose],
    order: &[usize],
    at: usize,
    image: &Pictured,
    settled: bool,
) -> bool {
    let shot = &report[order[at]];
    // Every number may be off by half a unit of its last digit.
    let (mut sum, mut steps) = (shot.value, shot.step + image.step);
    for &before in order[..at].iter().rev().take(MAX_SCREENING) {
        sum += report[before].value;
        steps += report[before].step;
        let most = rounding(steps, image.value, settled).max(0.005 * image.value);
        if (sum - image.value).abs() <= most {
            return true;
        }
        // The sum only grows.
        if sum - image.value > most {
            return false;
        }
    }
    false
}

/// How much speaks for the line being the picture's, whatever else was paired: the same irradiation above all, then
/// the same moment and how well the values agree. `None` if nothing does, or the two name different irradiations.
pub(crate) fn evidence(line: &ReportDose, image: &Pictured) -> Option<u32> {
    if !line.event.is_empty() && !image.event.is_empty() {
        return (line.event == image.event).then_some(100);
    }
    let near = apart(&line.started, image).is_some_and(|seconds| seconds <= 5);
    let value = (0..3)
        .find(|&rule| image.value > 0.0 && agrees(rule, line, image, true))
        .map_or(0, |rule| 3 - rule as u32);
    let weight = u32::from(near) * 10 + value;
    (weight > 0).then_some(weight)
}

/// Seconds since midnight. `None` without seconds, and for the zeros that stand
/// for "unknown".
fn of_day(time: &str) -> Option<u32> {
    let part = |from: usize| time.get(from..from + 2)?.parse::<u32>().ok();
    let seconds = part(0)? * 3600 + part(2)? * 60 + part(4)?;
    (seconds > 0).then_some(seconds)
}

/// Seconds between a line and an image. Their clocks may differ a little.
pub(crate) fn apart(started: &Option<Moment>, image: &Pictured) -> Option<u32> {
    let (date, time) = started.as_ref()?;
    if date != image.taken.0 {
        return None;
    }
    Some(of_day(time)?.abs_diff(of_day(image.taken.1)?))
}

/// What belongs together.
pub struct Pairs {
    /// For each line of the report: an image stands for it.
    pub on_image: Vec<bool>,
    /// For each image: the line whose value is listed in place of its own.
    pub instead: Vec<Option<usize>>,
    /// For each image: a line of the report is its own.
    pub stated: Vec<bool>,
    /// For each image: which line that is.
    pub line_of: Vec<Option<usize>>,
    /// Image and report give different values for one shot, and nothing explains
    /// it, or one of each is left over. The exam has to be named.
    pub contradict: bool,
}

/// Each line of the report belongs to at most one image.
///
/// `settled` is false only while the unit is being decided. Then nothing but the
/// values is evidence. Afterwards an identifier or the same second is enough,
/// whatever the values say.
pub fn pair(images: &[Pictured], report: &[ReportDose], settled: bool) -> Pairs {
    let mut pairs = Pairs {
        on_image: vec![false; report.len()],
        instead: vec![None; images.len()],
        stated: vec![false; images.len()],
        line_of: vec![None; images.len()],
        contradict: false,
    };
    // The lines as they happened: by their start if all have one, or else as the
    // report lists them.
    let mut order: Vec<usize> = (0..report.len()).collect();
    if report.iter().all(|line| line.started.is_some()) {
        order.sort_by(|&a, &b| (&report[a].started, a).cmp(&(&report[b].started, b)));
    }
    let mut place = vec![0; report.len()];
    for (at, &r) in order.iter().enumerate() {
        place[r] = at;
    }
    let same =
        |r: usize, i: usize| (0..3).any(|rule| agrees(rule, &report[r], &images[i], settled));
    let sums = |r: usize, i: usize| with_screening(report, &order, place[r], &images[i], settled);
    let fits = |r: usize, i: usize| same(r, i) || sums(r, i);
    let near = |r: usize, i: usize| {
        apart(&report[r].started, &images[i]).is_some_and(|seconds| seconds <= 5)
    };

    let event =
        |r: usize, i: usize| !report[r].event.is_empty() && report[r].event == images[i].event;
    // Once one identifier occurs on both sides, two different ones are two
    // exposures.
    let shared = (0..report.len()).any(|r| (0..images.len()).any(|i| event(r, i)));
    let other_event = |r: usize, i: usize| {
        shared && !report[r].event.is_empty() && !images[i].event.is_empty() && !event(r, i)
    };

    for rule in 0..7 {
        let belongs = |r: usize, i: usize| match rule {
            _ if other_event(r, i) => false,
            _ if !settled && images[i].value <= 0.0 => false,
            0 => event(r, i) && (settled || fits(r, i)),
            // An equal value comes before a sum, which can fit by chance.
            1 => near(r, i) && same(r, i),
            2 => near(r, i) && sums(r, i),
            3..6 => agrees(rule - 3, &report[r], &images[i], settled),
            _ => settled && apart(&report[r].started, &images[i]) == Some(0),
        };
        // The most precise lines choose first, so that "1.4" cannot take the
        // image that "1.45" means. Then the pair that is closest in time, then in
        // value.
        let mut found: Vec<((usize, u32), f64, usize, usize)> = Vec::new();
        for r in (0..report.len()).filter(|&r| !pairs.on_image[r]) {
            for i in (0..images.len()).filter(|&i| !pairs.stated[i]) {
                if belongs(r, i) {
                    let digits = if rule == 5 {
                        0
                    } else {
                        17 - report[r].digits.min(17)
                    };
                    let apart = apart(&report[r].started, &images[i]).unwrap_or(u32::MAX);
                    found.push((
                        (digits, apart),
                        (report[r].value - images[i].value).abs(),
                        r,
                        i,
                    ));
                }
            }
        }
        found.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.total_cmp(&b.1))
                .then((a.2, a.3).cmp(&(b.2, b.3)))
        });
        for (_, _, r, i) in found {
            if pairs.on_image[r] || pairs.stated[i] {
                continue;
            }
            (pairs.on_image[r], pairs.stated[i]) = (true, true);
            pairs.line_of[i] = Some(r);
            let blank = images[i].value <= 0.0 && report[r].value > 0.0;
            if blank || (!same(r, i) && sums(r, i)) {
                pairs.instead[i] = Some(r);
            } else if !same(r, i) {
                pairs.contradict = true;
            }
        }
    }
    // A complete report has a line for every image. If one is left over on each
    // side, they may be one exposure.
    pairs.contradict |= (0..images.len()).any(|i| {
        let line = |r: usize| report[r].value > 0.0 && !pairs.on_image[r] && !other_event(r, i);
        images[i].value > 0.0 && !pairs.stated[i] && (0..report.len()).any(line)
    });
    pairs
}

/// The pairs of an image and a line that more than their values ties together:
/// the same irradiation, the same second, or the only line and the only image.
/// Only values above zero are looked at.
pub fn tied(images: &[Pictured], report: &[ReportDose]) -> Vec<(usize, usize)> {
    let lines: Vec<usize> = (0..report.len())
        .filter(|&r| report[r].value > 0.0)
        .collect();
    let valued: Vec<usize> = (0..images.len())
        .filter(|&i| images[i].value > 0.0)
        .collect();
    let other = |r: usize, i: usize| {
        !report[r].event.is_empty()
            && !images[i].event.is_empty()
            && report[r].event != images[i].event
    };
    if let (&[i], &[r]) = (valued.as_slice(), lines.as_slice()) {
        return if other(r, i) {
            Vec::new()
        } else {
            vec![(i, r)]
        };
    }
    // A line is the image's only if it alone answers.
    let one = |answers: &dyn Fn(usize) -> bool| {
        let mut found = lines.iter().copied().filter(|&r| answers(r));
        found.next().filter(|_| found.next().is_none())
    };
    let line = |i: usize| {
        one(&|r| !report[r].event.is_empty() && report[r].event == images[i].event)
            .or_else(|| one(&|r| !other(r, i) && apart(&report[r].started, &images[i]) == Some(0)))
    };
    valued
        .into_iter()
        .filter_map(|i| line(i).map(|r| (i, r)))
        .collect()
}

/// The order in which an exam's values are listed. Every image is listed. A line
/// of the report is added only if no image stands for it: where its time puts it,
/// or at the end if it has none.
pub fn listing(images: &[Pictured], report: &[ReportDose], settled: bool) -> Vec<Source> {
    let pairs = pair(images, report, settled);
    let mut listed: Vec<((&str, &str), Source)> = images
        .iter()
        .zip(&pairs.instead)
        .enumerate()
        .map(|(i, (image, instead))| {
            (
                image.taken,
                instead.map_or(Source::Image(i), Source::Instead),
            )
        })
        .collect();
    for (r, line) in report
        .iter()
        .enumerate()
        .filter(|(r, _)| !pairs.on_image[*r])
    {
        let started = line
            .started
            .as_ref()
            .map(|(date, time)| (date.as_str(), time.as_str()));
        let at = started
            .and_then(|started| listed.iter().position(|(taken, _)| *taken > started))
            .unwrap_or(listed.len());
        listed.insert(at, (started.unwrap_or_default(), Source::Report(r)));
    }
    listed.into_iter().map(|(_, source)| source).collect()
}
