//! Main screen. State lives in the worker; only the selection and the folded
//! panels belong to the interface.

mod details;
mod dnd;
mod overlays;
mod panels;
mod settings;
mod sidebar;
mod theme;
mod update;
mod widgets;

use std::sync::mpsc::{self, Sender};

use freya::prelude::*;
use futures_util::StreamExt;
use openvpn_ipc::VpnStatus;

use crate::prefs::{self, Prefs};
use crate::worker::{self, Profile, Request, Snapshot};

pub use theme::fonts;

pub fn background() -> theme::Rgb {
    theme::c().base
}

#[derive(Clone)]
struct Ui {
    requests: Sender<Request>,
    snap: State<Snapshot>,
    /// Mirror of the saved preferences, so that a change redraws the screen.
    prefs: State<Prefs>,
    settings_open: State<bool>,
    banner: State<update::Banner>,
    updates: update::Updates,
    theme: State<Theme>,
    selected: State<Option<String>>,
    /// Connect and disconnect requests sent; the worker counts the completed ones.
    sent: State<u64>,
    logs_open: State<bool>,
    history_open: State<bool>,
    /// Profile open in the edit dialog, and the content of its fields.
    edit: State<Option<overlays::Edit>>,
    edit_name: State<String>,
    edit_folder: State<String>,
    edit_file: State<String>,
    /// Row held by the mouse, and whether it moved since the button went down.
    drag: State<Option<dnd::Drag>>,
    dragged: State<bool>,
    zones: State<dnd::Zones>,
}

impl Ui {
    fn send(&self, request: Request) {
        // Fails only once the worker is gone, when the application is closing.
        let _ = self.requests.send(request);
    }

    /// Saves a preference and applies it at once.
    fn set_prefs(&self, change: impl FnOnce(&mut Prefs)) {
        let (mut shown, mut theme) = (self.prefs, self.theme);
        if let Err(error) = prefs::update(change) {
            self.send(Request::Error(error));
        }
        theme.set(theme::theme());
        shown.set(prefs::get());
    }

    fn busy(&self) -> bool {
        *self.sent.read() > self.snap.read().done
    }

    /// The selected profile, else the first one.
    fn current(&self) -> Option<Profile> {
        let snap = self.snap.read();
        let selected = self.selected.read();
        snap.profiles
            .iter()
            .find(|p| Some(&p.path) == selected.as_ref())
            .or_else(|| snap.profiles.first())
            .cloned()
    }
}

/// Room the web interface reserves for the scrollbar of the content.
const SCROLLBAR: f32 = 8.;

/// Below this width the sidebar sits above the content.
const NARROW: f32 = 780.;

/// The responsive sizes of the style sheets, for a window of a given size.
#[derive(Clone, Copy)]
struct Metrics {
    width: f32,
    height: f32,
}

impl Metrics {
    fn page(&self) -> f32 {
        (self.width * 0.015).clamp(8., 20.)
    }
    fn narrow(&self) -> bool {
        self.width <= NARROW
    }
    fn sidebar(&self) -> f32 {
        if self.narrow() {
            self.width - 2. * self.page() - 2.
        } else {
            (self.width * 0.22).clamp(244., 360.)
        }
    }
    fn sidebar_height(&self) -> f32 {
        (self.height * 0.42).min(360.)
    }
    fn inline(&self) -> f32 {
        (self.width * 0.028).clamp(16., 48.)
    }
    /// Width left to the content, inside its side margins.
    fn content(&self) -> f32 {
        let sidebar = if self.narrow() { 0. } else { self.sidebar() };
        self.width - 2. * self.page() - 2. - sidebar - 2. * self.inline() - SCROLLBAR
    }
}

/// Daemon status as it applies to `path`: another profile's session reads as idle.
fn status_for(snap: &Snapshot, path: &str) -> VpnStatus {
    match &snap.active {
        Some(active) if active.trim() != path.trim() => VpnStatus::Idle,
        _ => snap.status,
    }
}

fn is_active(snap: &Snapshot, path: &str) -> bool {
    snap.active
        .as_deref()
        .is_some_and(|a| a.trim() == path.trim())
}

pub fn app() -> impl IntoElement {
    let theme = use_init_theme(theme::theme);
    let prefs = use_state(prefs::get);
    let settings_open = use_state(|| false);
    let banner = use_state(update::Banner::default);
    let mut snap = use_state(Snapshot::default);
    let mut selected = use_state(|| None::<String>);
    let mut edit = use_state(|| None::<overlays::Edit>);
    let edit_name = use_state(String::new);
    let edit_folder = use_state(String::new);
    let edit_file = use_state(String::new);
    let drag = use_state(|| None::<dnd::Drag>);
    let dragged = use_state(|| false);
    let zones = use_state(dnd::Zones::default);
    let mut dropping = use_state(|| false);
    let sent = use_state(|| 0u64);
    let logs_open = use_state(|| true);
    let history_open = use_state(|| true);
    let mut size = use_state(|| Metrics {
        width: 1280.,
        height: 720.,
    });
    let requests = use_hook(move || {
        let (requests, inbox) = mpsc::channel();
        let (publish, mut snapshots) = futures_channel::mpsc::unbounded();
        std::thread::spawn(move || {
            worker::run(inbox, |snapshot| {
                let _ = publish.unbounded_send(snapshot);
            })
        });
        spawn(async move {
            while let Some(next) = snapshots.next().await {
                follow_selection(&mut selected, &snap.peek(), &next);
                let edited = next.edited.0 != snap.peek().edited.0;
                if edited && next.edited.1 {
                    edit.set(None);
                } else if let Some(open) = edit.write().as_mut().filter(|_| edited) {
                    open.saving = false;
                }
                snap.set(next);
            }
        });
        requests
    });
    let updates = update::use_updates(banner, requests.clone());
    let ui = Ui {
        requests,
        snap,
        prefs,
        settings_open,
        banner,
        updates,
        theme,
        selected,
        sent,
        logs_open,
        history_open,
        edit,
        edit_name,
        edit_folder,
        edit_file,
        drag,
        dragged,
        zones,
    };
    let metrics = *size.read();
    // Redraws the whole screen in the new theme or language.
    let _ = prefs.read();

    let shell = rect()
        .expanded()
        .background(theme::c().surface)
        .border(
            Border::new()
                .width(1.)
                .fill(theme::c().border)
                .alignment(BorderAlignment::Inner),
        )
        .corner_radius(24.)
        .overflow(Overflow::Clip)
        .padding(1.)
        .content(Content::Flex)
        .maybe(!metrics.narrow(), |shell| shell.horizontal())
        .child(sidebar::view(&ui, metrics))
        .child(details::view(&ui, metrics));

    let open = edit.read().clone();

    rect()
        .expanded()
        .background(theme::c().base)
        .color(theme::c().text)
        .padding(metrics.page())
        .on_sized(move |e: Event<SizedEventData>| {
            size.set(Metrics {
                width: e.area.width(),
                height: e.area.height(),
            });
        })
        // Files dragged from another application.
        .on_drag_over(move |e: Event<DragEventData>| {
            if e.data.has_files() {
                e.accept(DropAction::Copy);
                dropping.set_if_modified(true);
            }
        })
        .on_drag_leave(move |_| dropping.set_if_modified(false))
        .on_drop({
            let requests = ui.requests.clone();
            move |e: Event<DragEventData>| {
                dropping.set_if_modified(false);
                import_dropped(e.data.clone(), requests.clone());
            }
        })
        .child(shell)
        .maybe_child(settings_open().then(|| settings::SettingsDialog {
            ui: ui.clone(),
            width: metrics.width,
        }))
        .maybe_child(open.map(|open| overlays::EditDialog {
            ui: ui.clone(),
            saving: open.saving,
            width: metrics.width,
        }))
        .maybe_child(dropping().then(overlays::drop_veil))
}

/// Keeps the selection on an existing profile, the first one by default.
fn follow_selection(selected: &mut State<Option<String>>, old: &Snapshot, new: &Snapshot) {
    let exists =
        |path: &Option<String>| new.profiles.iter().any(|p| Some(&p.path) == path.as_ref());
    if new.select.0 != old.select.0 {
        selected.set(Some(new.select.1.clone()));
    } else if !exists(&selected.peek()) {
        selected.set_if_modified(new.profiles.first().map(|p| p.path.clone()));
    }
}

fn import_dropped(data: DragDataHandle, requests: Sender<Request>) {
    spawn(async move {
        let request = match data.read_files().await {
            Ok(mut paths) => {
                paths.retain(|p| {
                    p.extension()
                        .is_some_and(|ext| ext == "ovpn" || ext == "conf")
                });
                Request::Import(paths)
            }
            Err(error) => Request::Error(error.to_string()),
        };
        let _ = requests.send(request);
    });
}
