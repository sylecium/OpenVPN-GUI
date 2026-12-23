//! The settings dialog of `src/ui/settings-modal.ts`.

use freya::animation::*;
use freya::prelude::*;

use super::theme::{self, icon, text};
use super::widgets::Press;
use super::Ui;
use crate::prefs::{tr, Prefs};

pub struct SettingsDialog {
    pub ui: Ui,
    pub width: f32,
}

impl PartialEq for SettingsDialog {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

fn close(ui: &Ui) {
    let mut open = ui.settings_open;
    open.set(false);
}

impl Component for SettingsDialog {
    fn render(&self) -> impl IntoElement {
        let ui = &self.ui;
        let prefs = ui.prefs.read().clone();
        let appear = use_animation(|conf| {
            conf.on_creation(OnCreation::Run);
            AnimNum::new(0., 1.)
                .time(300)
                .function(Function::Expo)
                .ease(Ease::Out)
        });
        let t = appear.get().value();

        let on_close = ui.clone();
        let close_button = Press::new(|hovered| {
            let (background, color) = if hovered {
                (theme::c().hover, theme::c().text)
            } else {
                (theme::c().deep, theme::c().muted)
            };
            rect()
                .a11y_alt(tr("Close", "Fermer"))
                .padding(8.)
                .corner_radius(18.)
                .background(background)
                .child(icon(theme::CLOSE, 20., color))
        })
        .on_press(move |_| close(&on_close));

        let header = rect()
            .width(Size::fill())
            .height(Size::px(67.))
            .padding((0., 16., 0., 24.))
            .horizontal()
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .child(
                rect().width(Size::flex(1.)).child(
                    text(
                        tr("Settings & Preferences", "Réglages & Préférences"),
                        18.,
                        theme::c().text,
                    )
                    .font_weight(700)
                    .letter_spacing(-0.3),
                ),
            )
            .child(close_button);

        // The default margins of the web heading add to its padding.
        let title = rect().padding((24., 24., 20., 24.)).child(
            text(
                tr("General", "Général").to_uppercase(),
                12.,
                theme::c().muted,
            )
            .font_weight(700)
            .letter_spacing(0.6),
        );

        let panel = rect()
            .width(Size::px(540_f32.min(self.width - 40.)))
            .background(theme::c().deep)
            .border(Border::new().width(1.).fill(theme::c().border))
            .corner_radius(16.)
            .overflow(Overflow::Clip)
            .shadow((0., 10., 15., -3., (0, 0, 0, theme::c().shadow)))
            .padding(1.)
            .opacity(t)
            .offset_y(20. * (1. - t))
            .a11y_role(AccessibilityRole::Dialog)
            .a11y_alt(tr("Settings & Preferences", "Réglages & Préférences"))
            .on_pointer_press(|e: Event<PointerEventData>| e.stop_propagation())
            .child(header)
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(1.))
                    .background(theme::c().border),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .padding((12., 0., 20., 0.))
                    .child(title)
                    .child(row(
                        ui,
                        tr("Auto-connect on startup", "Connexion auto au démarrage"),
                        tr(
                            "Automatically connect to the last used profile when the app starts.",
                            "Se connecter automatiquement au dernier profil utilisé au lancement.",
                        ),
                        prefs.auto_connect,
                        |p| p.auto_connect = !p.auto_connect,
                    ))
                    .child(row(
                        ui,
                        tr(
                            "Show protocol and cipher",
                            "Afficher le protocole et le chiffrement",
                        ),
                        tr(
                            "Display them as badges below the profile path.",
                            "Les afficher en badges sous le chemin du profil.",
                        ),
                        prefs.show_profile_badges,
                        |p| p.show_profile_badges = !p.show_profile_badges,
                    )),
            );

        let on_escape = ui.clone();
        let on_backdrop = ui.clone();
        rect()
            .position(Position::new_global().top(0.).left(0.))
            .width(Size::window_percent(100.))
            .height(Size::window_percent(100.))
            .layer(Layer::Overlay)
            .backdrop_blur(4.)
            .background((0, 0, 0, (102. * t) as u8))
            .center()
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape) {
                    close(&on_escape);
                }
            })
            .on_pointer_press(move |_| close(&on_backdrop))
            .child(panel)
    }
}

fn row(
    ui: &Ui,
    name: &'static str,
    description: &'static str,
    on: bool,
    change: fn(&mut Prefs),
) -> Row {
    Row {
        ui: ui.clone(),
        name,
        description,
        on,
        change,
    }
}

struct Row {
    ui: Ui,
    name: &'static str,
    description: &'static str,
    on: bool,
    change: fn(&mut Prefs),
}

impl PartialEq for Row {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl Component for Row {
    fn render(&self) -> impl IntoElement {
        let mut hovering = use_state(|| false);
        let knob = use_animation_with_dependencies(&self.on, |conf, on| {
            conf.on_creation(OnCreation::Finish);
            conf.on_change(OnChange::Rerun);
            let (from, to) = if *on { (0., 18.) } else { (18., 0.) };
            AnimNum::new(from, to).time(300).ease(Ease::Out)
        });
        let offset = knob.get().value();
        let (on, change, name) = (self.on, self.change, self.name);
        let ui = self.ui.clone();
        let switch = Press::new(move |_| {
            rect()
                .width(Size::px(38.))
                .height(Size::px(20.))
                .corner_radius(10.)
                .background(if on { theme::ORANGE } else { theme::c().border })
                .padding(3.)
                .a11y_alt(name)
                .child(
                    rect()
                        .width(Size::px(14.))
                        .height(Size::px(14.))
                        .corner_radius(7.)
                        .margin((0., 0., 0., offset))
                        .background((255, 255, 255))
                        .shadow((0., 2., 4., 0., (0, 0, 0, 51))),
                )
        })
        .toggled(on)
        .on_press(move |_| ui.set_prefs(change));

        rect()
            .width(Size::fill())
            .padding((14., 24.))
            .background(if hovering() {
                theme::c().hover
            } else {
                theme::c().deep
            })
            .horizontal()
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .spacing(20.)
            .on_pointer_over(move |_| hovering.set_if_modified(true))
            .on_pointer_out(move |_| hovering.set_if_modified(false))
            .child(
                rect()
                    .width(Size::flex(1.))
                    .spacing(2.)
                    .child(text(self.name, 14., theme::c().text).font_weight(600))
                    .child(text(self.description, 12., theme::c().dim).line_height(1.4)),
            )
            .child(switch)
    }
}
