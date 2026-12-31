use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

use helm::host::check::{Repair, Urgency};
use helm::theme::Palette;
use helm::ui::hosts_preferences::{hosts_section, HostFields, HostView, HostsAction, HostsView};

#[derive(Default)]
struct Page {
    hosts: Vec<HostFields>,
    is_new: bool,
    repairs: Vec<Repair>,
    actions: Vec<HostsAction>,
}

fn page(addresses: &[&str]) -> Harness<'static, Page> {
    let fields = addresses.iter().map(|address| HostFields {
        address: (*address).to_owned(),
        ..HostFields::default()
    });
    let repair = |told: &str, command: &str| Repair {
        told: told.to_owned(),
        advice: "helm needs it",
        command: Some(command.to_owned()),
        urgency: Urgency::Required,
    };
    let page = Page {
        hosts: fields.collect(),
        repairs: vec![
            repair("it needs rsync, not installed there", "ssh -t vps apt-get"),
            repair(
                "it has no /Users/me folder me can write in",
                "ssh -t vps mkdir",
            ),
        ],
        ..Page::default()
    };
    let known = ["ovh".to_owned(), "nas".to_owned()];
    let mut harness = Harness::builder()
        .with_size(egui::vec2(700.0, 1_100.0))
        .build_ui_state(
            move |ui, page: &mut Page| {
                let hosts = page.hosts.iter_mut().map(|fields| HostView {
                    label: "vps".to_owned(),
                    fields,
                    is_new: page.is_new,
                    is_checking: false,
                    repairs: Some(&page.repairs),
                });
                let view = HostsView {
                    hosts: hosts.collect(),
                    known: &known,
                };
                let action = hosts_section(ui, &Palette::dark(), view);
                page.actions.extend(action);
            },
            page,
        );
    harness.run();
    harness
}

#[test]
fn a_new_host_is_connected_to_once_its_address_is_typed() {
    let mut harness = page(&[""]);
    harness.state_mut().is_new = true;
    harness.run();
    let connect = harness.get_by_label("Connect");
    assert!(connect.accesskit_node().is_disabled());
    assert!(harness.query_by_label("Add a host").is_none());

    harness.event(egui::Event::Text("me@vps.example".to_owned()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().hosts[0].address, "me@vps.example");
    assert_eq!(harness.state().actions, [HostsAction::Check(0)]);
}

#[test]
fn a_host_that_only_lacks_what_sessions_run_without_is_ready() {
    let mut harness = page(&["vps"]);
    harness.get_by_label("2 things to install or fix");

    harness.state_mut().repairs.truncate(1);
    harness.state_mut().repairs[0].urgency = Urgency::Recommended;
    harness.run();

    harness.get_by_label("Ready");
    harness.get_by_label("Optional: it needs rsync, not installed there");
}

#[test]
fn what_most_leave_alone_is_folded_and_says_when_it_was_changed() {
    let mut harness = page(&["vps"]);
    assert!(harness.query_by_label("Remove").is_none());

    harness
        .get_by_label("Advanced, Recommended defaults")
        .click();
    harness.run();
    harness.get_by_role(Role::CheckBox).click();
    harness.run();

    assert!(harness.state().hosts[0].lends_keys);
    harness.get_by_label("Advanced, Customized");
    harness.get_by_label("Remove").click();
    harness.run();
    let actions = [HostsAction::Changed, HostsAction::Remove(0)];
    assert_eq!(harness.state().actions, actions);
    assert!(harness.query_by_label("Remove").is_none());
}

#[test]
fn a_long_command_stays_clear_of_its_button_and_of_the_next_row() {
    let mut harness = page(&["vps"]);
    let command = format!("ssh -t vps brew install{}", " formula".repeat(60));
    harness.state_mut().repairs[0].command = Some(command.clone());
    harness.run();

    let command = harness.get_by_label(&command).rect();
    let fixes: Vec<_> = harness.get_all_by_label("Fix in Terminal").collect();
    let next = harness.get_by_label("It has no /Users/me folder me can write in");

    assert!(command.right() < fixes[0].rect().left());
    assert!(command.bottom() < next.rect().top());
}

#[test]
fn a_repair_is_made_by_its_own_button() {
    let mut harness = page(&["vps"]);

    let fixes: Vec<_> = harness.get_all_by_label("Fix in Terminal").collect();
    fixes[1].click();
    harness.run();

    let fixed = [HostsAction::Fix { host: 0, repair: 1 }];
    assert_eq!(harness.state().actions, fixed);
}

#[test]
fn a_host_the_ssh_config_names_is_added_in_two_clicks() {
    let mut harness = page(&[]);

    harness.get_by_label("Add a host").click();
    harness.run();
    harness.get_by_label("ovh").click();
    harness.run();

    let added = [HostsAction::Add("ovh".to_owned())];
    assert_eq!(harness.state().actions, added);
}
