//! Folding log terminal and connection history.

use std::collections::VecDeque;
use std::sync::Arc;

use freya::prelude::*;

use super::theme::{self, line, text};
use super::widgets::Press;
use super::{Ui, SCROLLBAR};
use crate::format;
use crate::prefs::tr;
use crate::worker::{Request, Snapshot};

const TERMINAL_TEXT: theme::Rgb = (212, 212, 212);

fn copy_logs(ui: &Ui) {
    let lines = ui.snap.peek().logs.clone();
    if lines.is_empty() {
        return ui.send(Request::Feedback(
            tr("No logs to copy", "Aucun journal à copier"),
            true,
        ));
    }
    let content: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let copy = Clipboard::set_text(content);
    let ui = ui.clone();
    spawn_in_window(async move {
        ui.send(match copy.await {
            Ok(()) => Request::Feedback(
                tr(
                    "Logs copied to clipboard",
                    "Journaux copiés dans le presse-papiers",
                ),
                false,
            ),
            Err(_) => Request::Feedback(
                tr(
                    "Failed to copy (permissions)",
                    "Copie impossible (permissions)",
                ),
                true,
            ),
        });
    });
}

/// Header of a folding panel: pressing it shows or hides what follows.
fn folding(look: impl Fn(bool) -> Rect + 'static, mut open: State<bool>) -> Press {
    Press::new(look)
        .width(Size::fill())
        .on_press(move |_| open.toggle())
}

fn terminal_button(ui: &Ui, name: &'static str, on_press: fn(&Ui)) -> Element {
    let busy = ui.busy();
    let look = move |hovered: bool| {
        let (background, color) = if hovered {
            ((38, 38, 38), (255, 255, 255))
        } else {
            ((26, 26, 26), TERMINAL_TEXT)
        };
        rect()
            .padding((7., 11.))
            .corner_radius(8.)
            .background(background)
            .border(Border::new().width(1.).fill((51, 51, 51)))
            .opacity(if busy { 0.45 } else { 1. })
            .child(text(name, 12., color).font_weight(500).line_height(1.2))
    };
    let mut button = Press::new(look);
    if !busy {
        let ui = ui.clone();
        button = button.on_press(move |_| on_press(&ui));
    }
    button.into_element()
}

pub fn logs(ui: &Ui, snap: &Snapshot, inline: f32) -> impl IntoElement {
    let open = *ui.logs_open.read();
    let lines = ui.clone();
    let header = move |hovered: bool| {
        let ui = &lines;
        let background: theme::Rgb = if hovered { (26, 26, 26) } else { (17, 17, 17) };
        rect()
            .width(Size::fill())
            .background(background)
            .padding((8., 12.))
            .horizontal()
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .spacing(6.)
            .child(
                rect().width(Size::flex(1.)).child(
                    line(
                        tr("openvpn-gui-daemon · logs", "openvpn-gui-daemon · journaux"),
                        11.,
                        (136, 136, 136),
                    )
                    .font_family(theme::MONO)
                    .letter_spacing(0.44),
                ),
            )
            .child(terminal_button(ui, tr("Copy", "Copier"), copy_logs))
            .child(terminal_button(
                ui,
                tr("Clear view", "Vider l'affichage"),
                |ui| ui.send(Request::ClearLogs),
            ))
            .child(terminal_button(ui, tr("Refresh", "Rafraîchir"), |ui| {
                ui.send(Request::Refresh)
            }))
    };

    let terminal = rect()
        .width(Size::fill())
        .background((0, 0, 0))
        .border(Border::new().width(1.).fill(theme::c().border))
        .corner_radius(12.)
        .overflow(Overflow::Clip)
        .padding(1.)
        .child(folding(header, ui.logs_open))
        .maybe(open, |terminal| {
            terminal
                .child(
                    rect()
                        .width(Size::fill())
                        .height(Size::px(1.))
                        .background((51, 51, 51)),
                )
                .child(LogView {
                    lines: snap.logs.clone(),
                })
        });

    rect()
        .width(Size::fill())
        .padding((0., inline + SCROLLBAR, if open { 24. } else { 12. }, inline))
        .child(terminal)
}

/// Its own component: the scroll position must survive the refreshes.
#[derive(PartialEq)]
struct LogView {
    lines: Arc<VecDeque<String>>,
}

impl Component for LogView {
    fn render(&self) -> impl IntoElement {
        let scroll = use_scroll_controller(|| ScrollConfig {
            default_vertical_position: ScrollPosition::End,
            ..Default::default()
        });
        rect()
            .width(Size::fill())
            .height(Size::px(480.))
            .padding(12.)
            .child(
                ScrollView::new_controlled(scroll)
                    // Follows new lines unless the user scrolled up.
                    .snap_to_end(true)
                    .children(self.lines.iter().enumerate().map(|(index, content)| {
                        rect()
                            .key(index)
                            .width(Size::fill())
                            .child(
                                text(content.clone(), 12., TERMINAL_TEXT)
                                    .font_family(theme::MONO)
                                    .line_height(1.5),
                            )
                            .into_element()
                    })),
            )
    }
}

pub fn history(ui: &Ui, snap: &Snapshot, inline: f32, bottom: f32) -> impl IntoElement {
    let open = *ui.history_open.read();
    let busy = ui.busy();
    let owner = ui.clone();
    let head =
        move |hovered: bool| {
            let mut clear = Press::new(move |hovered: bool| {
                let (background, border, color) = if hovered {
                    (theme::c().hover, theme::c().dim, theme::c().text)
                } else {
                    (theme::c().surface, theme::c().border, theme::c().dim)
                };
                rect()
                    .padding((7., 13.))
                    .corner_radius(8.)
                    .background(background)
                    .border(Border::new().width(1.).fill(border))
                    .opacity(if busy { 0.45 } else { 1. })
                    .child(
                        text(tr("Clear history", "Effacer l'historique"), 12., color)
                            .font_weight(600)
                            .line_height(1.2),
                    )
            });
            if !busy {
                let ui = owner.clone();
                clear = clear.on_press(move |_| ui.send(Request::ClearHistory));
            }
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::Flex)
                .cross_align(Alignment::Center)
                .spacing(12.)
                .padding((19., 0., 27., 0.))
                .opacity(if hovered { 0.8 } else { 1. })
                .child(rect().width(Size::flex(1.)).child(
                    line(tr("History", "Historique"), 22.5, theme::c().text).font_weight(700),
                ))
                .child(clear)
        };

    rect()
        .width(Size::fill())
        .padding((8., inline + SCROLLBAR, bottom, inline))
        .child(folding(head, ui.history_open))
        .maybe(open, |section| section.child(history_list(snap)))
}

fn history_card() -> Rect {
    rect()
        .width(Size::fill())
        .padding((9., 11.))
        .corner_radius(8.)
        .background(theme::c().surface)
        .border(Border::new().width(1.).fill(theme::c().border))
        .spacing(4.)
}

fn history_list(snap: &Snapshot) -> impl IntoElement {
    if snap.history.is_empty() {
        return text(
            tr("No recorded events", "Aucun événement enregistré"),
            15.,
            theme::c().dim,
        )
        .into_element();
    }
    let entries = snap.history.iter().enumerate().map(|(index, item)| {
        history_card()
            .key(index)
            .child(
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(10.)
                    .child(
                        text(format::date_time(item.ts), 11., theme::c().dim)
                            .font_family(theme::MONO),
                    )
                    .child(
                        text(
                            format::history_event(&item.event).to_string(),
                            12.,
                            theme::c().text,
                        )
                        .font_weight(600),
                    ),
            )
            .child(
                text(
                    if item.body.is_empty() {
                        tr("No details", "Aucun détail").to_string()
                    } else {
                        item.body.clone()
                    },
                    12.,
                    theme::c().dim,
                )
                .line_height(1.4),
            )
            .into_element()
    });
    ScrollView::new()
        .height(Size::px(160.))
        .spacing(8.)
        .children(entries.map(|card| {
            // Keeps the cards clear of the scrollbar.
            rect()
                .width(Size::fill())
                .padding((0., 9., 0., 0.))
                .child(card)
                .into_element()
        }))
        .into_element()
}
