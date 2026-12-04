//! `$` skill mentions in a prompt, as the Mac's `SkillMention` and `SkillPicker`: typing `$`
//! at the end of the prompt opens a list of the session's skills above it, and the one chosen
//! goes in as `$name`, which the adapters rewrite for each provider. Return or Tab chooses the
//! first, Escape closes the list.

use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};
use herder_client_core::Machine;
use herder_protocol::{AccountId, SessionId, SessionSkill, SkillSource};

/// The skill name being typed at the end of `text`: what follows the `$` that starts its last
/// word; `None` when that word is no mention.
pub fn query(text: &str) -> Option<&str> {
    let word = text.rsplit(char::is_whitespace).next().unwrap_or(text);
    let name = word.strip_prefix('$')?;
    name.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        .then_some(name)
}

/// The skills `query` picks: those whose name starts with it, then those that hold it, each
/// by name.
pub fn matches(query: &str, skills: &[SessionSkill]) -> Vec<SessionSkill> {
    let mut named = unique(skills);
    named.sort_by(|a, b| a.name.cmp(&b.name));
    if query.is_empty() {
        return named;
    }
    let (starting, rest): (Vec<_>, Vec<_>) = named
        .into_iter()
        .filter(|skill| skill.name.contains(query))
        .partition(|skill| skill.name.starts_with(query));
    starting.into_iter().chain(rest).collect()
}

/// `text` with the mention being typed at its end completed to `name`, and a space after.
pub fn complete(text: &str, name: &str) -> String {
    match query(text) {
        Some(typed) => format!("{}${name} ", &text[..text.len() - typed.len() - 1]),
        None => text.to_owned(),
    }
}

/// One skill per name: a project skill of the same name as a library one is the one the agent
/// gets, as its CLI prefers it.
fn unique(skills: &[SessionSkill]) -> Vec<SessionSkill> {
    let mut by_name: HashMap<&str, &SessionSkill> = HashMap::new();
    for skill in skills {
        if by_name
            .get(skill.name.as_str())
            .is_none_or(|kept| kept.source != SkillSource::Project)
        {
            by_name.insert(&skill.name, skill);
        }
    }
    by_name.into_values().cloned().collect()
}

/// Where a skill comes from, as the picker says it.
pub fn source(skill: &SessionSkill) -> &'static str {
    match skill.source {
        SkillSource::Library => "Library",
        SkillSource::Project => "Project",
        SkillSource::Account => "Account",
    }
}

/// The skills a session's agent may use, as its machine lists them.
pub fn of_session(machine: &Machine, session_id: &SessionId) -> Vec<SessionSkill> {
    machine
        .session_skills
        .get(session_id)
        .cloned()
        .unwrap_or_default()
}

/// The skills a new session on `machine` gets: the library skills enabled there, and those in
/// the config dir of `account`, the account it starts on.
pub fn for_draft(machine: &Machine, account: Option<&AccountId>) -> Vec<SessionSkill> {
    let Some(status) = &machine.skills else {
        return Vec::new();
    };
    let library = status
        .skills
        .iter()
        .filter(|skill| skill.enabled)
        .map(|skill| SessionSkill {
            name: skill.name.clone(),
            description: skill.description.clone(),
            source: SkillSource::Library,
            path: None,
        });
    let own = status
        .accounts
        .iter()
        .find(|a| Some(&a.account_id) == account)
        .map(|a| a.skills.clone())
        .unwrap_or_default();
    library.chain(own).collect()
}

/// The list of skills a `$` mention being typed picks, above the prompt; the first is what
/// Return chooses.
// screen: skill-picker
#[derive(Clone)]
pub struct SkillPicker {
    list: gtk::ListBox,
    text: gtk::TextView,
    shown: Rc<std::cell::RefCell<Vec<SessionSkill>>>,
}

impl SkillPicker {
    /// The picker of `text`'s mentions, offering what `skills` gives as it is typed.
    pub fn new(text: &gtk::TextView, skills: Rc<dyn Fn() -> Vec<SessionSkill>>) -> Self {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["skill-picker"])
            .visible(false)
            .build();
        let picker = Self {
            list,
            text: text.clone(),
            shown: Rc::default(),
        };
        let redraw = picker.clone();
        text.buffer()
            .connect_changed(move |_| redraw.redraw(&skills()));
        let chosen = picker.clone();
        picker.list.connect_row_activated(move |_, row| {
            let at = usize::try_from(row.index()).unwrap_or_default();
            let skill = chosen.shown.borrow().get(at).cloned();
            if let Some(skill) = skill {
                chosen.choose(&skill);
            }
        });
        // Ahead of the editor's own keys and its Enter that sends.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let keyed = picker.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| keyed.key(key, modifiers));
        text.add_controller(keys);
        picker
    }

    /// Whether it shows: the editor's Enter then chooses a skill rather than sending.
    pub fn is_open(&self) -> bool {
        self.list.get_visible()
    }

    /// Return or Tab chooses the first skill, Escape closes the list.
    pub fn key(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
        if !self.is_open()
            || modifiers.intersects(gdk::ModifierType::SHIFT_MASK | gdk::ModifierType::ALT_MASK)
        {
            return glib::Propagation::Proceed;
        }
        match key {
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::Tab => {
                let first = self.shown.borrow().first().cloned();
                if let Some(skill) = first {
                    self.choose(&skill);
                }
                glib::Propagation::Stop
            }
            gdk::Key::Escape => {
                self.list.set_visible(false);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    }

    pub fn widget(&self) -> &gtk::ListBox {
        &self.list
    }

    /// The names of the skills it offers now, when it shows.
    #[cfg(test)]
    pub fn offered(&self) -> Option<Vec<String>> {
        self.list.get_visible().then(|| {
            self.shown
                .borrow()
                .iter()
                .map(|skill| skill.name.clone())
                .collect()
        })
    }

    fn text(&self) -> String {
        let buffer = self.text.buffer();
        buffer
            .text(&buffer.start_iter(), &buffer.end_iter(), false)
            .to_string()
    }

    fn redraw(&self, skills: &[SessionSkill]) {
        let text = self.text();
        let found = query(&text).map(|q| matches(q, skills)).unwrap_or_default();
        self.list.remove_all();
        for (at, skill) in found.iter().enumerate() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("skill-option");
            if at == 0 {
                row.add_css_class("first");
            }
            row.append(&gtk::Image::from_icon_name(
                "accessories-dictionary-symbolic",
            ));
            row.append(
                &gtk::Label::builder()
                    .label(format!("${}", skill.name))
                    .css_classes(["mono", "heading"])
                    .build(),
            );
            row.append(
                &gtk::Label::builder()
                    .label(&skill.description)
                    .hexpand(true)
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .css_classes(["dim-label", "caption"])
                    .build(),
            );
            row.append(
                &gtk::Label::builder()
                    .label(source(skill))
                    .css_classes(["dim-label", "caption"])
                    .build(),
            );
            self.list.append(&row);
        }
        self.list.set_visible(!found.is_empty());
        *self.shown.borrow_mut() = found;
    }

    /// Puts `skill` in as `$name`, in place of the mention being typed.
    fn choose(&self, skill: &SessionSkill) {
        let text = complete(&self.text(), &skill.name);
        let buffer = self.text.buffer();
        buffer.set_text(&text);
        buffer.place_cursor(&buffer.end_iter());
        self.list.set_visible(false);
        self.text.grab_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(name: &str, source: SkillSource) -> SessionSkill {
        SessionSkill {
            name: name.to_owned(),
            description: format!("About {name}"),
            source,
            path: None,
        }
    }

    #[test]
    fn a_mention_is_the_last_word_after_a_dollar() {
        assert_eq!(query("use $rev"), Some("rev"));
        assert_eq!(query("$"), Some(""));
        assert_eq!(query("use $rev now"), None);
        assert_eq!(query("costs $5.00"), None);
        assert_eq!(query("Use $Rev"), None);
        assert_eq!(query("no mention"), None);
        assert_eq!(complete("use $rev", "review-pr"), "use $review-pr ");
        assert_eq!(complete("plain", "review-pr"), "plain");
    }

    #[test]
    fn skills_that_start_with_the_query_come_first_one_per_name() {
        let skills = [
            skill("prereview", SkillSource::Library),
            skill("review", SkillSource::Library),
            skill("review", SkillSource::Project),
            skill("deploy", SkillSource::Account),
        ];
        let found = matches("rev", &skills);
        let names: Vec<&str> = found.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["review", "prereview"]);
        assert_eq!(found[0].source, SkillSource::Project);
        assert_eq!(matches("", &skills).len(), 3);
        assert_eq!(source(&found[0]), "Project");
    }
}
