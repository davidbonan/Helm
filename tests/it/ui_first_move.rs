use std::path::PathBuf;

use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

use helm::host::ignored::{Entry, LARGE_BYTES};
use helm::host::moving::Luggage;
use helm::theme::Palette;
use helm::ui::first_move_modal::{first_move_modal, FirstMoveView};

#[derive(Default)]
struct Sheet {
    luggage: Option<Luggage>,
    ticked: Vec<PathBuf>,
    is_gone: bool,
    is_dismissed: bool,
}

fn sheet(luggage: Option<Luggage>) -> Harness<'static, Sheet> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(700.0, 600.0))
        .build_ui_state(
            |ui, sheet: &mut Sheet| {
                let view = FirstMoveView {
                    host: "vps",
                    project: "film",
                    luggage: sheet.luggage.as_ref(),
                    has_post_create: true,
                };
                let action = first_move_modal(ui, &Palette::dark(), &view, &mut sheet.ticked);
                sheet.is_gone |= action.go;
                sheet.is_dismissed |= action.dismiss;
            },
            Sheet {
                luggage,
                ..Sheet::default()
            },
        );
    harness.run_steps(3);
    harness
}

fn entry(path: &str, bytes: u64) -> Entry {
    Entry {
        path: path.into(),
        bytes,
        is_cut_short: false,
        is_rebuilt: false,
    }
}

#[test]
fn a_first_move_awaits_the_measure_then_takes_the_large_entries_ticked() {
    let mut harness = sheet(None);
    let go = harness.get_by_label("Move to vps");
    assert!(go.accesskit_node().is_disabled());
    harness.get_by_label("Your git, npm and gh settings");

    harness.state_mut().luggage = Some(Luggage {
        taken: vec![
            entry(".env", 1_200),
            entry("renders", 3 * LARGE_BYTES),
            entry("textures", LARGE_BYTES + 1),
        ],
        left: Vec::new(),
    });
    harness.run_steps(3);
    harness.get_by_label_contains("renders").click();
    harness.run_steps(3);
    harness.get_by_label("Move to vps").click();
    harness.run_steps(3);

    assert!(harness.query_by_label_contains(".env —").is_none());
    assert_eq!(harness.state().ticked, [PathBuf::from("renders")]);
    assert!(harness.state().is_gone);
    assert!(!harness.state().is_dismissed);
}

#[test]
fn what_was_built_for_this_mac_is_told_to_stay_and_never_offered() {
    let harness = sheet(Some(Luggage {
        taken: vec![entry(".env", 1_200)],
        left: vec![entry("node_modules", 2 * LARGE_BYTES)],
    }));

    harness.get_by_label_contains(
        "built for this Mac: node_modules; the project's post-create script runs on vps instead",
    );
    assert!(harness.query_by_label_contains("Over 500 MB").is_none());
}
