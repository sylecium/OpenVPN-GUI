//! What covers the window: the profile edit dialog and the file drop veil.

use std::process::Command;

use freya::prelude::*;

use super::theme::{self, icon, text};
use super::widgets::Press;
use super::Ui;
use crate::prefs::tr;
use crate::worker::{Profile, Request};

/// The profile being edited.
#[derive(Clone)]
pub struct Edit {
    pub original: String,
    pub saving: bool,
}

pub fn open_edit(ui: &Ui, profile: &Profile) {
    let (mut name, mut folder, mut file, mut edit) =
        (ui.edit_name, ui.edit_folder, ui.edit_file, ui.edit);
    let trimmed = |value: &Option<String>| value.as_deref().unwrap_or_default().trim().to_string();
    name.set(trimmed(&profile.display_name));
    folder.set(trimmed(&profile.group));
    file.set(profile.path.clone());
    edit.set(Some(Edit {
        original: profile.path.clone(),
        saving: false,
    }));
}

fn close(ui: &Ui) {
    let mut edit = ui.edit;
    edit.set(None);
}

fn save(ui: &Ui) {
    let mut edit = ui.edit;
    let Some(current) = edit.peek().clone() else {
        return;
    };
    if current.saving {
        return;
    }
    let path = ui.edit_file.peek().trim().to_string();
    if path.is_empty() {
        return ui.send(Request::Feedback(
            tr(
                "File path cannot be empty.",
                "Le chemin du fichier ne peut pas être vide.",
            ),
            true,
        ));
    }
    edit.set(Some(Edit {
        saving: true,
        ..current.clone()
    }));
    ui.send(Request::Edit {
        original: current.original,
        path,
        display_name: ui.edit_name.peek().clone(),
        group: ui.edit_folder.peek().clone(),
    });
}

fn open_in_editor(ui: &Ui) {
    let path = ui.edit_file.peek().trim().to_string();
    if path.is_empty() {
        return ui.send(Request::Feedback(
            tr("No path to open.", "Aucun chemin à ouvrir."),
            true,
        ));
    }
    let requests = ui.requests.clone();
    // xdg-open may only return once the editor is closed.
    std::thread::spawn(move || {
        let failure = match Command::new("xdg-open").arg(&path).status() {
            Ok(status) if status.success() => return,
            Ok(status) => format!("cannot open {path}: xdg-open {status}"),
            Err(error) => format!("cannot open {path}: {error}"),
        };
        let _ = requests.send(Request::Error(failure));
    });
}

fn basename(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    path.rsplit('/').next().unwrap_or(path)
}

fn field(name: &str, input: impl IntoElement) -> impl IntoElement {
    rect()
        .width(Size::fill())
        .padding((0., 0., 14., 0.))
        .spacing(6.)
        .child(
            text(name.to_uppercase(), 12., theme::c().dim)
                .font_weight(600)
                .letter_spacing(0.48),
        )
        .child(input)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Ghost,
    Primary,
}

fn button(name: &'static str, kind: Kind, on_press: Option<Box<dyn FnMut(())>>) -> Press {
    let disabled = on_press.is_none();
    let look = move |hovered: bool| {
        let (background, border, color) = match kind {
            Kind::Primary if hovered => (
                theme::c().accent_hover.into(),
                theme::c().accent_hover.into(),
                theme::c().on_accent,
            ),
            Kind::Primary => (
                theme::c().text.into(),
                theme::c().text.into(),
                theme::c().on_accent,
            ),
            Kind::Ghost if hovered => (
                Color::from(theme::c().hover),
                Color::from(theme::c().border),
                theme::c().dim,
            ),
            Kind::Ghost => (Color::TRANSPARENT, theme::c().border.into(), theme::c().dim),
        };
        rect()
            .padding((10., 16.))
            .corner_radius(8.)
            .background(background)
            .border(Border::new().width(1.).fill(border))
            .opacity(if disabled { 0.5 } else { 1. })
            .child(text(name, 13., color).font_weight(600).line_height(1.2))
    };
    let button = Press::new(look);
    match on_press {
        Some(on_press) => button.on_press(on_press),
        None => button,
    }
}

/// Tab moves to `next` and Shift+Tab to `previous`: left to itself, the focus would
/// stop on the invisible scroll area inside each field.
fn tab_order(
    next: AccessibilityId,
    previous: Option<AccessibilityId>,
) -> Callback<Event<KeyboardEventData>, bool> {
    Callback::new(move |e: Event<KeyboardEventData>| match &e.key {
        Key::Named(NamedKey::Tab) => {
            e.prevent_default();
            let target = if e.modifiers.contains(Modifiers::SHIFT) {
                previous
            } else {
                Some(next)
            };
            if let Some(target) = target {
                // So that the button reached this way shows its ring.
                let mut mode = Platform::get().current_window().navigation_mode;
                mode.set(NavigationMode::Keyboard);
                target.request_focus();
            }
            false
        }
        // What a field does without this handler.
        Key::Named(NamedKey::Enter | NamedKey::Escape | NamedKey::Shift) => true,
        _ => {
            e.stop_propagation();
            e.prevent_default();
            true
        }
    })
}

pub struct EditDialog {
    pub ui: Ui,
    pub saving: bool,
    pub width: f32,
}

impl PartialEq for EditDialog {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl Component for EditDialog {
    fn render(&self) -> impl IntoElement {
        let ui = &self.ui;
        let [name, folder, path, cancel] =
            use_hook(|| [(); 4].map(|_| AccessibilityId::new_unique()));
        // Asked once the dialog is mounted: the pencil that was clicked holds the focus.
        use_hook(move || {
            spawn(async move { name.request_focus() });
        });

        let input = |value: State<String>, placeholder: &'static str, id| {
            let ui = ui.clone();
            Input::new(value)
                .placeholder(placeholder)
                .width(Size::fill())
                .a11y_id(id)
                .on_submit(move |_: String| save(&ui))
        };
        let hint = |content: String| text(content, 12., theme::c().muted).line_height(1.45);

        let file = ui.edit_file.read().trim().to_string();
        let file_hint = if file.is_empty() {
            String::new()
        } else {
            format!(
                "{}{}",
                tr("File name: ", "Nom du fichier : "),
                basename(&file)
            )
        };

        let on_cancel = ui.clone();
        let on_editor = ui.clone();
        let on_save = ui.clone();
        let actions = rect()
            .width(Size::fill())
            .horizontal()
            .main_align(Alignment::End)
            .spacing(8.)
            .child(
                button(
                    tr("Cancel", "Annuler"),
                    Kind::Ghost,
                    Some(Box::new(move |_| close(&on_cancel))),
                )
                .a11y_id(cancel),
            )
            .child(button(
                tr("Open in editor", "Ouvrir dans l'éditeur"),
                Kind::Ghost,
                Some(Box::new(move |_| open_in_editor(&on_editor))),
            ))
            .child(button(
                tr("Save", "Enregistrer"),
                Kind::Primary,
                (!self.saving).then(|| Box::new(move |_| save(&on_save)) as Box<dyn FnMut(())>),
            ));

        let panel = rect()
        .width(Size::px(440_f32.min(self.width - 40.)))
        .background(theme::c().surface)
        .border(Border::new().width(1.).fill(theme::c().border))
        .corner_radius(16.)
        .shadow((0., 10., 15., -3., (0, 0, 0, theme::c().shadow)))
        .padding((23., 23., 19., 23.))
        .a11y_role(AccessibilityRole::Dialog)
        .a11y_alt(tr("Edit profile", "Modifier le profil"))
        // Presses inside the panel must not reach the backdrop.
        .on_pointer_press(|e: Event<PointerEventData>| e.stop_propagation())
        .child(text(tr("Edit profile", "Modifier le profil"), 17., theme::c().text).font_weight(600))
        .child(
            rect()
                .width(Size::fill())
                .padding((16., 0., 16., 0.))
                .child(hint(
                    tr(
                        "The display name is local to this application. The path modifies the file on disk (rename or move on the same volume).",
                        "Le nom affiché est propre à cette application. Le chemin modifie le fichier sur le disque (renommage ou déplacement sur le même volume).",
                    )
                    .into(),
                )),
        )
        .child(field(
            tr("Display name", "Nom affiché"),
            input(ui.edit_name, tr("Leave empty to use filename", "Laisser vide pour utiliser le nom du fichier"), name)
                .on_pre_key_down(tab_order(folder, None)),
        ))
        .child(field(
            tr("Folder / Group", "Dossier / Groupe"),
            input(ui.edit_folder, tr("Folder name (leave empty for root)", "Nom du dossier (laisser vide pour la racine)"), folder)
                .on_pre_key_down(tab_order(path, Some(name))),
        ))
        .child(field(
            tr("File path", "Chemin du fichier"),
            rect().width(Size::fill()).font_family(theme::MONO).child(
                input(ui.edit_file, "", path)
                    .font_size(12.)
                    .on_pre_key_down(tab_order(cancel, Some(folder))),
            ),
        ))
        .child(
            rect()
                .width(Size::fill())
                .padding((0., 0., 16., 0.))
                .child(hint(file_hint)),
        )
        .child(actions);

        let on_escape = ui.clone();
        let on_backdrop = ui.clone();
        cover((0, 0, 0, 140))
            .padding(20.)
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape) {
                    close(&on_escape);
                }
            })
            .on_pointer_press(move |_| close(&on_backdrop))
            .child(panel)
    }
}

/// Covers the whole window and centers its content.
fn cover(background: (u8, u8, u8, u8)) -> Rect {
    rect()
        .position(Position::new_global().top(0.).left(0.))
        .width(Size::window_percent(100.))
        .height(Size::window_percent(100.))
        .layer(Layer::Overlay)
        .background(background)
        .center()
}

const DROP_BOX: (f32, f32) = (226., 200.);

pub fn drop_veil() -> impl IntoElement {
    let (width, height) = DROP_BOX;
    // Borders cannot be dashed, so the outline is drawn.
    let (r, g, b) = theme::c().text;
    let outline = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}"><rect x="1" y="1" width="{}" height="{}" rx="23" fill="none" stroke="rgb({r},{g},{b})" stroke-width="2" stroke-dasharray="6 4"/></svg>"##,
        width - 2.,
        height - 2.
    );
    let content = rect()
        .width(Size::px(width))
        .height(Size::px(height))
        .background(theme::c().surface)
        .corner_radius(24.)
        .center()
        .spacing(30.)
        .padding((0., 0., 16., 0.))
        .child(
            rect()
                .position(Position::new_absolute().top(0.).left(0.))
                .child(
                    SvgViewer::new((
                        format!("drop-outline-{r}"),
                        bytes::Bytes::from(outline.into_bytes()),
                    ))
                    .show_loader(false)
                    .width(Size::px(width))
                    .height(Size::px(height)),
                ),
        )
        .child(icon(theme::UPLOAD, 48., theme::c().text))
        .child(text(
            tr("Drop to import .ovpn", "Déposer pour importer .ovpn"),
            15.,
            theme::c().text,
        ));
    // Not interactive: the drag events stay on the window.
    cover((0, 0, 0, 184)).interactive(false).child(content)
}
