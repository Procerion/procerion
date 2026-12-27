//! The window of a tool Studio starts: what it is for at the top, the state at the bottom, and
//! its cards between them.
use crate::look::*;
use crate::widgets::*;
use egui::{Color32, Frame, Margin, Painter, Rect};

/// The top of the window. The texts are translated.
pub struct Top<'a> {
    pub title: &'a str,
    /// What the setup belongs to: the PLC's name.
    pub owner: &'a str,
    /// The name of the «?» button for a screen reader, and what it shows.
    pub about: &'a str,
    pub help: &'a str,
}

/// Draws the window. `menu` stands at the top right (from the right), `status` is the colour of
/// the dot and the text at the bottom, with what more there is to say after it.
pub fn window(
    ctx: &egui::Context,
    picture: impl FnOnce(&Painter, Rect),
    top: Top,
    menu: impl FnOnce(&mut egui::Ui),
    status: (Color32, &str, Option<&str>),
    contents: impl FnOnce(&mut egui::Ui),
) {
    follow(ctx);
    let bar = |vertical| {
        Frame::new()
            .fill(panel())
            .inner_margin(Margin::symmetric(14, vertical))
    };
    egui::TopBottomPanel::top("tool-top")
        .frame(bar(6))
        .show(ctx, |ui| {
            header(
                ui,
                picture,
                [top.title, top.owner],
                [top.about, top.help],
                |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        flat(ui);
                        menu(ui);
                    });
                },
            );
        });
    egui::TopBottomPanel::bottom("tool-status")
        .frame(bar(3))
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                dot(ui, status.0);
                note(ui, status.1);
                if let Some(more) = status.2 {
                    note(ui, more);
                }
            });
        });
    let page = Frame::new()
        .fill(editor())
        .inner_margin(Margin::symmetric(14, 12));
    egui::CentralPanel::default().frame(page).show(ctx, |ui| {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // A very wide window would pull the fields and their explanations apart.
                ui.set_max_width(ui.available_width().min(1280.));
                ui.spacing_mut().item_spacing.y = 8.;
                contents(ui);
            });
    });
}
