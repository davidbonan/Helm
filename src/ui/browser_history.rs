//! Shared browsing history and WebKit storage, reached from the More menu.
use super::browser_panel::{BrowserChrome, BrowserIntent};

#[derive(Default)]
pub struct BrowsingMenu {
    section: Option<Section>,
    query: String,
    confirm: Option<BrowserIntent>,
}

enum Section {
    History,
    Sites,
}

impl BrowsingMenu {
    pub(super) fn is_open(&self) -> bool {
        self.section.is_some()
    }

    pub(super) fn history(&mut self) {
        self.section = Some(Section::History);
    }

    pub(super) fn sites(&mut self) {
        self.section = Some(Section::Sites);
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        chrome: &BrowserChrome<'_>,
    ) -> Option<BrowserIntent> {
        if ui.button("‹ More").clicked() {
            *self = Self::default();
            return None;
        }
        if let Some(action) = &self.confirm {
            return self.confirmation(ui, action.clone());
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("Search")
                .desired_width(f32::INFINITY),
        );
        match self.section.as_ref()? {
            Section::History => self.visits(ui, chrome),
            Section::Sites => {
                let Some(sites) = &chrome.sites else {
                    ui.spinner();
                    return None;
                };
                self.site_list(ui, sites);
                None
            }
        }
    }

    fn confirmation(&mut self, ui: &mut egui::Ui, action: BrowserIntent) -> Option<BrowserIntent> {
        let label = match &action {
            BrowserIntent::ClearSite(name) => {
                ui.label(format!("Remove cookies, cache and storage for {name} across all worktrees? You may be signed out."));
                "Remove Website Data"
            }
            _ => {
                ui.label("Clear history and recently closed tabs across all worktrees? Favorites and website data will remain.");
                "Clear All History"
            }
        };
        if ui.button(label).clicked() {
            self.confirm = None;
            return Some(action);
        }
        if ui.button("Cancel").clicked() {
            self.confirm = None;
        }
        None
    }

    fn visits(&mut self, ui: &mut egui::Ui, chrome: &BrowserChrome<'_>) -> Option<BrowserIntent> {
        let visits = chrome.library.recent_visits(&self.query);
        ui.weak("All worktrees · Most recent first");
        let mut picked = None;
        if visits.is_empty() {
            ui.label("No visits");
        }
        egui::ScrollArea::vertical().max_height(240.0).show_rows(
            ui,
            38.0,
            visits.len(),
            |ui, range| {
                for visit in &visits[range] {
                    ui.horizontal(|ui| {
                        let label = format!("{}\n{}", visit.title, visit.url);
                        let row = ui
                            .add_sized(
                                [ui.available_width() - 38.0, 38.0],
                                egui::Button::new(label).truncate(),
                            )
                            .on_hover_text(&visit.url);
                        if row.clicked() || row.middle_clicked() {
                            let new_tab = row.middle_clicked() || ui.input(|i| i.modifiers.command);
                            picked = Some(if new_tab {
                                BrowserIntent::OpenInNewTab(visit.url.clone())
                            } else {
                                BrowserIntent::Open(visit.url.clone())
                            });
                            ui.close();
                        }
                        if ui
                            .button("×")
                            .on_hover_text("Remove from history")
                            .clicked()
                        {
                            picked = Some(BrowserIntent::ForgetVisit(visit.url.clone()));
                        }
                    });
                }
            },
        );
        if ui.button("Clear History…").clicked() {
            self.confirm = Some(BrowserIntent::ClearHistory);
        }
        picked
    }

    fn site_list(&mut self, ui: &mut egui::Ui, sites: &[String]) {
        ui.weak("Website data · All worktrees");
        let query = self.query.to_lowercase();
        let matches: Vec<_> = sites
            .iter()
            .filter(|site| site.to_lowercase().contains(&query))
            .collect();
        if matches.is_empty() {
            ui.label("No sites");
        }
        egui::ScrollArea::vertical().max_height(240.0).show_rows(
            ui,
            24.0,
            matches.len(),
            |ui, range| {
                for &site in &matches[range] {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [ui.available_width() - 84.0, 24.0],
                            egui::Label::new(site).truncate(),
                        )
                        .on_hover_text(site);
                        if ui.button("Remove…").clicked() {
                            self.confirm = Some(BrowserIntent::ClearSite(site.clone()));
                        }
                    });
                }
            },
        );
    }
}
