//! Right side: header of the selected profile, indicators, then logs and history.

use freya::prelude::*;
use openvpn_ipc::VpnStatus;

use super::theme::{self, icon, line, text};
use super::widgets::{tip, Animation, Press, StatusDot};
use super::{is_active, panels, status_for, Metrics, Ui, SCROLLBAR};
use crate::format;
use crate::prefs::tr;
use crate::worker::{Profile, Request, Snapshot};

fn main_area() -> Rect {
    rect()
        .width(Size::fill())
        .height(Size::fill())
        .background(theme::c().base)
        .overflow(Overflow::Clip)
}

pub fn view(ui: &Ui, metrics: Metrics) -> impl IntoElement {
    let area = rect().width(Size::flex(1.)).height(Size::fill());
    let Some(profile) = ui.current() else {
        return area.child(empty_state());
    };
    let snap = ui.snap.read();
    let inline = metrics.inline();

    area.child(
        main_area().child(
            ScrollView::new()
                .auto_hide_scrollbars(false)
                .child(header(ui, &snap, &profile, metrics))
                .child(stats(&snap, &profile, metrics))
                .child(interface_line(&snap, &profile, inline))
                .child(panels::logs(ui, &snap, inline))
                .child(panels::history(
                    ui,
                    &snap,
                    inline,
                    (metrics.width * 0.03).clamp(20., 40.),
                )),
        ),
    )
}

fn empty_state() -> impl IntoElement {
    main_area()
        .center()
        .spacing(16.)
        .padding((40., 24.))
        .child(icon(theme::FOLDER, 48., theme::c().muted))
        .child(
            rect()
                .cross_align(Alignment::Center)
                .spacing(8.)
                .child(text(tr("No profile selected", "Aucun profil sélectionné"), 18., theme::c().text).font_weight(700))
                .child(
                    text(
                        tr(
                            "Choose a profile from the left list or import an .ovpn file.",
                            "Choisissez un profil dans la liste à gauche ou importez un fichier .ovpn.",
                        ),
                        14.,
                        theme::c().dim,
                    )
                    .max_width(Size::px(360.))
                    .text_align(TextAlign::Center),
                ),
        )
}

fn chip() -> Rect {
    rect()
        .background(theme::c().surface)
        .border(Border::new().width(1.).fill(theme::c().border))
}

fn header(ui: &Ui, snap: &Snapshot, profile: &Profile, metrics: Metrics) -> impl IntoElement {
    let (color, animation) = match snap.status {
        _ if !is_active(snap, &profile.path) => (theme::c().offline, Animation::None),
        VpnStatus::Connected => (theme::c().online, Animation::Wave),
        VpnStatus::Connecting => (theme::c().connecting, Animation::Pulse(1500)),
        VpnStatus::Error => (theme::c().danger, Animation::Pulse(1200)),
        VpnStatus::Idle => (theme::c().offline, Animation::None),
    };

    let title = rect()
        .horizontal()
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .spacing(16.)
        .a11y_alt(format!(
            "Active profile (daemon): {}",
            snap.active.as_deref().unwrap_or("none")
        ))
        .child(StatusDot { color, animation })
        .child(
            // Lines the glyphs up with the dot.
            rect().offset_y(-3.).child(
                line(
                    profile.label.clone(),
                    (metrics.width * 0.022).clamp(22., 30.),
                    theme::c().text,
                )
                .font_weight(600)
                .letter_spacing(-0.5),
            ),
        );

    let path = chip()
        .corner_radius(8.)
        .padding((6., 12.))
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(8.)
        .child(icon(theme::FILE, 14., theme::c().dim))
        .child(line(profile.path.clone(), 13., theme::c().dim).font_family(theme::MONO));

    let shown = ui.prefs.read().show_profile_badges;
    let badges: Vec<Element> = [
        (tr("Protocol", "Protocole"), profile.protocol),
        (tr("Cipher", "Chiffrement"), profile.cipher.as_deref()),
    ]
    .into_iter()
    .filter(|_| shown)
    .filter_map(|(title, badge)| Some((title, badge?)))
    .map(|(title, badge)| {
        let chip = chip()
            .corner_radius(999.)
            .padding((2., 10.))
            .child(text(badge.to_string(), 12., theme::c().dim).font_family(theme::MONO));
        tip(title, chip).into_element()
    })
    .collect();

    rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::Flex)
        .spacing(20.)
        .padding((
            (metrics.width * 0.035).clamp(20., 40.),
            metrics.inline() + SCROLLBAR,
            (metrics.width * 0.02).clamp(14., 20.),
            metrics.inline(),
        ))
        .child(
            rect()
                .width(Size::flex(1.))
                .spacing(12.)
                .child(title)
                .child(path)
                .maybe(!badges.is_empty(), |column| {
                    column.child(rect().horizontal().spacing(8.).children(badges))
                }),
        )
        .child(connect_button(ui, status_for(snap, &profile.path), profile))
}

fn connect_button(ui: &Ui, status: VpnStatus, profile: &Profile) -> impl IntoElement {
    let label = match status {
        VpnStatus::Idle | VpnStatus::Error => tr("Connect", "Connecter"),
        VpnStatus::Connecting => tr("Connecting...", "Connexion en cours..."),
        VpnStatus::Connected => tr("Disconnect", "Déconnecter"),
    };
    let connected = status == VpnStatus::Connected;
    let busy = ui.busy();

    let look = move |hovered: bool| {
        let (background, border, color) = if connected {
            let accent = if hovered {
                theme::c().danger
            } else {
                theme::c().text
            };
            let border = if hovered {
                theme::c().danger
            } else {
                theme::c().border
            };
            (theme::c().base, border, accent)
        } else {
            let background = if hovered {
                theme::c().accent_hover
            } else {
                theme::c().text
            };
            (background, background, theme::c().on_accent)
        };
        rect()
            .height(Size::px(if connected { 46. } else { 44. }))
            .padding((0., 23.))
            .corner_radius(12.)
            .background(background)
            .border(Border::new().width(1.).fill(border))
            .maybe(!connected, |button| {
                button.shadow((0., 4., 6., -1., (0, 0, 0, theme::c().shadow)))
            })
            .opacity(if busy { 0.55 } else { 1. })
            .horizontal()
            .center()
            .spacing(8.)
            .child(icon(theme::POWER, 16., color))
            .child(text(label, 15., color).font_weight(600))
    };

    let mut button = Press::new(look);
    if !busy {
        let path = profile.path.clone();
        let mut sent = ui.sent;
        let ui = ui.clone();
        button = button.on_press(move |_| {
            if ui.busy() {
                return;
            }
            *sent.write() += 1;
            ui.send(match status {
                VpnStatus::Connected | VpnStatus::Connecting => Request::Disconnect,
                VpnStatus::Idle | VpnStatus::Error => Request::Connect(path.clone()),
            });
        });
    }

    if status == VpnStatus::Connecting {
        tip(tr("Cancel", "Abandonner"), button).into_element()
    } else {
        button.into_element()
    }
}

/// Traffic of the running session, only shown on the profile it belongs to.
fn shown_traffic<'a>(snap: &'a Snapshot, profile: &Profile) -> Option<&'a crate::traffic::Traffic> {
    snap.traffic
        .as_ref()
        .filter(|_| is_active(snap, &profile.path))
}

/// As many columns as fit, like the CSS grid.
fn stats(snap: &Snapshot, profile: &Profile, metrics: Metrics) -> impl IntoElement {
    // The address OpenVPN resolved wins over the one written in the file.
    let remote = match &snap.log_remote {
        Some((path, endpoint))
            if snap.status == VpnStatus::Connected
                && is_active(snap, &profile.path)
                && path.trim() == profile.path.trim() =>
        {
            Some(endpoint.clone())
        }
        _ => profile.remote.clone(),
    };
    let traffic = shown_traffic(snap, profile);
    let values = [
        (tr("Remote", "Distant"), remote),
        (
            tr("Down", "Descendant"),
            traffic.map(|t| format::bitrate(t.down_bps)),
        ),
        (
            tr("Up", "Ascendant"),
            traffic.map(|t| format::bitrate(t.up_bps)),
        ),
        (
            tr("Total Down", "Total Reçu"),
            traffic.map(|t| format::bytes(t.total_down)),
        ),
        (
            tr("Total Up", "Total Envoyé"),
            traffic.map(|t| format::bytes(t.total_up)),
        ),
    ];

    let gap = (metrics.width * 0.015).clamp(12., 16.);
    let minimum = if metrics.width >= 1400. { 176. } else { 144. };
    let columns = (((metrics.content() + gap) / (minimum + gap)) as usize).clamp(1, values.len());

    let cards: Vec<Element> = values
        .into_iter()
        .map(|(name, value)| {
            chip()
                .width(Size::flex(1.))
                .corner_radius(12.)
                .padding(15.)
                .spacing(4.)
                .child(
                    line(name.to_uppercase(), 12., theme::c().dim)
                        .font_weight(500)
                        .letter_spacing(0.5),
                )
                .child(
                    line(value.unwrap_or_else(|| "—".into()), 15., theme::c().text)
                        .font_family(theme::MONO)
                        .font_weight(600),
                )
                .into_element()
        })
        .collect();

    let rows = cards.chunks(columns).map(|row| {
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::Flex)
            .spacing(gap)
            .children(row.to_vec())
            // Keeps the columns of an incomplete last row aligned.
            .children((row.len()..columns).map(|_| rect().width(Size::flex(1.)).into_element()))
            .into_element()
    });

    rect()
        .width(Size::fill())
        .padding((0., metrics.inline() + SCROLLBAR, 24., metrics.inline()))
        .spacing(gap)
        .children(rows)
}

fn interface_line(snap: &Snapshot, profile: &Profile, inline: f32) -> impl IntoElement {
    let iface = shown_traffic(snap, profile).map_or("—", |t| {
        t.iface
            .as_deref()
            .unwrap_or_else(|| tr("none (tun/tap)", "aucune (tun/tap)"))
    });
    rect()
        .width(Size::fill())
        .padding((0., inline + SCROLLBAR, 12., inline))
        .child(line(format!("Interface: {iface}"), 12., theme::c().dim).font_family(theme::MONO))
}
