//! Browsing is local to one installation. Explicit changes to the displayed
//! period can request native Solar detail, never a script action or feed URL.
use super::{Control, Direction, Page, State, Target};
use luma_widget_runtime::{History, HistoryMonth, Line};
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryControl {
    Previous,
    Period,
    Next,
    Bar(u8), // calendar day or month, starting at one
}

#[derive(Default, Clone, Copy)]
pub struct HistoryCursor {
    // None follows the newest month. Keep an absolute date when a rolling
    // window drops its oldest month, not an index into the old snapshot.
    month: Option<(i32, u8)>,
    yearly: bool,
}

pub struct HistoryPage<'a> {
    pub data: &'a History,
    pub anchor: &'a HistoryMonth,
    pub yearly: bool,
}

impl HistoryPage<'_> {
    pub fn range(&self) -> RangeInclusive<u8> {
        if !self.yearly {
            return 1..=self.anchor.days.len() as u8;
        }
        let mut months = self.year().map(|m| m.month);
        let start = months.next().unwrap();
        start..=months.next_back().unwrap_or(start)
    }

    pub fn year(&self) -> impl DoubleEndedIterator<Item = &HistoryMonth> {
        self.data
            .months
            .iter()
            .filter(|m| m.year == self.anchor.year)
    }

    fn shift(&self, forward: bool) -> Option<(i32, u8)> {
        let months = &self.data.months;
        let first = months.first()?;
        let last = months.last()?;
        let (year, month) = (self.anchor.year, self.anchor.month);
        let target = match (self.yearly, forward) {
            (true, true) if year < last.year => (year + 1, month),
            (true, false) if year > first.year => (year - 1, month),
            (true, _) => return None,
            (false, true) if month == 12 => (year + 1, 1),
            (false, false) if month == 1 => (year - 1, 12),
            (false, true) => (year, month + 1),
            (false, false) => (year, month - 1),
        };
        let target = target.clamp((first.year, first.month), (last.year, last.month));
        (target != (year, month)).then_some(target)
    }

    /// The period a script should load, unless it is the newest month it always shows.
    pub fn browsed(&self) -> Option<(i32, u8, bool)> {
        let newest = self.data.months.last()?;
        let (year, month) = (self.anchor.year, self.anchor.month);
        (self.yearly || (year, month) != (newest.year, newest.month)).then_some((
            year,
            month,
            self.yearly,
        ))
    }

    pub fn can_step(&self, forward: bool) -> bool {
        self.shift(forward).is_some()
    }
}

impl State {
    pub fn history_page(&self, id: u32) -> Option<HistoryPage<'_>> {
        let widget = self.preferences.lua_widgets.get(&id)?;
        let card = self.lua_cards.get(&id)?;
        if !widget.enabled || widget.revision != card.revision {
            return None;
        }
        let [Line::History(data)] = card.rows.as_slice() else {
            return None;
        };
        let date = card.history.month.unwrap_or((i32::MAX, 12));
        let anchor = data
            .months
            .iter()
            .rev()
            .find(|m| (m.year, m.month) <= date)
            .or_else(|| data.months.first())?;
        Some(HistoryPage {
            data,
            anchor,
            yearly: card.history.yearly,
        })
    }

    pub(super) fn activate_history(&mut self, id: u32, control: HistoryControl) {
        use HistoryControl::*;
        if self.page != Page::Home
            || self.overlay.is_some()
            || self.drawer_visibility > 0.
            || self
                .pressed
                .as_ref()
                .is_some_and(|held| *held != self.focus)
        {
            return;
        }
        let Some(page) = self.history_page(id) else {
            return;
        };
        let mut cursor = self.lua_cards[&id].history;
        match control {
            Previous | Next => {
                let Some(target) = page.shift(control == Next) else {
                    return;
                };
                let newest = page.data.months.last().unwrap();
                cursor.month = (target != (newest.year, newest.month)).then_some(target);
            }
            Period => cursor.yearly = !cursor.yearly,
            Bar(month) if page.yearly && page.range().contains(&month) => {
                cursor.month = Some((page.anchor.year, month));
                cursor.yearly = false;
                self.focus = Target::LuaHistory(id, Period);
                self.hover = None;
            }
            Bar(_) => return,
        }
        self.lua_cards.get_mut(&id).unwrap().history = cursor;
        if self.preferences.lua_widgets[&id].solar() {
            self.solar.browse(id);
        }
    }

    // Logical directions here; the scene and input adapter mirror together.
    // Returning false at the edge hands navigation back to the Home grid.
    pub(super) fn navigate_history(&mut self, direction: Direction, controls: &[Control]) -> bool {
        use HistoryControl::*;
        let Target::LuaHistory(id, control) = self.focus else {
            return false;
        };
        let Some(page) = self.history_page(id) else {
            return false;
        };
        let next = match (control, direction) {
            (Bar(_), Direction::Down) => Period,
            (Bar(_), Direction::Up) => return false,
            (Bar(n), Direction::Left) => Bar(n.saturating_sub(1).max(*page.range().start())),
            (Bar(n), Direction::Right) => Bar((n + 1).min(*page.range().end())),
            (_, Direction::Up) => Bar(if page.yearly {
                page.anchor.month
            } else {
                *page.range().end()
            }),
            (Previous, Direction::Right) | (Next, Direction::Left) => Period,
            (Period, Direction::Left) => Previous,
            (Period, Direction::Right) => Next,
            _ => return false,
        };
        self.focus(Target::LuaHistory(id, next), controls);
        true
    }
}
