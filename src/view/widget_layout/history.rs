//! A full-card, read-only calendar plot. Both styles use the same scale, including
//! while inspecting a value. Hit regions include the entire column, even at zero.
use super::*;
use crate::state::{HistoryControl, HistoryPage};
use luma_widget_runtime::{History, HistoryStyle};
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

    fn month(month: &luma_widget_runtime::HistoryMonth) -> Self {
        let mut amount = Self::default();
        if month.total.is_some() {
            amount.add(month.total);
        } else {
            for &value in &month.days {
                amount.add(value);
            }
        }
        amount
    }

    fn label(self, unit: &str) -> String {
        match self.sum {
            None => format!("— {unit}"),
            Some(value) => format!("{}{value:.2} {unit}", if self.partial { "≥ " } else { "" }),
        }
    }

    fn estimate(self, history: &History) -> Option<String> {
        let (total, price) = (self.sum?, history.price.as_ref()?);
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
        Some(format!("{prefix}{money}"))
    }
}

fn readings(page: &HistoryPage<'_>) -> ([Amount; 31], Amount) {
    let mut bars = [Amount::default(); 31];
    let mut total = Amount::default();
    if page.yearly {
        total.partial = *page.range().start() != 1;
        for month in page.year() {
            let bar = Amount::month(month);
            bars[usize::from(month.month) - 1] = bar;
            total.add(bar.sum);
            total.partial |= bar.partial;
        }
    } else {
        total = Amount::month(page.anchor);
        for (bar, &value) in bars.iter_mut().zip(&page.anchor.days) {
            bar.add(value);
        }
    }
    (bars, total)
}

// Right-align the pair as a unit. Measure the actual price rather than
// reserving a fixed currency column that leaves a gap on short amounts.
fn header(
    out: &mut Scene,
    assets: &Assets,
    cell: Rect,
    title: &str,
    total: Amount,
    history: &History,
) {
    let x = cell.x + 26.;
    let y = cell.y + 35.;
    let mut right = cell.x + cell.w - 27.;
    let mut width = cell.w * 0.56 - 26.;
    if let Some(amount) = total.estimate(history) {
        let (amount, style) =
            assets.fit_line(&amount, text(25., 500, -0.022).right(), width * 0.45, 14.);
        let span = assets.width(&amount, style).ceil() + 1.;
        out.text(
            amount,
            Rect::new(right - span, y - style.size * 0.6, span, style.size * 1.25),
            style,
            c(0xffffff, 0.85),
            false,
        );
        const GAP: f32 = 10.;
        out.shape(
            Rect::new(right - span - GAP, y - 11., 1., 22.),
            0.5,
            c(0xffffff, 0.32),
        );
        right -= span + 2. * GAP + 1.;
        width -= span + 2. * GAP + 1.;
    }
    let (energy, style) = assets.fit_line(
        &total.label(&history.unit),
        text(28., 600, -0.022).right(),
        width,
        14.,
    );
    let span = assets.width(&energy, style).ceil() + 1.;
    out.text(
        energy,
        Rect::new(right - span, y - style.size * 0.6, span, style.size * 1.25),
        style,
        WHITE,
        false,
    );
    let available = right - span - x - 16.;
    let (title, style) = assets.fit_line(title, text(22., 550, -0.022), available, 14.);
    out.text(
        title,
        Rect::new(x, y - style.size * 0.6, available, style.size * 1.25),
        style,
        WHITE,
        false,
    );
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
    let top = cell.y + cell.h - 62.;
    let right = cell.x + cell.w - 22.;
    let group = Rect::new(right - 271., top, 271., 44.);
    let failed = state.lua_cards[&id].failed;
    let current = if failed {
        lang.t("lastReading")
    } else {
        &page.data.current
    };
    let width = group.x - cell.x - 42.;
    let (label, style) = assets.fit_line(current, text(34., 600, -0.035), width, 15.);
    let used = assets.width(&label, style);
    let x = cell.x + 26.;
    out.text(
        label,
        Rect::new(x, top + 22. - style.size * 0.6, width, 44.),
        style,
        WHITE,
        false,
    );
    let now = lang.t("historyNow");
    let hint = text(17.5, 500, -0.008);
    if !failed && current != "–" && used + 14. + assets.width(now, hint) < width {
        out.text(
            now,
            Rect::new(x + used + 14., top + 15., width - used - 14., 23.),
            hint,
            c(0xffffff, 0.7),
            false,
        );
    }
    out.shadow(group, 22., 7., 3., 0.09);
    out.draw.push(Draw::RoundedGradient(
        group,
        22.,
        c(0xffffff, 0.165),
        c(0xffffff, 0.099),
    ));
    out.border(group, 22., 0.85, c(0xffffff, 0.245));
    for x in [group.x + 44., right - 45.] {
        out.shape(Rect::new(x, top + 12., 1., 20.), 0., c(0xffffff, 0.24));
    }
    for (control, rect) in [
        (Previous, Rect::new(group.x, top, 44., 44.)),
        (Period, Rect::new(group.x + 44., top, group.w - 88., 44.)),
        (Next, Rect::new(right - 44., top, 44., 44.)),
    ] {
        let target = Target::LuaHistory(id, control);
        let focused = state.focus == target && state.overlay.is_none();
        let enabled = control == Period || page.can_step(control == Next);
        let down = state.pressed.as_ref() == Some(&target);
        if focused {
            out.shape(
                rect.inset(1.5),
                20.5,
                c(0xf5f7fa, if down { 0.74 } else { 0.99 }),
            );
        }
        let ink = c(
            if focused { 0x10161d } else { 0xffffff },
            if enabled { 1. } else { 0.36 },
        );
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

// Preserve calendar positions. Missing dates break the path rather than
// connecting two measurements across an interval we know nothing about.
fn curve_plot(
    out: &mut Scene,
    bars: &[Amount],
    plot: Rect,
    ceiling: f64,
    color: Color,
    selected: Option<u8>,
) {
    let pitch = plot.w / bars.len() as f32;
    let center = |i: usize| plot.x + (i as f32 + 0.5) * pitch;
    let y = |v: f32| plot.y + (1. - v) * plot.h;
    let mut start = 0;
    while start < bars.len() {
        if bars[start].sum.is_none() {
            start += 1;
            continue;
        }
        let samples: Vec<_> = bars[start..]
            .iter()
            .map_while(|b| b.sum)
            .map(|v| (v / ceiling) as f32)
            .collect();
        let end = start + samples.len();
        if let [value] = samples.as_slice() {
            out.shape(
                Rect::new(center(start) - 3., y(*value) - 3., 6., 6.),
                3.,
                color,
            );
        } else {
            let span = center(end - 1) - center(start);
            out.draw.push(Draw::Curve(
                Rect::new(center(start), plot.y, span, plot.h),
                samples,
                color,
            ));
        }
        start = end;
    }
    let marker = selected
        .map(|n| usize::from(n - 1))
        .or_else(|| bars.iter().rposition(|b| b.sum.is_some()));
    if let Some(i) = marker
        && let Some(value) = bars[i].sum
    {
        let x = center(i);
        let y = y((value / ceiling) as f32);
        out.shape(
            Rect::new(x - 0.5, plot.y, 1., plot.h),
            0.,
            c(0xffffff, 0.35),
        );
        out.shape(Rect::new(x - 9., y - 9., 18., 18.), 9., c(0xffffff, 0.21));
        out.shape(
            Rect::new(x - 5.5, y - 5.5, 11., 11.),
            5.5,
            if selected.is_some() { WHITE } else { color },
        );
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

    out.glass(cell, 31.);
    out.shape(cell.inset(1.), 30., c(0x0c2040, 0.19));
    out.draw.push(Draw::RoundedGradient(
        cell.inset(1.),
        30.,
        c(0xecf7ff, 0.066),
        c(0x0a1432, 0.13),
    ));
    out.border(cell, 31., 1., c(0xffffff, 0.145));
    header(out, assets, cell, &title, total, page.data);
    let plot = Rect::new(cell.x + 24., cell.y + 72., cell.w - 77., cell.h - 174.);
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
        let (tick, style) = assets.fit_line(tick, text(15., 500, 0.), 37., 11.);
        out.text(
            tick,
            Rect::new(plot.x + plot.w + 10., y - 9., 37., 18.),
            style,
            c(0xffffff, 0.64),
            false,
        );
        if frac == 0. {
            out.shape(Rect::new(plot.x, y, plot.w, 1.), 0., c(0xffffff, 0.22));
        } else {
            for j in 0..(plot.w as usize / 9) {
                out.shape(
                    Rect::new(plot.x + j as f32 * 9., y, 4., 1.),
                    0.5,
                    c(0xffffff, 0.23),
                );
            }
        }
    }
    let pitch = plot.w / f32::from(count);
    let width = (pitch * 0.61).min(48.);
    let curve = page.data.style == HistoryStyle::Curve;
    if curve {
        curve_plot(
            out,
            &bars[..usize::from(count)],
            plot,
            ceiling,
            accent(1.),
            selected,
        );
    }
    for n in 1..=count {
        let center = plot.x + (f32::from(n) - 0.5) * pitch;
        let active = selected == Some(n);
        if range.contains(&n) {
            let hit = Rect::new(center - pitch / 2., plot.y - 6., pitch, plot.h + 34.);
            out.control(Target::LuaHistory(id, HistoryControl::Bar(n)), hit, false);
            if active && (!curve || bars[usize::from(n - 1)].sum.is_none()) {
                out.shape(hit, 10., c(0xffffff, 0.15));
            }
            if let Some(value) = bars[usize::from(n - 1)].sum {
                if !curve {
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
                    let mut base = tint;
                    base[3] *= 0.79;
                    out.draw.push(Draw::RoundedGradient(
                        Rect::new(center - width / 2., bottom - h, width, h),
                        (width * 0.25).min(8.).min(h * 0.5),
                        tint,
                        base,
                    ));
                }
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
