//! Bounded background template discovery and image decoding.
use crate::project_templates::{self, Template};
use eframe::egui;
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};
pub enum Event {
    Progress(String, usize, usize),
    Picture(PathBuf, Result<egui::ColorImage, String>),
    Navigation(egui::ColorImage),
    Done(Vec<Template>, Vec<String>),
}
pub struct Loader {
    rx: Receiver<Event>,
}
impl Loader {
    pub fn start(ctx: egui::Context, roots: Vec<(PathBuf, project_templates::Origin)>) -> Self {
        let (tx, rx) = mpsc::sync_channel(2);
        std::thread::spawn(move || {
            let send = |event| {
                let sent = tx.send(event).is_ok();
                ctx.request_repaint();
                sent
            };
            let (templates, errors) = project_templates::discover_all(&roots, |done, total| {
                send(Event::Progress("Reading templates…".into(), done, total));
            });
            let assets: BTreeSet<_> = templates
                .iter()
                .flat_map(|t| {
                    t.manifest
                        .cover_image
                        .iter()
                        .chain(t.manifest.steps.iter().filter_map(|s| s.image.as_ref()))
                        .filter_map(|a| t.asset(a).ok())
                })
                .collect();
            let total = assets.len() + 1;
            if !send(Event::Progress(
                "Preparing template images…".into(),
                0,
                total,
            )) {
                return;
            }
            if let Ok(image) =
                image::load_from_memory(include_bytes!("../assets/start-navigation.png"))
            {
                let rgba = image.thumbnail(800, 1200).into_rgba8();
                if !send(Event::Navigation(egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    &rgba,
                ))) {
                    return;
                }
            }
            if !send(Event::Progress(
                "Preparing template images…".into(),
                1,
                total,
            )) {
                return;
            }
            for (index, path) in assets.into_iter().enumerate() {
                let image = crate::branding::read_image(&path);
                if !send(Event::Picture(path, image))
                    || !send(Event::Progress(
                        "Preparing template images…".into(),
                        index + 2,
                        total,
                    ))
                {
                    return;
                }
            }
            send(Event::Done(templates, errors));
        });
        Self { rx }
    }
    pub fn next(&self) -> Result<Event, TryRecvError> {
        self.rx.try_recv()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_template_directory_completes_without_blocking_and_reports_error() {
        let root = std::env::temp_dir().join(format!(
            "missing-procerion-templates-{}",
            std::process::id()
        ));
        let loader = Loader::start(
            egui::Context::default(),
            vec![
                (root.clone(), project_templates::Origin::BuiltIn),
                (root.join("user"), project_templates::Origin::User),
            ],
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match loader
                .rx
                .recv_timeout(std::time::Duration::from_millis(100))
            {
                Ok(Event::Done(t, e)) => {
                    assert!(t.is_empty());
                    assert_eq!(
                        e.len(),
                        1,
                        "only the missing built-in folder, not the user folder: {e:?}"
                    );
                    break;
                }
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    assert!(std::time::Instant::now() < deadline)
                }
                Err(e) => panic!("{e}"),
            }
        }
    }
}
