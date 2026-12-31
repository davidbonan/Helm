use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

use helm::host::moving::Step;
use helm::host::switches::Position;
use helm::theme::Palette;
use helm::ui::host_switch::{host_switch, HostChoice, HostSwitch};
use helm::ui::quit_modal::quit_modal;
use helm::ui::repo_sidebar::DeleteModalAction;

const THERE: Position = Position::There {
    is_out_of_reach: false,
};
const LOST: Position = Position::There {
    is_out_of_reach: true,
};

fn session(host: Option<&str>, position: Position) -> HostSwitch {
    HostSwitch {
        host: host.map(str::to_owned),
        position,
        hosts: vec!["M1".to_owned(), "vps".to_owned()],
        refusal: None,
    }
}

#[derive(Default)]
struct Pane {
    /// What it shows behind the switch.
    lines: usize,
    /// In the menu.
    chosen: Vec<HostChoice>,
}

/// A pane the pointer is on.
fn pane(switch: HostSwitch) -> Harness<'static, Pane> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(600.0, 300.0))
        .build_ui_state(
            move |ui, state: &mut Pane| {
                let pane = ui.max_rect();
                for line in 0..state.lines {
                    ui.label(format!("line {line}"));
                }
                let chosen = host_switch(ui, &Palette::dark(), pane, &switch);
                state.chosen.extend(chosen);
            },
            Pane::default(),
        );
    harness.hover_at(egui::pos2(200.0, 200.0));
    harness.run_steps(3);
    harness
}

fn click(harness: &mut Harness<'static, Pane>, label: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(3);
}

#[test]
fn the_menu_sends_a_session_to_any_host() {
    let mut harness = pane(session(None, Position::Here));

    click(&mut harness, "On this Mac");
    click(&mut harness, "vps");
    click(&mut harness, "On this Mac");
    click(&mut harness, "Manage hosts…");

    let chosen = [HostChoice::Host(1), HostChoice::ManageHosts];
    assert_eq!(harness.state().chosen, chosen);
}

#[test]
fn what_is_typed_after_a_choice_is_for_the_session() {
    let mut harness = pane(session(None, Position::Here));
    click(&mut harness, "On this Mac");
    click(&mut harness, "vps");

    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);

    assert!(harness.query_by_label("Manage hosts…").is_none());
    assert_eq!(harness.ctx.memory(|memory| memory.focused()), None);
}

#[test]
fn the_menu_stays_open_while_the_pane_behind_it_changes() {
    let mut harness = pane(session(None, Position::Here));
    click(&mut harness, "On this Mac");

    harness.state_mut().lines = 3;
    click(&mut harness, "vps");

    assert_eq!(harness.state().chosen, [HostChoice::Host(1)]);
}

#[test]
fn from_a_host_out_of_reach_a_session_can_still_come_back() {
    for (position, label) in [(THERE, "On M1"), (LOST, "M1 is out of reach")] {
        let mut harness = pane(session(Some("M1"), position));

        click(&mut harness, label);
        click(&mut harness, "This Mac");

        assert_eq!(harness.state().chosen, [HostChoice::ThisMac]);
    }
}

#[test]
fn a_session_that_stays_says_why_and_opens_no_menu() {
    let why = "A session moves before its first message";
    let mut harness = pane(HostSwitch {
        refusal: Some(why.to_owned()),
        ..session(None, Position::Here)
    });

    let label = harness.get_by_label("On this Mac");
    assert!(label.accesskit_node().is_disabled());
    label.hover();
    harness.run_steps(8);
    harness.get_by_label_contains(why);
}

#[test]
fn a_session_on_its_way_says_where_it_is_and_can_stay() {
    let step = Step::SendingFiles {
        sent: 120_000_000,
        bytes: 480_000_000,
    };
    let mut harness = pane(session(Some("vps"), Position::Leaving(step)));
    harness.event(egui::Event::PointerGone);
    harness.run_steps(3);

    click(&mut harness, "Copying 114 MB of 458 MB…");

    assert_eq!(harness.state().chosen, [HostChoice::GiveUp]);
}

#[test]
fn quitting_names_the_hosts_whose_sessions_stop_and_waits_for_a_yes() {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(500.0, 300.0))
        .build_ui_state(
            |ui, asked: &mut DeleteModalAction| {
                let hosts = ["M1", "vps"].map(str::to_owned);
                let mut action = DeleteModalAction::default();
                quit_modal(ui, &Palette::dark(), &hosts, &mut action);
                asked.confirm |= action.confirm;
                asked.dismiss |= action.dismiss;
            },
            DeleteModalAction::default(),
        );
    harness.run_steps(3);
    harness.get_by_label_contains("Your sessions on M1 and vps stop with helm");

    harness.get_by_label("Cancel").click();
    harness.run_steps(3);
    assert!(harness.state().dismiss && !harness.state().confirm);
    harness.get_by_label("Stop them and quit").click();
    harness.run_steps(3);
    assert!(harness.state().confirm);
}
