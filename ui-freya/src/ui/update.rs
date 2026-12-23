//! The update banner and flow of `src/app/updater.ts`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use freya::prelude::*;
use futures_channel::mpsc::UnboundedSender;
use futures_util::StreamExt;

use super::theme::{self, text, ORANGE};
use super::widgets::Press;
use super::Ui;
use crate::prefs::tr;
use crate::update;
use crate::worker::Request;

#[derive(Clone, Default, PartialEq)]
pub struct Banner {
    /// Version on offer, while the banner shows.
    version: Option<String>,
    updating: bool,
    percent: u32,
}

/// What the update threads report to the interface.
pub enum Event {
    Available(String),
    Started,
    Progress(Option<u32>),
    Downloaded,
    Failed,
}

pub type Updates = UnboundedSender<Event>;

/// Looks for an update once, silently, and applies what the threads report.
pub fn use_updates(mut banner: State<Banner>, requests: Sender<Request>) -> Updates {
    use_hook(move || {
        let (updates, mut events) = futures_channel::mpsc::unbounded();
        let found = updates.clone();
        std::thread::spawn(move || match update::check() {
            Ok(Some(release)) => {
                let _ = found.unbounded_send(Event::Available(release.version));
            }
            Ok(None) => {}
            Err(error) => eprintln!("cannot check for updates: {error}"),
        });
        spawn(async move {
            while let Some(event) = events.next().await {
                let mut next = banner.peek().clone();
                let message = match event {
                    Event::Available(version) => {
                        next.version = Some(version);
                        None
                    }
                    Event::Started => {
                        next.updating = true;
                        next.percent = 0;
                        Some(Request::Say(
                            tr(
                                "Downloading update...",
                                "Téléchargement de la mise à jour...",
                            )
                            .into(),
                        ))
                    }
                    Event::Progress(percent) => percent.map(|percent| {
                        next.percent = percent;
                        Request::Say(format!(
                            "{}{percent}%",
                            tr("Downloading update: ", "Téléchargement : ")
                        ))
                    }),
                    Event::Downloaded => {
                        next.percent = 100;
                        Some(Request::Say(
                            tr(
                                "Update installed. Restarting...",
                                "Mise à jour installée. Redémarrage...",
                            )
                            .into(),
                        ))
                    }
                    Event::Failed => {
                        next.updating = false;
                        Some(Request::Error(
                            tr(
                                "Update failed. Please try again later.",
                                "Échec de la mise à jour. Veuillez réessayer plus tard.",
                            )
                            .into(),
                        ))
                    }
                };
                banner.set(next);
                if let Some(message) = message {
                    let _ = requests.send(message);
                }
            }
        });
        updates
    })
}

/// Downloads, installs and restarts, off the interface thread, one run at a time.
fn start(updates: Updates) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let send = |event| {
            let _ = updates.unbounded_send(event);
        };
        let result = update::check().and_then(|release| {
            let Some(release) = release else {
                return Ok(());
            };
            send(Event::Started);
            let mut shown = None;
            let bytes = update::download(&release, |received, total| {
                let percent = total
                    .filter(|total| *total > 0)
                    .map(|total| (received as f64 / total as f64 * 100.).round() as u32);
                if percent != shown {
                    shown = percent;
                    send(Event::Progress(percent));
                }
            })?;
            send(Event::Downloaded);
            update::install(&bytes)?;
            update::relaunch()
        });
        if let Err(error) = result {
            eprintln!("update installation failed: {error}");
            send(Event::Failed);
        }
        RUNNING.store(false, Ordering::Relaxed);
    });
}

fn button(label: &'static str, primary: bool, enabled: bool) -> impl Fn(bool) -> Rect {
    move |hovered| {
        let hovered = hovered && enabled;
        let (background, border, color) = match (primary, hovered) {
            (true, false) => (ORANGE, ORANGE, (255, 255, 255)),
            (true, true) => ((251, 122, 35), (251, 122, 35), (255, 255, 255)),
            (false, false) => (theme::c().surface, theme::c().border, theme::c().dim),
            (false, true) => (theme::c().hover, theme::c().muted, theme::c().text),
        };
        rect()
            .width(Size::fill())
            .height(Size::px(34.))
            .corner_radius(8.)
            .background(background)
            .border(Border::new().width(1.).fill(border))
            .center()
            .opacity(if enabled { 1. } else { 0.6 })
            .child(text(label, 12., color).font_weight(if primary { 700 } else { 500 }))
    }
}

pub fn banner(ui: &Ui) -> Option<Rect> {
    let state = ui.banner.read().clone();
    let version = state.version?;

    let mut now = Press::new(button(
        tr("Update now", "Mettre à jour"),
        true,
        !state.updating,
    ))
    .width(Size::fill());
    if !state.updating {
        let updates = ui.updates.clone();
        now = now.on_press(move |_| start(updates.clone()));
    }
    let mut hide = ui.banner;
    let later = Press::new(button(tr("Later", "Plus tard"), false, true))
        .width(Size::fill())
        .on_press(move |_| hide.write().version = None);

    let actions = rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::Flex)
        .spacing(8.)
        .maybe(!state.updating, |row| {
            row.child(rect().width(Size::flex(1.)).child(later))
        })
        .child(rect().width(Size::flex(2.)).child(now));

    let progress = rect()
        .width(Size::fill())
        .height(Size::px(4.))
        .corner_radius(2.)
        .background(theme::c().base)
        .overflow(Overflow::Clip)
        .child(
            rect()
                .width(Size::percent(state.percent as f32))
                .height(Size::fill())
                .background(ORANGE),
        );

    let content = rect()
        .width(Size::fill())
        .padding(16.)
        .spacing(10.)
        .child(
            rect()
                .spacing(2.)
                .child(
                    text(
                        tr("Update available", "Mise à jour disponible"),
                        14.,
                        theme::c().text,
                    )
                    .font_weight(700),
                )
                .child(text(format!("v{version}"), 11., theme::c().dim).font_family(theme::MONO)),
        )
        .child(actions)
        .maybe(state.updating, |content| content.child(progress));

    let card = rect()
        .width(Size::fill())
        .corner_radius(12.)
        .background(theme::c().deep)
        .border(Border::new().width(1.).fill(theme::c().border))
        .overflow(Overflow::Clip)
        .child(
            rect()
                .width(Size::fill())
                .height(Size::px(2.))
                .background(ORANGE),
        )
        .child(content);

    Some(rect().width(Size::fill()).padding((16., 12.)).child(card))
}
