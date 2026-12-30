use super::{
    HOME_GRID_CELLS, HomeWidget, Overlay, State, Subpage, Target, WIDGET_PAGE, WidgetPosition,
};
use crate::widgets::{
    Installed,
    discovery::{Candidate, Inventory},
};
use std::sync::mpsc;

enum Result {
    List(Vec<Candidate>),
    Review(usize, Option<Box<Installed>>),
}

#[derive(Default)]
pub struct Discovery {
    job: Option<mpsc::Receiver<Result>>,
    pub entries: Vec<Candidate>,
    pub review: Option<(usize, Box<Installed>)>,
    pub pending: Option<(HomeWidget, Box<Installed>)>,
}

impl Discovery {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn start(&mut self, work: impl FnOnce() -> Result + Send + 'static) {
        let (send, recv) = mpsc::channel();
        self.job = Some(recv);
        let _ = std::thread::Builder::new()
            .name("widget-scan".into())
            .spawn(move || {
                let _ = send.send(work());
            });
    }
}

impl State {
    pub fn scanning_widgets(&self) -> bool {
        matches!(
            self.overlay,
            Some(Overlay::WidgetCatalog {
                discovery: true,
                ..
            })
        )
    }

    pub fn catalog_choices(&self, shortcuts: bool) -> Vec<Target> {
        if !self.scanning_widgets() {
            return self.widget_choices(shortcuts);
        }
        if self.discovery.busy() || self.discovery.entries.is_empty() {
            return vec![Target::CloseDialog];
        }
        if self.discovery.review.is_some() {
            return vec![Target::ImportWidget, Target::CloseDialog];
        }
        (0..self.discovery.entries.len())
            .map(Target::AppWidget)
            .collect()
    }

    pub(super) fn scan_widgets(&mut self) {
        let Some(Overlay::WidgetCatalog {
            discovery,
            offset,
            shortcuts: false,
            ..
        }) = &mut self.overlay
        else {
            return;
        };
        *discovery = true;
        *offset = 0;
        self.focus = Target::CloseDialog;
        let inventory = Inventory::snapshot(self);
        self.discovery = Discovery::default();
        self.discovery.start(move || Result::List(inventory.scan()));
    }

    pub(super) fn inspect_widget(&mut self, index: usize) {
        if !self.scanning_widgets() || self.discovery.busy() {
            return;
        }
        let Some(entry) = self
            .discovery
            .entries
            .get(index)
            .filter(|e| !e.installed)
            .cloned()
        else {
            return;
        };
        self.focus = Target::CloseDialog;
        self.discovery
            .start(move || Result::Review(index, entry.inspect().map(Box::new)));
    }

    pub(super) fn poll_widget_scan(&mut self) {
        if self
            .discovery
            .pending
            .as_ref()
            .is_some_and(|(kind, _)| self.subpage != Some(Subpage::WidgetPosition(*kind)))
        {
            self.discovery.pending = None;
        }
        let Some(job) = &self.discovery.job else {
            return;
        };
        let result = job.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return;
        }
        self.discovery.job = None;
        if !self.scanning_widgets() {
            return;
        }
        match result {
            Ok(Result::List(entries)) => {
                if !entries.is_empty() {
                    self.focus = Target::AppWidget(0)
                }
                self.discovery.entries = entries;
            }
            Ok(Result::Review(index, Some(widget))) => {
                self.discovery.review = Some((index, widget));
                self.focus = Target::ImportWidget;
            }
            other => {
                if let Ok(Result::Review(index, None)) = other {
                    self.focus = Target::AppWidget(index)
                }
                self.notify(self.preferences.language.t("widgetScanError"));
            }
        }
        self.hover = None;
        self.pressed = None;
        self.dirty = true;
    }

    pub(super) fn back_from_scan(&mut self, cell: usize, restore: Target, offset: usize) {
        let (discovery, offset) = if let Some((index, _)) = self.discovery.review.take() {
            self.focus = Target::AppWidget(index);
            (true, offset)
        } else {
            self.discovery = Discovery::default();
            self.focus = Target::ScanWidgets;
            let index = self
                .widget_choices(false)
                .iter()
                .position(|t| t == &self.focus)
                .unwrap_or(0);
            (false, index / WIDGET_PAGE * WIDGET_PAGE)
        };
        self.overlay = Some(Overlay::WidgetCatalog {
            cell,
            restore,
            offset,
            shortcuts: false,
            discovery,
        });
        self.hover = None;
        self.pressed = None;
    }

    pub(super) fn place_import(&mut self) {
        let Some(Overlay::WidgetCatalog {
            discovery: true,
            cell,
            ..
        }) = self.overlay
        else {
            return;
        };
        let Some(id) = self.preferences.lua_widgets.free_slot() else {
            return;
        };
        let Some((_, widget)) = self.discovery.review.take() else {
            return;
        };
        let kind = HomeWidget::Lua(id);
        self.discovery = Discovery {
            pending: Some((kind, widget)),
            ..Default::default()
        };
        self.overlay = None;
        self.subpage = Some(Subpage::WidgetPosition(kind));
        let first = std::iter::once(cell)
            .chain(0..HOME_GRID_CELLS)
            .filter_map(WidgetPosition::from_cell)
            .find(|p| self.can_place_preview(kind, *p))
            .map_or(cell, WidgetPosition::cell);
        self.widget_position_cell = first;
        self.focus = Target::Choice(first);
        self.panel_started = None;
        self.scroll = 0.;
    }

    pub fn preview_span(&self, kind: HomeWidget) -> (u8, u8) {
        if let Some((id, draft)) = &self.discovery.pending
            && *id == kind
        {
            return (draft.manifest.width, draft.manifest.height);
        }
        self.preferences.widget_span(kind)
    }

    pub(super) fn can_place_preview(&self, kind: HomeWidget, position: WidgetPosition) -> bool {
        self.preferences
            .can_place_span(kind, position, self.preview_span(kind))
    }
}
