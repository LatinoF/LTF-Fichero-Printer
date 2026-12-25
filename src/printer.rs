//! What the printer understands (AiYin D11s, sold as Fichero 5836), and the
//! thread that talks to it.

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// A connection to a printer.
pub trait Link {
    fn send(&mut self, data: &[u8]) -> Result<(), String>;
    /// Waits for an answer; empty when none came in time.
    fn receive(&mut self, wait: Duration) -> Result<Vec<u8>, String>;
}

const MODEL: &[u8] = &[0x10, 0xff, 0x20, 0xf0];
const BATTERY: &[u8] = &[0x10, 0xff, 0x50, 0xf1];
const STATUS: &[u8] = &[0x10, 0xff, 0x40];
const AUTO_OFF: &[u8] = &[0x10, 0xff, 0x13];
const LABELS_WITH_GAPS: &[u8] = &[0x10, 0xff, 0x84, 0];
const WAKE: &[u8] = &[0; 12];
/// Only for this family of printers: others use F1 03 and F1 45, which this one
/// accepts without printing anything.
const BEGIN: &[u8] = &[0x10, 0xff, 0xfe, 0x01];
const END: &[u8] = &[0x10, 0xff, 0xfe, 0x45];
const NEXT_LABEL: &[u8] = &[0x1d, 0x0c];
/// Bytes of a line across the print head.
const LINE: usize = 12;

const ANSWER: Duration = Duration::from_secs(2);
/// An answer is complete when nothing follows for this long.
const QUIET: Duration = Duration::from_millis(60);
const LABEL_DONE: Duration = Duration::from_secs(60);
/// After this time without work the printer is free for other devices.
const IDLE: Duration = Duration::from_secs(120);

/// Pauses where the printer needs time but gives no answer.
#[derive(Clone, Copy)]
struct Pauses {
    command: Duration,
    burn: Duration,
    feed: Duration,
}

const PAUSES: Pauses = Pauses {
    command: Duration::from_millis(50),
    burn: Duration::from_millis(400),
    feed: Duration::from_millis(250),
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub address: u64,
    /// See `raster::lines`.
    pub lines: Vec<u8>,
    pub copies: u32,
    /// 0 is light, 2 is dark.
    pub density: u8,
}

pub enum Task {
    /// Connects and looks how the printer is.
    Check(u64),
    /// Minutes until the printer turns itself off, 0 for never.
    AutoOff(u64, u16),
    Print(Job),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Phase {
    #[default]
    Apart,
    Connecting,
    Ready,
    Printing {
        done: u32,
        total: u32,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub phase: Phase,
    /// Percent.
    pub battery: Option<u8>,
    pub auto_off: Option<u16>,
    /// What went wrong last.
    pub problem: String,
}

impl Status {
    pub fn is_printing(&self) -> bool {
        matches!(self.phase, Phase::Printing { .. })
    }

    pub fn is_busy(&self) -> bool {
        self.is_printing() || self.phase == Phase::Connecting
    }
}

/// What keeps the printer from printing, from its status byte.
fn trouble(status: u8) -> Option<&'static str> {
    if status & 0x02 != 0 {
        Some("The cover of the printer is open")
    } else if status & 0x04 != 0 {
        Some("The printer has no labels")
    } else if status & 0x50 != 0 {
        Some("The printer is too hot: wait a moment")
    } else {
        None
    }
}

/// The same from the report it sends by itself, which starts with FF.
fn reported(bits: u8) -> Option<&'static str> {
    if bits & 0x02 != 0 {
        Some("The cover of the printer is open")
    } else if bits & 0x04 != 0 {
        Some("The printer has no labels")
    } else if bits & 0x01 != 0 {
        Some("The printer is too hot: wait a moment")
    } else if bits & 0x08 != 0 {
        Some("The battery of the printer is empty")
    } else {
        None
    }
}

/// Sends a question and collects the answer; what came before it is dropped.
fn ask(link: &mut dyn Link, question: &[u8]) -> Result<Vec<u8>, String> {
    while !link.receive(Duration::ZERO)?.is_empty() {}
    link.send(question)?;
    let mut answer = link.receive(ANSWER)?;
    if !answer.is_empty() {
        loop {
            let more = link.receive(QUIET)?;
            if more.is_empty() {
                break;
            }
            answer.extend(more);
        }
    }
    Ok(answer)
}

fn check(link: &mut dyn Link) -> Result<(), String> {
    let answer = ask(link, STATUS)?;
    let status = answer.last().ok_or("The printer does not answer")?;
    trouble(*status).map_or(Ok(()), |problem| Err(problem.into()))
}

/// Prints one label and waits until it is out.
fn print_label(link: &mut dyn Link, lines: &[u8], pauses: Pauses) -> Result<(), String> {
    check(link)?;
    ask(link, LABELS_WITH_GAPS)?;
    std::thread::sleep(pauses.command);
    link.send(WAKE)?;
    std::thread::sleep(pauses.command);
    link.send(BEGIN)?;
    std::thread::sleep(pauses.command);
    let count = (lines.len() / LINE) as u16;
    let mut picture = vec![0x1d, 0x76, 0x30, 0, LINE as u8, 0];
    picture.extend(count.to_le_bytes());
    picture.extend(lines);
    link.send(&picture)?;
    std::thread::sleep(pauses.burn);
    link.send(NEXT_LABEL)?;
    std::thread::sleep(pauses.feed);
    // An early answer would be taken for the one to the end.
    let mut heard = Vec::new();
    loop {
        let more = link.receive(Duration::ZERO)?;
        if more.is_empty() {
            break;
        }
        heard.extend(more);
    }
    let report = |heard: &[u8]| heard.windows(2).find(|pair| pair[0] == 0xff).and_then(|pair| reported(pair[1]));
    if let Some(problem) = report(&heard) {
        return Err(problem.into());
    }
    link.send(END)?;
    let start = Instant::now();
    let mut answer = Vec::new();
    while start.elapsed() < LABEL_DONE {
        answer.extend(link.receive(Duration::from_secs(1))?);
        if let Some(problem) = report(&answer) {
            return Err(problem.into());
        }
        if answer.contains(&0xaa) || answer.windows(2).any(|pair| pair == b"OK") {
            return Ok(());
        }
    }
    check(link)?;
    Err("The printer did not confirm the label".into())
}

type Connect = Box<dyn Fn(u64) -> Result<Box<dyn Link>, String> + Send>;
type Report = Box<dyn Fn(Status) + Send>;

struct Worker {
    connect: Connect,
    report: Report,
    cancel: Arc<AtomicBool>,
    pauses: Pauses,
    link: Option<(u64, Box<dyn Link>)>,
    status: Status,
}

impl Worker {
    fn tell(&mut self, phase: Phase) {
        self.status.phase = phase;
        (self.report)(self.status.clone());
    }

    /// A working connection, a new one when the old one went away meanwhile.
    fn link(&mut self, address: u64) -> Result<&mut dyn Link, String> {
        let works = match &mut self.link {
            Some((known, link)) if *known == address => {
                ask(link.as_mut(), STATUS).is_ok_and(|answer| !answer.is_empty())
            }
            _ => false,
        };
        if !works {
            self.link = None;
            self.tell(Phase::Connecting);
            let mut link = (self.connect)(address)?;
            let model = ask(link.as_mut(), MODEL)?;
            let model = String::from_utf8_lossy(&model).trim_matches(['\0', ' ', '\r', '\n']).to_owned();
            if model.is_empty() {
                return Err("The printer does not answer".into());
            }
            if !model.to_uppercase().starts_with("D11") {
                return Err(format!("This printer ({model}) is not supported"));
            }
            self.link = Some((address, link));
        }
        match &mut self.link {
            Some((_, link)) => Ok(link.as_mut()),
            None => Err("The printer does not answer".into()),
        }
    }

    fn look(&mut self, address: u64) -> Result<(), String> {
        let link = self.link(address)?;
        let battery = ask(link, BATTERY)?;
        let auto_off = ask(link, AUTO_OFF)?;
        let checked = check(link);
        self.status.battery = battery.get(1).copied().filter(|percent| *percent <= 100);
        self.status.auto_off = <[u8; 2]>::try_from(auto_off).ok().map(u16::from_be_bytes);
        checked
    }

    fn print(&mut self, job: &Job) -> Result<(), String> {
        let total = job.copies.max(1);
        let (pauses, cancel) = (self.pauses, self.cancel.clone());
        let link = self.link(job.address)?;
        ask(link, &[0x10, 0xff, 0x10, 0, job.density.min(2)])?;
        std::thread::sleep(pauses.command * 2);
        for done in 0..total {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            self.tell(Phase::Printing { done, total });
            let Some((_, link)) = &mut self.link else { break };
            print_label(link.as_mut(), &job.lines, pauses)?;
        }
        if let Some((_, link)) = &mut self.link {
            self.status.battery =
                ask(link.as_mut(), BATTERY)?.get(1).copied().filter(|percent| *percent <= 100);
        }
        Ok(())
    }

    fn work(&mut self, task: Task) {
        self.status.problem.clear();
        let result = match task {
            Task::Check(address) => self.look(address),
            Task::AutoOff(address, minutes) => self.link(address).and_then(|link| {
                let [high, low] = minutes.to_be_bytes();
                ask(link, &[0x10, 0xff, 0x12, high, low])
            }).and_then(|_| self.look(address)),
            Task::Print(job) => {
                let result = self.print(&job);
                self.cancel.store(false, Ordering::Relaxed);
                result
            }
        };
        self.status.problem = result.err().unwrap_or_default();
        // Whatever failed, a printer that still answers stays connected.
        let answers = match &mut self.link {
            Some((_, link)) if !self.status.problem.is_empty() => {
                ask(link.as_mut(), STATUS).is_ok_and(|answer| !answer.is_empty())
            }
            link => link.is_some(),
        };
        if !answers {
            self.link = None;
        }
        self.tell(if answers { Phase::Ready } else { Phase::Apart });
    }

    fn run(mut self, tasks: Receiver<Task>) {
        loop {
            let task = if self.link.is_some() {
                match tasks.recv_timeout(IDLE) {
                    Ok(task) => task,
                    Err(RecvTimeoutError::Timeout) => {
                        self.link = None;
                        self.tell(Phase::Apart);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match tasks.recv() {
                    Ok(task) => task,
                    Err(_) => return,
                }
            };
            self.work(task);
        }
    }
}

/// The thread for the printer, started with the first task.
pub struct Printer {
    tasks: Option<Sender<Task>>,
    cancel: Arc<AtomicBool>,
}

impl Printer {
    pub fn new() -> Self {
        Self { tasks: None, cancel: Arc::default() }
    }

    pub fn send(&mut self, task: Task, report: fn(Status)) {
        let cancel = &self.cancel;
        let tasks = self.tasks.get_or_insert_with(|| {
            let (sender, receiver) = channel();
            let cancel = cancel.clone();
            std::thread::spawn(move || {
                Worker {
                    connect: Box::new(crate::bluetooth::connect),
                    report: Box::new(report),
                    cancel,
                    pauses: PAUSES,
                    link: None,
                    status: Status::default(),
                }
                .run(receiver);
            });
            sender
        });
        let _ = tasks.send(task);
    }

    /// Stops after the label that is being printed.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// A printer that exists only in tests. It follows the real one closely: what
/// comes in the wrong order is not printed.
#[cfg(any(test, debug_assertions))]
pub mod fake {
    use super::*;
    use std::collections::VecDeque;

    /// A debug build on the hidden desktop prints into files.
    pub fn is_wanted() -> bool {
        crate::settings::is_separate() && std::env::var_os("LTF_FAKE_PRINTER").is_some()
    }

    #[derive(Default)]
    pub struct Printer {
        answers: VecDeque<Vec<u8>>,
        begun: bool,
        lines: Vec<u8>,
        fed: bool,
        pub density: u8,
        pub labels: Vec<Vec<u8>>,
        pub status: u8,
        pub gone: bool,
        pub model: Option<&'static str>,
        /// Runs out of labels after this many.
        pub stock: Option<usize>,
        files: bool,
        auto_off: Option<[u8; 2]>,
    }

    impl Printer {
        pub fn with_files() -> Self {
            Self { files: true, ..Self::default() }
        }

        fn finish(&mut self) {
            if self.begun && self.fed && !self.lines.is_empty() {
                let lines = std::mem::take(&mut self.lines);
                if self.files
                    && let Ok(path) = crate::settings::config_path()
                {
                    let name = format!("printed-{}.bin", self.labels.len() + 1);
                    let _ = std::fs::write(path.with_file_name(name), &lines);
                    std::thread::sleep(Duration::from_millis(500));
                }
                self.labels.push(lines);
            }
            self.begun = false;
            self.fed = false;
            if self.stock.is_some_and(|stock| self.labels.len() >= stock) {
                self.status = 0x04;
            }
            self.answers.push_back(vec![0xaa]);
        }
    }

    impl Link for Printer {
        fn send(&mut self, data: &[u8]) -> Result<(), String> {
            if self.gone {
                return Err("gone".into());
            }
            match data {
                MODEL => self.answers.push_back(self.model.unwrap_or("D11s").into()),
                BATTERY => self.answers.push_back(vec![0, 86]),
                STATUS => self.answers.push_back(vec![self.status]),
                AUTO_OFF => self.answers.push_back(self.auto_off.unwrap_or([0, 20]).to_vec()),
                LABELS_WITH_GAPS => self.answers.push_back(b"OK".into()),
                WAKE => {}
                BEGIN => self.begun = true,
                NEXT_LABEL => self.fed = true,
                END => self.finish(),
                [0x10, 0xff, 0x10, 0, density] => {
                    self.density = *density;
                    // In two parts, as it happens over the air.
                    self.answers.extend([b"O".to_vec(), b"K".to_vec()]);
                }
                [0x10, 0xff, 0x12, high, low] => {
                    self.auto_off = Some([*high, *low]);
                    self.answers.push_back(b"OK".into());
                }
                [0x1d, 0x76, 0x30, 0, 12, 0, low, high, lines @ ..] => {
                    assert_eq!(lines.len(), usize::from(u16::from_le_bytes([*low, *high])) * LINE);
                    if self.begun {
                        self.lines = lines.into();
                    }
                }
                other => panic!("unknown command {other:02x?}"),
            }
            Ok(())
        }

        fn receive(&mut self, _: Duration) -> Result<Vec<u8>, String> {
            if self.gone {
                return Err("gone".into());
            }
            Ok(self.answers.pop_front().unwrap_or_default())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const NONE: Pauses = Pauses { command: Duration::ZERO, burn: Duration::ZERO, feed: Duration::ZERO };

    /// A printer the test can look into while the worker uses it.
    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<fake::Printer>>);

    impl Link for Shared {
        fn send(&mut self, data: &[u8]) -> Result<(), String> {
            self.0.lock().unwrap().send(data)
        }
        fn receive(&mut self, wait: Duration) -> Result<Vec<u8>, String> {
            self.0.lock().unwrap().receive(wait)
        }
    }

    fn worker(printer: &Shared) -> (Worker, Arc<Mutex<Vec<Status>>>) {
        let told: Arc<Mutex<Vec<Status>>> = Arc::default();
        let (printer, heard) = (printer.clone(), told.clone());
        let worker = Worker {
            connect: Box::new(move |_| {
                printer.0.lock().unwrap().gone = false;
                Ok(Box::new(printer.clone()))
            }),
            report: Box::new(move |status| heard.lock().unwrap().push(status)),
            cancel: Arc::default(),
            pauses: NONE,
            link: None,
            status: Status::default(),
        };
        (worker, told)
    }

    fn job(copies: u32) -> Job {
        Job { address: 1, lines: (0..240 * 12).map(|n| n as u8).collect(), copies, density: 2 }
    }

    #[test]
    fn every_copy_is_printed_and_counted() {
        let printer = Shared::default();
        let (mut worker, told) = worker(&printer);
        worker.work(Task::Print(job(3)));
        let printer = printer.0.lock().unwrap();
        assert_eq!(printer.labels, vec![job(1).lines; 3]);
        assert_eq!(printer.density, 2);
        let told = told.lock().unwrap();
        let phases: Vec<_> = told.iter().map(|status| status.phase).collect();
        let printing = |done| Phase::Printing { done, total: 3 };
        assert_eq!(phases, [Phase::Connecting, printing(0), printing(1), printing(2), Phase::Ready]);
        assert_eq!(told.last().unwrap().battery, Some(86));
        assert_eq!(told.last().unwrap().problem, "");
    }

    /// All the printer can burn, with a line at the top and bottom end of the
    /// head and the millimetres since the first line: shows where a label is.
    fn ruler() -> Vec<u8> {
        use crate::{label::Style, raster::{Bitmap, HEAD}, text};
        let mut all = Bitmap::from_fn(208, HEAD, |x, y| {
            let long = if x % 40 == 0 { 26 } else { 12 };
            !(2..HEAD - 2).contains(&y) || x % 8 == 0 && (HEAD / 2 - long / 2..HEAD / 2 + long / 2).contains(&y)
        });
        let style = Style { font: "Arial".into(), ..Style::default() };
        for number in 0..13 {
            // Even ones above the marks, in two rows so they stay large.
            let (number, x) = (number * 2, number * 16);
            let (digits, _) = text::draw(&number.to_string(), &style, 24, 18);
            let top = if number % 4 == 0 { 8 } else { HEAD - 26 };
            for y in 0..18 {
                for across in 0..24 {
                    if digits.get(across, y) {
                        all.set(x - 12 + across, top + y, true);
                    }
                }
            }
        }
        (0..208 * HEAD / 8)
            .map(|byte| {
                let (x, first) = (byte / 12, HEAD - 1 - byte % 12 * 8);
                (0..8).fold(0u8, |bits, bit| bits << 1 | u8::from(all.get(x, first - bit)))
            })
            .collect()
    }

    /// With the paired printer turned on, by hand:
    /// `cargo test the_real_printer -- --ignored --nocapture`. Uses up a label
    /// only if `LTF_PRINT_LABEL` is set, to `ruler` or
    /// how many to print.
    #[test]
    #[ignore = "needs the printer"]
    fn the_real_printer_answers() {
        use crate::label::{Form, Kind, Label, Style};
        let printers = crate::bluetooth::paired();
        assert_eq!(printers.len(), 1);
        let address = printers[0].address;
        let mut worker = Worker {
            connect: Box::new(crate::bluetooth::connect),
            pauses: PAUSES,
            ..worker(&Shared::default()).0
        };
        let start = Instant::now();
        worker.work(Task::Check(address));
        println!("{:?} after {:?}", worker.status, start.elapsed());
        assert_eq!((worker.status.phase, worker.status.problem.as_str()), (Phase::Ready, ""));
        if let Some(what) = std::env::var_os("LTF_PRINT_LABEL") {
            let mut label = Label::new();
            label.add(Kind::Text { text: "Test 1".into(), style: Style::default() });
            label.add(Kind::Qr { data: "https://example.com".into() });
            label.add(Kind::Shape { form: Form::Rectangle, thickness: 2, filled: false });
            let lines = if what == "ruler" { ruler() } else { crate::raster::lines(&crate::raster::draw(&label), 0, 0) };
            if let Some(file) = std::env::var_os("LTF_ONLY_FILE") {
                std::fs::write(file, lines).unwrap();
                return;
            }
            let copies = what.to_str().and_then(|what| what.parse().ok()).unwrap_or(1);
            worker.work(Task::Print(Job { address, lines, copies, density: 1 }));
            println!("{:?} after {:?}", worker.status, start.elapsed());
            assert_eq!(worker.status.problem, "");
        }
    }
    #[test]
    fn it_stops_when_the_labels_run_out() {
        let printer = Shared::default();
        printer.0.lock().unwrap().stock = Some(2);
        let (mut worker, told) = worker(&printer);
        worker.work(Task::Print(job(5)));
        assert_eq!(printer.0.lock().unwrap().labels.len(), 2);
        let last = told.lock().unwrap().last().unwrap().clone();
        assert_eq!((last.phase, last.problem.as_str()), (Phase::Ready, "The printer has no labels"));
    }

    #[test]
    fn a_lost_connection_is_made_again() {
        let printer = Shared::default();
        let (mut worker, _) = worker(&printer);
        worker.work(Task::Check(1));
        assert_eq!(worker.status.auto_off, Some(20));
        printer.0.lock().unwrap().gone = true;
        worker.work(Task::Print(job(1)));
        assert_eq!(printer.0.lock().unwrap().labels.len(), 1);
        assert_eq!(worker.status.problem, "");
    }

    #[test]
    fn a_cancelled_job_does_not_stop_the_next() {
        let printer = Shared::default();
        let (mut worker, _) = worker(&printer);
        worker.cancel.store(true, Ordering::Relaxed);
        worker.work(Task::Print(job(4)));
        assert!(printer.0.lock().unwrap().labels.is_empty());
        worker.work(Task::Print(job(1)));
        assert_eq!(printer.0.lock().unwrap().labels.len(), 1);
    }

    #[test]
    fn other_printers_are_refused() {
        let printer = Shared::default();
        printer.0.lock().unwrap().model = Some("L13");
        let (mut worker, _) = worker(&printer);
        worker.work(Task::Print(job(1)));
        assert_eq!(worker.status.phase, Phase::Apart);
        assert!(worker.status.problem.contains("L13"));
    }

    #[test]
    fn the_status_names_the_problem() {
        assert_eq!(trouble(0), None);
        assert_eq!(trouble(0x20), None);
        assert_eq!(trouble(0x08), None);
        assert!(trouble(0x02).unwrap().contains("cover"));
        assert!(trouble(0x44).unwrap().contains("labels"));
        assert!(trouble(0x10).unwrap().contains("hot"));
        assert!(reported(0x04).unwrap().contains("labels"));
    }
}
