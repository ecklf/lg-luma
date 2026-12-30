//! Read-only illustrations: navigation belongs to the guide, not the features it shows.
use super::{Assets, Draw, Language, Rect, Scene, State, Target, TextStyle, WHITE, c, text};
use crate::whats_new::{INDICATOR_DURATION, Indicators, SLIDES, Visual, primary_action};

const SCREEN: Rect = Rect::new(0., 0., 1920., 1080.);
const PICTURE: Rect = Rect::new(752., 196., 1072., 603.);
const LEFT: f32 = 96.;
const FOOTER: f32 = 930.;

pub(super) fn scene(
    state: &State,
    assets: &Assets,
    page: usize,
    indicator_from: Indicators,
    confirming: bool,
) -> Scene {
    let mut out = Scene::new();
    out.modal = Some(SCREEN);
    out.draw.push(Draw::RoundedGradient(
        SCREEN,
        0.,
        c(0x18212c, 1.),
        c(0x0b0f15, 1.),
    ));
    let content = out.draw.len();
    let elapsed = state
        .panel_started
        .map_or(INDICATOR_DURATION, |start| start.elapsed());
    let indicators = indicator_from.toward(page, elapsed);
    let progress = (elapsed.as_secs_f32() / 0.12).min(1.);
    // Move only the slide, never the navigation controls beneath a pointer.
    let dx = (1. - progress).powi(2)
        * if indicator_from.page > page {
            -32.
        } else {
            32.
        };
    content_page(&mut out, state.preferences.language, assets, page, dx);
    if progress < 1. {
        out.fade(content, 0.35 + 0.65 * progress, 1.);
    }
    navigation(&mut out, state, assets, indicators, confirming);
    if confirming {
        finish_confirmation(&mut out, state, assets);
    }
    out
}

fn content_page(out: &mut Scene, lang: Language, assets: &Assets, page: usize, dx: f32) {
    let slide = &SLIDES[page];
    let crate::whats_new::LocalizedSlide {
        title,
        body,
        note,
        credit,
    } = slide.localized(lang);
    let centered = !matches!(slide.visual, Visual::Screenshot(_));
    let width = if centered { 1240. } else { 600. };
    let x = if centered {
        (SCREEN.w - width) / 2.
    } else {
        LEFT
    } + dx;
    let mut heading = text(68., 600, -0.035).leading(1.08);
    let mut paragraph = text(31., 400, -0.012).leading(1.4);
    let mut hint = text(26., if centered { 400 } else { 650 }, -0.008).leading(1.38);
    if !centered {
        // Keep feature names and short menu paths together. Wrap longer translations
        // rather than shrinking the whole column to fit a single line.
        heading.size = assets.fit_text(title, heading, width).size.max(60.);
        for word in title.split_whitespace() {
            heading = assets.fit_text(word, heading, width);
        }
        if let Some(path) = &note {
            hint.size = assets.fit_text(path, hint, width).size.max(24.);
        }
    }
    let height = |value: &str, style: TextStyle| {
        assets.lines(value, style, width) as f32 * style.size * style.line_height
    };
    let header = if page == 0 { 78. } else { 0. };
    let (above, below) = match slide.visual {
        Visual::SignOff => (212., 208.),
        _ => (0., 0.),
    };
    let credit_style = text(27., 500, -0.01).leading(1.4);
    let credit_height = credit.map_or(0., |s| height(s, credit_style) + 54.);
    let (h1, h2, h3, total) = loop {
        let h1 = height(title, heading);
        let h2 = body.as_ref().map_or(0., |s| height(s, paragraph) + 30.);
        let h3 = note.as_ref().map_or(0., |s| height(s, hint) + 24.);
        let total = header + above + h1 + h2 + h3 + credit_height + below;
        if total <= 720. || heading.size <= 44. {
            break (h1, h2, h3, total);
        }
        heading.size -= 4.;
        paragraph.size -= 1.;
        hint.size -= 1.;
    };
    let mut y = PICTURE.center().1 - total / 2.;
    if page == 0 {
        out.icon(
            assets,
            "luma-mark",
            Rect::new(x - 8., y - 6., 56., 56.),
            WHITE,
        );
        out.text(
            format!("{}  ·  {}", lang.t("whatsNew"), assets.version),
            Rect::new(x + 58., y + 5., width - 58., 40.),
            text(27., 550, -0.01),
            c(0xaedff8, 1.),
            false,
        );
        y += header;
    }
    let center = SCREEN.center().0 + dx;
    match slide.visual {
        Visual::SignOff => {
            out.icon(
                assets,
                "luma-mark",
                Rect::new(center - 96., y, 192., 192.),
                WHITE,
            );
            out.image(
                assets.path("ui-icons/signature.lvec"),
                Rect::new(center - 134., y + total - 146., 268., 146.),
                0.,
                true,
            );
        }
        Visual::Screenshot(path) => {
            let frame = Rect {
                x: PICTURE.x + dx,
                ..PICTURE
            };
            out.shadow(frame, 32., 68., 20., 0.38);
            out.image(assets.path(path), frame, 32., false);
            out.border(frame, 32., 1.5, c(0xffffff, 0.15));
        }
    }
    y += above;
    let title_width = balanced_width(assets, title, heading, width, 0.88);
    let title_x = if centered {
        center - title_width / 2.
    } else {
        x
    };
    out.text(
        title,
        Rect::new(title_x, y, title_width, h1),
        heading,
        WHITE,
        centered,
    );
    y += h1;
    if let Some(body) = body {
        let body_width = balanced_width(assets, &body, paragraph, width, 0.88);
        out.text(
            body,
            Rect::new(x, y + 30., body_width, h2 - 30.),
            paragraph,
            c(0xd5dce5, 1.),
            centered,
        );
        y += h2;
    }
    if let Some(note) = note {
        let bounds = Rect::new(x, y + 24., width, h3 - 24.);
        if centered {
            replay_text(out, assets, lang, bounds, hint, c(0xaab8c9, 1.));
        } else {
            out.text(note, bounds, hint, c(0xaedff8, 1.), false);
        }
        y += h3;
    }
    if let Some(credit) = credit {
        out.text(
            credit,
            Rect::new(x, y + 54., width, credit_height - 54.),
            credit_style,
            c(0xaedff8, 1.),
            centered,
        );
    }
}

// Avoid a short last line without adding lines or splitting a long word.
fn balanced_width(assets: &Assets, value: &str, style: TextStyle, width: f32, ratio: f32) -> f32 {
    let narrow = width * ratio;
    let lines = assets.lines(value, style, width);
    if lines > 1
        && assets.lines(value, style, narrow) == lines
        && value
            .split_whitespace()
            .all(|word| assets.width(word, style) <= narrow)
    {
        narrow
    } else {
        width
    }
}

// Center each instruction as one line, measuring the label at its own weight.
fn replay_text(
    out: &mut Scene,
    assets: &Assets,
    lang: Language,
    bounds: Rect,
    style: TextStyle,
    color: crate::renderer::Color,
) {
    let height = style.size * style.line_height;
    for (i, line) in crate::whats_new::replay_lines(lang).into_iter().enumerate() {
        let runs = [
            (line.before, style, color),
            (line.label.as_str(), style.weight(650), WHITE),
            (line.after, style, color),
        ];
        let mut size = style.size;
        let widths = loop {
            let widths = runs.map(|(s, font, _)| assets.width(s, TextStyle { size, ..font }));
            if widths.iter().sum::<f32>() + 2. <= bounds.w || size <= 18. {
                break widths;
            }
            size -= 1.;
        };
        let mut x = bounds.center().0 - widths.iter().sum::<f32>() * 0.5;
        let y = bounds.y + i as f32 * height + (height - size * style.line_height) * 0.5;
        for ((s, font, color), width) in runs.into_iter().zip(widths) {
            if s.is_empty() {
                continue;
            }
            // The scene mirrors run positions. Punctuation-only suffixes also
            // need visual ordering, as the renderer detects RTL per text run.
            let value = if lang.is_rtl() && !crate::bidi::is_rtl(s) {
                crate::bidi::visual_line(s)
            } else {
                s.to_owned()
            };
            out.text(
                value,
                Rect::new(x, y, width + 1., height),
                TextStyle { size, ..font },
                color,
                false,
            );
            x += width;
        }
    }
}

fn finish_confirmation(out: &mut Scene, state: &State, assets: &Assets) {
    let lang = state.preferences.language;
    let title = lang.t("whatsNewFinishTitle");
    let width = 960.;
    let inner = width - 80.;
    let style = text(25., 450, -0.01).leading(1.4);
    let body_height = 2. * style.size * style.line_height;
    let height = 236. + body_height;
    let panel = Rect::new(
        (SCREEN.w - width) / 2.,
        (SCREEN.h - height) / 2.,
        width,
        height,
    );
    // Keep the slide visible, but make only the confirmation buttons interactive.
    out.controls.clear();
    out.modal = Some(panel);
    out.shape(SCREEN, 0., c(0x080b12, 0.7));
    out.shadow(panel, 28., 100., 24., 0.47);
    out.modal_surface(panel, 28.);
    out.border(panel, 28., 1., c(0xffffff, 0.12));
    out.text(
        title,
        Rect::new(panel.x + 40., panel.y + 34., inner, 48.),
        assets.fit_text(title, text(36., 600, -0.03), inner),
        WHITE,
        true,
    );
    replay_text(
        out,
        assets,
        lang,
        Rect::new(panel.x + 40., panel.y + 100., inner, body_height),
        style,
        c(0xd5dce5, 1.),
    );
    super::confirmation_actions(
        out,
        state,
        panel,
        [
            (Target::CloseDialog, "cancel"),
            (Target::WhatsNewFinish, "whatsNewFinish"),
        ],
    );
}

fn navigation(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    indicators: Indicators,
    confirming: bool,
) {
    let page = indicators.page;
    let lang = state.preferences.language;
    let mut button = |target: Target, key: &str, icon: &str| {
        let leading_icon = matches!(target, Target::WhatsNewPrevious | Target::WhatsNewExit);
        let right = SCREEN.w - LEFT - 260.;
        let x = match target {
            Target::WhatsNewPrevious => LEFT,
            Target::WhatsNewExit => right - 280.,
            _ => right,
        };
        let rect = Rect::new(x, FOOTER - 40., 260., 80.);
        let focused = !confirming && state.focus == target;
        let color = if focused { c(0x121b24, 1.) } else { WHITE };
        let fill = if focused {
            c(0xe5ebf0, 1.)
        } else {
            c(0xffffff, 0.09)
        };
        out.shape(rect, rect.h / 2., fill);
        out.border(
            rect,
            rect.h / 2.,
            1.5,
            c(0xffffff, if focused { 0.75 } else { 0.12 }),
        );
        let mut label = rect.inset(20.);
        if leading_icon {
            label.x += 36.;
        }
        label.w -= 36.;
        let icon_x = if leading_icon {
            rect.x + 26.
        } else {
            rect.x + rect.w - 58.
        };
        out.icon(
            assets,
            icon,
            Rect::new(icon_x, FOOTER - 16., 32., 32.),
            color,
        );
        let style = assets.fit_text(lang.t(key), text(27., 550, -0.015), label.w);
        label.y = FOOTER - style.size * style.line_height / 2.;
        out.text(lang.t(key), label, style, color, true);
        out.control(target, rect, false);
    };
    if page == 0 {
        button(Target::WhatsNewExit, "whatsNewExit", "back");
    } else {
        button(Target::WhatsNewPrevious, "whatsNewPrevious", "left");
    }
    let action = primary_action(page);
    if action == Target::WhatsNewFinish {
        button(action, "whatsNewFinish", "check");
    } else {
        button(action, "whatsNewNext", "arrow");
    }
    for (i, activity) in indicators.activity.into_iter().enumerate() {
        let target = Target::WhatsNewPage(i);
        let center = SCREEN.center().0 + (i as f32 - (SLIDES.len() - 1) as f32 / 2.) * 56.;
        let width = 14. + 24. * activity;
        let dot = Rect::new(center - width / 2., FOOTER - 7., width, 14.);
        out.shape(dot, 7., c(0xffffff, 0.35 + 0.65 * activity));
        if state.focus == target {
            out.border(dot.inset(-6.), 13., 2., WHITE);
        }
        out.control(
            target,
            Rect::new(center - 28., FOOTER - 32., 56., 64.),
            false,
        );
    }
}
