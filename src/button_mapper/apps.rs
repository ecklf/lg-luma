use super::{Model, Op, Row, Session};

pub fn app_id(row: &Row) -> Option<&str> {
    match &row.op {
        Op::App(value) => value["id"].as_str(),
        Op::AddRule(id) => Some(id),
        Op::EditRule(_) => Some(&row.title),
        _ => None,
    }
}

// Keep each picker's original apps while a nested action is open. Rebuild
// through the editor so its rule and launch operations keep their own scope.
pub(super) struct Search {
    pub depth: usize,
    pub rule: bool,
    pub query: String,
    pub apps: serde_json::Value,
}

impl Session {
    pub fn trim_searches(&mut self) {
        let depth = self.model.as_ref().map_or(0, |m| m.panels.len());
        self.searches.retain(|search| search.depth <= depth);
    }

    fn search(&self) -> Option<&Search> {
        let depth = self.model.as_ref()?.panels.len();
        self.searches.last().filter(|s| s.depth == depth)
    }

    pub fn query(&self) -> &str {
        self.search().map_or("", |s| s.query.as_str())
    }

    pub fn has_results(&self) -> bool {
        self.model.as_ref().is_some_and(|m| {
            matches!(
                m.rows().first().map(|r| &r.op),
                Some(Op::App(_) | Op::AddRule(_))
            )
        })
    }

    pub fn picking_app(&self) -> bool {
        self.search().is_some()
            && (self.has_results() || self.model.as_ref().is_some_and(|m| m.rows().is_empty()))
    }

    pub fn filter_apps(&mut self, query: &str) {
        if !self.picking_app() {
            return;
        }
        let search = self.searches.last_mut().unwrap();
        search.query = query.to_owned();
        rebuild(self.model.as_mut().unwrap(), search);
    }

    pub fn has_pickers(&self) -> bool {
        self.model.is_some() && !self.searches.is_empty()
    }

    pub fn refresh_apps(&mut self, launch: &serde_json::Value, rules: &serde_json::Value) -> bool {
        let Some(m) = self.model.as_mut() else {
            return false;
        };
        if m.busy {
            return false;
        }
        let mut changed = false;
        for search in &mut self.searches {
            let apps = if search.rule { rules } else { launch };
            if &search.apps == apps {
                continue;
            }
            // Keep nested edits only while the same app is still selectable.
            let children = m.panels.split_off(search.depth);
            let selected = m
                .rows()
                .get(m.selection())
                .and_then(app_id)
                .map(str::to_owned);
            search.apps.clone_from(apps);
            rebuild(m, search);
            changed = true;
            if let Some(id) = selected
                && let Some(index) = m.rows().iter().position(|row| app_id(row) == Some(&id))
            {
                m.select(index);
                m.panels.extend(children);
            } else {
                m.keyboard = None;
                break;
            }
        }
        if !changed {
            return false;
        }
        // The companion keeps an unsent draft only while the field's revision
        // stays current. Losing its parent app clears the keyboard above.
        if m.keyboard.is_none() {
            self.bump();
        }
        self.trim_searches();
        true
    }
}

fn rebuild(m: &mut Model, search: &Search) {
    m.panels.truncate(search.depth - 1);
    m.complete(super::Request::Apps, Ok(search.apps.clone()));
    let panel = m.panels.last_mut().unwrap();
    if !matches!(panel.rows.first().map(|r| &r.op), Some(Op::Back)) {
        let needle = search.query.to_lowercase();
        panel.rows.retain(|row| {
            let title = app_id(row)
                .and_then(|id| search.apps["labels"][id].as_str())
                .unwrap_or(&row.title);
            title.to_lowercase().contains(&needle)
        });
    }
}

pub(super) fn hide_unavailable(model: &mut Model) {
    // Inside a category the runtime uses informational rows for actions
    // missing a capability. Other panels use them for logs and reset.
    if let Some((panel, parents)) = model.panels.split_last_mut()
        && let Some(parent) = parents.last()
        && matches!(
            parent.rows.get(parent.focus).map(|row| &row.op),
            Some(Op::Category(_))
        )
    {
        panel.rows.retain(|r| !matches!(r.op, Op::Info));
    }
}

pub(super) fn rule_count(model: &Model, discovered: Option<&str>) -> Option<usize> {
    let (_, parents) = model.panels.split_last()?;
    let mut origins = parents.iter().filter_map(|p| p.rows.get(p.focus));
    let key = origins
        .clone()
        .find_map(|r| match r.op {
            Op::Pick(key, false) => Some(key),
            _ => None,
        })
        .or_else(|| match &model.main.get(model.focus)?.op {
            Op::Edit(key) => Some(key.as_str()),
            _ => discovered,
        });
    let key = key?;
    let binding = &model.status["config"][key];
    let action = match origins.next_back().map(|r| &r.op) {
        Some(Op::Gesture(1)) => &binding["long"],
        Some(Op::Gesture(2)) => &binding["double"],
        _ => binding.get("short").unwrap_or(binding),
    };
    let actions = action
        .as_array()
        .map_or_else(|| std::slice::from_ref(action), Vec::as_slice);
    let count = actions
        .iter()
        .filter(|v| {
            v["appId"]
                .as_str()
                .is_some_and(|id| id != "!" && !id.is_empty())
        })
        .count();
    (count > 0).then_some(count)
}

// Build duplicate labels once per inventory snapshot. Number by
// ID, matching the native rows even when the inventory order changes.
pub fn labels(
    inventory: &crate::model::Inventory,
) -> std::collections::HashMap<&str, Option<String>> {
    let mut apps: Vec<_> = inventory.apps.iter().collect();
    apps.sort_unstable_by_key(|app| (&app.title, &app.id));
    let mut labels = std::collections::HashMap::with_capacity(apps.len());
    for group in apps.chunk_by(|a, b| a.title == b.title) {
        for (i, app) in group.iter().enumerate() {
            labels.insert(
                app.id.as_str(),
                (group.len() > 1).then(|| format!("{} · {} ({})", i + 1, app.title, app.id)),
            );
        }
    }
    labels
}
