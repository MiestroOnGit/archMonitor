//! One run of a plugin process, with a time limit.

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// What a plugin left behind when it exited.
pub(super) struct Finished {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// Whether the whole request went out. A plugin may exit without reading it.
    pub written: io::Result<()>,
}

pub(super) enum Failure {
    Io(io::Error),
    /// The plugin was still running at the time limit, and was killed.
    TimedOut,
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// One end of the conversation with a plugin has finished.
enum Event {
    Written(io::Result<()>),
    Stdout(io::Result<Vec<u8>>),
    Stderr(io::Result<Vec<u8>>),
}

/// Start one process at a time. On macOS, the pipes of a process exist for a
/// moment before they are marked as its own. A process that another thread
/// starts in that moment inherits them, and then holds the input or output of
/// the first one open until it exits itself.
static STARTING: Mutex<()> = Mutex::new(());

/// Send the request to the plugin and collect what it prints, until it exits.
/// `None` is no time limit. A plugin that outlives its limit is killed.
pub(super) fn run(
    path: &Path,
    request: Vec<u8>,
    limit: Option<Duration>,
) -> Result<Finished, Failure> {
    let mut child = start(path)?;
    // The time that the system takes to start the process is not the plugin's.
    let deadline = Deadline::after(limit);
    let finished = converse(&mut child, request, &deadline);
    if finished.is_err() {
        // Do not leave the plugin running. Both calls fail if it has exited.
        let _ = child.kill();
        let _ = child.wait();
    }
    finished
}

fn start(path: &Path) -> io::Result<Child> {
    let _one_at_a_time = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    Command::new(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

/// Each pipe has its own thread. A plugin may print before it has read its
/// input, or never read it, and a full pipe must not block the other ones. The
/// threads end by themselves when the plugin has exited or was killed.
fn converse(child: &mut Child, request: Vec<u8>, deadline: &Deadline) -> Result<Finished, Failure> {
    let (sender, events) = mpsc::channel();
    let stdin = child.stdin.take();
    report(&sender, move || Event::Written(write_all(stdin, &request)))?;
    let stdout = child.stdout.take();
    report(&sender, move || Event::Stdout(read_all(stdout)))?;
    let stderr = child.stderr.take();
    report(&sender, move || Event::Stderr(read_all(stderr)))?;
    drop(sender);

    let (mut written, mut stdout, mut stderr) = (None, None, None);
    while written.is_none() || stdout.is_none() || stderr.is_none() {
        match deadline.receive(&events)? {
            Event::Written(result) => written = Some(result),
            Event::Stdout(bytes) => stdout = Some(bytes?),
            Event::Stderr(bytes) => stderr = Some(bytes?),
        }
    }
    Ok(Finished {
        status: deadline.wait(child)?,
        stdout: stdout.unwrap_or_default(),
        stderr: stderr.unwrap_or_default(),
        written: written.unwrap_or(Ok(())),
    })
}

/// Run `work` on a new thread and send its result.
fn report(sender: &Sender<Event>, work: impl FnOnce() -> Event + Send + 'static) -> io::Result<()> {
    let sender = sender.clone();
    // Nobody listens any more after a time limit.
    let send = move || drop(sender.send(work()));
    thread::Builder::new().spawn(send).map(drop)
}

/// Dropping the pipe closes it, which ends the input of the plugin.
fn write_all(pipe: Option<ChildStdin>, request: &[u8]) -> io::Result<()> {
    pipe.map_or(Ok(()), |mut pipe| pipe.write_all(request))
}

fn read_all(pipe: Option<impl Read>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        pipe.read_to_end(&mut bytes)?;
    }
    Ok(bytes)
}

/// The moment at which a plugin has to be done. `None` is never.
struct Deadline(Option<Instant>);

impl Deadline {
    /// A limit that the clock cannot hold is as good as none.
    fn after(limit: Option<Duration>) -> Self {
        Self(limit.and_then(|limit| Instant::now().checked_add(limit)))
    }

    fn receive(&self, events: &Receiver<Event>) -> Result<Event, Failure> {
        let stopped = || io::Error::other("a thread that talks to the plugin stopped");
        let Some(end) = self.0 else {
            return events.recv().map_err(|_| stopped().into());
        };
        let left = end.saturating_duration_since(Instant::now());
        events.recv_timeout(left).map_err(|error| match error {
            RecvTimeoutError::Timeout => Failure::TimedOut,
            RecvTimeoutError::Disconnected => stopped().into(),
        })
    }

    /// Wait for the exit of a plugin that has closed its output, which is as
    /// good as immediate. There is no wait with a time limit, so ask again and
    /// again.
    fn wait(&self, child: &mut Child) -> Result<ExitStatus, Failure> {
        let Some(end) = self.0 else {
            return Ok(child.wait()?);
        };
        let mut pause = Duration::from_millis(1);
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            if Instant::now() >= end {
                return Err(Failure::TimedOut);
            }
            thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(50));
        }
    }
}
