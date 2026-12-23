//! The pressable area behind every button and row, and the animated status dot.

use std::rc::Rc;
use std::time::Duration;

use freya::animation::*;
use freya::prelude::*;

use super::theme::{self, Rgb, ORANGE};

/// Draws `look(false)`, or `look(true)` under the pointer and when focused by the keyboard.
/// Enter and Space activate it. Without a handler it is inert and skipped by Tab.
pub struct Press {
    look: Rc<dyn Fn(bool) -> Rect>,
    on_press: Option<EventHandler<()>>,
    width: Option<Size>,
    cursor: CursorIcon,
    a11y_id: Option<AccessibilityId>,
    /// Set for an on/off switch.
    toggled: Option<bool>,
    key: DiffKey,
}

/// Looks cannot be compared: a `Press` is redrawn whenever its parent is.
impl PartialEq for Press {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl Press {
    pub fn new(look: impl Fn(bool) -> Rect + 'static) -> Self {
        Self {
            look: Rc::new(look),
            on_press: None,
            width: None,
            cursor: CursorIcon::Pointer,
            a11y_id: None,
            toggled: None,
            key: DiffKey::None,
        }
    }

    pub fn on_press(mut self, on_press: impl FnMut(()) + 'static) -> Self {
        self.on_press = Some(EventHandler::new(on_press));
        self
    }

    /// Lets another element give it the focus.
    pub fn a11y_id(mut self, a11y_id: AccessibilityId) -> Self {
        self.a11y_id = Some(a11y_id);
        self
    }

    pub fn toggled(mut self, toggled: bool) -> Self {
        self.toggled = Some(toggled);
        self
    }

    pub fn cursor(mut self, cursor: CursorIcon) -> Self {
        self.cursor = cursor;
        self
    }

    /// Must repeat the width of the two looks when it is relative to the parent.
    pub fn width(mut self, width: Size) -> Self {
        self.width = Some(width);
        self
    }
}

impl KeyExt for Press {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for Press {
    fn render(&self) -> impl IntoElement {
        let mut hovering = use_state(|| false);
        let own = use_a11y();
        let a11y_id = self.a11y_id.unwrap_or(own);
        let focus = use_focus(a11y_id);
        let keyboard = focus() == Focus::Keyboard;
        let enabled = self.on_press.is_some();

        let mut area = (self.look)((hovering() && enabled) || keyboard);
        if keyboard {
            // The track of a switch turned on is orange itself.
            let ring = if self.toggled == Some(true) {
                theme::c().text
            } else {
                ORANGE
            };
            area = area.border(
                Border::new()
                    .width(2.)
                    .fill(ring)
                    .alignment(BorderAlignment::Inner),
            );
        }
        let on_press = self.on_press.clone();
        let toggled = self.toggled;

        area.map(self.width.clone(), |area, width| area.width(width))
            .a11y_id(a11y_id)
            .a11y_focusable(enabled)
            .a11y_role(match toggled {
                Some(_) => AccessibilityRole::Switch,
                None => AccessibilityRole::Button,
            })
            .maybe(toggled.is_some(), |area| {
                area.a11y_builder(move |node| node.set_toggled((toggled == Some(true)).into()))
            })
            .maybe(enabled, |area| area.cursor(self.cursor))
            .on_pointer_over(move |_| hovering.set_if_modified(true))
            .on_pointer_out(move |_| hovering.set_if_modified(false))
            .on_press(move |e: Event<PressEventData>| {
                // A button inside a folding header must not fold it.
                e.stop_propagation();
                if let Some(on_press) = &on_press {
                    on_press.call(());
                }
            })
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

fn circle(size: f32, color: impl Into<Fill>) -> Rect {
    rect()
        .width(Size::px(size))
        .height(Size::px(size))
        .corner_radius(size / 2.)
        .background(color)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Animation {
    None,
    /// Connected: a wave leaving the dot.
    Wave,
    /// Connecting and error: the dot fades in and out, with this period in milliseconds.
    Pulse(u64),
}

#[derive(PartialEq)]
pub struct StatusDot {
    pub color: Rgb,
    pub animation: Animation,
}

impl Component for StatusDot {
    fn render(&self) -> impl IntoElement {
        match self.animation {
            Animation::None => circle(12., self.color).into_element(),
            animation => Animated {
                color: self.color,
                animation,
            }
            .into_element(),
        }
    }
}

/// Separate component: the clock only runs while something moves.
#[derive(PartialEq)]
struct Animated {
    color: Rgb,
    animation: Animation,
}

impl Component for Animated {
    fn render(&self) -> impl IntoElement {
        let period = match self.animation {
            Animation::Pulse(period) => period,
            _ => 2000,
        };
        let clock = use_animation_with_dependencies(&period, |conf, period| {
            conf.on_creation(OnCreation::Run);
            conf.on_finish(OnFinish::restart());
            AnimNum::new(0., 1.).time(*period)
        });
        let t = clock.get().value();

        if self.animation == Animation::Wave {
            let grown = (t / 0.7).min(1.);
            let size = 12. * (1. + 1.2 * grown);
            let offset = (12. - size) / 2.;
            circle(12., self.color).child(
                circle(
                    size,
                    (
                        self.color.0,
                        self.color.1,
                        self.color.2,
                        (153. * (1. - grown)) as u8,
                    ),
                )
                .position(Position::new_absolute().top(offset).left(offset)),
            )
        } else {
            let fade = 1. - (2. * t - 1.).abs();
            let alpha = (255. * (1. - 0.55 * fade)) as u8;
            circle(12., (self.color.0, self.color.1, self.color.2, alpha))
        }
    }
}

/// Wide enough for the longest tooltip on one line.
const TIP_WIDTH: f32 = 320.;

/// The tooltip the web interface gets from a `title` attribute. Freya's own container
/// squeezes the text into the width of its target.
#[derive(PartialEq)]
pub struct Tip {
    content: &'static str,
    target: Element,
    width: Size,
    position: AttachedPosition,
}

impl Tip {
    /// A target as wide as its parent.
    pub fn wide(mut self) -> Self {
        self.width = Size::fill();
        self
    }

    pub fn above(mut self) -> Self {
        self.position = AttachedPosition::Top;
        self
    }
}

pub fn tip(content: &'static str, target: impl IntoElement) -> Tip {
    Tip {
        content,
        target: target.into_element(),
        width: Size::auto(),
        position: AttachedPosition::Bottom,
    }
}

impl Component for Tip {
    fn render(&self) -> impl IntoElement {
        let mut shown = use_state(|| false);
        let mut pending = use_state(|| None::<TaskHandle>);
        // A button is down somewhere: a click or a drag, no tooltip meanwhile.
        let mut held = use_state(|| false);
        let mut cancel = move || {
            if let Some(task) = pending.write().take() {
                task.cancel();
            }
        };
        let bubble = rect()
            .width(Size::px(TIP_WIDTH))
            .cross_align(Alignment::Center)
            .padding((5., 0.))
            .interactive(false)
            .child(Tooltip::new_text(self.content));

        rect()
            .width(self.width.clone())
            .on_pointer_over(move |_| {
                cancel();
                if *held.peek() {
                    return;
                }
                pending.set(Some(spawn(async move {
                    timer(Duration::from_millis(500)).await;
                    shown.set_if_modified(true);
                })));
            })
            .on_pointer_out(move |_| {
                cancel();
                shown.set_if_modified(false);
            })
            // Global: the buttons inside keep the press to themselves.
            .on_global_pointer_down(move |_| {
                held.set_if_modified(true);
                cancel();
                shown.set_if_modified(false);
            })
            .on_global_pointer_up(move |_| held.set_if_modified(false))
            .child(
                Attached::new(rect().width(self.width.clone()).child(self.target.clone()))
                    .position(self.position)
                    .maybe_child(shown().then_some(bubble)),
            )
    }
}
