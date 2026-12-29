//! Shared mapper menus, with independent TV and paired-device navigation.
//! Only the focused menu crosses the companion connection. Never serialize
//! the mapping store, editor requests, keyboard contents or private URL fields.
use crate::i18n::Language;
use luma_tv_helper::shortcut_setting::mapper::Reset;
use magic_mapper_runtime::editor::{DiscoveryPrompt, Model, Op, Reply, Request, Row, describe};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub const MAPPER_BLOCKED: &str =
    "Another remote mapper is active. Check the remote shortcut settings.";
pub const SETUP_REQUIRED: &str = "Set up the mapper first.";

mod apps;
pub use apps::{app_id, labels as picker_labels};

#[derive(Default)]
pub struct Session {
    pub model: Option<Model>,
    pending_reset: Option<Reset>,
    searches: Vec<apps::Search>,
    discovered: Option<String>,
    pub(crate) feedback: Option<(usize, usize)>,
    revision: u64,
    prefetch: Option<Instant>,
}

pub struct Job {
    pub paired: bool,
    pub prefetch: bool,
    pub(crate) revision: u64,
    pub request: Request,
    /// Confirmed startup file fingerprint. Never sent to the paired device.
    pub startup: Option<String>,
    pub reset: Option<Reset>,
}

impl Session {
    pub fn nested(&self) -> bool {
        self.model.as_ref().is_some_and(|m| {
            !m.panels.is_empty() || m.keyboard.is_some() || m.discovery.is_some() || confirming(m)
        })
    }

    pub fn private_editor(&self) -> bool {
        // Discovery clears its prompt while the helper arms the receiver. Keep that
        // interval private too, but not the initial status read on an empty page.
        self.nested()
            || self
                .model
                .as_ref()
                .is_some_and(|m| m.busy && !m.status.is_null())
    }

    pub fn listening(&self) -> bool {
        self.model
            .as_ref()
            .is_some_and(|m| matches!(m.discovery, Some(DiscoveryPrompt::Source)))
    }

    pub fn awaiting_preview_button(&self) -> bool {
        self.model
            .as_ref()
            .is_some_and(|m| matches!(m.next, Some(Request::Discover { .. })))
    }

    pub fn shortcut_visible(&self) -> bool {
        !self.nested()
            && self
                .model
                .as_ref()
                .is_some_and(|m| m.installed() && m.running() && m.status["conflict"].is_null())
    }

    pub fn leave(&mut self) {
        self.model = None;
        self.prefetch = None;
    }

    // One speculative read per visit. A failed read waits for Remote to open
    // instead of retrying every frame on unrelated settings pages.
    pub fn prepare(&mut self, remote: bool) -> bool {
        if remote {
            self.enter_remote();
        } else if self.prefetch.is_some() {
            return false;
        }
        if self.model.is_some() {
            return false;
        }
        self.open();
        if !remote {
            self.prefetch = Some(Instant::now());
        }
        true
    }

    pub fn discard_prefetch(&mut self) {
        if self.prefetch.is_some() {
            self.leave();
        }
    }

    pub fn enter_remote(&mut self) {
        // Discard old results before the first frame and before choosing focus.
        if self
            .prefetch
            .take()
            .is_some_and(|at| at.elapsed() > Duration::from_secs(10))
        {
            self.model = None;
        }
    }

    pub fn open(&mut self) {
        if self.model.as_ref().is_some_and(|m| m.busy) {
            return;
        }
        self.feedback = None;
        self.pending_reset = None;
        self.searches.clear();
        self.discovered = None;
        self.model = Some(Model::launcher());
        self.bump();
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn take(&mut self, paired: bool) -> Option<Job> {
        let m = self.model.as_mut()?;
        let reset = self.pending_reset.take();
        // The editor rebuilds Settings and restores its selected row on completion.
        // Only the separate, confirmed reset command goes to the helper.
        let request = if reset.is_some() {
            Request::Settings(Value::Null)
        } else {
            m.take_request()?
        };
        let startup = if confirming(m) {
            Some(m.status["startup"]["digest"].as_str()?.to_owned())
        } else {
            None
        };
        self.bump();
        Some(Job {
            paired,
            prefetch: self.prefetch.is_some()
                && matches!(request, Request::Status)
                && startup.is_none(),
            revision: self.revision,
            startup,
            reset,
            request,
        })
    }

    pub fn discovery_ready(&mut self, revision: u64, target: bool) {
        if self.revision == revision
            && let Some(m) = self.model.as_mut()
            && m.busy
        {
            m.discovery_ready(target);
        }
    }

    pub fn complete(&mut self, job: Job, reply: Reply) -> bool {
        if self.revision != job.revision {
            return false;
        }
        let Some(model) = &mut self.model else {
            return false;
        };
        if job.prefetch && !reply.as_ref().is_ok_and(|r| r["status"].is_object()) {
            self.model = None;
            return false;
        }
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
        if matches!(job.request, Request::Apps)
            && let Ok(apps) = &reply
        {
            self.searches.push(apps::Search {
                depth: model.panels.len() + 1,
                rule: matches!(
                    model.rows().get(model.selection()).map(|r| &r.op),
                    Some(Op::PickApp)
                ),
                query: String::new(),
                apps: apps.clone(),
            });
        }
        let stopped = matches!(job.request, Request::Stop) && reply.is_ok();
        // Ownership can change between showing a row and activating it. A
        // rejected edit must refresh the gate, never retry the edit itself.
        let recheck = (job.startup.is_some() && reply.is_ok())
            || (stopped && !model.status["conflict"].is_null())
            || (!matches!(job.request, Request::Status)
                && matches!(
                    reply.as_ref().err().map(String::as_str),
                    Some(MAPPER_BLOCKED | SETUP_REQUIRED)
                ));
        let reset_feedback = job.reset.is_some().then(|| {
            if reply.as_ref().is_ok_and(|r| r["stale"] == true) {
                "mapperResetChanged"
            } else {
                "done"
            }
        });
        let discovered = if matches!(job.request, Request::Discover { target: false }) {
            reply
                .as_ref()
                .ok()
                .and_then(|r| r["button"].as_str())
                .map(str::to_owned)
        } else {
            None
        };
        if discovered.is_some() {
            self.discovered.clone_from(&discovered);
        }
        // The helper owns every key during capture. Let OK finish the capture
        // normally before offering the full list, including OK itself.
        let manual =
            discovered.as_deref() == Some("ok") && reply.as_ref().is_ok_and(|r| r["code"] == 28);
        model.complete(job.request, reply);
        if stopped {
            model.panels.clear();
            model.select(1);
        }
        if recheck {
            self.leave();
            self.open();
            return true;
        }
        if job.startup.is_some() {
            model.select(0);
        }
        adapt_root(model);
        if manual {
            choose_by_name(model);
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
        if let Some(key) = reset_feedback.filter(|_| model.error.is_empty()) {
            model.toast = key.into();
        } else if silent {
            model.toast.clear();
        }
        self.feedback = None;
        adapt_panel(model, &mut self.feedback, discovered.as_deref());
        self.trim_searches();
        self.bump();
        true
    }

    pub fn detail(&self, m: &Model, index: usize, language: Language) -> String {
        let detail = self.raw_detail(m, index, language);
        let row = &m.rows()[index];
        if let Op::Edit(key) = &row.op
            && detail == row.detail
            && language != Language::En
        {
            // Read the gestures separately. Play/Pause and app names can contain slashes.
            let binding = &m.status["config"][key];
            let parts: Vec<_> = GESTURES
                .iter()
                .filter_map(|&(id, title)| {
                    let action = binding.get(id)?;
                    let summary = runtime_text(language, &describe(action));
                    Some(format!("{} · {summary}", language.t(title)))
                })
                .collect();
            if !parts.is_empty() {
                return parts.join(" / ");
            }
        }
        if matches!(m.rows()[index].op, Op::Rules)
            && !m.busy
            && m.error.is_empty()
            && let Some(count) = apps::rule_count(m, self.discovered.as_deref())
        {
            return count.to_string();
        }
        // Never translate entered text, URLs, JSON or other literal field values.
        if matches!(m.rows()[index].op, Op::Field(_))
            && !adjustable(&m.rows()[index])
            && !matches!(detail, "Select to enter text" | "Headers saved")
        {
            return detail.to_owned();
        }
        runtime_text(language, detail)
    }

    fn raw_detail<'a>(&self, m: &'a Model, index: usize, language: Language) -> &'a str {
        let row = &m.rows()[index];
        if m.busy && m.selection() == index {
            return language.t("pleaseWait");
        }
        // Keep feedback on the initiating row when focus moves elsewhere.
        if self.feedback == Some((m.panels.len(), index)) {
            if !m.error.is_empty() {
                return &m.error;
            }
            if !m.toast.is_empty() {
                return if reset_row(m, index) {
                    language.t(&m.toast)
                } else {
                    &m.toast
                };
            }
        }
        if matches!(m.rows().first().map(|r| &r.op), Some(Op::Choose(id)) if id == "launch_app") {
            return picker_detail(language, row);
        }
        if row.detail.is_empty() && press_row(m, index) {
            return language.t("notSet");
        }
        if let Op::Request(Request::Settings(patch)) = &row.op
            && row.detail.is_empty()
        {
            let on = patch["block_mouse"] == true;
            return language.t(if on { "stateOn" } else { "stateOff" });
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
            json!({"label": label(language, k.field["label"].as_str().unwrap_or_default()), "multiline": multiline, "placeholder": placeholder})
        });
        let mut rows = Vec::new();
        let labels = self.picking_app().then(|| picker_labels(inventory));
        if field.is_none() && show_rows(m) {
            for i in visible_rows(m) {
                let row = &m.rows()[i];
                let adjust = adjustable(row);
                // Text values can contain webhook IDs, headers or request bodies.
                let detail = if matches!(row.op, Op::AddRule(_) | Op::App(_))
                    || matches!(row.op, Op::Field(_)) && !adjust
                {
                    String::new()
                } else {
                    self.detail(m, i, language)
                };
                let id = app_id(row);
                let (title, icon) = if let Some(labels) = &labels {
                    let app = id.and_then(|id| labels.get(id));
                    (
                        app.and_then(Option::as_ref).unwrap_or(&row.title).clone(),
                        id.filter(|id| app.is_some() || *id == crate::platform::APP_ID),
                    )
                } else {
                    (
                        row_title(language, inventory, row),
                        id.filter(|id| inventory.apps.iter().any(|app| app.id == *id)),
                    )
                };
                rows.push(json!({
                    "appId": icon,
                    "title": title,
                    "detail": detail,
                    "disabled": false, "adjust": adjust, "group": group_start(m,i),
                    "press": press_row(m, i), "reset": reset_row(m, i)
                }));
            }
        }
        json!({
            "title": title, "hint": hint, "message": if field.is_some() { runtime_text(language, &m.error) } else { String::new() },
            "listening": self.listening(),
            "appPicker": self.picking_app(),
            "depth": m.panels.len(),
            "selected": visible_rows(m).position(|i| i == m.selection()),
            "root": !self.nested(), "shortcut": self.shortcut_visible(),
            "rows": rows, "field": field, "busy": m.busy, "revision": self.revision
        })
    }

    pub fn confirm_reset(&mut self, index: usize) -> bool {
        let Some(m) = self.model.as_mut() else {
            return false;
        };
        if m.busy || !reset_row(m, index) || !m.running() || !m.installed() {
            return false;
        }
        let Some(reset) = Reset::from_status(&m.status) else {
            return false;
        };
        m.select(index);
        m.error.clear();
        m.toast.clear();
        m.busy = true;
        self.pending_reset = Some(reset);
        self.bump();
        true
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
            "back" => back(m),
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
                if kind == "reset" {
                    return self.confirm_reset(index);
                }
                if reset_row(m, index)
                    || m.keyboard.is_some()
                    || (kind != "pick" && !adjustable(&m.rows()[index]))
                {
                    return false;
                }
                m.select(index);
                match kind {
                    "pick" => activate(m),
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
        self.trim_searches();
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
    apps::hide_unavailable(model);
    arrange_presses(model, discovered);
    group_actions(model);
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
            panel.title.clear();
            panel.hint.clear();
            panel
                .rows
                .retain(|row| !matches!(row.op, Op::Close | Op::ListButtons(false)));
            panel
                .rows
                .sort_by_key(|r| matches!(r.op, Op::Request(Request::Stop)));
            for row in &mut panel.rows {
                match row.op {
                    Op::Pointer => {
                        let blocked = model.status["settings"]["block_mouse"] == true;
                        row.op = Op::Request(Request::Settings(json!({"block_mouse": !blocked})));
                        row.detail.clear();
                    }
                    Op::Backup => row.detail.clear(),
                    Op::Request(Request::Stop) => row.title = "Disable mapper".into(),
                    _ => {}
                }
            }
            if let Some(backup) = panel.rows.iter().position(|r| matches!(r.op, Op::Backup)) {
                // Inert to the runtime: only explicit confirmation can enqueue a reset.
                panel
                    .rows
                    .insert(backup + 1, row("Reset to defaults", Op::Info));
            }
            let focus = panel.focus;
            model.select(focus);
        }
    }
}

// Keep the runtime's scoped action panel. Reuse its Basic submenu for
// actions that require extra setup or a button list.
fn group_actions(model: &mut Model) {
    let Some(panel) = model.panels.last_mut() else {
        return;
    };
    if matches!(panel.rows.first().map(|r| &r.op), Some(Op::Category(id)) if id == "common") {
        panel.hint.clear();
        let mut advanced = panel.rows.remove(0);
        advanced.title = "Advanced".into();
        advanced.detail.clear();
        let end = panel
            .rows
            .iter()
            .take_while(|r| matches!(r.op, Op::Category(_)))
            .count();
        panel.rows.insert(end, advanced);
        panel.rows.splice(
            0..0,
            [
                row("Open an app", Op::Choose("launch_app".into())),
                row("Copy another button", Op::Choose("press_button".into())),
                row("Disable button", Op::Choose("disabled".into())),
            ],
        );
    } else if panel
        .rows
        .iter()
        .any(|r| matches!(&r.op, Op::Choose(id) if id == "launch_app"))
        && panel
            .rows
            .iter()
            .any(|r| matches!(r.op, Op::ListButtons(true)))
    {
        panel.title = "Advanced".into();
        panel.hint.clear();
        panel.rows.retain(
            |r| !matches!(&r.op, Op::Choose(id) if id == "disabled" || id == "press_button"),
        );
        for item in &mut panel.rows {
            if matches!(&item.op, Op::Choose(id) if id == "launch_app") {
                *item = row("Open an app with parameters", Op::Request(Request::Apps));
            }
        }
    }
}

const GESTURES: [(&str, &str); 3] = [
    ("short", "mapperSingle"),
    ("long", "mapperLong"),
    ("double", "mapperDouble"),
];

fn arrange_presses(model: &mut Model, discovered: Option<&str>) {
    let Some((panel, parents)) = model.panels.split_last_mut() else {
        return;
    };
    if !panel
        .rows
        .iter()
        .any(|row| matches!(row.op, Op::Gesture(1)))
        || panel.eyebrow.is_empty()
    {
        return;
    }
    if matches!(panel.rows.first().map(|r| &r.op), Some(Op::Category(_))) {
        panel.rows.retain(|r| !matches!(r.op, Op::Category(_)));
        panel.rows.insert(0, row("Single press", Op::Categories));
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
    let split = GESTURES.iter().any(|&(key, _)| binding.get(key).is_some());
    panel.title = magic_mapper_runtime::editor::label(key);
    panel.hint = if discovered.is_some() {
        std::mem::take(&mut panel.eyebrow)
    } else {
        panel.eyebrow.clear();
        String::new()
    };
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
            matches!(verb, "pick" | "next" | "prev" | "reset") && i.parse::<u16>().is_ok()
        });
    valid.then_some((revision, op))
}

pub fn valid(action: &str) -> bool {
    action == "buttons_open" || parse(action).is_some()
}

fn row(title: &str, op: Op) -> Row {
    Row {
        title: title.into(),
        detail: String::new(),
        op,
    }
}

fn parent_row(m: &Model) -> Option<&Row> {
    let parent = m.panels.iter().rev().nth(1)?;
    parent.rows.get(parent.focus)
}

fn parameter_picker(m: &Model) -> bool {
    matches!(
        parent_row(m).map(|r| &r.op),
        Some(Op::Request(Request::Apps))
    )
}

fn choose_by_name(m: &mut Model) {
    // Replace the editor opened for OK with the list, leaving OK mappable.
    m.back();
    // Invoke the runtime's list operation from Map button so Back returns
    // there without a second, permanently visible entry.
    let index = m.focus;
    let original = std::mem::replace(&mut m.main[index].op, Op::ListButtons(false));
    m.activate();
    m.main[index].op = original;
    if let Some(i) = m
        .rows()
        .iter()
        .position(|r| matches!(r.op, Op::Pick("ok", false)))
    {
        m.select(i);
    }
}

fn adapt_root(m: &mut Model) {
    if !m.status["conflict"].is_null() {
        let action = &m.status["startup"];
        let title = if action["restore"] == true {
            "Restore at startup"
        } else {
            "Disable at startup"
        };
        m.main = vec![
            row(title, Op::Info),
            row("Check again", Op::Request(Request::Status)),
        ];
        if m.status["lumaStartup"] == true {
            m.main
                .push(row("Disable Luma mapper", Op::Request(Request::Stop)));
        }
        m.select(first_row(m));
    } else if m.installed() && !m.running() && m.status["lumaStartup"] == true {
        // An inactive mapper has no usable settings. Keep recovery available
        // without making the user start a failed mapper just to disable it.
        m.main = vec![
            row("Start mapper", Op::Request(Request::Start)),
            row("Disable mapper", Op::Request(Request::Stop)),
        ];
    }
}

fn startup_row(m: &Model, index: usize) -> bool {
    index == 0 && !m.status["conflict"].is_null() && !confirming(m)
}

fn confirming(m: &Model) -> bool {
    !m.status["conflict"].is_null() && matches!(m.main[0].op, Op::Back)
}

fn disabled(m: &Model, index: usize) -> bool {
    startup_row(m, index)
        && (m.status["conflict"] == "native" || !m.status["startup"]["digest"].is_string())
}

// A separate menu revision and explicit OK are required on both devices.
// Only the helper can choose the files. The paired page sends row indices.
pub fn activate(m: &mut Model) {
    if m.busy || disabled(m, m.selection()) {
        return;
    }
    if confirming(m) {
        if m.selection() == 0 {
            back(m);
        } else {
            m.busy = true;
            m.next = Some(Request::Status);
        }
    } else if startup_row(m, m.selection()) {
        m.error.clear();
        m.main = vec![row("Cancel", Op::Back), row("Confirm", Op::Info)];
        m.select(0);
    } else {
        // Only the quick picker skips the launch parameters and test screen.
        let app = matches!(parent_row(m).map(|r| &r.op), Some(Op::Choose(id)) if id == "launch_app")
            && m.keyboard.is_none()
            && matches!(m.rows().get(m.selection()).map(|r| &r.op), Some(Op::App(_)));
        m.activate();
        // Let the editor populate and validate the app fields in the current
        // gesture/rule scope. Keep its Save row for retry on a failed write.
        if app && let Some(i) = m.rows().iter().position(|r| matches!(r.op, Op::Save)) {
            m.select(i);
            m.activate();
        }
    }
}

pub fn back(m: &mut Model) {
    if confirming(m) {
        adapt_root(m);
        m.select(0);
    } else {
        m.back();
    }
}

// Both interfaces display the same order. Only saved keys scroll on TV.
pub fn visible_rows(m: &Model) -> impl Iterator<Item = usize> {
    let mut footer = None;
    let mut primary = None;
    let rows = if startup_row(m, 0) {
        // Keep the runtime's two pinned slots. Only show the next recovery
        // step, keeping restore and releasing Luma's own hook secondary.
        if disabled(m, 0) {
            1..m.main.len()
        } else if m.status["startup"]["restore"] == true {
            footer = Some(0);
            1..m.main.len()
        } else {
            primary = Some(0);
            // After a failed confirmation the user can refresh stale state.
            let start = if m.error.is_empty() { 2 } else { 1 };
            start..m.main.len()
        }
    } else if !m.panels.is_empty() || confirming(m) {
        0..m.rows().len()
    } else if m.installed() && m.running() {
        footer = Some(0);
        1..m.main.len()
    } else if m.installed() && m.status["lumaStartup"] == true {
        0..2
    } else {
        1..2
    };
    primary.into_iter().chain(rows).chain(footer)
}

pub fn first_row(m: &Model) -> usize {
    visible_rows(m).next().unwrap_or(0)
}

fn conflict_heading(status: &str, language: Language, can_disable: bool) -> (String, String) {
    let keys = match status {
        "native" => ("mapperInstalled", "mapperUninstall"),
        _ if can_disable => ("mapperStartupDetected", "mapperStartupHint"),
        "paused" | "live-python" | "live-inputhook" | "live-both" => {
            ("mapperRestartRequired", "mapperSession")
        }
        "python" | "inputhook" | "both" => {
            let app = match status {
                "python" => "Magic Mapper (Python)",
                "inputhook" => "LG Input Hook",
                _ => "Magic Mapper (Python) + LG Input Hook",
            };
            return (
                language.format("mapperDetected", &[("app", app)]),
                language.t("mapperUninstallCheck").into(),
            );
        }
        _ => ("mapperBlocked", "mapperUnchanged"),
    };
    (language.t(keys.0).into(), language.t(keys.1).into())
}

fn picker_detail(language: Language, row: &Row) -> &str {
    let key = match &row.op {
        Op::Category(id) => match id.as_str() {
            "picture" => "mapperPictureHelp",
            "automation" => "mapperAutomationHelp",
            "experimental" => "mapperExperimentalHelp",
            _ => return &row.detail,
        },
        Op::Rules => "mapperRulesHelp",
        _ => return &row.detail,
    };
    language.t(key)
}

pub fn discovery_hint(l: Language) -> String {
    format!(
        "OK · {}    {} · {}",
        l.t("mapperManual"),
        l.t("back"),
        l.t("cancel")
    )
}

pub fn heading(m: &Model, l: Language) -> (String, String) {
    if confirming(m) {
        let action = &m.status["startup"];
        let title = l.t(if action["restore"] == true {
            "mapperRestore"
        } else {
            "mapperDisableStartup"
        });
        let files = action["files"].as_str().unwrap_or_default();
        return (format!("{title} · {files}"), l.t("mapperRestart").into());
    }
    if let Some(d) = &m.discovery {
        if matches!(d, DiscoveryPrompt::Source) {
            return (l.t("mapperPressButton").into(), discovery_hint(l));
        }
        let (title, hint) = d.copy();
        return (label(l, title), runtime_text(l, hint));
    }
    if let Some(p) = m.panels.last() {
        let parent = parent_row(m);
        let apps = matches!(p.rows.first().map(|r| &r.op), Some(Op::App(_)));
        let parameters = apps && parameter_picker(m);
        let title = if parameters {
            l.t("mapperParameters").into()
        } else {
            label(l, &p.title)
        };
        let title = if p.eyebrow.is_empty() {
            title
        } else {
            let eyebrow = p
                .eyebrow
                .split(" · ")
                .map(|part| context_label(l, part))
                .collect::<Vec<_>>()
                .join(" · ");
            format!("{eyebrow} · {title}")
        };
        if !p.hint.is_empty() && press_row(m, 0) {
            let source = p
                .hint
                .split(" · ")
                .map(|part| context_label(l, part))
                .collect::<Vec<_>>()
                .join(" · ");
            return (title, format!("{source} · {}", l.t("mapperRegion")));
        }
        if apps && !parameters {
            return (title, l.t("mapperPickSave").into());
        }
        // The runtime repeats the selected category summary as its subtitle.
        // Leave distinct setup instructions and warnings untouched.
        let hint = parent
            .filter(|row| matches!(row.op, Op::Category(_)) && row.detail == p.hint)
            .map_or(p.hint.as_str(), |row| picker_detail(l, row));
        return (title, runtime_text(l, hint));
    }
    if let Some(code) = m.status["conflict"].as_str() {
        let can_disable = !disabled(m, 0) && m.status["startup"]["restore"] != true;
        return conflict_heading(code, l, can_disable);
    }
    Default::default()
}

// The editor uppercases the key and gesture before joining them.
fn context_label(l: Language, part: &str) -> String {
    if let Some(code) = part.strip_prefix("KEY ") {
        return l.uppercase(&l.format("mapperKey", &[("code", code)]));
    }
    let mut name = part.to_ascii_lowercase();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let translated = label(l, &name);
    if translated == name {
        part.to_owned()
    } else {
        l.uppercase(&translated)
    }
}

// The external editor supplies English copy rather than Luma message IDs.
// Translate only at display time: the editor uses the originals for navigation.
fn runtime_text(l: Language, s: &str) -> String {
    // Magic Mapper joins these labels before handing saved actions to both editors.
    // App rules can append a literal app ID, which must stay untouched.
    if let Some((kind @ ("Sound output" | "Luna"), detail)) = s.split_once(" · ") {
        let value = detail.split_once(" in ").map_or_else(
            || detail.strip_suffix(" (fallback)").unwrap_or(detail),
            |(v, _)| v,
        );
        if kind == "Sound output"
            || matches!(value, "Disable notifications" | "Enable notifications")
        {
            return format!(
                "{} · {}{}",
                mapper_dictionary_text(l, kind),
                mapper_dictionary_text(l, value),
                &detail[value.len()..]
            );
        }
    }
    if let Some(gesture) = s
        .strip_prefix("Remove this ")
        .and_then(|s| s.strip_suffix(" mapping"))
        && let Some((_, key)) = GESTURES
            .iter()
            .find(|(_, key)| Language::En.t(key).eq_ignore_ascii_case(gesture))
    {
        let value = if l == Language::En { gesture } else { l.t(key) };
        return l.format("mapperRemoveMapping", &[("gesture", value)]);
    }
    if let Some(app) = s.strip_prefix("Opens ") {
        return l.format("mapperOpens", &[("app", app)]);
    }
    if let Some(count) = s
        .strip_suffix(" custom actions")
        .filter(|n| n.parse::<usize>().is_ok())
    {
        return l.format("mapperCustomCount", &[("count", count)]);
    }
    if let Some(button) = s.strip_prefix("Acts like ") {
        return l.format("mapperActsLike", &[("button", &label(l, button))]);
    }
    if let Some(button) = s
        .strip_prefix("Often labeled ")
        .and_then(|s| s.strip_suffix(". Labels vary by remote and region."))
    {
        return l.format("mapperDetectedLabel", &[("button", &label(l, button))]);
    }
    if let Some(code) = s
        .strip_prefix("Key ")
        .filter(|code| code.parse::<u16>().is_ok())
    {
        return l.format("mapperKey", &[("code", code)]);
    }
    let key = match s {
        "Single press" => "mapperSingle",
        "Long press" => "mapperLong",
        "Double press" => "mapperDouble",
        "Change one action without replacing the others." => "mapperEditOne",
        "Disabled, default action blocked" => "mapperDisabledAction",
        "Replace custom rule?" => "mapperReplaceQuestion",
        "Saving a new action replaces all actions and app conditions for this press only." => {
            "mapperReplaceHint"
        }
        "Change action" => "mapperChangeAction",
        "Replace all actions" => "mapperReplaceAll",
        "Choose an app" => "mapperChooseApp",
        "Set an action while that app is open." => "mapperChooseAppHint",
        "Default action" => "mapperDefaultAction",
        "Every app" => "mapperEveryApp",
        "Remove rule" => "mapperRemoveRule",
        "Only this rule changes." => "mapperOnlyRule",
        "Keep the other actions." => "mapperKeepOthers",
        "Adding an app keeps the current action for other apps." => "mapperAddHint",
        "Actions marked “Every app” also run when an app rule matches." => "mapperEveryHint",
        "The default action runs when the current app is known and no earlier rule matches." => {
            "mapperDefaultHint"
        }
        "Without a matching app rule, the button keeps its usual behavior." => "mapperNoMatchHint",
        "Try it once without saving." => "mapperTryHint",
        "Run test?" => "mapperRunQuestion",
        "Run test" => "mapperRunTest",
        "This runs the action now. It can change TV settings or control other devices. Your mapping stays unchanged." => {
            "mapperRunHint"
        }
        "Test action sent" => "mapperTestSent",
        "Action validated in preview" => "mapperPreviewValid",
        "Restore default action" => "mapperRestoreAction",
        "Restore default action?" => "mapperRestoreActionQuestion",
        "This removes all actions and app conditions for this press only." => {
            "mapperRestoreActionHint"
        }
        "No button detected" => "mapperNoButton",
        "Reconnect your remote" => "mapperReconnect",
        "Another app is using the remote" => "mapperRemoteBusy",
        "Turn off the other mapper before trying again." => "mapperStopOther",
        "Try a different button" => "mapperUnsupported",
        "Choose a group. Back returns one level." => "mapperChooseGroup",
        "On" => "stateOn",
        "Off" => "stateOff",
        _ => return mapper_dictionary_text(l, s),
    };
    l.t(key).to_owned()
}

fn mapper_dictionary_text(l: Language, s: &str) -> String {
    match l {
        Language::Tr => turkish_runtime_text(s),
        Language::El => greek_runtime_text(s),
        _ => czech_runtime_text(l, s),
    }
}

fn turkish_runtime_text(s: &str) -> String {
    static TR: std::sync::LazyLock<std::collections::BTreeMap<&str, &str>> =
        std::sync::LazyLock::new(|| {
            serde_json::from_str(include_str!("../assets/mapper-tr.json"))
                .expect("Turkish mapper translations")
        });
    if let Some(text) = TR.get(s) {
        return (*text).into();
    }
    if let Some(rest) = s.strip_prefix("Labels vary by region. ") {
        return format!(
            "Tuş adları bölgeye göre değişir. {}",
            runtime_text(Language::Tr, rest)
        );
    }
    if let Some(app) = s.strip_prefix("Open ") {
        return format!("{app} uygulamasını aç");
    }
    if let Some(value) = s.strip_prefix("Set OLED light to ") {
        return format!("OLED ışığını {value} olarak ayarla");
    }
    if let Some(value) = s.strip_prefix("Decrease OLED light by ") {
        return format!("OLED ışığını {value} azalt");
    }
    if let Some(value) = s.strip_prefix("Increase OLED light by ") {
        return format!("OLED ışığını {value} artır");
    }
    if let Some(code) = s.strip_prefix("HDMI-CEC key ") {
        return format!("HDMI-CEC tuşu {code}");
    }
    s.into()
}

#[test]
fn bluetooth_audio_mapper_localizes_fields_choices_and_address_errors() {
    let id = "toggle_bluetooth_audio";
    let action = magic_mapper_core::catalog()["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == id)
        .unwrap();
    let invalid = magic_mapper_core::Action::parse(&json!({
        "function": id, "inputs": {"address": "bad"}
    }))
    .unwrap_err();
    for language in [Language::Cs, Language::Tr, Language::El] {
        let check = |text: &str| {
            let translated = runtime_text(language, text);
            assert!(!translated.is_empty());
            assert_ne!(translated, text, "{language:?}: {text}");
        };
        check(action["title"].as_str().unwrap());
        check(action["summary"].as_str().unwrap());
        for field in action["inputs"].as_array().unwrap() {
            let label = field["label"].as_str().unwrap();
            check(label);
            if field["name"] == "address" {
                check(&format!("Enter {label}."));
            }
            if let Some(options) = field["options"].as_array() {
                for option in options {
                    if option["value"] != "external_arc" {
                        check(option["label"].as_str().unwrap());
                    }
                }
            }
        }
        check(&invalid);
        assert!(runtime_text(language, &invalid).contains("aa:bb:cc:dd:ee:ff"));
    }
}

#[test]
fn saved_sound_and_notification_summaries_translate_without_changing_app_ids() {
    for language in [Language::Cs, Language::Tr, Language::El] {
        let sound = json!({"function":"set_sound_output","inputs":{"output":"external_optical"}});
        let expected = format!(
            "{} · {}",
            runtime_text(language, "Sound output"),
            runtime_text(language, "Optical")
        );
        assert_eq!(runtime_text(language, &describe(&sound)), expected);
        for (method, label) in [
            ("disable", "Disable notifications"),
            ("enable", "Enable notifications"),
        ] {
            let mut action = json!({"function":"luna_call","inputs":{
                "endpoint":format!("luna://com.webos.notification/{method}"),"payload":{}
            }});
            let expected = format!("Luna · {}", runtime_text(language, label));
            assert_eq!(runtime_text(language, &describe(&action)), expected);
            action["appId"] = json!("com.example.Optical");
            assert_eq!(
                runtime_text(language, &describe(&action)),
                format!("{expected} in com.example.Optical")
            );
        }
    }
}

#[test]
fn sound_output_and_notification_luna_calls_localize_for_all_dictionaries() {
    let actions = magic_mapper_core::catalog()["actions"].as_array().unwrap();
    let sound = actions
        .iter()
        .find(|a| a["id"] == "set_sound_output")
        .unwrap();
    let luna = actions.iter().find(|a| a["id"] == "luna_call").unwrap();
    for language in [Language::Cs, Language::Tr, Language::El] {
        let check = |text: &str| {
            let translated = runtime_text(language, text);
            assert!(!translated.is_empty());
            assert_ne!(translated, text, "{language:?}: {text}");
        };
        check(sound["title"].as_str().unwrap());
        check(sound["summary"].as_str().unwrap());
        for field in sound["inputs"].as_array().unwrap() {
            check(field["label"].as_str().unwrap());
            if let Some(options) = field["options"].as_array() {
                for option in options {
                    if option["value"] != "external_arc" {
                        check(option["label"].as_str().unwrap());
                    }
                }
            }
        }
        for option in luna["inputs"][0]["options"].as_array().unwrap() {
            if matches!(
                option["value"].as_str(),
                Some(
                    "luna://com.webos.notification/disable"
                        | "luna://com.webos.notification/enable"
                )
            ) {
                check(option["label"].as_str().unwrap());
            }
        }
    }
}

#[test]
fn turkish_mapper_preserves_app_names_and_capitalizes_dotted_i() {
    let tr = Language::Tr;
    assert_eq!(context_label(tr, "GREEN"), "YEŞİL");
    assert_eq!(runtime_text(tr, "Opens İzTV"), "İzTV uygulamasını açar");
    assert_eq!(
        runtime_text(tr, "Set OLED light to 45"),
        "OLED ışığını 45 olarak ayarla"
    );
    assert_eq!(label(tr, "Accessibility"), "Erişilebilirlik");
}

fn greek_runtime_text(s: &str) -> String {
    static EL: std::sync::LazyLock<std::collections::BTreeMap<&str, &str>> =
        std::sync::LazyLock::new(|| {
            serde_json::from_str(include_str!("../assets/mapper-el.json"))
                .expect("Greek mapper translations")
        });
    if let Some(text) = EL.get(s) {
        return (*text).into();
    }
    let el = Language::El;
    if let Some(rest) = s.strip_prefix("Labels vary by region. ") {
        return format!("{} {}", el.t("mapperRegion"), runtime_text(el, rest));
    }
    if let Some(app) = s.strip_prefix("Open ") {
        return format!("{} {app}", el.t("open"));
    }
    for (prefix, action) in [
        ("Set OLED light to ", "Set OLED light"),
        ("Decrease OLED light by ", "Decrease OLED light"),
        ("Increase OLED light by ", "Increase OLED light"),
    ] {
        if let Some(value) = s.strip_prefix(prefix)
            && let Some(translated) = EL.get(action)
        {
            return format!("{translated}: {value}");
        }
    }
    if let Some(code) = s.strip_prefix("HDMI-CEC key ") {
        return el.format("mapperKey", &[("code", &format!("HDMI-CEC {code}"))]);
    }
    s.into()
}

#[test]
fn greek_mapper_localizes_prefixes_and_keeps_app_names_and_values() {
    let el = Language::El;
    assert_eq!(
        context_label(el, "GREEN"),
        el.uppercase(el.t("shortcutGreen"))
    );
    assert_eq!(
        context_label(el, "KEY 401"),
        el.uppercase(&el.format("mapperKey", &[("code", "401")]))
    );
    assert_ne!(label(el, "Accessibility"), "Accessibility");
    for (prefix, value) in [
        ("Open ", "My TV+"),
        ("Set OLED light to ", "45"),
        ("Decrease OLED light by ", "10"),
        ("Increase OLED light by ", "20"),
        ("HDMI-CEC key ", "0x45"),
    ] {
        let translated = runtime_text(el, &format!("{prefix}{value}"));
        assert!(!translated.contains(prefix), "{translated}");
        assert!(translated.contains(value), "{translated}");
    }
    let region = runtime_text(el, "Labels vary by region. Open My TV+");
    assert!(!region.contains("Labels vary by region."));
    assert!(region.ends_with(&runtime_text(el, "Open My TV+")));
    assert_eq!(runtime_text(el, "My TV+"), "My TV+");
}

fn czech_runtime_text(l: Language, s: &str) -> String {
    if l != Language::Cs || s.is_empty() {
        return s.into();
    }
    static CS: std::sync::LazyLock<std::collections::BTreeMap<&str, &str>> =
        std::sync::LazyLock::new(|| {
            serde_json::from_str(include_str!("../assets/mapper-cs.json"))
                .expect("Czech mapper translations")
        });
    if let Some(text) = CS.get(s) {
        return (*text).into();
    }
    if let Some(rest) = s.strip_prefix("Labels vary by region. ") {
        return format!("Popisky se liší podle regionu. {}", runtime_text(l, rest));
    }
    for (prefix, translated) in [
        ("Open ", "Otevřít "),
        ("Set OLED light to ", "Nastavit jas OLED na "),
        ("Decrease OLED light by ", "Snížit jas OLED o "),
        ("Increase OLED light by ", "Zvýšit jas OLED o "),
        ("HDMI-CEC key ", "Tlačítko HDMI-CEC "),
    ] {
        if let Some(value) = s.strip_prefix(prefix) {
            return format!("{translated}{value}");
        }
    }
    s.into()
}

pub fn label(l: Language, s: &str) -> String {
    let key = match s {
        "Space" => "space",
        "Delete" => "delete",
        "Settings" => "settings",
        "Remote" => "webRemote",
        "Red" => "shortcutRed",
        "Green" => "shortcutGreen",
        "Yellow" => "shortcutYellow",
        "Blue" => "shortcutBlue",
        "Back" => "back",
        "Home" => "webHomeKey",
        "Up" => "webRemoteUp",
        "Down" => "webRemoteDown",
        "Left" => "webRemoteLeft",
        "Right" => "webRemoteRight",
        "Volume up" => "webRemoteVolumeUp",
        "Volume down" => "webRemoteVolumeDown",
        "Mute" => "webMute",
        "Inputs" => "inputs",
        "Previous" => "mapperPrevious",
        "Next" => "mapperNext",
        "Play" => "webRemotePlay",
        "Pause" => "webRemotePause",
        "Play/Pause" | "Play/pause" => {
            return format!("{}/{}", l.t("webRemotePlay"), l.t("webRemotePause"));
        }
        "Reset to defaults" => "resetWidgets",
        "Done" => "done",
        "Cancel" => "cancel",
        "Confirm" => "confirm",
        "Restore at startup" => "mapperRestore",
        "Disable Luma mapper" => return format!("Luma · {}", l.t("mapperDisable")),
        "Advanced" => "mapperAdvanced",
        "Open an app" => "mapperOpen",
        "Open an app with parameters" => "mapperParameters",
        "Copy another button" => "mapperCopy",
        "Copy a button by name" => "mapperCopyByName",
        "Disable button" => "mapperDisableButton",
        "Map Button" | "Map button" | "Add button" => "mapperAdd",
        "What should it do?" => "mapperActionQuestion",
        "Everyday actions" => "mapperBasic",
        "Picture & screen" => "mapperPicture",
        "Devices & automation" => "mapperAutomation",
        "Experimental" => "mapperExperimental",
        "Magic Remote pointer" => "mapperPointer",
        "Stop mapper" => "mapperStop",
        "View recent log" => "mapperLogs",
        "Choose a button" | "Choose a button by name" => "mapperByName",
        "Backup and restore" => "mapperBackup",
        "Set up mapper" => "mapperSetup",
        "Start mapper" => "mapperStart",
        "Check again" => "checkAgain",
        "Retry" => "retry",
        "Disable mapper" => "mapperDisable",
        "Disable at startup" => "mapperDisableStartup",
        "App rules" => "mapperRules",
        "Save action" => "mapperSave",
        "Test action" => "mapperTest",
        _ => return runtime_text(l, s),
    };
    l.t(key).to_owned()
}

pub fn show_rows(m: &Model) -> bool {
    !m.busy || (!m.status.is_null() && m.discovery.is_none())
}

pub fn row_title(language: Language, inventory: &crate::model::Inventory, row: &Row) -> String {
    let id = match &row.op {
        Op::App(value) => value["id"].as_str().unwrap_or_default(),
        Op::AddRule(id) => id.as_str(),
        Op::EditRule(_) if matches!(row.title.as_str(), "Default action" | "Every app") => {
            return label(language, &row.title);
        }
        Op::EditRule(_) => &row.title,
        _ => return label(language, &row.title),
    };
    let Some(app) = inventory.apps.iter().find(|app| app.id == id) else {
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

pub fn reset_row(model: &Model, index: usize) -> bool {
    index > 0
        && model.keyboard.is_none()
        && matches!(model.rows().get(index).map(|row| &row.op), Some(Op::Info))
        && matches!(model.rows()[index - 1].op, Op::Backup)
}

fn press_row(model: &Model, index: usize) -> bool {
    index < 3 && matches!(model.rows().get(1).map(|row| &row.op), Some(Op::Gesture(1)))
}

pub fn group_start(model: &Model, index: usize) -> bool {
    let rows = model.rows();
    if index == 0 {
        // Settings has runtime index zero but is displayed after the mapped buttons.
        return matches!(rows[0].op, Op::Settings);
    }
    match &rows[index].op {
        Op::Request(Request::Discover { target: false }) => true,
        Op::Category(id) => id == "picture",
        Op::Rules | Op::Save | Op::Backup | Op::PickApp => true,
        Op::Request(Request::Start | Request::Stop | Request::Logs) => !matches!(
            rows[index - 1].op,
            Op::Request(Request::Start | Request::Stop)
        ),
        _ => false,
    }
}

fn adjustable(row: &Row) -> bool {
    matches!(row.op, Op::Field(f)
        if matches!(f["type"].as_str(), Some("integer" | "number" | "choice" | "boolean")))
}

// Right follows a chevron. Keep actions that write settings or run a test on OK.
pub fn chevron(model: &Model, row: &Row) -> bool {
    match &row.op {
        Op::App(_) => parameter_picker(model),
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
        | Op::Category(_) => true,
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
        Direction::Up | Direction::Down if !editing => {
            let current = model.selection();
            let rows = visible_rows(model);
            let next = if matches!(direction, Direction::Up) {
                rows.take_while(|&i| i != current).last()
            } else {
                rows.skip_while(|&i| i != current).nth(1)
            };
            if let Some(index) = next {
                model.select(index);
            }
        }
        Direction::Up => model.move_focus(0, -1),
        Direction::Down => model.move_focus(0, 1),
        Direction::Left if editing => model.move_focus(-1, 0),
        Direction::Right if editing => model.move_focus(1, 0),
        Direction::Left => back(model),
        Direction::Right if row.is_some_and(|r| chevron(model, r)) => model.activate(),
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
            state: json!({"config":{},"configDigest":"0","settings":{"ir_input_enabled":true},"installed":false,"active":false}),
            backup: None,
        }
    }
}

impl Preview {
    // Desktop-only fixtures for native screenshots. The TV always queries its helper.
    pub fn desktop() -> Self {
        let mut preview = Self::default();
        preview.state["fresh"] = json!(true);
        match std::env::var("LUMA_TEST_MAPPER").as_deref() {
            Ok("inactive") => {
                preview.state["fresh"] = json!(false);
                preview.state["installed"] = json!(true);
                preview.state["lumaStartup"] = json!(true);
            }
            Ok(
                code @ ("native" | "python" | "inputhook" | "both" | "live-inputhook" | "blocked"),
            ) => {
                preview.state["conflict"] = json!(code);
                let files = match code {
                    "native" | "blocked" => "z-magic-mapper",
                    "inputhook" => "inputhook",
                    "python" => "start_magic_mapper",
                    "both" => "start_magic_mapper, inputhook",
                    _ => return preview,
                };
                preview.state["startup"] =
                    json!({"digest":"preview", "files":files, "restore":false});
            }
            _ => (),
        }
        preview
    }

    pub fn reset(&mut self, expected: &Reset) -> Reply {
        if self.state["active"] != true || self.state["installed"] != true {
            return Err(SETUP_REQUIRED.into());
        }
        if Reset::from_status(&self.state).as_ref() != Some(expected) {
            return Ok(json!({"stale":true,"status":self.state}));
        }
        self.state["config"] = json!({});
        self.state["configDigest"] = json!("{}");
        self.state["settings"]["block_mouse"] = json!(false);
        self.handle(&Request::Status)
    }

    pub fn change_startup(&mut self, digest: &str) -> Reply {
        if self.state["startup"]["digest"] != digest {
            return Err("Startup script changed".into());
        }
        let status = self.state["conflict"].clone();
        if status == "paused" {
            self.state["conflict"] = self.state["previous"].take();
            self.state["startup"]["restore"] = json!(false);
            self.state["startup"]["digest"] = json!("preview");
        } else {
            self.state["previous"] = status.clone();
            self.state["conflict"] = json!("paused");
            if matches!(status.as_str(), Some("native" | "blocked")) {
                self.state["startup"] = Value::Null;
            } else {
                self.state["startup"]["restore"] = json!(true);
                self.state["startup"]["digest"] = json!("restore-preview");
            }
        }
        Ok(json!({}))
    }

    pub fn handle(&mut self, req: &Request) -> Reply {
        let s = &mut self.state;
        let mut reply = json!({"preview":true,"piccap":true});
        match req {
            Request::Status => (),
            Request::Install | Request::Start => {
                if matches!(req, Request::Install)
                    && s["installed"] == false
                    && s["fresh"].take() == true
                {
                    use luma_tv_helper::shortcut_setting::switcher;
                    reply["firstSetup"] = json!(true);
                    s["config"] = switcher::Destination::Switcher
                        .change(&s["config"], switcher::DEFAULT)
                        .ok_or("Invalid shortcut")?;
                    s["configDigest"] = json!(s["config"].to_string());
                }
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
            // SDL and scripted presses complete discovery, never a fixed simulated key.
            Request::Discover { .. } => return Err("cancelled".into()),
            Request::Test(_) => return Ok(reply),
            Request::Settings(patch) => {
                for (key, value) in patch.as_object().ok_or("Invalid settings")? {
                    s["settings"][key] = value.clone();
                }
            }
            Request::Configure(edit) => {
                if let Some(dest) =
                    luma_tv_helper::shortcut_setting::switcher::Destination::edit(edit)
                {
                    let value = edit[dest.field()].as_str().ok_or("Invalid shortcut")?;
                    if edit["previous"] != dest.current(&s["config"]) {
                        reply["stale"] = json!(true);
                    } else if let Some(next) = dest.change(&s["config"], value) {
                        s["config"] = next;
                    } else {
                        reply["switcherConflict"] = json!(true);
                    }
                } else {
                    let key = edit["key"].as_str().ok_or("Missing button")?;
                    if s["config"][key] != edit["previous"] {
                        reply["stale"] = json!(true);
                    } else if edit["binding"].is_null() {
                        s["config"].as_object_mut().unwrap().remove(key);
                    } else {
                        s["config"][key] = edit["binding"].clone();
                    }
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
