//! The user's messages in a transcript as places to jump back to, as the Mac's
//! `CheckpointRail`: a tick per message down the transcript's leading edge, the one in view
//! marked. Hovering one shows the message and the start of its reply; clicking scrolls to it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{cairo, graphene};
use herder_protocol::{Item, ItemBody};

use crate::session::Entry;
use crate::transcript::vbox;

/// A user message, by the index of its entry, and the first prose the agent answered with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub entry: usize,
    pub prompt: String,
    pub reply: Option<String>,
}

/// The user's messages in `entries`; not herder's own follow-ups.
pub fn checkpoints(entries: &[Entry]) -> Vec<Checkpoint> {
    let mut out: Vec<Checkpoint> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let Entry::Item(Item {
            body, follow_up, ..
        }) = entry
        else {
            continue;
        };
        match body {
            ItemBody::UserMessage { text, .. } if follow_up.is_none() => out.push(Checkpoint {
                entry: at,
                prompt: flat(text),
                reply: None,
            }),
            ItemBody::AssistantMessage { text, .. } if !text.trim().is_empty() => {
                if let Some(last) = out.last_mut()
                    && last.reply.is_none()
                {
                    last.reply = Some(flat(text));
                }
            }
            _ => {}
        }
    }
    out
}

/// `text` on one line.
fn flat(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The checkpoints and the widget of each, in order.
pub type Source = Rc<dyn Fn() -> Vec<(Checkpoint, gtk::Widget)>>;

/// The spacing of ticks, closer when more than fit.
const STEP: f64 = 10.0;
const WIDTH: i32 = 18;

/// The rail, over the transcript's leading edge. Cheap to clone.
// screen: checkpoints
#[derive(Clone)]
pub struct CheckpointRail {
    area: gtk::DrawingArea,
    card: gtk::Popover,
    card_prompt: gtk::Label,
    card_reply: gtk::Label,
    source: Source,
    scroller: gtk::ScrolledWindow,
    hovered: Rc<Cell<Option<usize>>>,
    shown: Rc<RefCell<Vec<(Checkpoint, gtk::Widget)>>>,
}

impl CheckpointRail {
    pub fn new(source: Source, scroller: &gtk::ScrolledWindow) -> Self {
        let area = gtk::DrawingArea::builder()
            .width_request(WIDTH)
            .halign(gtk::Align::Start)
            .margin_top(20)
            .margin_bottom(20)
            .css_classes(["checkpoints"])
            .tooltip_text("Your messages")
            .build();
        area.set_cursor_from_name(Some("pointer"));
        let card_prompt = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(40)
            .css_classes(["heading"])
            .build();
        let card_reply = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .lines(3)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(40)
            .css_classes(["dim-label"])
            .build();
        let card_box = vbox(6);
        card_box.add_css_class("checkpoint-card");
        card_box.append(&card_prompt);
        card_box.append(&card_reply);
        let card = gtk::Popover::builder()
            .child(&card_box)
            .position(gtk::PositionType::Right)
            .autohide(false)
            .has_arrow(false)
            .can_target(false)
            .build();
        card.set_parent(&area);
        let this = Self {
            area,
            card,
            card_prompt,
            card_reply,
            source,
            scroller: scroller.clone(),
            hovered: Rc::default(),
            shown: Rc::default(),
        };
        let rail = this.clone();
        this.area
            .set_draw_func(move |_, cr, _, height| rail.draw(cr, height));
        let motion = gtk::EventControllerMotion::new();
        let rail = this.clone();
        motion.connect_motion(move |_, _, y| rail.hover(Some(y)));
        let rail = this.clone();
        motion.connect_leave(move |_| rail.hover(None));
        this.area.add_controller(motion);
        let click = gtk::GestureClick::new();
        let rail = this.clone();
        click.connect_pressed(move |_, _, _, y| {
            if let Some(at) = rail.index(y) {
                rail.jump(at);
            }
        });
        this.area.add_controller(click);
        let rail = this.clone();
        scroller
            .vadjustment()
            .connect_value_changed(move |_| rail.area.queue_draw());
        this
    }

    pub fn widget(&self) -> &gtk::DrawingArea {
        &self.area
    }

    /// Takes the transcript as it stands.
    pub fn refresh(&self) {
        let shown = (self.source)();
        self.area.set_visible(!shown.is_empty());
        *self.shown.borrow_mut() = shown;
        self.area.queue_draw();
    }

    fn step(&self, height: f64) -> f64 {
        let count = self.shown.borrow().len().max(1) as f64;
        STEP.min((height - 40.0).max(0.0) / count).max(1.0)
    }

    /// The checkpoint at `y` down the rail.
    fn index(&self, y: f64) -> Option<usize> {
        let count = self.shown.borrow().len();
        let last = count.checked_sub(1)?;
        let step = self.step(f64::from(self.area.height()));
        Some(((y / step).max(0.0) as usize).min(last))
    }

    /// The checkpoint the top of the view falls under.
    pub fn current(&self) -> Option<usize> {
        let content = self.scroller.child()?;
        let top = self.scroller.vadjustment().value() + 8.0;
        self.shown.borrow().iter().rposition(|(_, widget)| {
            widget
                .compute_point(&content, &graphene::Point::new(0.0, 0.0))
                .is_some_and(|point| f64::from(point.y()) <= top)
        })
    }

    fn draw(&self, cr: &cairo::Context, height: i32) {
        let shown = self.shown.borrow().len();
        let step = self.step(f64::from(height));
        let current = self.current();
        let hovered = self.hovered.get();
        let color = self.area.color();
        for at in 0..shown {
            let marked = Some(at) == current || Some(at) == hovered;
            let alpha = if marked { 1.0 } else { 0.35 };
            cr.set_source_rgba(
                f64::from(color.red()),
                f64::from(color.green()),
                f64::from(color.blue()),
                alpha,
            );
            let width = if marked { 14.0 } else { 8.0 };
            let thick = 2.0_f64.min(step / 2.0);
            cr.rectangle(2.0, at as f64 * step + (step - thick) / 2.0, width, thick);
            // A failed fill only leaves the tick undrawn.
            let _ = cr.fill();
        }
    }

    fn hover(&self, y: Option<f64>) {
        let at = y.and_then(|y| self.index(y));
        if self.hovered.replace(at) == at {
            return;
        }
        self.area.queue_draw();
        let Some(at) = at else {
            self.card.popdown();
            return;
        };
        let Some((checkpoint, _)) = self.shown.borrow().get(at).cloned() else {
            return;
        };
        self.card_prompt.set_label(&checkpoint.prompt);
        self.card_reply
            .set_label(checkpoint.reply.as_deref().unwrap_or_default());
        self.card_reply.set_visible(checkpoint.reply.is_some());
        let step = self.step(f64::from(self.area.height()));
        self.card.set_pointing_to(Some(&gtk::gdk::Rectangle::new(
            WIDTH,
            (at as f64 * step) as i32,
            1,
            1,
        )));
        self.card.popup();
    }

    /// Scrolls to the checkpoint at `at`.
    pub fn jump(&self, at: usize) {
        let widget = self.shown.borrow().get(at).map(|(_, w)| w.clone());
        if let Some(widget) = widget {
            crate::find::scroll_to(&self.scroller, &widget);
        }
    }

    /// The prompts of the checkpoints, in order.
    #[cfg(test)]
    pub fn prompts(&self) -> Vec<String> {
        self.shown
            .borrow()
            .iter()
            .map(|(c, _)| c.prompt.clone())
            .collect()
    }

    /// Shows the card of the checkpoint at `at`, as hovering its tick does; its texts.
    #[cfg(test)]
    pub fn hover_at(&self, at: usize) -> Vec<String> {
        let step = self.step(f64::from(self.area.height()));
        self.hover(Some(at as f64 * step + 0.5));
        let mut texts = vec![self.card_prompt.label().to_string()];
        if self.card_reply.get_visible() {
            texts.push(self.card_reply.label().to_string());
        }
        texts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(body: serde_json::Value, follow_up: bool) -> Entry {
        let mut item = serde_json::json!({ "id": "i", "turn_id": "t", "body": body });
        if follow_up {
            item["follow_up"] = serde_json::json!({ "reason": "ci_failed" });
        }
        Entry::Item(serde_json::from_value(item).expect("an item"))
    }

    #[test]
    fn a_checkpoint_is_a_users_message_with_the_first_reply_to_it() {
        let user = |text: &str| {
            item(
                serde_json::json!({ "type": "user_message", "text": text }),
                false,
            )
        };
        let reply = |text: &str| {
            item(
                serde_json::json!({ "type": "assistant_message", "text": text }),
                false,
            )
        };
        let entries = [
            reply("before any message"),
            user("Add a health\n  endpoint"),
            reply("Adding it."),
            reply("Done."),
            item(
                serde_json::json!({ "type": "user_message", "text": "keep going" }),
                true,
            ),
            user("Now the docs"),
        ];
        assert_eq!(
            checkpoints(&entries),
            [
                Checkpoint {
                    entry: 1,
                    prompt: "Add a health endpoint".to_owned(),
                    reply: Some("Adding it.".to_owned())
                },
                Checkpoint {
                    entry: 5,
                    prompt: "Now the docs".to_owned(),
                    reply: None
                },
            ]
        );
    }
}
