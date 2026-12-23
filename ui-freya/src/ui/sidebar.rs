use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use freya::prelude::*;
use openvpn_ipc::VpnStatus;

use super::dnd::{self, Drag, Zone};
use super::overlays::open_edit;
use super::theme::{self, icon, line, text};
use super::widgets::{tip, Press};
use super::{is_active, update, Metrics, Ui};
use crate::prefs;
use crate::prefs::{tr, Lang, Mode};
use crate::worker::{Profile, Request, Snapshot};

/// Shown while the list is empty, like the web interface.
const DEMO_NAMES: [&str; 3] = ["work-paris-france", "home-udp", "backup-amsterdam-nl"];

fn separator() -> Rect {
    rect()
        .width(Size::fill())
        .height(Size::px(1.))
        .background(theme::c().border)
}

pub fn view(ui: &Ui, metrics: Metrics) -> Rect {
    let snap = ui.snap.read();
    let column = rect()
        .background(theme::c().surface)
        .content(Content::Flex)
        .child(header(ui, metrics.narrow()))
        .child(separator())
        .child(import_button(ui, metrics.sidebar() - 33.))
        .child(profile_list(ui, &snap))
        .child(separator())
        .maybe_child(update::banner(ui))
        .child(footer(ui, &snap))
        .maybe_child(drag_image(ui, &snap));

    if metrics.narrow() {
        return rect()
            .width(Size::fill())
            .height(Size::px(metrics.sidebar_height()))
            .content(Content::Flex)
            .child(column.width(Size::fill()).height(Size::flex(1.)))
            .child(separator());
    }
    rect()
        .width(Size::px(metrics.sidebar()))
        .height(Size::fill())
        .horizontal()
        .content(Content::Flex)
        .child(column.width(Size::flex(1.)).height(Size::fill()))
        .child(
            rect()
                .width(Size::px(1.))
                .height(Size::fill())
                .background(theme::c().border),
        )
}

/// The square buttons of the header: language and theme.
fn toggle(
    title: &'static str,
    label: &'static str,
    content: impl Fn(theme::Rgb) -> Element + 'static,
    on_press: impl FnMut(()) + 'static,
) -> impl IntoElement {
    let button = Press::new(move |hovered| {
        let (background, color) = if hovered {
            (theme::c().hover, theme::c().text)
        } else {
            (theme::c().surface, theme::c().dim)
        };
        rect()
            .a11y_alt(label)
            .width(Size::px(32.))
            .height(Size::px(32.))
            .corner_radius(8.)
            .background(background)
            .border(Border::new().width(1.).fill(theme::c().border))
            .center()
            .child(content(color))
    })
    .on_press(on_press);
    tip(title, button)
}

fn header(ui: &Ui, wide: bool) -> impl IntoElement {
    let (language, theming) = (ui.clone(), ui.clone());
    let lang = prefs::lang();
    let mode = prefs::mode();
    let version = rect()
        .padding((1., 4.))
        .corner_radius(4.)
        .background(theme::c().input)
        .border(Border::new().width(1.).fill(theme::c().border))
        .opacity(0.75)
        .child(
            text(
                concat!("v", env!("CARGO_PKG_VERSION")),
                10.,
                theme::c().muted,
            )
            .font_family(theme::MONO)
            .font_weight(600)
            .letter_spacing(0.5),
        );

    let brand = rect()
        .width(Size::flex(1.))
        .horizontal()
        .spacing(8.)
        .child(icon(theme::LOCK, 24., theme::c().text))
        .child(
            rect()
                .spacing(4.)
                // Room enough: the version sits next to the name.
                .maybe(wide, |names| {
                    names.horizontal().cross_align(Alignment::Center)
                })
                .child(
                    line("OpenVPN-GUI", 16., theme::c().text)
                        .font_weight(700)
                        .line_height(1.2),
                )
                .child(version),
        );

    rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .padding((16., 12., 12., 12.))
        .spacing(8.)
        .child(brand)
        // As in the web interface, the two tooltips stay in English.
        .child(toggle(
            "Language",
            "Language",
            move |color| {
                let code = if lang == Lang::En { "EN" } else { "FR" };
                text(code, 12., color).font_weight(700).into_element()
            },
            move |_| {
                let next = if lang == Lang::En { Lang::Fr } else { Lang::En };
                language.set_prefs(|p| p.language = Some(next));
            },
        ))
        .child(toggle(
            "Theme",
            tr(
                "Toggle light or dark theme",
                "Basculer le thème clair ou sombre",
            ),
            move |color| {
                let source = if mode == Mode::Dark {
                    theme::SUN
                } else {
                    theme::MOON
                };
                icon(source, 18., color).into_element()
            },
            move |_| {
                let next = if mode == Mode::Dark {
                    Mode::Light
                } else {
                    Mode::Dark
                };
                theming.set_prefs(|p| p.theme = Some(next));
            },
        ))
}

/// Opens the file chooser of the desktop, one at a time, without blocking the window.
fn pick_profiles(requests: Sender<Request>) {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let files = rfd::FileDialog::new()
            .set_title(tr("Choose OpenVPN files", "Choisir des fichiers OpenVPN"))
            .add_filter("OpenVPN", &["ovpn", "conf"])
            .pick_files();
        if let Some(files) = files {
            let _ = requests.send(Request::Import(files));
        }
        OPEN.store(false, Ordering::Relaxed);
    });
}

fn import_button(ui: &Ui, width: f32) -> impl IntoElement {
    let busy = ui.busy();
    // Borders cannot be dashed, so the outline is drawn.
    let (r, g, b) = theme::c().border;
    let outline = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} 44"><rect x="0.5" y="0.5" width="{}" height="43" rx="12" fill="none" stroke="rgb({r},{g},{b})" stroke-dasharray="4 3"/></svg>"##,
        width - 1.
    );
    let look = move |hovered: bool| {
        rect()
            .width(Size::fill())
            .height(Size::px(44.))
            .background(if hovered && !busy {
                theme::c().hover
            } else {
                theme::c().surface
            })
            .opacity(if busy { 0.55 } else { 1. })
            .corner_radius(12.)
            .horizontal()
            .center()
            .spacing(8.)
            .child(
                rect()
                    .position(Position::new_absolute().top(0.).left(0.))
                    .child(
                        SvgViewer::new((
                            format!("dashed-outline-{r}-{width}"),
                            bytes::Bytes::from(outline.clone().into_bytes()),
                        ))
                        .show_loader(false)
                        .width(Size::px(width))
                        .height(Size::px(44.)),
                    ),
            )
            .child(icon(theme::UPLOAD, 16., theme::c().text))
            .child(
                text(
                    tr("Import .ovpn file", "Importer un fichier .ovpn"),
                    14.,
                    theme::c().text,
                )
                .font_weight(500),
            )
    };
    let mut button = Press::new(look).width(Size::fill());
    if !busy {
        let requests = ui.requests.clone();
        button = button.on_press(move |_| pick_profiles(requests.clone()));
    }
    rect()
        .width(Size::fill())
        .padding((16., 16., 12., 16.))
        .child(button)
}

fn profile_list(ui: &Ui, snap: &Snapshot) -> impl IntoElement {
    let (mut zones, mut drag, mut dragged, mut saved) = (ui.zones, ui.drag, ui.dragged, ui.snap);
    let requests = ui.requests.clone();
    rect()
        .width(Size::fill())
        .height(Size::flex(1.))
        .padding((4., 12., 16., 12.))
        .on_sized(move |e: Event<SizedEventData>| {
            zones.write().insert(Zone::List, e.area);
        })
        .on_global_pointer_move(move |e: Event<PointerEventData>| {
            let Some(mut current) = drag.peek().clone() else {
                return;
            };
            current.at = e.global_location();
            if !current.moving {
                if (current.at - current.from).length() < dnd::THRESHOLD {
                    return;
                }
                current.moving = true;
                dragged.set(true);
            }
            dnd::follow(&mut current, &zones.peek());
            drag.set(Some(current));
        })
        .on_global_pointer_up(move |_| {
            let Some(done) = drag.write().take().filter(|d| d.moving) else {
                return;
            };
            let paths = dnd::order(&done.layout);
            let folder = dnd::folder_of(&done.layout, &done.path);
            let moved = (folder != dnd::folder_of(&done.start, &done.path))
                .then(|| (done.path.clone(), folder.clone()));
            if moved.is_none() && paths == dnd::order(&done.start) {
                return;
            }
            // Shown at once; the worker's next snapshot confirms or reverts it.
            {
                let mut snap = saved.write();
                let profiles = Arc::make_mut(&mut snap.profiles);
                if let Some(profile) = profiles.iter_mut().find(|p| p.path == done.path) {
                    profile.group = folder;
                }
                profiles.sort_by_key(|p| paths.iter().position(|path| *path == p.path));
            }
            let _ = requests.send(Request::Reorder { paths, moved });
        })
        .child(ScrollView::new().spacing(4.).children(list(ui, snap)))
}

/// Folders sorted by name, then the profiles outside any folder.
fn list(ui: &Ui, snap: &Snapshot) -> Vec<Element> {
    if snap.profiles.is_empty() {
        return DEMO_NAMES
            .iter()
            .enumerate()
            .map(|(index, name)| demo_row(ui, name).key(index).into_element())
            .collect();
    }
    let current = ui.current().map(|p| p.path);
    let drag = ui.drag.read();
    let moving = drag.as_ref().filter(|d| d.moving);
    let layout = match moving {
        Some(drag) => drag.layout.clone(),
        None => dnd::layout_of(&snap.profiles),
    };
    let rows = |paths: &[String]| -> Vec<Element> {
        paths
            .iter()
            .filter_map(|path| snap.profiles.iter().find(|p| p.path == *path))
            .map(|p| {
                let selected = current.as_ref() == Some(&p.path);
                let held = moving.is_some_and(|d| d.path == p.path);
                row(ui, snap, p, selected, held)
            })
            .collect()
    };

    let mut out = Vec::new();
    for (folder, paths) in &layout {
        let Some(name) = folder else {
            out.extend(rows(paths));
            continue;
        };
        let open = !snap.collapsed.iter().any(|g| g == name);
        out.push(group_header(ui, name, open));
        if open {
            let (mut zones, zone) = (ui.zones, name.clone());
            out.push(
                rect()
                    .key(("group-rows", name))
                    .width(Size::fill())
                    .padding((0., 0., 8., 12.))
                    .on_sized(move |e: Event<SizedEventData>| {
                        zones.write().insert(Zone::Folder(zone.clone()), e.area);
                    })
                    // Keeps an emptied folder open to the pointer while dragging.
                    .min_height(Size::px(if paths.is_empty() { 28. } else { 0. }))
                    .spacing(4.)
                    .children(rows(paths))
                    .into_element(),
            );
        }
    }
    out
}

/// The picture of the dragged row under the pointer.
fn drag_image(ui: &Ui, snap: &Snapshot) -> Option<Element> {
    let drag = ui.drag.read();
    let drag = drag.as_ref().filter(|d| d.moving)?;
    let profile = snap.profiles.iter().find(|p| p.path == drag.path)?;
    let area = *ui.zones.peek().get(&Zone::Row(drag.path.clone()))?;
    Some(
        row_look(
            &profile.label,
            row_status(snap, profile),
            RowLook::idle(false),
            None,
        )
        .width(Size::px(area.width()))
        .opacity(0.6)
        .position(
            Position::new_global()
                .left(area.min_x() + (drag.at.x - drag.from.x) as f32)
                .top(drag.at.y as f32 - area.height() / 2.),
        )
        .layer(Layer::Overlay)
        .interactive(false)
        .into_element(),
    )
}

fn group_header(ui: &Ui, name: &str, open: bool) -> Element {
    let title = name.to_string();
    let look = move |hovered: bool| {
        let (background, color) = if hovered {
            (theme::c().hover, theme::c().text)
        } else {
            (theme::c().surface, theme::c().dim)
        };
        rect()
            .width(Size::fill())
            .padding((6., 12.))
            .corner_radius(8.)
            .background(background)
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(8.)
            .child(rect().rotate(if open { 90. } else { 0. }).child(icon(
                theme::CHEVRON,
                14.,
                color,
            )))
            .child(line(title.clone(), 13., color).font_weight(600))
    };
    let ui = ui.clone();
    let name = name.to_string();
    Press::new(look)
        .key(("group", &name))
        .width(Size::fill())
        .on_press(move |_| ui.send(Request::ToggleGroup(name.clone())))
        .into_element()
}

struct RowAction {
    icon: &'static [u8],
    /// For screen readers: the button only shows its icon.
    label: &'static str,
    color: theme::Rgb,
    background: (u8, u8, u8, u8),
    on_press: Option<EventHandler<()>>,
}

/// The pencil and the trash of a row. Without a handler they are disabled.
fn row_action(action: RowAction, color: theme::Rgb, opacity: f32) -> impl IntoElement {
    let RowAction {
        icon: source,
        label,
        color: hover_color,
        background,
        on_press,
    } = action;
    let enabled = on_press.is_some();
    let look = move |hovered: bool| {
        let (color, background, opacity) = if hovered {
            (hover_color, Color::from(background), 1.)
        } else {
            (color, Color::TRANSPARENT, opacity)
        };
        rect()
            .a11y_alt(label)
            .padding(6.)
            .corner_radius(8.)
            .background(background)
            .opacity(opacity)
            .child(icon(source, 16., color))
    };
    let mut button = Press::new(look);
    if let Some(on_press) = on_press {
        button = button.on_press(move |_| on_press.call(()));
    }
    // Holding a button must not start dragging the row.
    rect()
        .on_pointer_down(move |e: Event<PointerEventData>| {
            if enabled {
                e.stop_propagation();
            }
        })
        .child(button)
}

#[derive(Clone, Copy)]
struct RowLook {
    selected: bool,
    background: theme::Rgb,
    name: theme::Rgb,
    status: theme::Rgb,
    key: theme::Rgb,
    action: theme::Rgb,
    action_opacity: f32,
}

impl RowLook {
    fn selected(hovered: bool) -> Self {
        Self {
            selected: true,
            background: theme::c().text,
            name: theme::c().on_accent,
            status: theme::c().row_status,
            key: theme::c().row_key,
            action: theme::c().on_accent,
            action_opacity: if hovered { 1. } else { 0.65 },
        }
    }

    fn idle(hovered: bool) -> Self {
        Self {
            selected: false,
            background: if hovered {
                theme::c().hover
            } else {
                theme::c().surface
            },
            name: theme::c().text,
            status: theme::c().dim,
            key: theme::c().dim,
            action: theme::c().muted,
            action_opacity: if hovered { 1. } else { 0. },
        }
    }
}

fn row_look(label: &str, status: &str, look: RowLook, actions: Option<[RowAction; 2]>) -> Rect {
    let [edit, remove] = actions.unwrap_or_else(|| {
        [theme::PENCIL, theme::TRASH].map(|icon| RowAction {
            icon,
            color: look.action,
            background: (0, 0, 0, 0),
            label: "",
            on_press: None,
        })
    });
    rect()
        .width(Size::fill())
        .padding((11., 13.))
        .corner_radius(12.)
        .background(look.background)
        .horizontal()
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .spacing(10.)
        .child(icon(theme::KEY, 20., look.key))
        .child(
            rect()
                .width(Size::flex(1.))
                .child(line(label.to_string(), 14., look.name).font_weight(600))
                .child(line(status.to_string(), 12., look.status)),
        )
        .child(
            rect()
                .horizontal()
                .spacing(2.)
                .child(row_action(edit, look.action, look.action_opacity))
                .child(row_action(remove, look.action, look.action_opacity)),
        )
}

fn row_status(snap: &Snapshot, profile: &Profile) -> &'static str {
    match snap.status {
        VpnStatus::Connected if is_active(snap, &profile.path) => tr("Connected", "Connecté"),
        VpnStatus::Connecting if is_active(snap, &profile.path) => {
            tr("Connecting...", "Connexion en cours...")
        }
        _ => tr("Disconnected", "Déconnecté"),
    }
}

fn row(ui: &Ui, snap: &Snapshot, profile: &Profile, selected: bool, held: bool) -> Element {
    let status = row_status(snap, profile);
    let busy = ui.busy();
    let data = profile.clone();
    let owner = ui.clone();
    let look = move |hovered: bool| {
        let look = if selected {
            RowLook::selected(hovered)
        } else {
            RowLook::idle(hovered)
        };
        let edit = (!busy).then(|| {
            let (ui, profile) = (owner.clone(), data.clone());
            EventHandler::new(move |_| open_edit(&ui, &profile))
        });
        let remove = (!busy).then(|| {
            let (ui, path) = (owner.clone(), data.path.clone());
            EventHandler::new(move |_| ui.send(Request::Remove(path.clone())))
        });
        let (edit_color, edit_background) = if look.selected {
            (theme::c().on_accent, theme::c().row_edit_hover)
        } else {
            (theme::c().text, theme::c().accent_muted)
        };
        let actions = [
            RowAction {
                icon: theme::PENCIL,
                label: tr(
                    "Edit profile (display name, path)",
                    "Modifier le profil (nom affiché, chemin)",
                ),
                color: edit_color,
                background: edit_background,
                on_press: edit,
            },
            RowAction {
                icon: theme::TRASH,
                label: tr("Remove from list", "Retirer de la liste"),
                color: theme::c().danger,
                background: (248, 113, 113, if look.selected { 41 } else { 20 }),
                on_press: remove,
            },
        ];
        let mut look = look;
        if busy && !hovered {
            look.action_opacity = 0.35;
        }
        row_look(&data.label, status, look, Some(actions)).opacity(if held { 0.78 } else { 1. })
    };

    let path = profile.path.clone();
    let mut selection = ui.selected;
    let dragged = ui.dragged;
    let handler = ui.clone();
    let press = Press::new(look)
        .width(Size::fill())
        .cursor(if held {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Grab
        })
        .on_press(move |_| {
            // The release that ends a drag is not a click.
            if *dragged.peek() {
                return;
            }
            selection.set(Some(path.clone()));
            handler.send(Request::Feedback(
                tr("Profile selected", "Profil sélectionné"),
                false,
            ));
        });

    let (mut zones, mut drag, mut dragged, snap) = (ui.zones, ui.drag, ui.dragged, ui.snap);
    let (held_path, zone) = (profile.path.clone(), profile.path.clone());
    rect()
        .key(&profile.path)
        .width(Size::fill())
        .on_sized(move |e: Event<SizedEventData>| {
            zones.write().insert(Zone::Row(zone.clone()), e.area);
        })
        .on_pointer_down(move |e: Event<PointerEventData>| {
            dragged.set_if_modified(false);
            let profiles = snap.peek().profiles.clone();
            if e.data().is_primary() && profiles.len() > 1 {
                let layout = dnd::layout_of(&profiles);
                drag.set(Some(Drag {
                    path: held_path.clone(),
                    from: e.global_location(),
                    at: e.global_location(),
                    moving: false,
                    start: layout.clone(),
                    layout,
                }));
            }
        })
        .child(
            tip(
                tr(
                    "Drag and drop to reorder profiles",
                    "Glisser-déposer pour réorganiser les profils",
                ),
                press,
            )
            .wide(),
        )
        .into_element()
}

fn demo_row(ui: &Ui, name: &str) -> Rect {
    let name = name.to_string();
    let look = move |_| {
        let look = RowLook {
            action_opacity: 0.35,
            ..RowLook::idle(false)
        };
        row_look(&name, tr("Example", "Exemple"), look, None).opacity(0.85)
    };
    let ui = ui.clone();
    let press = Press::new(look).width(Size::fill()).on_press(move |_| {
        ui.send(Request::Feedback(
            tr(
                "Visual example only: import a real .ovpn file.",
                "Exemple visuel uniquement : importez un fichier .ovpn réel.",
            ),
            true,
        ));
    });
    rect()
        .width(Size::fill())
        .child(tip(tr("Unsaved example", "Exemple non sauvegardé"), press).wide())
}

fn footer(ui: &Ui, snap: &Snapshot) -> impl IntoElement {
    let mut settings_open = ui.settings_open;
    rect()
        .width(Size::fill())
        .padding((10., 6., 6., 10.))
        .horizontal()
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .spacing(8.)
        .child(rect().width(Size::flex(1.)).child(line(
            snap.feedback.clone(),
            13.,
            if snap.feedback_error {
                theme::c().danger
            } else {
                theme::c().dim
            },
        )))
        // As in the web interface, the tooltip stays in English.
        .child(
            tip(
                "Settings",
                Press::new(|hovered| {
                    let (background, border, color) = if hovered {
                        (theme::c().hover, theme::c().border, theme::c().text)
                    } else {
                        (theme::c().surface, theme::c().surface, theme::c().muted)
                    };
                    rect()
                        .a11y_alt(tr(
                            "Open settings and preferences",
                            "Ouvrir les réglages et préférences",
                        ))
                        .width(Size::px(32.))
                        .height(Size::px(32.))
                        .corner_radius(8.)
                        .background(background)
                        .border(Border::new().width(1.).fill(border))
                        .center()
                        .child(rect().rotate(if hovered { 45. } else { 0. }).child(icon(
                            theme::GEAR,
                            18.,
                            color,
                        )))
                })
                .on_press(move |_| settings_open.set(true)),
            )
            // At the bottom edge of the window.
            .above(),
        )
}
