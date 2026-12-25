//! A full-card, read-only calendar plot. All bars use the same scale, including
//! while inspecting a value. Hit regions include the entire column, even at zero.
use super::*;
use crate::state::{HistoryControl, HistoryPage};
use time::Month;

#[derive(Default, Clone, Copy)]
struct Amount {
    sum: Option<f64>,
    partial: bool,
}

impl Amount {
    fn add(&mut self, reading: Option<f64>) {
        if let Some(value) = reading {
            *self.sum.get_or_insert(0.) += value;
        } else {
            self.partial = true;
        }
    }

    fn label(self, unit: &str) -> String {
        match self.sum {
            None => format!("— {unit}"),
            Some(value) => format!("{}{value:.2} {unit}", if self.partial { "≥ " } else { "" }),
        }
    }

    fn summary(self, history: &luma_widget_runtime::History) -> String {
        let energy = self.label(&history.unit);
        let (Some(total), Some(price)) = (self.sum, &history.price) else {
            return energy;
        };
        // Apply one flat rate to the unrounded period total, not to each bar.
        let value = total * price.rate;
        let rounded = (value * 100.).round() / 100.;
        let money = match price.currency.as_str() {
            "EUR" => format!("€{rounded:.2}"),
            "USD" => format!("${rounded:.2}"),
            "GBP" => format!("£{rounded:.2}"),
            "JPY" => format!("¥{:.0}", value.round()),
            code => format!("{rounded:.2} {code}"),
        };
        let prefix = if self.partial { "≥ " } else { "" };
        format!("{energy} · {prefix}{money}")
    }
}

fn readings(page: &HistoryPage<'_>) -> ([Amount; 31], Amount) {
    let mut bars = [Amount::default(); 31];
    let mut total = Amount::default();
    if page.yearly {
        total.partial = *page.range().start() != 1;
        for month in page.year() {
            for &value in &month.days {
                bars[usize::from(month.month) - 1].add(value);
                total.add(value);
            }
        }
    } else {
        for (bar, &value) in bars.iter_mut().zip(&page.anchor.days) {
            bar.add(value);
            total.add(value);
        }
    }
    (bars, total)
}

fn footer(
    out: &mut Scene,
    assets: &Assets,
    state: &State,
    id: u32,
    cell: Rect,
    page: &HistoryPage<'_>,
) {
    use HistoryControl::*;
    let lang = state.preferences.language;
    let year = page.anchor.year;
    let month = Month::try_from(page.anchor.month).unwrap();
    let period = if page.yearly {
        year.to_string()
    } else if lang == Language::En {
        format!("{month} {year}")
    } else {
        format!("{} {year}", lang.short_month(month))
    };
    let top = cell.y + cell.h - 60.;
    let right = cell.x + cell.w - 20.;
    let middle = Rect::new(right - 250., top, 198., 44.);
    let current = if state.lua_cards[&id].failed {
        lang.t("lastReading")
    } else {
        &page.data.current
    };
    let width = middle.x - cell.x - 92.;
    let (label, style) = assets.fit_line(current, text(30., 600, -0.03), width, 15.);
    out.text(
        label,
        Rect::new(cell.x + 22., top + 4., width, 36.),
        style,
        WHITE,
        false,
    );
    for (control, rect) in [
        (Previous, Rect::new(middle.x - 52., top, 44., 44.)),
        (Period, middle),
        (Next, Rect::new(right - 44., top, 44., 44.)),
    ] {
        let target = Target::LuaHistory(id, control);
        let focused = state.focus == target && state.overlay.is_none();
        let enabled = control == Period || page.can_step(control == Next);
        let down = state.pressed.as_ref() == Some(&target);
        let fill = if focused {
            c(0xf5f7fa, if down { 0.74 } else { 0.98 })
        } else {
            c(0xffffff, 0.09)
        };
        let ink = c(
            if focused { 0x10161d } else { 0xffffff },
            if enabled { 1. } else { 0.36 },
        );
        out.shape(rect, 22., fill);
        if control == Period {
            let (label, style) =
                assets.fit_line(&period, text(20., 550, -0.015), rect.w - 20., 14.);
            out.text(
                label,
                Rect::new(rect.x, rect.y + 10., rect.w, 24.),
                style,
                ink,
                true,
            );
        } else {
            // Use the SVG's 24px grid and optically center the open shape
            // toward its tip. Keep the circular button and hit area fixed.
            let (icon, shift) = if control == Previous {
                ("chevron-left", -1.)
            } else {
                ("right", 1.)
            };
            let mut glyph = rect.inset(10.);
            glyph.x += shift;
            out.icon(assets, icon, glyph, ink);
        }
        out.control(target, rect, false);
    }
}

pub(super) fn paint(
    out: &mut Scene,
    assets: &Assets,
    state: &State,
    id: u32,
    cell: Rect,
    page: HistoryPage<'_>,
) {
    let lang = state.preferences.language;
    let accent = |opacity| widget_color(&page.data.color, opacity);
    let range = page.range();
    let selected = match state.focus {
        Target::LuaHistory(widget, HistoryControl::Bar(n))
            if widget == id && state.overlay.is_none() && range.contains(&n) =>
        {
            Some(n)
        }
        _ => None,
    };
    let month = Month::try_from(page.anchor.month).unwrap();
    let count = if page.yearly {
        12
    } else {
        month.length(page.anchor.year)
    };
    let (bars, total) = readings(&page);
    let title = if let Some(n) = selected {
        let date = if page.yearly {
            lang.short_month(Month::try_from(n).unwrap()).to_owned()
        } else {
            format!("{} {n}", lang.short_month(month))
        };
        format!(
            "{}   ·   {date}   {}",
            page.data.title,
            bars[usize::from(n - 1)].label(&page.data.unit)
        )
    } else {
        page.data.title.clone()
    };

    out.shape(cell, 22., c(0x0b121a, 0.53));
    out.border(cell, 22., 1., c(0xffffff, 0.1));
    let x = cell.x + 22.;
    let y = cell.y + 15.;
    let share = if page.data.price.is_some() {
        0.51
    } else {
        0.41
    };
    let width = cell.w * (1. - share) - 28.;
    let (title, style) = assets.fit_line(&title, text(21., 550, -0.015), width, 14.);
    out.text(title, Rect::new(x, y + 3., width, 26.), style, WHITE, false);
    let width = cell.w * share - 22.;
    let (sum, style) = assets.fit_line(
        &total.summary(page.data),
        text(26., 600, -0.025).right(),
        width,
        14.,
    );
    out.text(
        sum,
        Rect::new(cell.x + cell.w - width - 22., y, width, 32.),
        style,
        WHITE,
        false,
    );

    let plot = Rect::new(x + 48., cell.y + 64., cell.w - 94., cell.h - 174.);
    let bottom = plot.y + plot.h;
    let peak = bars.iter().filter_map(|b| b.sum).fold(0., f64::max);
    // Round both the peak and half-height tick to at most two decimals,
    // including very small or all-zero series.
    let ceiling = if peak == 0. {
        1.
    } else {
        let step = 10f64.powf(peak.log10().floor()).max(0.02);
        (peak / step).ceil() * step
    };
    for frac in [0., 0.5, 1.] {
        let y = bottom - plot.h * frac;
        let value = ceiling * f64::from(frac);
        let tick = format!("{value:.2}");
        let tick = tick.trim_end_matches('0').trim_end_matches('.');
        let (tick, style) = assets.fit_line(tick, text(15., 500, 0.).right(), 37., 11.);
        out.text(
            tick,
            Rect::new(x - 2., y - 9., 37., 18.),
            style,
            c(0xffffff, 0.64),
            false,
        );
        out.shape(Rect::new(plot.x, y, plot.w, 1.), 0., c(0xffffff, 0.16));
    }
    let pitch = plot.w / f32::from(count);
    let width = (pitch * 0.69).min(48.);
    for n in 1..=count {
        let center = plot.x + (f32::from(n) - 0.5) * pitch;
        let active = selected == Some(n);
        if range.contains(&n) {
            let hit = Rect::new(center - pitch / 2., plot.y - 6., pitch, plot.h + 34.);
            out.control(Target::LuaHistory(id, HistoryControl::Bar(n)), hit, false);
            if active {
                out.shape(hit, 6., c(0xffffff, 0.15));
            }
            if let Some(value) = bars[usize::from(n - 1)].sum {
                let h = if value == 0. {
                    2.
                } else {
                    (plot.h * (value / ceiling) as f32).max(4.)
                };
                let tint = if active {
                    WHITE
                } else {
                    accent(if selected.is_some() { 0.62 } else { 1. })
                };
                out.shape(
                    Rect::new(center - width / 2., bottom - h, width, h),
                    (width * 0.28).min(5.).min(h * 0.5),
                    tint,
                );
            } else {
                out.shape(
                    Rect::new(center - 2., bottom - 4., 4., 4.),
                    2.,
                    c(0xffffff, 0.45),
                );
            }
        }
        let (label, span) = if page.yearly {
            (
                lang.short_month(Month::try_from(n).unwrap()).to_owned(),
                pitch - 2.,
            )
        } else if n == 1 || n == count || (n % 5 == 0 && count - n > 2) {
            (n.to_string(), 28.)
        } else {
            continue;
        };
        let (label, style) = assets.fit_line(&label, text(15., 500, -0.01), span, 11.);
        out.text(
            label,
            Rect::new(center - span / 2., bottom + 7., span, 18.),
            style,
            c(0xffffff, if active { 1. } else { 0.72 }),
            true,
        );
    }
    footer(out, assets, state, id, cell, &page);
}
