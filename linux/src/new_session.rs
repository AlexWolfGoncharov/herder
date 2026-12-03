//! New Session: where it runs, as the Mac app's project picker asks it: one row per project
//! across machines, a chat, then a repository on a machine for a new project. The pick opens a
//! draft, the new session's empty chat.

use std::rc::Rc;

use adw::prelude::*;
use herder_client_core::{ConnectionState, Machine};
use herder_protocol::{CommandBody, CommandResult, HostId, ProjectId};

use crate::draft::Draft;
use crate::folders::FolderBrowser;
use crate::session_view::Sender;
use crate::transcript::{hbox, vbox};

/// What a pick opens: the draft.
pub type Picked = Rc<dyn Fn(Draft)>;

/// A row of the picker: a project and the machines with it, or a chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub title: String,
    /// The machines it can run on, by name.
    pub detail: String,
    /// The draft it opens: on the first of its machines.
    pub draft: Draft,
}

/// The connected machines that run sessions.
fn runs(machines: &[Machine]) -> impl Iterator<Item = &Machine> + Clone {
    machines
        .iter()
        .filter(|m| m.hosts.is_empty() && m.connection == ConnectionState::Connected)
}

/// One row per project on the connected machines that run sessions, by name, then a chat.
pub fn targets(machines: &[Machine]) -> Vec<Target> {
    let mut targets: Vec<Target> = Vec::new();
    for machine in runs(machines) {
        for project in &machine.projects {
            match targets
                .iter_mut()
                .find(|t| t.draft.project_id.as_ref() == Some(&project.project_id))
            {
                Some(target) => {
                    target.detail = format!("{}, {}", target.detail, machine.name);
                }
                None => targets.push(Target {
                    title: project.name.clone(),
                    detail: machine.name.clone(),
                    draft: Draft {
                        host_id: machine.host_id.clone(),
                        project_id: Some(project.project_id.clone()),
                    },
                }),
            }
        }
    }
    targets.sort_by_key(|target| target.title.to_lowercase());
    if let Some(machine) = runs(machines).next() {
        targets.push(Target {
            title: "Chat".to_owned(),
            detail: "About no project".to_owned(),
            draft: Draft {
                host_id: machine.host_id.clone(),
                project_id: None,
            },
        });
    }
    targets
}

/// The targets whose title holds `query`, ignoring case.
fn found(targets: &[Target], query: &str) -> Vec<Target> {
    let query = query.trim().to_lowercase();
    targets
        .iter()
        .filter(|t| query.is_empty() || t.title.to_lowercase().contains(&query))
        .cloned()
        .collect()
}

/// A row: its symbol, title and, at the end, the detail.
fn row(icon: &str, title: &str, detail: &str) -> gtk::ListBoxRow {
    let line = hbox(12);
    line.add_css_class("pick-row");
    line.append(&gtk::Image::from_icon_name(icon));
    line.append(
        &gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["heading"])
            .build(),
    );
    line.append(
        &gtk::Label::builder()
            .label(detail)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["dim-label", "caption"])
            .build(),
    );
    gtk::ListBoxRow::builder().child(&line).build()
}

/// Asks where a new session runs, then opens its draft with `picked`.
// screen: new-session
pub fn dialog(
    parent: &impl IsA<gtk::Widget>,
    machines: &[Machine],
    sender: Option<Sender>,
    picked: Picked,
) -> adw::Dialog {
    let dialog = adw::Dialog::builder()
        .title("New Session")
        .content_width(520)
        .build();
    let targets = targets(machines);
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Start a session in…")
        .hexpand(true)
        .css_classes(["title-3", "pick-search"])
        .build();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["navigation-sidebar"])
        .build();
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(360)
        .child(&list)
        .build();
    let palette = vbox(0);
    palette.append(&search);
    palette.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    palette.append(&scroller);

    let stack = gtk::Stack::builder()
        .vhomogeneous(false)
        .interpolate_size(true)
        .build();
    stack.add_named(&palette, Some("pick"));
    if let Some(sender) = sender {
        let form = add_project(&dialog, machines, sender, picked.clone());
        stack.add_named(&form, Some("add"));
    }
    dialog.set_child(Some(&stack));

    let shown: Rc<std::cell::RefCell<Vec<Target>>> = Rc::default();
    let fill = {
        let list = list.clone();
        let shown = Rc::clone(&shown);
        let addable = stack.child_by_name("add").is_some();
        move |query: &str| {
            list.remove_all();
            let rows = found(&targets, query);
            for target in &rows {
                let icon = if target.draft.project_id.is_some() {
                    "folder-symbolic"
                } else {
                    "chat-message-new-symbolic"
                };
                list.append(&row(icon, &target.title, &target.detail));
            }
            if addable {
                list.append(&row("folder-new-symbolic", "Other repository…", ""));
            }
            *shown.borrow_mut() = rows;
        }
    };
    fill("");
    let refill = fill.clone();
    search.connect_search_changed(move |search| refill(&search.text()));
    let chosen = {
        let dialog = dialog.clone();
        let stack = stack.clone();
        let shown = Rc::clone(&shown);
        let picked = picked.clone();
        move |at: usize| {
            let target = shown.borrow().get(at).cloned();
            match target {
                Some(target) => {
                    dialog.close();
                    picked(target.draft);
                }
                None => stack.set_visible_child_name("add"),
            }
        }
    };
    let choose = chosen.clone();
    list.connect_row_activated(move |_, row| {
        choose(usize::try_from(row.index()).unwrap_or_default());
    });
    // Enter takes the first project the search finds.
    let first = Rc::clone(&shown);
    search.connect_activate(move |_| {
        if !first.borrow().is_empty() {
            chosen(0);
        }
    });
    dialog.present(Some(parent));
    search.grab_focus();
    dialog
}

/// The Add project form: a machine, then a repository on it, typed or browsed; adding it opens
/// a draft in it.
fn add_project(
    dialog: &adw::Dialog,
    machines: &[Machine],
    sender: Sender,
    picked: Picked,
) -> gtk::Box {
    let hosts: Vec<(HostId, String)> = runs(machines)
        .map(|m| (m.host_id.clone(), m.name.clone()))
        .collect();
    let close = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .tooltip_text("Cancel")
        .css_classes(["flat", "circular"])
        .valign(gtk::Align::Start)
        .build();
    let titles = vbox(4);
    titles.set_hexpand(true);
    titles.append(
        &gtk::Label::builder()
            .label("Add project")
            .xalign(0.0)
            .css_classes(["title-3"])
            .build(),
    );
    titles.append(
        &gtk::Label::builder()
            .label("Choose a repository on the machine where you’ll work.")
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label"])
            .build(),
    );
    let top = hbox(8);
    top.append(&titles);
    top.append(&close);

    let form = vbox(20);
    form.add_css_class("add-project");
    form.append(&top);

    let names: Vec<&str> = hosts.iter().map(|(_, name)| name.as_str()).collect();
    let machine = gtk::DropDown::from_strings(&names);
    let machine_row = hbox(8);
    let machine_label = hbox(6);
    machine_label.add_css_class("dim-label");
    machine_label.set_hexpand(true);
    machine_label.append(&gtk::Image::from_icon_name("computer-symbolic"));
    machine_label.append(&gtk::Label::new(Some("Machine")));
    machine_row.append(&machine_label);
    machine_row.append(&machine);

    let repo = gtk::Entry::builder()
        .placeholder_text("~/Projects/project")
        .css_classes(["mono"])
        .build();
    let browser_slot = adw::Bin::builder().height_request(220).build();
    let field = vbox(8);
    field.append(
        &gtk::Label::builder()
            .label("Repository")
            .xalign(0.0)
            .css_classes(["heading"])
            .build(),
    );
    field.append(&repo);
    field.append(&browser_slot);
    field.append(
        &gtk::Label::builder()
            .label("Browse or enter a repository path on the selected machine.")
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label", "caption"])
            .build(),
    );
    let error = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(["error"])
        .visible(false)
        .build();
    if hosts.is_empty() {
        form.append(
            &gtk::Label::builder()
                .label("Connect a machine to add a project.")
                .xalign(0.0)
                .css_classes(["dim-label"])
                .build(),
        );
    } else {
        form.append(&machine_row);
        form.append(&field);
    }
    form.append(&error);

    let cancel = gtk::Button::with_label("Cancel");
    let add = gtk::Button::builder()
        .label("Add project")
        .css_classes(["suggested-action"])
        .sensitive(false)
        .width_request(160)
        .build();
    let buttons = hbox(8);
    buttons.append(&cancel);
    buttons.append(&gtk::Box::builder().hexpand(true).build());
    buttons.append(&add);
    form.append(&buttons);

    let host = {
        let hosts = hosts.clone();
        let machine = machine.clone();
        move || {
            usize::try_from(machine.selected())
                .ok()
                .and_then(|at| hosts.get(at))
                .map(|(id, _)| id.clone())
        }
    };
    // The browser belongs to one machine: another one starts over from its home folder.
    let browse = {
        let sender = sender.clone();
        let repo = repo.clone();
        let slot = browser_slot.clone();
        let host = host.clone();
        move || {
            repo.set_text("");
            if let Some(host_id) = host() {
                let browser = FolderBrowser::new(sender.clone(), host_id, &repo);
                slot.set_child(Some(browser.widget()));
            }
        }
    };
    browse();
    machine.connect_selected_notify(move |_| browse());
    let ready = {
        let add = add.clone();
        let error = error.clone();
        move |entry: &gtk::Entry| {
            let path = entry.text();
            let path = path.trim();
            add.set_sensitive(path.starts_with('/') || path.starts_with("~/"));
            error.set_visible(false);
        }
    };
    repo.connect_changed(ready);
    for button in [&close, &cancel] {
        let dialog = dialog.clone();
        button.connect_clicked(move |_| {
            dialog.close();
        });
    }
    // Registers the repository as a project on the machine, then opens a draft in it.
    let submit = {
        let dialog = dialog.clone();
        let repo = repo.clone();
        let add = add.clone();
        let error = error.clone();
        move || {
            let Some(host_id) = host() else {
                return;
            };
            let path = repo.text().trim().to_owned();
            if !add.is_sensitive() {
                return;
            }
            add.set_sensitive(false);
            let (sender, dialog, add, error, picked) = (
                sender.clone(),
                dialog.clone(),
                add.clone(),
                error.clone(),
                picked.clone(),
            );
            gtk::glib::spawn_future_local(async move {
                let added = sender(host_id.clone(), CommandBody::AddProject { path }).await;
                add.set_sensitive(true);
                let project_id: Result<ProjectId, String> = match added {
                    Ok(CommandResult::ProjectAdded { project_id }) => Ok(project_id),
                    Ok(_) => Err("The machine did not add the project.".to_owned()),
                    Err(message) => Err(message),
                };
                match project_id {
                    Ok(project_id) => {
                        dialog.close();
                        picked(Draft {
                            host_id,
                            project_id: Some(project_id),
                        });
                    }
                    Err(message) => {
                        error.set_label(&message);
                        error.set_visible(true);
                    }
                }
            });
        }
    };
    let submitted = submit.clone();
    add.connect_clicked(move |_| submitted());
    repo.connect_activate(move |_| submit());
    form
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lists::tests::{fleet, project};

    #[test]
    fn a_session_starts_in_a_project_on_a_connected_machine_or_as_a_chat() {
        let (mut machines, _) = fleet();
        machines[1].projects.push(project("p-cli", "cli"));
        machines[1].connection = ConnectionState::Connecting;
        let rows: Vec<(String, String)> = targets(&machines)
            .into_iter()
            .map(|t| (t.title, t.detail))
            .collect();
        // nas is not connected; the hub runs no sessions.
        assert_eq!(
            rows,
            [
                ("api".to_owned(), "box".to_owned()),
                ("Chat".to_owned(), "About no project".to_owned())
            ]
        );
        let chat = targets(&machines).pop().expect("a chat");
        assert_eq!(chat.draft.project_id, None);
        assert_eq!(found(&targets(&machines), "AP").len(), 1);
    }
}
