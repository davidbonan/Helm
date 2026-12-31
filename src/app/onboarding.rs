//! App side of *Set up with an agent* (specs/onboarding.md): what each step of the page
//! starts, and what applying it writes and opens.

use std::ffi::OsString;
use std::time::SystemTime;

use crossbeam_channel::Receiver;

use super::*;
use crate::onboarding::agents::{readers, Shell};
use crate::onboarding::analysis::{install_schema, Desk, TIMEOUT};
use crate::onboarding::choice::{discover, Choice, Discovery};
use crate::onboarding::proposal::{Applied, Proposal};
use crate::onboarding::runner::{Analysis, AnalysisRunner, Progress};
use crate::onboarding::setup::RunSetup;
use crate::ui::onboarding_page::{onboarding_page, OnboardingAction, Stage, Step};

/// Where the user's agents and their histories are. `None` in an app under test, which
/// reads nothing of the Mac it runs on.
#[derive(Debug, Clone)]
pub struct AgentsPlace {
    pub home: PathBuf,
    pub search_path: Option<OsString>,
    pub shell: PathBuf,
    /// Codex reads the answer's schema from a file.
    pub schema_file: PathBuf,
}

impl AgentsPlace {
    pub(super) fn of_user() -> Option<Self> {
        Some(Self {
            home: std::env::var_os("HOME").map(PathBuf::from)?,
            search_path: std::env::var_os("PATH"),
            shell: crate::terminal::pty::shell_program().into(),
            schema_file: install_schema().ok()?,
        })
    }
}

pub(super) struct Onboarding {
    step: Step,
    /// Until the histories are read.
    finding: Option<Receiver<Discovery>>,
    choice: Choice,
    runner: AnalysisRunner,
    proposal: Proposal,
    asks_to_leave: bool,
}

impl Onboarding {
    /// Shows the review, once every project was read or failed.
    fn review(&mut self, prefs: &Prefs) {
        if !self.runner.is_settled() {
            return;
        }
        let setups = self
            .runner
            .analyses()
            .iter()
            .map(|analysis| (analysis.root.clone(), setup_of(analysis)))
            .collect();
        self.proposal = std::mem::take(&mut self.proposal).with_projects(setups, prefs);
        self.step = Step::Review;
    }

    fn has_read_all(&self) -> bool {
        let mut analyses = self.runner.analyses().iter();
        analyses.all(|it| matches!(it.progress, Progress::Done(_)))
    }
}

impl HelmApp {
    pub fn set_agents_place(&mut self, place: AgentsPlace) {
        self.agents_place = Some(place);
    }

    /// An agent is installed to do it.
    pub(super) fn can_set_up(&self) -> bool {
        self.agents_place.as_ref().is_some_and(|place| {
            let shell = Shell {
                home: &place.home,
                search_path: place.search_path.clone(),
                aliases: &self.shell_aliases,
            };
            !readers(&shell, &[]).is_empty()
        })
    }

    pub(super) fn open_onboarding(&mut self, ctx: &egui::Context) {
        let Some(place) = self.agents_place.clone() else {
            return;
        };
        let (found_tx, found) = crossbeam_channel::bounded(1);
        let aliases = self.shell_aliases.clone();
        let table = self.agents.clone();
        let repaint = git_session::repainter(ctx);
        let (home, search_path) = (place.home, place.search_path);
        std::thread::spawn(move || {
            let discovery = discover(&home, search_path, &aliases, &table);
            let _ = found_tx.send(discovery);
            repaint();
        });
        let desk = Desk {
            shell: &place.shell,
            schema_file: &place.schema_file,
            timeout: TIMEOUT,
        };
        self.onboarding = Some(Onboarding {
            step: Step::Projects,
            finding: Some(found),
            choice: Choice::default(),
            runner: AnalysisRunner::new(&desk, git_session::repainter(ctx)),
            proposal: Proposal::default(),
            asks_to_leave: false,
        });
        self.page = Page::Onboarding;
        ctx.request_repaint();
    }

    /// Adopts what the threads brought. Called while the window is hidden too: the
    /// projects waiting for an agent start all the same.
    pub(super) fn poll_onboarding(&mut self) {
        let Some(onboarding) = self.onboarding.as_mut() else {
            return;
        };
        let found = onboarding.finding.as_ref();
        if let Some(discovery) = found.and_then(|found| found.try_recv().ok()) {
            onboarding.finding = None;
            onboarding.proposal = Proposal::new(&discovery.table_changes);
            let known_roots = self.canonical_project_roots();
            if let Some(onboarding) = self.onboarding.as_mut() {
                onboarding.choice = Choice::new(&discovery, &known_roots, SystemTime::now());
            }
            return;
        }
        let was_settled = onboarding.runner.is_settled();
        onboarding.runner.poll();
        // Only as the last answer comes: the user may be back on a step already done.
        let has_just_read_all = !was_settled && onboarding.has_read_all();
        if has_just_read_all && onboarding.step == Step::Analysis {
            onboarding.review(&self.prefs);
        }
    }

    pub(super) fn render_onboarding(
        &mut self,
        ui: &mut egui::Ui,
        palette: theme::Palette,
        ctx: &egui::Context,
    ) {
        self.poll_onboarding();
        let Some(onboarding) = self.onboarding.as_mut() else {
            self.page = Page::Main;
            return;
        };
        let Onboarding {
            step,
            finding,
            choice,
            runner,
            proposal,
            asks_to_leave,
        } = onboarding;
        let stage = match step {
            Step::Projects if finding.is_some() => Stage::Finding,
            Step::Projects => Stage::Choosing {
                choice,
                analyses: runner.analyses(),
            },
            Step::Analysis => Stage::Reading {
                analyses: runner.analyses(),
                readers: &choice.readers,
            },
            Step::Review => Stage::Reviewing { proposal, choice },
        };
        let action = onboarding_page(ui, &palette, stage, asks_to_leave);
        self.apply_onboarding_action(action, ctx);
    }

    fn apply_onboarding_action(&mut self, action: OnboardingAction, ctx: &egui::Context) {
        if action.leave {
            self.leave_onboarding();
        } else if let (Some(step), Some(onboarding)) = (action.go_back_to, self.onboarding.as_mut())
        {
            onboarding.step = step;
        } else if action.add_folder {
            if let Some(folders) = rfd::FileDialog::new().pick_folders() {
                self.add_onboarding_folders(&folders, ctx);
            }
        } else if action.analyze {
            self.analyze_chosen();
        } else if let Some((root, reader)) = action.retry {
            self.analyze_again(root, reader);
        } else if action.review {
            if let Some(onboarding) = self.onboarding.as_mut() {
                onboarding.review(&self.prefs);
            }
        } else if action.apply {
            self.apply_onboarding(ctx);
        } else {
            return;
        }
        ctx.request_repaint();
    }

    /// Drops the runner with it: its agents stop.
    fn leave_onboarding(&mut self) {
        self.onboarding = None;
        self.page = Page::Main;
    }

    fn add_onboarding_folders(&mut self, folders: &[PathBuf], ctx: &egui::Context) {
        let Some(onboarding) = self.onboarding.as_mut() else {
            return;
        };
        for folder in folders {
            if !onboarding.choice.add_folder(folder) {
                let message = format!("“{}” cannot be opened", folder.display());
                self.toasts.error(message, ctx.input(|i| i.time));
            }
        }
    }

    fn analyze_chosen(&mut self) {
        let Some(onboarding) = self.onboarding.as_mut() else {
            return;
        };
        let wanted = onboarding.choice.ticked();
        onboarding
            .runner
            .read(wanted.map(|(project, reader)| (project.root.clone(), reader.clone())));
        onboarding.step = Step::Analysis;
        if onboarding.has_read_all() {
            onboarding.review(&self.prefs);
        }
    }

    fn analyze_again(&mut self, root: PathBuf, reader: usize) {
        let Some(onboarding) = self.onboarding.as_mut() else {
            return;
        };
        if let Some(chosen) = onboarding.choice.readers.get(reader).cloned() {
            onboarding.choice.read_with(&root, reader);
            onboarding.runner.request(root, chosen);
        }
    }

    /// Writes the settings, then opens the projects: analyzing them was trusting them.
    fn apply_onboarding(&mut self, ctx: &egui::Context) {
        let Some(Onboarding { proposal, .. }) = self.onboarding.take() else {
            return;
        };
        self.page = Page::Main;
        let mut prefs = self.prefs.clone();
        let applied = proposal.apply(&mut prefs);
        self.agents.clone_from(&prefs.agents);
        self.commit_message.clone_from(&prefs.commit_message);
        self.review_agent.clone_from(&prefs.review);
        self.minor_changes.clone_from(&prefs.minor_changes);
        // Its buffers hold the settings of before.
        self.project_settings_edit = None;
        self.persist(move |_| prefs);

        let known = self.canonical_project_roots();
        let new: Vec<PathBuf> = proposal
            .accepted_projects()
            .map(|project| project.root.clone())
            .filter(|root| !known.contains(root))
            .collect();
        let opened = new.len();
        if let Some(last_used) = new.first().cloned() {
            self.open_trusted_projects(Opening::Folders(new), ctx);
            self.activate_project(&last_used);
            self.central_mode = CentralMode::Terminal;
        }
        let summary = summary(opened, &applied);
        self.toasts.success(summary, ctx.input(|i| i.time));
    }

    fn canonical_project_roots(&self) -> Vec<PathBuf> {
        let roots = self.workspace_project_roots();
        roots.iter().map(|root| canonical_path(root)).collect()
    }

    fn activate_project(&mut self, root: &Path) {
        let row = (0..self.workspace.len()).find(|index| {
            self.project_root_for_index(*index)
                .is_some_and(|project| canonical_path(&project) == root)
        });
        if let Some(row) = row {
            self.workspace.set_active(row);
        }
    }
}

/// What the review starts from; a project no agent could read keeps helm's own guess.
fn setup_of(analysis: &Analysis) -> RunSetup {
    match &analysis.progress {
        Progress::Done(setup) => setup.clone(),
        Progress::Failed(reason) => RunSetup {
            note: Some(format!(
                "{} could not read it ({reason}): guessed from the manifest.",
                analysis.reader.name
            )),
            ..RunSetup::detected(&analysis.root)
        },
        Progress::Waiting | Progress::Reading => RunSetup::detected(&analysis.root),
    }
}

fn summary(opened: usize, applied: &Applied) -> String {
    let counted = |count: usize, one: &str, many: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        count => Some(format!("{count} {many}")),
    };
    let parts: Vec<String> = [
        counted(opened, "project opened", "projects opened"),
        counted(applied.run_commands, "run command set", "run commands set"),
        counted(applied.agents, "agent added", "agents added"),
    ]
    .into_iter()
    .flatten()
    .collect();
    match parts.is_empty() {
        true => "Nothing to change".to_owned(),
        false => parts.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_only_what_changed() {
        let applied = Applied {
            run_commands: 1,
            agents: 0,
        };
        assert_eq!(summary(2, &applied), "2 projects opened, 1 run command set");
        assert_eq!(summary(0, &Applied::default()), "Nothing to change");
    }

    const ANSWER: &str = r#"{"type":"result","is_error":false,"structured_output":{"run_command":"vite --port $PORT","port":5173,"post_create":"pnpm install","evidence":["package.json:1"],"note":null}}"#;

    /// A Mac where Claude Code, a fake, worked in `projects`.
    struct Mac {
        dir: tempfile::TempDir,
    }

    impl Mac {
        fn with(projects: &[&str], claude: &str) -> Self {
            use std::os::unix::fs::PermissionsExt;
            // Outside the temp folder, whose projects are left out.
            let dir =
                tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR").to_owned() + "/target").unwrap();
            let mac = Self { dir };
            let program = mac.path("bin/claude");
            mac.write("bin/claude", &format!("#!/bin/sh\n{claude}\n"));
            std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755)).unwrap();
            mac.write("schema.json", crate::onboarding::analysis::SCHEMA);
            for project in projects {
                let root = mac.path(project);
                git2::Repository::init(&root).unwrap();
                let line = serde_json::json!({ "cwd": root }).to_string();
                mac.write(&format!(".claude/projects/{project}/s.jsonl"), &line);
            }
            mac
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().canonicalize().unwrap().join(name)
        }

        fn write(&self, name: &str, content: &str) {
            let path = self.path(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }

        fn app(&self) -> HelmApp {
            let mut app = HelmApp::default();
            app.set_agents_place(AgentsPlace {
                home: self.path(""),
                search_path: Some(self.path("bin").into()),
                shell: "/bin/sh".into(),
                schema_file: self.path("schema.json"),
            });
            app
        }
    }

    fn poll_until(app: &mut HelmApp, is_reached: impl Fn(&Onboarding) -> bool) {
        let start = std::time::Instant::now();
        while !is_reached(app.onboarding.as_ref().unwrap()) {
            assert!(start.elapsed().as_secs() < 20, "never reached");
            std::thread::sleep(std::time::Duration::from_millis(10));
            app.poll_onboarding();
        }
    }

    fn analyzed(mac: &Mac, ctx: &egui::Context) -> HelmApp {
        let mut app = mac.app();
        app.open_onboarding(ctx);
        poll_until(&mut app, |it| it.finding.is_none());
        app.analyze_chosen();
        app
    }

    #[test]
    fn applying_opens_the_projects_and_writes_how_they_run() {
        let mac = Mac::with(&["api", "web"], &format!("echo '{ANSWER}'"));
        let ctx = egui::Context::default();
        let mut app = analyzed(&mac, &ctx);
        poll_until(&mut app, |it| it.step == Step::Review);
        assert!(app.workspace.is_empty(), "nothing opens before Apply");
        assert_eq!(app.prefs.project_settings, []);

        app.apply_onboarding(&ctx);

        assert_eq!(app.page, Page::Main);
        assert_eq!(app.workspace_project_roots().len(), 2);
        assert!(app.modal.is_none(), "analyzing them was trusting them");
        let port = |name: &str| {
            let settings = app.prefs.project_settings(&mac.path(name)).unwrap();
            assert_eq!(settings.run_command, "vite --port $PORT");
            assert_eq!(settings.post_create, "pnpm install");
            settings.base_port.unwrap()
        };
        assert_eq!(port("api").abs_diff(port("web")), 10);
        assert!(app.caches.run_panes.is_empty(), "no server starts");
    }

    #[test]
    fn a_project_no_agent_could_read_stays_until_the_user_goes_on() {
        let mac = Mac::with(&["api"], "echo 'not logged in' >&2; exit 1");
        std::fs::write(mac.path("api/Cargo.toml"), "").unwrap();
        let ctx = egui::Context::default();
        let mut app = analyzed(&mac, &ctx);
        poll_until(&mut app, |it| it.runner.is_settled());
        let onboarding = app.onboarding.as_mut().unwrap();
        assert!(onboarding.step == Step::Analysis, "the reason shows first");
        onboarding.review(&app.prefs);
        let project = &onboarding.proposal.projects[0];
        assert!(project.is_unfolded);
        assert_eq!(project.run_command.as_ref().unwrap().proposed, "cargo run");
        assert!(project
            .answer
            .note
            .as_ref()
            .unwrap()
            .contains("not logged in"));
    }

    #[test]
    fn going_back_reads_again_only_what_changed() {
        let mac = Mac::with(&["api", "web"], "");
        let home = mac.path("").display().to_string();
        let script = format!(r#"echo x >> "{home}/$(basename "$PWD").runs"; echo '{ANSWER}'"#);
        mac.write("bin/claude", &format!("#!/bin/sh\n{script}\n"));
        let ctx = egui::Context::default();
        let mut app = analyzed(&mac, &ctx);
        poll_until(&mut app, |it| it.step == Step::Review);

        let onboarding = app.onboarding.as_mut().unwrap();
        let command = onboarding.proposal.projects[0].run_command.as_mut();
        command.unwrap().proposed = "mine".to_owned();
        onboarding.step = Step::Projects;
        app.poll_onboarding();
        assert!(app.onboarding.as_ref().unwrap().step == Step::Projects);

        git2::Repository::init(mac.path("docs")).unwrap();
        app.add_onboarding_folders(&[mac.path("docs")], &ctx);
        app.analyze_chosen();
        poll_until(&mut app, |it| it.step == Step::Review);
        let projects = &app.onboarding.as_ref().unwrap().proposal.projects;
        assert_eq!(projects.len(), 3);
        let commands = projects.iter().filter_map(|it| it.run_command.as_ref());
        assert_eq!(commands.filter(|it| it.proposed == "mine").count(), 1);
        for name in ["api", "web", "docs"] {
            let runs = std::fs::read_to_string(mac.path(&format!("{name}.runs"))).unwrap();
            assert_eq!(runs, "x\n", "{name}");
        }
    }

    #[test]
    fn nothing_is_offered_without_an_agent() {
        let mac = Mac::with(&[], "");
        assert!(mac.app().can_set_up());
        std::fs::remove_file(mac.path("bin/claude")).unwrap();
        assert!(!mac.app().can_set_up());
        assert!(!HelmApp::default().can_set_up());
    }
}
