//! UI E2E of *Set up with an agent* (specs/onboarding.md §4–§6), step by step.

use std::path::PathBuf;
use std::time::SystemTime;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

use helm::agents::Agent;
use helm::onboarding::agents::{Reader, TableChanges};
use helm::onboarding::choice::{Choice, Discovery};
use helm::onboarding::histories::Account;
use helm::onboarding::projects::FoundProject;
use helm::onboarding::proposal::Proposal;
use helm::onboarding::runner::{Analysis, Progress};
use helm::onboarding::setup::RunSetup;
use helm::persistence::Prefs;
use helm::theme::Palette;
use helm::ui::onboarding_page::{onboarding_page, OnboardingAction, Stage, Step};

enum Shown {
    Choosing(Choice),
    Reading(Vec<Analysis>),
    Reviewing(Proposal),
}

struct Page {
    shown: Shown,
    asks_to_leave: bool,
    actions: Vec<OnboardingAction>,
}

fn harness(shown: Shown) -> Harness<'static, Page> {
    let palette = Palette::light();
    let page = Page {
        shown,
        asks_to_leave: false,
        actions: Vec::new(),
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 900.0))
        .build_ui_state(
            move |ui, page: &mut Page| {
                let readers = readers();
                let known = choice(1);
                let stage = match &mut page.shown {
                    Shown::Choosing(choice) => Stage::Choosing {
                        choice,
                        analyses: &[],
                    },
                    Shown::Reading(analyses) => Stage::Reading {
                        analyses,
                        readers: &readers,
                    },
                    Shown::Reviewing(proposal) => Stage::Reviewing {
                        proposal,
                        choice: &known,
                    },
                };
                let action = onboarding_page(ui, &palette, stage, &mut page.asks_to_leave);
                if action != OnboardingAction::default() {
                    page.actions.push(action);
                }
            },
            page,
        );
    helm::theme::install_fonts(&harness.ctx);
    harness.run_steps(3);
    harness
}

fn readers() -> Vec<Reader> {
    [
        ("Claude Code", Account::Opencode),
        ("Codex", Account::Codex),
    ]
    .map(|(name, account)| Reader {
        name: name.to_owned(),
        account,
        is_default_claude: false,
        program: "/bin/agent".into(),
    })
    .to_vec()
}

fn choice(projects: usize) -> Choice {
    let projects = (0..projects)
        .map(|index| FoundProject {
            root: format!("/dev/p{index}").into(),
            is_repository: true,
            last_used: SystemTime::now(),
            sessions: 2,
            accounts: vec![Account::Opencode],
        })
        .collect();
    let discovery = Discovery {
        projects,
        readers: readers(),
        ..Discovery::default()
    };
    Choice::new(&discovery, &["/dev/p0".into()], SystemTime::now())
}

fn proposal(prefs: &Prefs) -> Proposal {
    let setup = RunSetup {
        run_command: Some("vite --port $PORT".to_owned()),
        base_port: Some(5173),
        evidence: vec!["package.json:4".to_owned()],
        note: Some("Start the database first.".to_owned()),
        ..RunSetup::default()
    };
    let changes = TableChanges {
        added: vec![Agent::new("Claude perso", "ccp")],
        removed: Vec::new(),
    };
    Proposal::new(&changes).with_projects(vec![("/dev/api".into(), setup)], prefs)
}

fn analysis(root: &str, progress: Progress) -> Analysis {
    Analysis {
        root: root.into(),
        reader: readers().remove(0),
        progress,
    }
}

#[test]
fn the_projects_ticked_are_the_ones_analyzed() {
    let mut harness = harness(Shown::Choosing(choice(4)));
    harness.get_by_label("Already in helm");
    harness.get_by_role_and_label(Role::CheckBox, "p1").click();
    harness.run();
    harness.get_by_label("Analyze 2 projects").click();
    harness.run();
    assert!(harness.state().actions[0].analyze);
}

#[test]
fn projects_past_the_first_ones_show_on_demand() {
    let mut harness = harness(Shown::Choosing(choice(12)));
    assert!(harness
        .query_by_role_and_label(Role::CheckBox, "p11")
        .is_none());
    harness.get_by_label("Show 3 more").click();
    harness.run();
    harness.get_by_role_and_label(Role::CheckBox, "p11");
    harness.get_by_label("Analyze 8 projects");
}

#[test]
fn one_agent_is_picked_for_every_project() {
    let mut harness = harness(Shown::Choosing(choice(3)));
    harness
        .get_by_label("Last agent used in each project")
        .click();
    harness.run();
    harness.get_all_by_label("Codex").next().unwrap().click();
    harness.run();
    let Shown::Choosing(choice) = &harness.state().shown else {
        unreachable!()
    };
    assert!(choice.candidates.iter().all(|it| it.reader == 1));
    harness.get_by_label("Codex can also read files outside the project.");
}

#[test]
fn nothing_ticked_leaves_nothing_to_analyze() {
    let harness = harness(Shown::Choosing(choice(1)));
    let button = harness.get_by_label("Analyze");
    assert!(button.accesskit_node().is_disabled());
}

#[test]
fn a_failed_project_shows_why_and_is_read_again() {
    let mut harness = harness(Shown::Reading(vec![
        analysis("/dev/api", Progress::Failed("Usage limit reached".into())),
        analysis("/dev/web", Progress::Done(RunSetup::default())),
    ]));
    harness.get_by_label("Usage limit reached");
    harness.get_by_label("Retry api").click();
    harness.run();
    assert_eq!(
        harness.state().actions[0].retry,
        Some((PathBuf::from("/dev/api"), 0))
    );
    harness.get_by_label("Review").click();
    harness.run();
    assert!(harness.state().actions[1].review);
}

#[test]
fn the_review_waits_for_every_project() {
    let harness = harness(Shown::Reading(vec![
        analysis("/dev/api", Progress::Reading),
        analysis("/dev/web", Progress::Waiting),
    ]));
    let review = harness.get_all_by_label("Review").next().unwrap();
    assert!(review.accesskit_node().is_disabled());
    harness.get_by_label("2 left");
}

#[test]
fn the_setup_shows_with_its_evidence_and_applies() {
    let mut harness = harness(Shown::Reviewing(proposal(&Prefs::default())));
    harness.get_by_label("vite --port $PORT");
    harness.get_by_label("Apply and open 1 project");
    harness.get_by_label("Edit api").click();
    harness.run();
    for shown in [
        "Run command of api",
        "Base port of api",
        "package.json:4",
        "Start the database first.",
        "Add Claude perso",
    ] {
        harness.get_by_label(shown);
    }
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    harness.run();
    assert!(harness.state().actions[0].apply);
}

#[test]
fn a_command_already_set_shows_beside_the_one_proposed() {
    let mut prefs = Prefs::default();
    prefs.set_project_settings("/dev/api".into(), None, String::new(), "make dev".into());
    let mut harness = harness(Shown::Reviewing(proposal(&prefs)));
    harness.get_by_label("Now: make dev");
    harness.get_by_label("Replace Run command of api").click();
    harness.run();
    let Shown::Reviewing(proposal) = &harness.state().shown else {
        unreachable!()
    };
    assert!(proposal.projects[0].run_command.as_ref().unwrap().is_ticked);
}

#[test]
fn leaving_a_proposal_asks_first() {
    let mut harness = harness(Shown::Reviewing(proposal(&Prefs::default())));
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(harness.state().actions.is_empty());
    harness.get_by_label("Leave").click();
    harness.run();
    assert!(harness.state().actions[0].leave);
}

#[test]
fn leaving_the_projects_asks_nothing() {
    let mut harness = harness(Shown::Choosing(choice(2)));
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(harness.state().actions[0].leave);
}

#[test]
fn a_menu_takes_the_escape_that_closes_it() {
    let mut harness = harness(Shown::Choosing(choice(3)));
    harness
        .get_by_label("Last agent used in each project")
        .click();
    harness.run();
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(harness.state().actions.is_empty());
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(harness.state().actions[0].leave);
}

#[test]
fn a_project_read_by_another_agent_than_the_rest_shows() {
    let mut harness = harness(Shown::Choosing(choice(3)));
    let row = harness.get_all_by_label("Claude Code").next().unwrap();
    row.click();
    harness.run();
    harness.get_all_by_label("Codex").last().unwrap().click();
    harness.run();
    harness.get_by_label("Mixed");
}

#[test]
fn a_click_on_the_row_unticks_it() {
    let mut harness = harness(Shown::Choosing(choice(4)));
    let name = harness.get_by_role_and_label(Role::Label, "p1").rect();
    harness.hover_at(name.center());
    harness.drag_at(name.center());
    harness.drop_at(name.center());
    harness.run();
    harness.get_by_label("Analyze 2 projects");
}

#[test]
fn agents_at_work_are_not_stopped_without_asking() {
    let mut harness = harness(Shown::Reading(vec![analysis(
        "/dev/api",
        Progress::Reading,
    )]));
    harness.get_by_label("Back to app").click();
    harness.run_steps(3);
    assert!(harness.state().actions.is_empty());
    harness.get_by_label("Leave without applying?");
}

#[test]
fn a_step_already_done_opens_again() {
    let mut harness = harness(Shown::Reviewing(proposal(&Prefs::default())));
    harness.get_by_label("Step 1: Projects").click();
    harness.run();
    assert_eq!(harness.state().actions[0].go_back_to, Some(Step::Projects));
}

#[test]
fn correcting_a_proposed_command_takes_it() {
    let mut prefs = Prefs::default();
    prefs.set_project_settings("/dev/api".into(), None, String::new(), "make dev".into());
    let mut harness = harness(Shown::Reviewing(proposal(&prefs)));
    harness.get_by_label("Run command of api").click();
    harness.run();
    harness.event(egui::Event::Text("x".to_owned()));
    harness.run();
    let Shown::Reviewing(proposal) = &harness.state().shown else {
        unreachable!()
    };
    assert!(proposal.projects[0].run_command.as_ref().unwrap().is_ticked);
}

#[test]
fn a_wrong_port_shows_on_its_project_even_folded() {
    let mut proposal = proposal(&Prefs::default());
    proposal.projects[0].base_port.as_mut().unwrap().proposed = "70000".to_owned();
    let harness = harness(Shown::Reviewing(proposal));
    harness.get_by_label("A port goes from 1 to 65535");
    harness.get_by_label("The port of api is not valid");
    let apply = harness.get_by_label("Apply and open 1 project");
    assert!(apply.accesskit_node().is_disabled());
}
