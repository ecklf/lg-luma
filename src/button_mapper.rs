//! Shared mapper menus, with independent TV and paired-device navigation.
//! Only the focused menu crosses the companion connection. Never serialize
//! the mapping store, editor requests, keyboard contents or private URL fields.
use crate::i18n::Language;
use luma_tv_helper::shortcut_setting::mapper::Reset;
use magic_mapper_runtime::editor::{DiscoveryPrompt, Model, Op, Reply, Request, Row};
use serde_json::{Value, json};

pub const MAPPER_BLOCKED: &str =
    "Another remote mapper is active. Check the remote shortcut settings.";
pub const SETUP_REQUIRED: &str = "Set up the mapper first.";

#[derive(Default)]
pub struct Session {
    pub model: Option<Model>,
    pending_reset: Option<Reset>,
    pub(crate) feedback: Option<(usize, usize)>,
    revision: u64,
}

pub struct Job {
    pub paired: bool,
    revision: u64,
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

    pub fn open(&mut self) {
        if self.model.as_ref().is_some_and(|m| m.busy) {
            return;
        }
        self.feedback = None;
        self.pending_reset = None;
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
            m.next.take()?
        };
        let startup = if confirming(m) {
            Some(m.status["startup"]["digest"].as_str()?.to_owned())
        } else {
            None
        };
        self.bump();
        Some(Job {
            paired,
            revision: self.revision,
            startup,
            reset,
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
        // The helper owns every key during capture. Let OK finish the capture
        // normally before offering the full list, including OK itself.
        let manual =
            discovered.as_deref() == Some("ok") && reply.as_ref().is_ok_and(|r| r["code"] == 28);
        let toggle = match &job.request {
            Request::Settings(patch) if model.panels.is_empty() => {
                patch.as_object().and_then(|p| p.keys().next()).cloned()
            }
            _ => None,
        };
        let mut undo = None;
        let mut undo_result = None;
        if let Request::Configure(edit) = &job.request
            && let Ok(result) = &reply
        {
            if edit.get("undoDigest").is_some() {
                undo_result = Some((edit["key"].clone(), result["stale"] == true));
            } else if silent
                && editing_app(model)
                && edit["previous"] != edit["binding"]
                && let Some(digest) = result["status"]["configDigest"].as_str()
            {
                undo = Some(
                    json!({"key":edit["key"],"binding":edit["previous"],"previous":edit["binding"],"undoDigest":digest}),
                );
            }
        }
        model.complete(job.request, reply);
        if stopped {
            model.panels.clear();
            model.select(1);
        }
        if recheck {
            self.open();
            return true;
        }
        if job.startup.is_some() {
            model.select(0);
        }
        adapt_root(model);
        if let Some(key) = toggle
            && let Some(i) = model.main.iter().position(
                |r| matches!(&r.op, Op::Request(Request::Settings(p)) if p.get(&key).is_some()),
            )
        {
            model.select(i);
        }
        if manual {
            choose_by_name(model);
        }
        if let Some((key, stale)) = undo_result {
            // Browsing another button changes the runtime's current source.
            let index = model
                .main
                .iter()
                .position(|row| matches!(&row.op, Op::Edit(id) if key == *id))
                .unwrap_or(1);
            model.select(index);
            if stale {
                model.toast = "mapperUndoChanged".into();
            }
        }
        if let Some(edit) = undo
            && matches!(model.main[model.focus].op, Op::Edit(_))
        {
            // Keep the inverse local. The runtime compares the entire saved
            // binding before applying it, including other gestures and rules.
            let mut receipt = row("Undo", Op::Request(Request::Configure(edit)));
            receipt.detail = model.main[model.focus].title.clone();
            model.main.insert(model.focus, receipt);
            model.select(model.focus + 1);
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
        self.bump();
        true
    }

    pub fn detail<'a>(&self, m: &'a Model, index: usize, language: Language) -> &'a str {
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
                return if reset_row(m, index) || m.toast == "mapperUndoChanged" {
                    language.t(&m.toast)
                } else {
                    &m.toast
                };
            }
        }
        if matches!(row.op, Op::Request(Request::Configure(_))) {
            return language.t("webSaved");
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
            let on = patch["block_mouse"] == true || patch["ir_input_enabled"] == false;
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
                    "disabled": false, "adjust": adjust, "group": group_start(m,i),
                    "press": press_row(m, i), "reset": reset_row(m, i)
                }));
            }
        }
        json!({
            "title": title, "hint": hint, "message": if field.is_some() { m.error.as_str() } else { "" },
            "listening": self.listening(),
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
    flatten_actions(model);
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
            panel.title = "Advanced".into();
            panel.hint.clear();
            panel.rows.retain(|row| {
                !matches!(
                    row.op,
                    Op::Close
                        | Op::ListButtons(false)
                        | Op::Pointer
                        | Op::Request(Request::Settings(_))
                )
            });
            panel
                .rows
                .sort_by_key(|r| matches!(r.op, Op::Request(Request::Stop)));
            for row in &mut panel.rows {
                match row.op {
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

// Only replace the category rows. The runtime keeps its private edit
// scope on this panel and checks app conditions when saving.
fn flatten_actions(model: &mut Model) {
    let Some(panel) = model.panels.last_mut() else {
        return;
    };
    let Some(common) = panel
        .rows
        .iter()
        .position(|row| matches!(&row.op, Op::Category(id) if id == "common"))
    else {
        return;
    };
    panel.hint.clear();
    panel.rows.splice(
        common..=common,
        [
            row("Open an app", Op::Choose("launch_app".into())),
            row("Copy another button", Op::Choose("press_button".into())),
            row("Disable button", Op::Choose("disabled".into())),
            row("Copy a button by name", Op::ListButtons(true)),
            row("Open an app with parameters", Op::Request(Request::Apps)),
        ],
    );
    if let Some(i) = panel
        .rows
        .iter()
        .position(|r| matches!(&r.op, Op::Category(id) if id == "picture"))
    {
        panel.rows.insert(
            i + 1,
            row("Play media from a URL", Op::Choose("play_media".into())),
        );
    }
}

fn arrange_presses(model: &mut Model, discovered: Option<&str>) {
    use magic_mapper_runtime::editor::describe;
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
    let split = ["short", "long", "double"]
        .iter()
        .any(|key| binding.get(key).is_some());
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

fn editing_app(m: &Model) -> bool {
    m.panels
        .iter()
        .rev()
        .nth(1)
        .is_some_and(|p| matches!(p.rows.get(p.focus).map(|r| &r.op), Some(Op::App(_))))
}

fn choose_by_name(m: &mut Model) {
    // Replace the editor opened for OK with the list, leaving OK mappable.
    m.back();
    if let Some(i) = m
        .main
        .iter()
        .position(|r| matches!(r.op, Op::ListButtons(false)))
    {
        m.select(i);
        m.activate();
        if let Some(i) = m
            .rows()
            .iter()
            .position(|r| matches!(r.op, Op::Pick("ok", false)))
        {
            m.select(i);
        }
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
    } else if m.installed()
        && m.running()
        && matches!(m.main[0].op, Op::Settings)
        && saved_rows(m).is_none()
    {
        // Append controls after the runtime's saved keys so its selection
        // after Configure still points at the button that changed.
        m.main[0].title = "Advanced".into();
        let settings = &m.status["settings"];
        let ir = settings["ir_input_enabled"] == true;
        let mut infrared = row(
            "IR remote input",
            Op::Request(Request::Settings(json!({"ir_input_enabled": !ir}))),
        );
        if ir && m.status["irInputDevice"].is_null() {
            infrared.detail = "No IR receiver detected".into();
        }
        m.main.extend([
            row(
                "Magic Remote pointer",
                Op::Request(Request::Settings(
                    json!({"block_mouse": settings["block_mouse"] != true}),
                )),
            ),
            infrared,
            row("Choose by name", Op::ListButtons(false)),
        ]);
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
        let app = m.panels.iter().rev().nth(1).is_some_and(
            |parent| matches!(&parent.rows[parent.focus].op, Op::Choose(id) if id == "launch_app"),
        ) && m.keyboard.is_none()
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

// The runtime pins two controls before the bindings. Luma appends three.
pub fn saved_rows(m: &Model) -> Option<std::ops::Range<usize>> {
    matches!(m.main.last().map(|r| &r.op), Some(Op::ListButtons(false)))
        .then(|| 2..m.main.len() - 3)
}

// Both interfaces display the same order. Only saved keys scroll on TV.
pub fn visible_rows(m: &Model) -> impl Iterator<Item = usize> {
    let mut controls = None;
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
    } else if let Some(saved) = saved_rows(m) {
        let start = saved.end;
        controls = Some([start, start + 1, 1, start + 2]);
        footer = Some(0);
        saved
    } else if m.installed() && m.status["lumaStartup"] == true {
        0..2
    } else {
        1..2
    };
    primary
        .into_iter()
        .chain(controls.into_iter().flatten())
        .chain(rows)
        .chain(footer)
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
            return (
                l.t("mapperPressButton").into(),
                format!("OK · {}", l.t("mapperManual")),
            );
        }
        let (title, hint) = d.copy();
        return (title.into(), hint.into());
    }
    if let Some((p, parents)) = m.panels.split_last() {
        let title = label(l, &p.title);
        let title = if p.eyebrow.is_empty() {
            title
        } else {
            format!("{} · {title}", p.eyebrow)
        };
        if !p.hint.is_empty() && press_row(m, 0) {
            return (title, format!("{} · {}", p.hint, l.t("mapperRegion")));
        }
        // The runtime repeats the selected category summary as its subtitle.
        // Leave distinct setup instructions and warnings untouched.
        let hint = parents
            .last()
            .and_then(|parent| parent.rows.get(parent.focus))
            .filter(|row| matches!(row.op, Op::Category(_)) && row.detail == p.hint)
            .map_or(p.hint.as_str(), |row| picker_detail(l, row));
        return (title, hint.to_owned());
    }
    if let Some(code) = m.status["conflict"].as_str() {
        let can_disable = !disabled(m, 0) && m.status["startup"]["restore"] != true;
        return conflict_heading(code, l, can_disable);
    }
    Default::default()
}

pub fn label(l: Language, s: &str) -> String {
    let key = match s {
        "Space" => "space",
        "Delete" => "delete",
        "Settings" => "settings",
        "Reset to defaults" => "resetWidgets",
        "Done" => "done",
        "Cancel" => "cancel",
        "Confirm" => "confirm",
        "Restore at startup" => "mapperRestore",
        "Disable Luma mapper" => return format!("Luma · {}", l.t("mapperDisable")),
        "Add button" => "mapperAdd",
        "Advanced" => "mapperAdvanced",
        "Choose by name" => "mapperManual",
        "Open an app" => "mapperOpen",
        "Open an app with parameters" => "mapperParameters",
        "Copy another button" => "mapperCopy",
        "Disable button" => "mapperDisableButton",
        "Set up mapper" => "mapperSetup",
        "Start mapper" => "mapperStart",
        "Check again" => "checkAgain",
        "Retry" => "retry",
        "Disable mapper" => "mapperDisable",
        "Disable at startup" => "mapperDisableStartup",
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
        Op::Request(Request::Configure(_)) => {
            return format!("{} · {}", language.t("webUndo"), row.detail);
        }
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
        self.state["settings"]["ir_input_enabled"] = json!(false);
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
                let key = edit["key"].as_str().ok_or("Missing button")?;
                if s["config"][key] != edit["previous"]
                    || edit
                        .get("undoDigest")
                        .is_some_and(|digest| digest != &s["configDigest"])
                {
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
