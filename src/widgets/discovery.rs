use super::Installed;
use crate::{connections::digest, state::State};
use luma_tv_helper::widgets::{Script, valid_widget_name};
use serde::{Deserialize, Serialize};

/// Provenance is only a duplicate/update hint, never a permission grant.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub app: String,
    #[serde(alias = "file")]
    pub widget: String,
    pub hash: String,
}

impl Origin {
    pub fn matches(&self, code: &str) -> bool {
        luma_tv_helper::valid_app_id(&self.app)
            && valid_widget_name(&self.widget)
            && self.hash == digest(code)
    }
}

#[derive(Serialize, Clone)]
pub struct Candidate {
    pub title: String,
    pub origin: Origin,
    pub code: String,
    pub installed: bool,
    pub changed: bool,
}

impl Candidate {
    pub fn inspect(self) -> Option<Installed> {
        if self.installed {
            return None;
        }
        let source = luma_widget_runtime::Source {
            code: self.code,
            ..Default::default()
        };
        let widget = Installed {
            origin: Some(self.origin),
            revision: crate::companion::random_token().ok()?,
            manifest: source.inspect().ok()?,
            source,
            enabled: true,
            position: Default::default(),
        };
        widget.valid().then_some(widget)
    }
}

pub struct Inventory {
    apps: Vec<(String, String)>,
    origins: Vec<Origin>,
}

impl Inventory {
    pub fn snapshot(state: &State) -> Self {
        let mut apps: Vec<_> = state
            .inventory
            .apps
            .iter()
            .filter(|app| {
                !state.preferences.hidden.contains(&app.id)
                    && !crate::scroll_preview::is_placeholder(&app.id)
                    && !app.id.starts_with("luma.usb.")
                    && !app.id.starts_with(crate::model::CUSTOM_TILE_PREFIX)
                    && luma_tv_helper::valid_app_id(&app.id)
            })
            .take(512)
            .map(|app| (app.id.clone(), app.title.clone()))
            .collect();
        apps.sort_by_cached_key(|(_, title)| title.to_lowercase());
        Self {
            apps,
            origins: state
                .preferences
                .lua_widgets
                .values()
                .filter_map(|w| w.origin.clone())
                .collect(),
        }
    }

    pub fn scan(self) -> Vec<Candidate> {
        let ids = self
            .apps
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        self.candidates(crate::platform::scan_widgets(&ids))
    }

    fn candidates(&self, scripts: Vec<Script>) -> Vec<Candidate> {
        let mut remaining = 256 * 1024;
        scripts
            .into_iter()
            .take(64)
            .filter_map(|script| {
                let Script { app, widget, code } = script;
                let (_, title) = self.apps.iter().find(|(id, _)| *id == app)?;
                if !valid_widget_name(&widget) || code.len() > 32768 || code.len() > remaining {
                    return None;
                }
                remaining -= code.len();
                let origin = Origin {
                    app,
                    widget,
                    hash: digest(&code),
                };
                let installed = self.origins.contains(&origin);
                let changed = !installed
                    && self
                        .origins
                        .iter()
                        .any(|o| o.app == origin.app && o.widget == origin.widget);
                Some(Candidate {
                    title: title.clone(),
                    origin,
                    code,
                    installed,
                    changed,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::App,
        state::{Effect, Target},
        widgets::{Edit, edit},
    };

    fn scan(state: &State, code: &str) -> Vec<Candidate> {
        Inventory::snapshot(state).candidates(vec![Script {
            app: "org.clock".into(),
            widget: "time".into(),
            code: code.into(),
        }])
    }

    #[test]
    fn scan_respects_visibility_and_defers_inspection() {
        let mut state = State::new(Default::default());
        let code = "error('invalid')";
        assert!(scan(&state, code).is_empty());
        state.inventory.apps.push(App::new("org.clock", "Clock"));
        let entry = scan(&state, code).pop().unwrap();
        assert_eq!(entry.title, "Clock");
        assert!(entry.inspect().is_none());
        state.preferences.hidden.push("org.clock".into());
        assert!(scan(&state, code).is_empty());
    }

    #[test]
    fn placement_is_atomic_and_updates_get_fresh_slots_without_grants() {
        let mut state = State::new(Default::default());
        state.inventory.apps.push(App::new("org.clock", "Clock"));
        state.open(2);
        state.section = crate::state::WIDGETS_SECTION;
        let code = "return {name='Clock',size={2,1},render=function() return ui.text('OK') end}";
        let review = |s: &mut State| {
            s.focus = Target::WidgetAdd;
            s.activate();
            if let Some(crate::state::Overlay::WidgetCatalog { discovery, .. }) = &mut s.overlay {
                *discovery = true;
            }
            s.discovery.entries = scan(s, code);
            let widget = s.discovery.entries[0].clone().inspect().unwrap();
            s.discovery.review = Some((0, Box::new(widget)));
            s.focus = Target::ImportWidget;
            s.activate();
            assert_eq!(s.preview_span(crate::model::HomeWidget::Lua(0)), (2, 1));
            assert!(s.preferences.lua_widgets.is_empty());
        };
        review(&mut state);
        state.back();
        assert!(state.discovery.pending.is_none());
        assert!(state.preferences.lua_widgets.is_empty());
        review(&mut state);
        let Some(Effect::ImportWidget(widget)) = state.activate().pop() else {
            panic!("expected import")
        };
        let path = std::env::temp_dir().join(format!("widget-{}.json", widget.revision));
        let save = |s: &mut State, widget| {
            edit(
                s,
                Edit::Save {
                    previous: None,
                    widget,
                },
                &path,
            )
        };
        save(&mut state, widget.clone()).unwrap();
        state.preferences = crate::storage::load(&path).unwrap();
        assert!(scan(&state, code)[0].installed);
        assert!(save(&mut state, widget).is_err());
        state
            .preferences
            .lua_widgets
            .get_mut(&0)
            .unwrap()
            .source
            .url = "https://example.invalid".into();
        let updated = scan(&state, &format!("{code}\n-- v2")).pop().unwrap();
        assert!(updated.changed && !updated.installed);
        save(&mut state, Box::new(updated.inspect().unwrap())).unwrap();
        let saved = crate::storage::load(&path).unwrap();
        assert_eq!(saved.lua_widgets[&0].source.code, code);
        assert!(!saved.lua_widgets[&0].source.url.is_empty());
        assert!(saved.lua_widgets[&1].source.url.is_empty());
        state.inventory.apps.clear();
        assert!(scan(&state, code).is_empty());
        assert_eq!(saved.lua_widgets.len(), 2);
        std::fs::remove_file(path).unwrap();
    }
}
