//! Poll native file panels without blocking the egui frame.
use eframe::egui;
use rfd::{AsyncFileDialog, FileHandle};
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
};

pub(super) enum Choice<'a> {
    File(&'a str, &'a [&'a str]),
    Imports,
    Folder,
    Save(&'a str, &'a [&'a str], &'a str),
}

type FileChoice = Pin<Box<dyn Future<Output = Option<Vec<FileHandle>>>>>;

fn single(file: impl Future<Output = Option<FileHandle>> + 'static) -> FileChoice {
    Box::pin(async move { file.await.map(|f| vec![f]) })
}

#[derive(Default)]
pub(super) struct Picker(Option<FileChoice>);

struct Repaint(egui::Context);

impl Wake for Repaint {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }
}

impl Picker {
    pub fn pending(&self) -> bool {
        self.0.is_some()
    }

    pub fn open(&mut self, title: &str, choice: Choice<'_>, directory: Option<&Path>) {
        if self.pending() {
            return;
        }
        let mut dialog = AsyncFileDialog::new().set_title(title);
        if let Some(directory) = directory {
            dialog = dialog.set_directory(directory);
        }
        self.0 = Some(match choice {
            Choice::Imports => Box::pin(
                dialog
                    .add_filter("GPX and FIT", &["gpx", "fit"])
                    .add_filter("FIT activities and courses", &["fit"])
                    .add_filter("GPX tracks, routes and waypoints", &["gpx"])
                    .pick_files(),
            ),
            Choice::File(name, extensions) => {
                single(dialog.add_filter(name, extensions).pick_file())
            }
            Choice::Folder => single(dialog.pick_folder()),
            Choice::Save(name, extensions, filename) => single(
                dialog
                    .add_filter(name, extensions)
                    .set_file_name(filename)
                    .save_file(),
            ),
        });
    }

    pub fn button(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        choice: Choice<'_>,
        directory: Option<&Path>,
    ) {
        if ui
            .add_enabled(!self.pending(), egui::Button::new(title))
            .clicked()
        {
            self.open(title, choice, directory);
        }
    }

    /// The caller's typed field stays available if the portal cannot present a panel.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        self.poll_files(ctx)?.into_iter().next()
    }

    pub fn poll_files(&mut self, ctx: &egui::Context) -> Option<Vec<PathBuf>> {
        let waker = Waker::from(Arc::new(Repaint(ctx.clone())));
        match self
            .0
            .as_mut()?
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
        {
            Poll::Ready(selected) => {
                self.0 = None;
                selected.map(|files| {
                    files
                        .into_iter()
                        .map(|file| file.path().to_owned())
                        .collect()
                })
            }
            Poll::Pending => None,
        }
    }
}

pub(super) fn starting_directory(path: &str) -> Option<&Path> {
    let path = Path::new(path.trim());
    if path.is_dir() {
        Some(path)
    } else {
        path.parent().filter(|dir| dir.is_dir())
    }
}
