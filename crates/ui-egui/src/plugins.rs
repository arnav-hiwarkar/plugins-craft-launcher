//! The Plugins page: the shared plugin manager over every installed Craft app. One suite store,
//! installed once and turned on per app. Desktop only: the web build has no plugin store.

use craft_ext_manager::ui::{self, Theme};
use craft_ext_manager::{Action, App, AppInfo, Backend, CatalogueError, Effect, Listing, Model, Plugin, Runner, Scope, Source, TextKind, Word};

use crate::i18n::{fmt, t};
use crate::model::AppEntry;
use crate::theme::Tokens;

/// The suite store for these apps, or an empty one when the suite folder can't be found.
fn plugins_backend(apps: &[AppInfo]) -> Box<dyn Backend + Send> {
    let apps = apps.iter().map(|a| App::new(&a.id, &a.name, &a.version)).collect();
    match craft_ext_manager::StoreBackend::open_default(apps) {
        Ok(store) => Box::new(store),
        Err(e) => {
            log::warn!("plugin store: {e}");
            Box::new(NoStore { reason: fmt(tl!("The plugin store could not be opened: {reason}"), &[("reason", &e.to_string())]) })
        }
    }
}

/// A suite whose folder could not be opened: nothing installed, and every call fails with the reason.
struct NoStore {
    reason: String,
}

impl Backend for NoStore {
    fn installed(&mut self) -> Result<Vec<Plugin>, String> {
        Err(self.reason.clone())
    }

    fn catalogue(&mut self) -> Result<Listing, CatalogueError> {
        Err(CatalogueError::Failed(self.reason.clone()))
    }

    fn install(&mut self, _source: Source) -> Result<String, String> {
        Err(self.reason.clone())
    }

    fn uninstall(&mut self, _id: &str) -> Result<(), String> {
        Err(self.reason.clone())
    }

    fn enable(&mut self, _id: &str, _app: &str, _grants: &[String], _full_access: bool) -> Result<(), String> {
        Err(self.reason.clone())
    }

    fn disable(&mut self, _id: &str, _app: &str) -> Result<(), String> {
        Err(self.reason.clone())
    }

    fn update(&mut self, _id: &str) -> Result<(), String> {
        Err(self.reason.clone())
    }

    fn rollback(&mut self, _id: &str) -> Result<(), String> {
        Err(self.reason.clone())
    }

    fn text(&mut self, _id: &str, _kind: TextKind) -> Option<String> {
        None
    }
}

/// The installed Craft apps, with the versions found, in the launcher's order.
pub(crate) fn suite_apps(entries: &[AppEntry]) -> Vec<AppInfo> {
    entries
        .iter()
        .filter_map(|e| {
            let installed = e.installed.as_ref()?;
            let version = installed.version.as_ref().map(ToString::to_string).unwrap_or_default();
            Some(AppInfo { id: e.app.id.to_string(), name: e.app.name.to_string(), version })
        })
        .collect()
}

fn theme(t: &Tokens) -> Theme {
    Theme {
        text: t.ink,
        muted: t.muted,
        accent: t.accent_ink,
        warn: t.warn,
        error: t.bad,
        official: t.accent_ink,
        verified: t.good,
        community: t.muted,
        local: t.faint,
    }
}

/// The manager over one set of installed apps and the thread running its jobs, or why that thread did not start.
struct Open {
    apps: Vec<AppInfo>,
    manager: Result<(Model, Runner), String>,
}

impl Open {
    fn new(apps: Vec<AppInfo>, ctx: egui::Context) -> Open {
        let manager = Runner::start(plugins_backend(&apps), move || ctx.request_repaint())
            .map(|runner| {
                let mut model = Model::new(Scope::Suite { apps: apps.clone() });
                runner.run(model.apply(Action::Refresh));
                (model, runner)
            })
            .map_err(|e| fmt(tl!("The plugin job could not start: {reason}"), &[("reason", &e)]));
        Open { apps, manager }
    }
}

pub(crate) struct PluginsTab {
    open: Option<Open>,
}

impl PluginsTab {
    pub(crate) fn new() -> PluginsTab {
        PluginsTab { open: None }
    }

    /// Draws the page for the apps that are installed now, and returns the message the launcher should toast, if any.
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, apps: Vec<AppInfo>, host: &mut dyn crate::Host) -> Option<String> {
        let ctx = ui.ctx().clone();
        if self.open.as_ref().is_some_and(|open| open.apps != apps) {
            self.open = None;
        }
        let open = self.open.get_or_insert_with(|| Open::new(apps, ctx.clone()));
        let tokens = Tokens::get(&ctx);
        let (model, runner) = match &mut open.manager {
            Ok(manager) => manager,
            Err(reason) => {
                ui.colored_label(tokens.bad, reason.as_str());
                return None;
            }
        };
        let words = |word: Word| word.english().to_string();
        let mut effects = runner.advance(model);
        effects.extend(ui::show(model, ui, &theme(&tokens), &words, &mut |_, _, _| {}));
        if effects.contains(&Effect::PickFile)
            && let Some(path) = host.pick_file("craftplugin")
        {
            effects.extend(model.apply(Action::InstallFile(path)));
        }
        let mut notice = None;
        for effect in runner.run(effects) {
            match effect {
                Effect::OpenSettings { plugin, .. } | Effect::RestartPlugin(plugin) => {
                    let app = model
                        .installed()
                        .iter()
                        .find(|p| p.card.id == plugin)
                        .and_then(|p| p.enabled.first())
                        .and_then(|e| open.apps.iter().find(|a| a.id == e.app))
                        .map_or_else(|| tl!("the app").to_string(), |a| a.name.clone());
                    notice = Some(fmt(tl!("Open {app} to change this plugin's settings"), &[("app", &app)]));
                }
                Effect::Notice(text) => notice = Some(t(&text).to_string()),
                Effect::Work(_) | Effect::PickFile => {}
            }
        }
        notice
    }
}
