//! Background jobs: scanning, exporting and native file dialogs.
//!
//! Nothing here touches widgets; results come back over channels and the UI is
//! asked to repaint.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::Context;

use crate::debug_dump::{DebugDump, debug_dump};
use crate::domain::{DapChoice, DapValues};
use crate::excel::{SaveError, SaveOutcome, build_workbook, save_workbook};
use crate::i18n::ExcelLang;
use crate::scan::{Cancelled, ScanProgress, ScanReport, ScanResult, StudyRecord, scan};
use crate::summary::{Period, Selection};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

pub enum Message {
    Progress(ScanProgress),
    Scanned {
        result: Result<Box<ScanResult>, Cancelled>,
        debug: Option<DebugDump>,
    },
    Exported {
        outcome: Result<SaveOutcome, ExportError>,
        rows: usize,
    },
}

#[derive(Debug)]
pub enum ExportError {
    Build(String),
    Save(SaveError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Scan,
    Export,
}

pub struct Job {
    pub kind: JobKind,
    pub cancel: Arc<AtomicBool>,
    pub rx: Receiver<Message>,
}

/// Wakes the window when a worker ends, however it ends: a failure must not wait
/// for the next movement of the mouse to show. To be dropped after the sender,
/// so declared before it.
struct Wake(Context);

impl Drop for Wake {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

fn send(tx: &Sender<Message>, ctx: &Context, message: Message) {
    // A closed channel only means the window is gone.
    let _ = tx.send(message);
    ctx.request_repaint();
}

/// Scan `root`; with `debug_count`, also collect the raw tags of that many files.
pub fn spawn_scan(root: PathBuf, debug_count: Option<u32>, ctx: Context) -> Job {
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    thread::spawn(move || {
        let _wake = Wake(ctx.clone());
        let tx = tx;
        let mut last: Option<Instant> = None;
        let result = scan(&root, &flag, &mut |progress| {
            if progress.done == progress.total
                || last.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL)
            {
                last = Some(Instant::now());
                send(&tx, &ctx, Message::Progress(progress));
            }
        });
        let debug = match (&result, debug_count) {
            (Ok(_), Some(count)) => debug_dump(&root, count, &flag).ok(),
            _ => None,
        };
        let result = result.map(Box::new);
        send(&tx, &ctx, Message::Scanned { result, debug });
    });
    Job {
        kind: JobKind::Scan,
        cancel,
        rx,
    }
}

/// What the window's choices make of the workbook.
#[derive(Debug, Clone, Copy)]
pub struct ExportOptions {
    pub excel: ExcelLang,
    pub unit: DapChoice,
    pub values: DapValues,
    pub period: Period,
}

/// Build the workbook and write it, falling back to another name if locked.
pub fn spawn_export(
    records: Vec<StudyRecord>,
    report: ScanReport,
    selection: Selection,
    options: ExportOptions,
    target: PathBuf,
    ctx: Context,
) -> Job {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let _wake = Wake(ctx.clone());
        let tx = tx;
        let refs: Vec<&StudyRecord> = records.iter().collect();
        let ExportOptions {
            excel,
            unit,
            values,
            period,
        } = options;
        let outcome = build_workbook(&refs, &report, excel, unit, values, period, &selection)
            .map_err(|e| ExportError::Build(e.to_string()))
            .and_then(|bytes| save_workbook(&bytes, &target).map_err(ExportError::Save));
        let rows = refs.len();
        send(&tx, &ctx, Message::Exported { outcome, rows });
    });
    Job {
        kind: JobKind::Export,
        cancel: Arc::new(AtomicBool::new(false)),
        rx,
    }
}

/// Which path a native dialog is choosing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picking {
    Source,
    Output,
}

pub struct Picker {
    pub what: Picking,
    pub rx: Receiver<Option<PathBuf>>,
}

/// Show the dialog off the UI thread so the window keeps painting (rfd moves to
/// the main thread by itself where the platform demands it).
pub fn spawn_picker(what: Picking, dialog: rfd::FileDialog, ctx: Context) -> Picker {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let _wake = Wake(ctx);
        let tx = tx;
        let picked = match what {
            Picking::Source => dialog.pick_folder(),
            Picking::Output => dialog.save_file(),
        };
        let _ = tx.send(picked);
    });
    Picker { what, rx }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::TryRecvError;

    use super::*;

    #[test]
    fn a_worker_that_fails_wakes_the_window() {
        let ctx = Context::default();
        let waker = ctx.clone();
        let (tx, rx) = channel::<()>();
        let worker = thread::spawn(move || {
            let _wake = Wake(waker);
            let _tx = tx;
            panic!("as a scan might");
        });
        assert!(worker.join().is_err());
        assert_eq!(rx.try_recv(), Err(TryRecvError::Disconnected));
        assert!(ctx.has_requested_repaint());
    }
}
