//! The setup proposed for review, and what applying it writes (specs/onboarding.md §6).

use std::path::{Path, PathBuf};

use super::agents::TableChanges;
use super::setup::{part_ports, RunSetup};
use crate::agents::{add_under_free_name, Agent};
use crate::persistence::{Prefs, ProjectSettings};
use crate::run::uses_port;

/// A setting beside the one it would replace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Field {
    pub is_ticked: bool,
    /// Empty when the user set nothing.
    pub current: String,
    /// The user's to correct.
    pub proposed: String,
}

impl Field {
    /// `None` when there is nothing to change. What the user set is replaced only if they
    /// tick it.
    fn new(current: &str, proposed: Option<String>) -> Option<Self> {
        let proposed = proposed.filter(|proposed| proposed != current)?;
        Some(Self {
            is_ticked: current.is_empty(),
            current: current.to_owned(),
            proposed,
        })
    }

    /// The user set a value already.
    pub fn replaces(&self) -> bool {
        !self.current.is_empty()
    }

    pub fn accepted(&self) -> Option<&str> {
        let proposed = self.proposed.trim();
        (self.is_ticked && !proposed.is_empty()).then_some(proposed)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectProposal {
    pub root: PathBuf,
    pub is_ticked: bool,
    pub run_command: Option<Field>,
    pub base_port: Option<Field>,
    pub post_create: Option<Field>,
    /// What the agent answered, before any correction.
    pub answer: RunSetup,
    /// Its fields show, rather than what they add up to.
    pub is_unfolded: bool,
}

impl ProjectProposal {
    fn new(root: PathBuf, setup: RunSetup, current: &ProjectSettings) -> Self {
        let run_command = Field::new(&current.run_command, setup.run_command.clone());
        let takes_port = setup.run_command.as_deref().is_some_and(uses_port);
        let base_port = match current.base_port {
            Some(_) => None,
            None => setup.base_port.filter(|_| takes_port),
        };
        let post_create = Field::new(&current.post_create, setup.post_create.clone());
        let replaces = [&run_command, &post_create]
            .into_iter()
            .flatten()
            .any(Field::replaces);
        Self {
            root,
            is_ticked: true,
            is_unfolded: replaces || setup.is_guess,
            // An empty field, for the user to fill, where nobody knows how it runs.
            run_command: run_command.or_else(|| {
                current.run_command.is_empty().then(|| Field {
                    is_ticked: true,
                    ..Field::default()
                })
            }),
            base_port: Field::new("", base_port.map(|port| port.to_string())),
            post_create,
            answer: setup,
        }
    }

    fn port(&self) -> Option<u16> {
        accepted(&self.base_port).and_then(parsed_port)
    }

    pub fn has_valid_port(&self) -> bool {
        let typed = self.base_port.as_ref().and_then(Field::accepted);
        typed.is_none_or(|port| parsed_port(port).is_some())
    }
}

fn parsed_port(text: &str) -> Option<u16> {
    text.parse().ok().filter(|port| *port > 0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticked<T> {
    pub is_ticked: bool,
    pub item: T,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Proposal {
    pub added_agents: Vec<Ticked<Agent>>,
    /// Names in the agents table.
    pub removed_agents: Vec<Ticked<String>>,
    pub projects: Vec<ProjectProposal>,
}

/// What applying a proposal wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    pub run_commands: usize,
    pub agents: usize,
}

impl Proposal {
    pub fn new(changes: &TableChanges) -> Self {
        Self {
            added_agents: changes.added.iter().cloned().map(ticked).collect(),
            removed_agents: changes.removed.iter().cloned().map(ticked).collect(),
            projects: Vec::new(),
        }
    }

    /// Proposes `setups` and no other project. One answered as before keeps what the user
    /// corrected.
    #[must_use]
    pub fn with_projects(self, setups: Vec<(PathBuf, RunSetup)>, prefs: &Prefs) -> Self {
        let rank = |root: &Path| setups.iter().position(|(it, _)| it == root);
        let mut projects = self.projects;
        projects.retain(|project| {
            setups
                .iter()
                .any(|(root, setup)| *root == project.root && *setup == project.answer)
        });
        let is_kept = |root: &Path| projects.iter().any(|it| it.root == root);
        let answers: Vec<&(PathBuf, RunSetup)> =
            setups.iter().filter(|(root, _)| !is_kept(root)).collect();
        let saved_ports = prefs.project_settings.iter().filter_map(|it| it.base_port);
        let kept_ports = projects.iter().filter_map(ProjectProposal::port);
        let taken: Vec<u16> = saved_ports.chain(kept_ports).collect();
        let mut parted: Vec<(PathBuf, RunSetup)> = answers.iter().copied().cloned().collect();
        part_ports(
            parted
                .iter_mut()
                .filter(|(root, _)| settings_of(prefs, root).base_port.is_none())
                .map(|(_, setup)| setup),
            &taken,
        );
        for ((root, setup), (_, answer)) in parted.into_iter().zip(answers) {
            let current = settings_of(prefs, &root);
            projects.push(ProjectProposal {
                answer: answer.clone(),
                ..ProjectProposal::new(root, setup, &current)
            });
        }
        projects.sort_by_key(|project| rank(&project.root));
        Self { projects, ..self }
    }

    pub fn is_valid(&self) -> bool {
        self.with_wrong_port().is_none()
    }

    /// The first project whose port typed is not one.
    pub fn with_wrong_port(&self) -> Option<&ProjectProposal> {
        self.accepted_projects().find(|it| !it.has_valid_port())
    }

    pub fn accepted_projects(&self) -> impl Iterator<Item = &ProjectProposal> {
        self.projects.iter().filter(|project| project.is_ticked)
    }

    /// Writes what is ticked, and nothing else.
    pub fn apply(&self, prefs: &mut Prefs) -> Applied {
        let mut applied = Applied::default();
        for project in self.accepted_projects() {
            let mut settings = settings_of(prefs, &project.root);
            if let Some(command) = accepted(&project.run_command) {
                settings.run_command = command.to_owned();
                applied.run_commands += 1;
            }
            if let Some(script) = accepted(&project.post_create) {
                settings.post_create = script.to_owned();
            }
            prefs.set_base_port(&project.root, project.port().or(settings.base_port));
            prefs.set_project_settings(
                project.root.clone(),
                settings.worktree_base,
                settings.post_create,
                settings.run_command,
            );
        }
        applied.agents = self.apply_to_table(prefs);
        applied
    }

    fn apply_to_table(&self, prefs: &mut Prefs) -> usize {
        let removed: Vec<&String> = accepted_items(&self.removed_agents).collect();
        prefs.agents.retain(|agent| !removed.contains(&&agent.name));
        let mut added = 0;
        for agent in accepted_items(&self.added_agents) {
            add_under_free_name(&mut prefs.agents, agent.clone());
            added += 1;
        }
        // A task left to an agent no longer there would do nothing.
        if let Some(first) = prefs.agents.first().map(|agent| agent.name.clone()) {
            for chosen in [
                &mut prefs.commit_message.agent,
                &mut prefs.review.agent,
                &mut prefs.minor_changes.agent,
            ] {
                if removed.contains(&&*chosen) {
                    chosen.clone_from(&first);
                }
            }
        }
        added
    }
}

fn ticked<T>(item: T) -> Ticked<T> {
    Ticked {
        is_ticked: true,
        item,
    }
}

fn accepted_items<T>(items: &[Ticked<T>]) -> impl Iterator<Item = &T> {
    items.iter().filter(|it| it.is_ticked).map(|it| &it.item)
}

fn accepted(field: &Option<Field>) -> Option<&str> {
    field.as_ref().and_then(Field::accepted)
}

fn settings_of(prefs: &Prefs, root: &Path) -> ProjectSettings {
    prefs.project_settings(root).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const API: &str = "/dev/api";

    fn setup(command: &str, port: u16) -> RunSetup {
        RunSetup {
            run_command: Some(command.to_owned()),
            base_port: Some(port),
            post_create: Some("pnpm install".to_owned()),
            ..RunSetup::default()
        }
    }

    fn proposal(setup: RunSetup, prefs: &Prefs) -> Proposal {
        Proposal::default().with_projects(vec![(API.into(), setup)], prefs)
    }

    #[test]
    fn a_new_project_takes_what_is_proposed() {
        let mut prefs = Prefs::default();
        let applied = proposal(setup("vite --port $PORT", 5173), &prefs).apply(&mut prefs);
        let settings = prefs.project_settings(API.as_ref()).unwrap();
        assert_eq!(settings.run_command, "vite --port $PORT");
        assert_eq!(settings.base_port, Some(5173));
        assert_eq!(settings.post_create, "pnpm install");
        assert_eq!(applied.run_commands, 1);
    }

    #[test]
    fn what_the_user_set_stays_unless_they_tick_it() {
        let mut prefs = Prefs::default();
        prefs.set_project_settings(API.into(), None, "pnpm install".into(), "mine".into());
        prefs.set_base_port(API.as_ref(), Some(4000));
        let before = prefs.clone();

        let mut proposal = proposal(setup("vite --port $PORT", 5173), &prefs);
        assert_eq!(proposal.projects[0].post_create, None, "the same script");
        assert_eq!(proposal.projects[0].base_port, None);
        proposal.apply(&mut prefs);
        assert_eq!(prefs, before);

        proposal.projects[0].run_command.as_mut().unwrap().is_ticked = true;
        proposal.apply(&mut prefs);
        let settings = prefs.project_settings(API.as_ref()).unwrap();
        assert_eq!(settings.run_command, "vite --port $PORT");
        assert_eq!(settings.base_port, Some(4000));
    }

    #[test]
    fn a_project_unticked_writes_nothing() {
        let mut prefs = Prefs::default();
        let mut proposal = proposal(setup("vite", 5173), &prefs);
        proposal.projects[0].is_ticked = false;
        proposal.apply(&mut prefs);
        assert_eq!(prefs, Prefs::default());
    }

    #[test]
    fn a_base_port_steers_clear_of_the_other_projects() {
        let mut prefs = Prefs::default();
        prefs.set_base_port("/dev/other".as_ref(), Some(5173));
        let proposal = proposal(setup("vite --port $PORT", 5173), &prefs);
        let port = proposal.projects[0].base_port.as_ref().unwrap();
        assert_eq!(port.proposed, "5183");
    }

    #[test]
    fn a_port_that_is_not_one_blocks_the_proposal() {
        let mut proposal = proposal(setup("vite --port $PORT", 5173), &Prefs::default());
        assert!(proposal.is_valid());
        proposal.projects[0].base_port.as_mut().unwrap().proposed = "70000".to_owned();
        assert!(!proposal.is_valid());
    }

    #[test]
    fn a_project_nobody_can_run_leaves_the_command_to_the_user() {
        let proposal = proposal(RunSetup::default(), &Prefs::default());
        assert_eq!(
            proposal.projects[0].run_command.as_ref().unwrap().proposed,
            ""
        );
        assert_eq!(proposal.apply(&mut Prefs::default()).run_commands, 0);
    }

    #[test]
    fn the_agents_table_follows_and_no_task_is_left_to_a_removed_agent() {
        let mut prefs = Prefs::default();
        let changes = TableChanges {
            added: vec![Agent::new("Codex", "codex-work")],
            removed: vec!["Claude Code".to_owned()],
        };
        Proposal::new(&changes).apply(&mut prefs);
        let names: Vec<_> = prefs.agents.iter().map(|agent| &*agent.name).collect();
        assert_eq!(names, ["Codex", "opencode", "Codex 2"]);
        assert_eq!(prefs.commit_message.agent, "Codex");
        assert_eq!(prefs.review.agent, "Codex");
    }

    #[test]
    fn what_was_corrected_outlives_another_project_joining() {
        let prefs = Prefs::default();
        let api = (PathBuf::from(API), setup("vite --port $PORT", 5173));
        let web = (PathBuf::from("/dev/web"), setup("next -p $PORT", 5173));
        let mut proposal = Proposal::default().with_projects(vec![api.clone()], &prefs);
        proposal.projects[0].run_command.as_mut().unwrap().proposed = "mine".to_owned();

        let proposal = proposal.with_projects(vec![web.clone(), api.clone()], &prefs);
        let roots: Vec<_> = proposal.projects.iter().map(|it| it.root.clone()).collect();
        assert_eq!(roots, [web.0, api.0.clone()]);
        assert_eq!(accepted(&proposal.projects[1].run_command), Some("mine"));
        assert_eq!(proposal.projects[0].port(), Some(5183), "5173 is taken");

        let read_again = (api.0, setup("vite dev", 5173));
        let proposal = proposal.with_projects(vec![read_again], &prefs);
        assert_eq!(
            accepted(&proposal.projects[0].run_command),
            Some("vite dev")
        );
    }
}
