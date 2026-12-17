//! Shared mapper menus, with independent TV and paired-device navigation.
//! Only the focused menu crosses the companion connection. Never serialize
//! the mapping store, editor requests, keyboard contents or private URL fields.
use crate::i18n::Language;
use magic_mapper_runtime::editor::{Model, Op, Reply, Request, Row};
use serde_json::{Value, json};

pub const MAPPER_BLOCKED: &str =
    "Another remote mapper is active. Check the remote shortcut settings.";
pub const SETUP_REQUIRED: &str = "Set up the mapper first.";

#[derive(Default)]
pub struct Session {
    pub model: Option<Model>,
    pub(crate) feedback: Option<(usize, usize)>,
    revision: u64,
}

pub struct Job {
    pub paired: bool,
    revision: u64,
    pub request: Request,
}

impl Session {
    pub fn nested(&self) -> bool {
        self.model
            .as_ref()
            .is_some_and(|m| !m.panels.is_empty() || m.keyboard.is_some() || m.discovery.is_some())
    }

    pub fn shortcut_visible(&self) -> bool {
        !self.nested()
            && self
                .model
                .as_ref()
                .is_some_and(|m| m.installed() && m.running() && m.status["conflict"].is_null())
    }

    pub fn open(&mut self) {
        if self.model.as_ref().is_some_and(|m| m.busy) {
            return;
        }
        self.feedback = None;
        self.model = Some(Model::launcher());
        self.bump();
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn take(&mut self, paired: bool) -> Option<Job> {
        let request = self.model.as_mut()?.next.take()?;
        self.bump();
        Some(Job {
            paired,
            revision: self.revision,
            request,
        })
    }

    pub fn complete(&mut self, job: Job, reply: Reply) -> bool {
        if self.revision != job.revision {
            return false;
        }
        let Some(model) = &mut self.model else {
            return false;
        };
        // Preserve test results and warnings about edits made elsewhere.
        let silent = matches!(
            job.request,
            Request::Install | Request::Start | Request::Stop | Request::Settings(_)
        ) || matches!(job.request, Request::Configure(_))
            && reply.as_ref().is_ok_and(|r| r["stale"] != true);
        // The standalone editor exits after a backup. Keep Luma on the
        // originating row and accept a new import digest only after success.
        let backup = matches!(job.request, Request::Export | Request::Import(_));
        let imported = matches!(job.request, Request::Import(_))
            && reply.as_ref().is_ok_and(|r| r["stale"] != true);
        let panels = backup.then(|| std::mem::take(&mut model.panels));
        let discovered = if matches!(job.request, Request::Discover { target: false }) {
            reply
                .as_ref()
                .ok()
                .and_then(|r| r["button"].as_str())
                .map(str::to_owned)
        } else {
            None
        };
        let stopped = matches!(job.request, Request::Stop) && reply.is_ok();
        // Ownership can change between showing a row and activating it. A
        // rejected edit must refresh the gate, never retry the edit itself.
        let recheck = (stopped && !model.status["conflict"].is_null())
            || (!matches!(job.request, Request::Status)
                && matches!(
                    reply.as_ref().err().map(String::as_str),
                    Some(MAPPER_BLOCKED | SETUP_REQUIRED)
                ));
        model.complete(job.request, reply);
        if stopped {
            model.panels.clear();
            model.select(1);
        }
        if recheck {
            self.open();
            return true;
        }
        if !model.status["conflict"].is_null() {
            model.main[1] = Row {
                title: "Check again".into(),
                detail: String::new(),
                op: Op::Request(Request::Status),
            };
            if model.status["lumaStartup"] == true {
                model.main[0] = Row {
                    title: "Disable at startup".into(),
                    detail: String::new(),
                    op: Op::Request(Request::Stop),
                };
            }
        }
        if let Some(panels) = panels {
            model.panels = panels;
            if imported
                && let Some(digest) = model.status["configDigest"].as_str()
                && let Some(panel) = model.panels.last_mut()
            {
                for row in &mut panel.rows {
                    if let Op::Request(Request::Import(expected)) = &mut row.op {
                        *expected = digest.to_owned();
                    }
                }
            }
        }
        if silent {
            model.toast.clear();
        }
        self.feedback = None;
        adapt_panel(model, &mut self.feedback, discovered.as_deref());
        self.bump();
        true
    }

    pub fn detail<'a>(&self, m: &'a Model, index: usize, language: Language) -> &'a str {
        let row = &m.rows()[index];
        if m.busy && m.selection() == index {
            return "…";
        }
        // Keep feedback on the initiating row when focus moves elsewhere.
        if self.feedback == Some((m.panels.len(), index)) {
            if !m.error.is_empty() {
                return &m.error;
            }
            if !m.toast.is_empty() {
                return &m.toast;
            }
        }
        if row.detail.is_empty() && press_row(m, index) {
            return language.t("notSet");
        }
        if let Op::Request(Request::Settings(patch)) = &row.op
            && let Some(will_block) = patch["block_mouse"].as_bool()
        {
            return language.t(if will_block { "stateOn" } else { "stateOff" });
        }
        &row.detail
    }

    pub fn snapshot(&self, language: Language, inventory: &crate::model::Inventory) -> Value {
        let Some(m) = &self.model else {
            return Value::Null;
        };
        let (title, hint) = heading(m, language);
        let field = m.keyboard.as_ref().map(|k| {
            let multiline = matches!(k.field["type"].as_str(), Some("object" | "stringList"));
            let placeholder = if m.panels.last().is_some_and(|p| p.title == "Home Assistant")
                && k.field["name"] == "url"
            {
                "http://homeassistant.local:8123/api/webhook/"
            } else {
                ""
            };
            json!({"label": k.field["label"], "multiline": multiline, "placeholder": placeholder})
        });
        let mut rows = Vec::new();
        if field.is_none() && show_rows(m) {
            for i in visible_rows(m) {
                let row = &m.rows()[i];
                let adjust = adjustable(row);
                // Text values can contain webhook IDs, headers or request bodies.
                let detail = if matches!(row.op, Op::AddRule(_))
                    || matches!(row.op, Op::Field(_)) && !adjust
                {
                    ""
                } else {
                    self.detail(m, i, language)
                };
                rows.push(json!({
                    "title": row_title(language, inventory, row),
                    "detail": detail,
                    "adjust": adjust, "group": group_start(m,i),
                    "press": press_row(m, i)
                }));
            }
        }
        json!({
            "title": title, "hint": hint, "message": if field.is_some() { m.error.as_str() } else { "" },
            "root":!self.nested(), "shortcut": self.shortcut_visible(), "rows": rows, "field": field, "busy": m.busy, "revision": self.revision
        })
    }

    pub fn command(&mut self, command: &str) -> bool {
        if command == "buttons_open" {
            if self.model.is_some() {
                return false;
            }
            self.open();
            return true;
        }
        let Some((revision, op)) = parse(command) else {
            return false;
        };
        if revision != self.revision {
            return false;
        }
        let Some(m) = &mut self.model else {
            return false;
        };
        if m.busy {
            return false;
        }
        match op {
            "close" => m.exit = true,
            "back" => m.back(),
            _ if op.starts_with("text_") => {
                let Some(k) = &mut m.keyboard else {
                    return false;
                };
                k.value = op[5..].to_string();
                m.error = m.finish_input().err().unwrap_or_default();
            }
            _ => {
                let Some((kind, index)) = op.split_once('_') else {
                    return false;
                };
                let Ok(index) = index.parse::<usize>() else {
                    return false;
                };
                let Some(index) = visible_rows(m).nth(index) else {
                    return false;
                };
                if m.keyboard.is_some() || (kind != "pick" && !adjustable(&m.rows()[index])) {
                    return false;
                }
                m.select(index);
                match kind {
                    "pick" => m.activate(),
                    "prev" => m.move_focus(-1, 0),
                    "next" => m.move_focus(1, 0),
                    _ => return false,
                }
            }
        }
        adapt_panel(m, &mut self.feedback, None);
        if m.exit {
            self.model = None;
        }
        self.bump();
        true
    }
}

// Settings can be rebuilt after a helper reply as well as on activation.
// Adapt standalone controls before either interface indexes the shared rows.
pub fn adapt_panel(
    model: &mut Model,
    feedback: &mut Option<(usize, usize)>,
    discovered: Option<&str>,
) {
    if model.toast.is_empty() && model.error.is_empty() {
        *feedback = None;
    } else {
        feedback.get_or_insert((model.panels.len(), model.selection()));
    }
    arrange_presses(model, discovered);
    let Some(panel) = model.panels.last_mut() else {
        return;
    };
    if panel
        .rows
        .iter()
        .any(|r| matches!(r.op, Op::Request(Request::Export)))
    {
        panel.rows.retain(|row| !matches!(row.op, Op::Back));
    }
    if panel.eyebrow.eq_ignore_ascii_case("Magic Mapper") {
        panel.eyebrow.clear();
        if panel.title == "Settings" {
            panel.rows.retain(|row| !matches!(row.op, Op::Close));
            if model.status["lumaStartup"] == true
                && let Some(start) = panel
                    .rows
                    .iter()
                    .position(|row| matches!(row.op, Op::Request(Request::Start)))
            {
                panel.rows.insert(
                    start + 1,
                    Row {
                        title: "Disable at startup".into(),
                        detail: String::new(),
                        op: Op::Request(Request::Stop),
                    },
                );
            }
            for row in &mut panel.rows {
                if matches!(row.op, Op::Pointer) {
                    let blocked = model.status["settings"]["block_mouse"] == true;
                    row.op = Op::Request(Request::Settings(json!({"block_mouse": !blocked})));
                }
            }
            let focus = panel.focus;
            model.select(focus);
        }
    }
}

// Keep the runtime's edit scope and confirmation operations intact. New
// mappings start with categories and must keep their discovery prompts.
fn arrange_presses(model: &mut Model, discovered: Option<&str>) {
    use magic_mapper_runtime::editor::describe;
    let Some((panel, parents)) = model.panels.split_last_mut() else {
        return;
    };
    if !panel
        .rows
        .iter()
        .any(|row| matches!(row.op, Op::Gesture(1)))
        || !panel
            .rows
            .iter()
            .any(|row| matches!(row.op, Op::Categories | Op::ConfirmReplacement))
        || panel.hint.is_empty()
    {
        return;
    }
    let origin = parents
        .last()
        .map_or_else(|| model.main.get(model.focus), |p| p.rows.get(p.focus));
    let key = match (discovered, origin.map(|r| &r.op)) {
        (Some(key), _) => key,
        (_, Some(Op::Edit(key))) => key.as_str(),
        (_, Some(Op::Pick(key, false))) => *key,
        _ => return,
    };
    let binding = &model.status["config"][key];
    let split = ["short", "long", "double"]
        .iter()
        .any(|key| binding.get(key).is_some());
    panel.hint.clear();
    panel.rows.sort_by_key(|row| match row.op {
        Op::Categories | Op::ConfirmReplacement => 0,
        Op::Gesture(index) => index,
        Op::Rules => 3,
        _ => 4,
    });
    for row in &mut panel.rows {
        let action = match row.op {
            Op::Categories | Op::ConfirmReplacement => {
                row.title = "Single press".into();
                if split { &binding["short"] } else { binding }
            }
            Op::Gesture(1) => &binding["long"],
            Op::Gesture(2) => &binding["double"],
            Op::Restore if binding.get("long").is_some() || binding.get("double").is_some() => {
                row.op = Op::ConfirmRestore;
                row.detail.clear();
                continue;
            }
            _ => {
                row.detail.clear();
                continue;
            }
        };
        row.detail = if action.is_null() {
            String::new()
        } else {
            describe(action)
        };
    }
}

fn parse(action: &str) -> Option<(u64, &str)> {
    let (version, op) = action.strip_prefix("buttons_")?.split_once('_')?;
    let revision = version.parse().ok()?;
    let valid = matches!(op, "close" | "back")
        || op
            .strip_prefix("text_")
            .is_some_and(|s| s.len() <= 4096 && !s.contains('\0'))
        || op.split_once('_').is_some_and(|(verb, i)| {
            matches!(verb, "pick" | "next" | "prev") && i.parse::<u16>().is_ok()
        });
    valid.then_some((revision, op))
}

pub fn valid(action: &str) -> bool {
    action == "buttons_open" || parse(action).is_some()
}

// The runtime pins Settings and the primary action at indices 0 and 1.
// Keep those indices for navigation, but only expose usable rows on either device.
pub fn visible_rows(m: &Model) -> std::ops::Range<usize> {
    if !m.panels.is_empty() {
        0..m.rows().len()
    } else if !m.status["conflict"].is_null() {
        usize::from(m.status["lumaStartup"] != true)..2
    } else if !m.installed() {
        1..2
    } else if !m.running() {
        0..2
    } else {
        0..m.rows().len()
    }
}

fn conflict_hint(status: &str, language: Language) -> String {
    let app = match status {
        "native" => "Magic Mapper",
        "python" | "live-python" => "Magic Mapper (Python)",
        "inputhook" | "live-inputhook" => "LG Input Hook",
        "both" | "live-both" => "Magic Mapper (Python) + LG Input Hook",
        "paused" => return language.t("mapperSession").into(),
        _ => return language.t("mapperBlocked").into(),
    };
    if status.starts_with("live-") {
        return format!("{app} · {}", language.t("mapperSession"));
    }
    language.format(
        "mapperUninstall",
        &[("app", app), ("action", language.t("mapperSetup"))],
    )
}

pub fn heading(m: &Model, l: Language) -> (String, String) {
    if let Some(d) = &m.discovery {
        let (title, hint) = d.copy();
        return (title.into(), hint.into());
    }
    if let Some(p) = m.panels.last() {
        let title = label(l, &p.title);
        let title = if p.eyebrow.is_empty() {
            title
        } else {
            format!("{} · {title}", p.eyebrow)
        };
        return (title, p.hint.clone());
    }
    let hint = m.status["conflict"]
        .as_str()
        .map(|code| conflict_hint(code, l))
        .unwrap_or_default();
    (String::new(), hint)
}

pub fn label(l: Language, s: &str) -> String {
    let key = match s {
        "Space" => "space",
        "Delete" => "delete",
        "Settings" => "settings",
        "Done" => "done",
        "Cancel" => "cancel",
        "Add button" => "mapperAdd",
        "Set up mapper" => "mapperSetup",
        "Start mapper" => "mapperStart",
        "Check again" => "checkAgain",
        "Retry" => "retry",
        "Disable at startup" => "mapperPause",
        "App rules" => "mapperRules",
        "Long press" => "mapperLong",
        "Double press" => "mapperDouble",
        "Single press" => "mapperSingle",
        "Save action" => "mapperSave",
        "Test action" => "mapperTest",
        _ => return s.to_owned(),
    };
    l.t(key).to_owned()
}

pub fn show_rows(m: &Model) -> bool {
    !m.busy || (!m.status.is_null() && m.discovery.is_none())
}

pub fn row_title(language: Language, inventory: &crate::model::Inventory, row: &Row) -> String {
    let id = match &row.op {
        Op::AddRule(id) => id,
        Op::EditRule(_) => &row.title,
        _ => return label(language, &row.title),
    };
    let Some(app) = inventory.apps.iter().find(|app| &app.id == id) else {
        return row.title.clone();
    };
    if inventory
        .apps
        .iter()
        .any(|other| other.id != app.id && other.title == app.title)
    {
        // The TV truncates long titles on the right. Keep the same number
        // in the picker and saved rules, even if inventory order changes.
        let number = 1 + inventory
            .apps
            .iter()
            .filter(|other| other.title == app.title && other.id < app.id)
            .count();
        format!("{number} · {} ({})", app.title, app.id)
    } else {
        app.title.clone()
    }
}

fn press_row(model: &Model, index: usize) -> bool {
    index < 3 && matches!(model.rows().get(1).map(|row| &row.op), Some(Op::Gesture(1)))
}

pub fn group_start(model: &Model, index: usize) -> bool {
    if index == 0 {
        return false;
    }
    let rows = model.rows();
    match &rows[index].op {
        Op::Gesture(_) => matches!(rows[index - 1].op, Op::Category(_)),
        Op::Rules | Op::Save | Op::Backup | Op::PickApp => true,
        Op::Request(Request::Start | Request::Stop | Request::Logs) => !matches!(
            rows[index - 1].op,
            Op::Request(Request::Start | Request::Stop)
        ),
        Op::Edit(_) => index == 2,
        _ => false,
    }
}

fn adjustable(row: &Row) -> bool {
    matches!(row.op, Op::Field(f)
        if matches!(f["type"].as_str(), Some("integer" | "number" | "choice" | "boolean")))
}

// Right follows a chevron. Keep actions that write settings or run a test on OK.
pub fn chevron(row: &Row) -> bool {
    match &row.op {
        Op::Request(
            Request::Discover { target: false } | Request::Apps | Request::Logs | Request::Status,
        )
        | Op::Settings
        | Op::Backup
        | Op::HomeAssistant
        | Op::Edit(_)
        | Op::ListButtons(_)
        | Op::Pick(_, false)
        | Op::ConfirmRestore
        | Op::ConfirmReplacement
        | Op::Gesture(_)
        | Op::Rules
        | Op::PickApp
        | Op::EditRule(_)
        | Op::AddRule(_)
        | Op::Test
        | Op::Categories
        | Op::Category(_)
        | Op::App(_) => true,
        // Target discovery saves the next key immediately, including a navigation key.
        Op::Choose(id) => !matches!(id.as_str(), "disabled" | "press_button"),
        Op::Field(_) => !adjustable(row),
        _ => false,
    }
}

pub fn navigate(model: &mut Model, direction: crate::state::Direction) {
    use crate::state::Direction;
    let row = model.rows().get(model.selection());
    let editing = model.keyboard.is_some() || row.is_some_and(adjustable);
    match direction {
        Direction::Up if !editing && model.selection() == visible_rows(model).start => {}
        Direction::Down if !editing && model.selection() + 1 == visible_rows(model).end => {}
        Direction::Up => model.move_focus(0, -1),
        Direction::Down => model.move_focus(0, 1),
        Direction::Left if editing => model.move_focus(-1, 0),
        Direction::Right if editing => model.move_focus(1, 0),
        Direction::Left => model.back(),
        Direction::Right if row.is_some_and(chevron) => model.activate(),
        Direction::Right => {}
    }
}

// Desktop controls use volatile data. Never forward preview actions to a TV or a URL.
pub struct Preview {
    state: Value,
    backup: Option<Value>,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            state: json!({"config":{},"configDigest":"0","settings":{},"installed":false,"active":false}),
            backup: None,
        }
    }
}

impl Preview {
    // Desktop-only fixtures for native screenshots. The TV always queries its helper.
    pub fn desktop() -> Self {
        let mut preview = Self::default();
        match std::env::var("LUMA_TEST_MAPPER").as_deref() {
            Ok("inactive") => {
                preview.state["installed"] = json!(true);
                preview.state["lumaStartup"] = json!(true);
            }
            Ok(
                code @ ("native" | "python" | "inputhook" | "both" | "live-inputhook" | "blocked"),
            ) => {
                preview.state["conflict"] = json!(code);
            }
            _ => (),
        }
        preview
    }

    pub fn handle(&mut self, req: &Request) -> Reply {
        let s = &mut self.state;
        let mut reply = json!({"preview":true,"piccap":true});
        match req {
            Request::Status => (),
            Request::Install | Request::Start => {
                s["active"] = json!(true);
                s["installed"] = json!(true);
            }
            Request::Stop => {
                s["active"] = json!(false);
                s["installed"] = json!(false);
            }
            Request::Apps => {
                return Ok(
                    json!({"apps":[{"id":"com.ecklf.luma","title":"Luma","removable":true},{"id":"com.webos.app.browser","title":"Browser","removable":false}]}),
                );
            }
            Request::Discover { target } => {
                return Ok(if *target {
                    json!({"button":"green","code":399,"source":"bluetooth"})
                } else {
                    json!({"button":"red","code":398,"source":"bluetooth"})
                });
            }
            Request::Test(_) => return Ok(reply),
            Request::Settings(patch) => {
                for (key, value) in patch.as_object().ok_or("Invalid settings")? {
                    s["settings"][key] = value.clone();
                }
            }
            Request::Configure(edit) => {
                let key = edit["key"].as_str().ok_or("Missing button")?;
                if s["config"][key] != edit["previous"] {
                    reply["stale"] = json!(true);
                } else if edit["binding"].is_null() {
                    s["config"].as_object_mut().unwrap().remove(key);
                } else {
                    s["config"][key] = edit["binding"].clone();
                }
            }
            Request::Export => self.backup = Some(s["config"].clone()),
            Request::Import(expected) => {
                if s["configDigest"] != *expected {
                    reply["stale"] = json!(true);
                } else {
                    s["config"] = self.backup.clone().ok_or("No backup yet")?;
                }
            }
            Request::Logs => return Ok(json!({"log":"Desktop preview"})),
            Request::Uninstall => return Err("Unavailable".into()),
        }
        if matches!(req, Request::Configure(_) | Request::Import(_)) {
            s["configDigest"] = json!(s["config"].to_string());
        }
        reply["status"] = s.clone();
        Ok(reply)
    }
}
