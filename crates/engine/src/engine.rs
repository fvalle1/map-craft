use crate::registry::Registry;
use crate::state::{Persisted, ViewState};
use crate::tasks::{self, Finished, Running, Task, TaskId, TaskState, TaskStatus};
use crate::{Command, Error, Outcome};
use library::Library;
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

const UNDO_LIMIT: usize = 100;
const VIEW_KEY: &str = "view";

/// Source of "now" in Unix ms, injectable so tests are deterministic.
pub trait Clock: Send {
    fn now_ms(&self) -> i64;
}

pub struct SystemClock;
impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    }
}

pub struct Engine {
    lib: Library,
    registry: Registry,
    clock: Box<dyn Clock>,
    undo: Vec<Box<dyn Command>>,
    redo: Vec<Box<dyn Command>>,
    pub view: ViewState,
    running: Vec<Running>,
    next_task: u64,
    tx: mpsc::Sender<Finished>,
    rx: mpsc::Receiver<Finished>,
}

impl Engine {
    pub fn new(lib: Library, clock: Box<dyn Clock>) -> Result<Self, Error> {
        let mut view = ViewState::default();
        if let Some(saved) = lib.setting(VIEW_KEY)? {
            // A damaged or older saved view is not worth failing over: start from defaults.
            if let Ok(p) = serde_json::from_value::<Persisted>(saved) {
                view.camera = p.camera;
                view.panels = p.panels;
            }
        }
        let (tx, rx) = mpsc::channel();
        Ok(Self {
            lib,
            registry: Registry::default(),
            clock,
            undo: Vec::new(),
            redo: Vec::new(),
            view,
            running: Vec::new(),
            next_task: 1,
            tx,
            rx,
        })
    }

    /// Read access for panels and the CLI. All writes go through [`Engine::run`].
    pub fn library(&self) -> &Library {
        &self.lib
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Runs a command by id with JSON arguments, the way the palette, CLI and MCP do.
    pub fn run(&mut self, id: &str, args: serde_json::Value) -> Result<Outcome, Error> {
        match id {
            "edit.undo" => self.undo(),
            "edit.redo" => self.redo(),
            "device.preview" | "device.send" => crate::devices::send(
                &self.lib,
                &self.view.selection,
                id,
                args,
                self.clock.now_ms(),
            ),
            "library.export"
            | "library.export_selection"
            | "library.export_list"
            | "library.export_all" => {
                crate::exchange::export(&self.lib, &self.view.selection, id, args)
            }
            _ => {
                let cmd = self.registry.build(id, args)?;
                self.execute(cmd)
            }
        }
    }

    /// Applies a command atomically and makes it undoable.
    pub fn execute(&mut self, mut cmd: Box<dyn Command>) -> Result<Outcome, Error> {
        let now = self.clock.now_ms();
        let outcome = self.atomically(|lib| cmd.apply(lib, now))?;
        if !cmd.changed() {
            return Ok(outcome);
        }
        if cmd.irreversible() {
            self.undo.clear();
            self.redo.clear();
            return Ok(outcome);
        }
        self.undo.push(cmd);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        Ok(outcome)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> Result<Outcome, Error> {
        let mut cmd = self.undo.pop().ok_or(Error::NothingToUndo)?;
        let id = cmd.id();
        if let Err(e) = self.atomically(|lib| cmd.undo(lib)) {
            self.undo.push(cmd);
            return Err(e);
        }
        self.redo.push(cmd);
        Ok(Outcome {
            message: format!("Undid {id}"),
            created: Vec::new(),
        })
    }

    pub fn redo(&mut self) -> Result<Outcome, Error> {
        let mut cmd = self.redo.pop().ok_or(Error::NothingToRedo)?;
        let now = self.clock.now_ms();
        match self.atomically(|lib| cmd.apply(lib, now)) {
            Ok(outcome) => {
                self.undo.push(cmd);
                Ok(outcome)
            }
            Err(e) => {
                self.redo.push(cmd);
                Err(e)
            }
        }
    }

    fn atomically<T>(&self, f: impl FnOnce(&Library) -> Result<T, Error>) -> Result<T, Error> {
        let mut inner = None;
        let r = self.lib.transaction(|lib| match f(lib) {
            Ok(v) => Ok(v),
            Err(e) => {
                inner = Some(e);
                Err(library::Error::Invalid("command failed"))
            }
        });
        match (r, inner) {
            (Ok(v), _) => Ok(v),
            (Err(_), Some(e)) => Err(e),
            (Err(e), None) => Err(e.into()),
        }
    }

    /// Saves the parts of the view that survive a restart.
    pub fn save_view(&self) -> Result<(), Error> {
        let p = Persisted {
            camera: self.view.camera,
            panels: self.view.panels,
        };
        let value = serde_json::to_value(p).map_err(|e| Error::Task(e.to_string()))?;
        self.lib.set_setting(VIEW_KEY, &value)?;
        Ok(())
    }

    // ---- background tasks ----------------------------------------------------------------

    pub fn spawn(&mut self, task: Box<dyn Task>) -> Result<TaskId, Error> {
        let id = TaskId(self.next_task);
        self.next_task += 1;
        self.running.push(tasks::spawn(id, task, self.tx.clone())?);
        Ok(id)
    }

    pub fn cancel(&self, id: TaskId) {
        if let Some(t) = self.running.iter().find(|t| t.id == id) {
            t.cancel.cancel();
        }
    }

    /// Applies finished tasks' results. Call regularly from the main thread (each UI frame).
    pub fn poll(&mut self) -> Vec<(TaskId, Result<Outcome, Error>)> {
        let mut done = Vec::new();
        while let Ok((id, result)) = self.rx.try_recv() {
            let cancelled = self
                .running
                .iter()
                .any(|t| t.id == id && t.cancel.is_cancelled());
            let outcome = match result {
                _ if cancelled => Err(Error::Cancelled),
                Ok(cmd) => self.execute(cmd),
                Err(e) => Err(e),
            };
            if let Some(t) = self.running.iter_mut().find(|t| t.id == id) {
                t.state = match &outcome {
                    Ok(o) => TaskState::Done(o.message.clone()),
                    Err(Error::Duplicates(_)) => TaskState::AwaitingChoice,
                    Err(Error::Cancelled) => TaskState::Cancelled,
                    Err(e) => TaskState::Failed(e.to_string()),
                };
                t.progress.set(1.0);
            }
            done.push((id, outcome));
        }
        done
    }

    /// Finish a paused import's task history without starting a second worker.
    pub fn finish_review(&mut self, id: TaskId, result: &Result<Outcome, Error>) {
        if let Some(task) = self
            .running
            .iter_mut()
            .find(|t| t.id == id && t.state == TaskState::AwaitingChoice)
        {
            task.state = match result {
                Ok(o) => TaskState::Done(o.message.clone()),
                Err(Error::Cancelled) => TaskState::Cancelled,
                Err(e) => TaskState::Failed(e.to_string()),
            };
        }
    }

    /// Every task started in this session, for the status bar and notifications.
    pub fn tasks(&self) -> Vec<TaskStatus> {
        self.running
            .iter()
            .map(|t| TaskStatus {
                id: t.id,
                label: t.label.clone(),
                progress: t.progress.get(),
                state: t.state.clone(),
            })
            .collect()
    }
}
