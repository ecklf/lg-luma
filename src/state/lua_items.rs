use super::{Direction, Effect, Overlay, Page, State, Target, WidgetPosition};
use luma_widget_runtime::{Item, Line};

/// Part of the press target, not just its presentation. A refresh can preserve
/// focus by ID without transferring an in-flight OK to a new action or row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaSelection {
    pub item: Item,
    pub actionable: bool,
    revision: String,
    position: WidgetPosition,
    row: usize,
    rows: usize,
}

impl LuaSelection {
    pub fn confirm(&self, widget: u32) -> Option<Target> {
        self.actionable
            .then(|| Target::LuaAction(widget, self.item.id.clone()))
    }
}

impl State {
    pub fn lua_details(&self, widget: u32) -> Vec<&Item> {
        self.lua_cards
            .get(&widget)
            .into_iter()
            .flat_map(|card| &card.rows)
            .filter_map(|line| match line {
                Line::Item(item) if item.detail.is_some() => Some(item),
                _ => None,
            })
            .collect()
    }

    pub fn lua_selection(&self, widget: u32, id: Option<&str>) -> Option<Box<LuaSelection>> {
        let installed = self.preferences.lua_widgets.get(&widget)?;
        let card = self.lua_cards.get(&widget)?;
        if !installed.enabled || card.revision != installed.revision {
            return None;
        }
        card.rows.iter().enumerate().find_map(|(row, line)| {
            let Line::Item(item) = line else { return None };
            if id.is_some_and(|id| id != item.id) {
                return None;
            }
            let actionable = card.action_ready()
                && item.action.as_ref().is_some_and(|key| {
                    installed.source.actions.contains_key(key) || card.actions.contains_key(key)
                });
            Some(Box::new(LuaSelection {
                item: item.clone(),
                actionable,
                revision: installed.revision.clone(),
                position: installed.position,
                row,
                rows: card.rows.len(),
            }))
        })
    }

    pub fn reconcile_lua_focus(&mut self) {
        if let (None, Target::LuaHistory(id, control)) = (&self.overlay, &self.focus) {
            use super::HistoryControl::{Bar, Period};
            self.focus = match self.history_page(*id) {
                None => self.first_content(),
                Some(page) if matches!(control, Bar(n) if !page.range().contains(n)) => {
                    Target::LuaHistory(*id, Period)
                }
                _ => return,
            };
            self.hover = None;
            self.dirty = true;
            return;
        }
        let (widget, selection, detail) = match (&self.overlay, &self.focus) {
            (Some(Overlay::LuaDetail { widget, selection }), _) => (*widget, selection, true),
            (None, Target::LuaItem(widget, selection)) => (*widget, selection, false),
            _ => return,
        };
        let current = self.lua_selection(widget, Some(&selection.item.id));
        let lost_pager = matches!(self.focus, Target::LuaPrevious | Target::LuaNext)
            && self.lua_details(widget).len() < 2;
        if current.as_ref() == Some(selection) && !lost_pager {
            return;
        }
        // Keep a detail readable while its feed refreshes, but never re-arm
        // Confirm automatically. A different reading requires opening it again.
        match current {
            Some(next)
                if detail && next.item == selection.item && next.revision == selection.revision =>
            {
                self.overlay = Some(Overlay::LuaDetail {
                    widget,
                    selection: next,
                });
                self.focus = Target::CloseDialog;
            }
            other => {
                self.overlay = None;
                self.panel_started = None;
                self.focus =
                    other.map_or_else(|| self.first_content(), |s| Target::LuaItem(widget, s));
            }
        }
        self.hover = None;
        self.dirty = true;
    }

    fn show_lua_detail(&mut self, widget: u32, selection: Box<LuaSelection>) {
        self.focus = selection.confirm(widget).unwrap_or(Target::CloseDialog);
        self.overlay = Some(Overlay::LuaDetail { widget, selection });
        self.hover = None;
        self.dirty = true;
    }

    pub(super) fn navigate_lua_detail(&mut self, direction: Direction) {
        let Some(Overlay::LuaDetail { widget, selection }) = &self.overlay else {
            return;
        };
        match direction {
            Direction::Left => self.focus = Target::CloseDialog,
            Direction::Right => {
                self.focus = selection.confirm(*widget).unwrap_or(Target::CloseDialog)
            }
            Direction::Up | Direction::Down => {
                let items = self.lua_details(*widget);
                if items.len() < 2 {
                    return;
                }
                let Some(index) = items.iter().position(|item| item.id == selection.item.id) else {
                    return;
                };
                let next = if matches!(direction, Direction::Up) {
                    (index + items.len() - 1) % items.len()
                } else {
                    (index + 1) % items.len()
                };
                if let Some(next) = self.lua_selection(*widget, Some(&items[next].id)) {
                    self.show_lua_detail(*widget, next);
                }
            }
        }
    }

    pub(super) fn activate_lua_item(&mut self) -> Vec<Effect> {
        if self.page != Page::Home
            || self.drawer_visibility > 0.
            || self
                .pressed
                .as_ref()
                .is_some_and(|held| held != &self.focus)
        {
            return vec![];
        }
        let (widget, selection, confirming) = match (&self.overlay, &self.focus) {
            (None, Target::LuaItem(widget, selection)) => (*widget, selection, false),
            (Some(Overlay::LuaDetail { widget, selection }), Target::LuaAction(owner, item))
                if widget == owner && &selection.item.id == item =>
            {
                (*widget, selection, true)
            }
            _ => return vec![],
        };
        let Some(selection) = self
            .lua_selection(widget, Some(&selection.item.id))
            .filter(|current| current == selection)
        else {
            self.reconcile_lua_focus();
            return vec![];
        };
        if !confirming && selection.item.detail.is_some() {
            self.show_lua_detail(widget, selection);
            self.pressed = None;
            self.animate_panel();
            return vec![];
        }
        if !selection.actionable {
            return vec![];
        }
        if confirming {
            self.back();
        }
        let effects = crate::widgets::action(self, widget, &selection.item.id);
        self.reconcile_lua_focus();
        effects
    }
}
