//! Background work. A task runs on its own thread and hands back a command; the engine
//! applies that command on the caller's thread, so all writes to the library stay serial.

use crate::{Command, Error};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

/// Long-running work, such as an import, a routing-graph build or a tile download.
pub trait Task: Send + 'static {
    fn label(&self) -> String;
    /// Runs off the main thread. Check `cancel` often; report progress in 0..=1.
    fn run(
        self: Box<Self>,
        progress: &Progress,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Command>, Error>;
}

#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);
impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Progress as a fraction, stored in millionths so it can be shared without a lock.
#[derive(Clone, Default)]
pub struct Progress(Arc<AtomicU32>);
impl Progress {
    pub fn set(&self, fraction: f64) {
        self.0
            .store((fraction.clamp(0.0, 1.0) * 1e6) as u32, Ordering::Relaxed);
    }
    pub fn get(&self) -> f64 {
        f64::from(self.0.load(Ordering::Relaxed)) / 1e6
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TaskId(pub u64);

#[derive(Clone, Debug, PartialEq)]
pub enum TaskState {
    Running,
    AwaitingChoice,
    Done(String),
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskStatus {
    pub id: TaskId,
    pub label: String,
    pub progress: f64,
    pub state: TaskState,
}

pub(crate) struct Running {
    pub id: TaskId,
    pub label: String,
    pub progress: Progress,
    pub cancel: CancelToken,
    pub state: TaskState,
}

pub(crate) type Finished = (TaskId, Result<Box<dyn Command>, Error>);

pub(crate) fn spawn(
    id: TaskId,
    task: Box<dyn Task>,
    tx: mpsc::Sender<Finished>,
) -> Result<Running, Error> {
    let label = task.label();
    let progress = Progress::default();
    let cancel = CancelToken::default();
    let (p, c) = (progress.clone(), cancel.clone());
    thread::Builder::new()
        .name(format!("mapcraft-task-{}", id.0))
        .spawn(move || {
            let result = if c.is_cancelled() {
                Err(Error::Cancelled)
            } else {
                task.run(&p, &c)
            };
            let result = if c.is_cancelled() {
                Err(Error::Cancelled)
            } else {
                result
            };
            let _ = tx.send((id, result)); // the engine may be gone; nothing to report to then
        })
        .map_err(|e| Error::Task(format!("could not start a background task: {e}")))?;
    Ok(Running {
        id,
        label,
        progress,
        cancel,
        state: TaskState::Running,
    })
}
