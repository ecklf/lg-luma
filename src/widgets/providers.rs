//! Read-only snapshots of the same services used by Home. No Lua VM, network
//! request or graphics handle crosses the thread boundary.
use super::{Line, Manifest, Source, State, Value, clock, json, mpsc};
use crate::{
    i18n::Language,
    markets,
    model::{DateFormat, HomeWidget, WeatherStyle, WeatherWidgetSettings},
    weather, weather_service,
};
use luma_widget_runtime::{Provider, Row, Span};
use std::{
    cell::RefCell,
    fmt::Write,
    sync::{Arc, OnceLock},
};
use time::OffsetDateTime;

fn builtin(widget: HomeWidget) -> String {
    match widget.kind() {
        HomeWidget::Greeting => include_str!("../../assets/widgets/greeting.lua").into(),
        HomeWidget::Weather => include_str!("../../assets/widgets/weather.lua").into(),
        HomeWidget::WeatherForecast => {
            include_str!("../../skills/luma-widget/examples/weather-timeline.lua").into()
        }
        HomeWidget::Stocks => include_str!("../../assets/widgets/markets.lua").into(),
        HomeWidget::Crypto => include_str!("../../assets/widgets/markets.lua")
            .replace("\"Stocks\"", "\"Crypto\"")
            .replace("\"stocks\"", "\"crypto\""),
        _ => unreachable!("built-in provider"),
    }
}

pub fn export_source(entry: &crate::web_settings::WebWidget) -> String {
    let mut code = builtin(entry.widget);
    if entry.widget.kind() == HomeWidget::Weather {
        code = code.replacen(
            "size = {2, 2}",
            &format!("size = {{{}, {}}}", entry.width, entry.height),
            1,
        );
    } else if entry.widget == HomeWidget::WeatherForecast && entry.width == 2 {
        // The first size in an exported script becomes the copy's default.
        code = code.replacen("{{4, 2}, {2, 2}}", "{{2, 2}, {4, 2}}", 1);
    }
    if entry.number > 1 {
        code = code.replacen(
            "return {",
            &format!("return {{\n    instance = {},", entry.number - 1),
            1,
        );
    }
    code
}

#[derive(Clone, PartialEq)]
enum Data {
    None,
    Greeting {
        name: String,
        show_date: bool,
    },
    Weather {
        config: WeatherWidgetSettings,
        forecast: bool,
        details: Option<Arc<Value>>,
        reading: Option<weather::Reading>,
        loading: bool,
        failed: bool,
    },
    Market {
        kind: &'static str,
        symbol: String,
        quote: Option<markets::Quote>,
        failed: bool,
        age_minute: i64,
    },
}

#[derive(Clone, PartialEq)]
pub struct Snapshot {
    language: Language,
    date_format: DateFormat,
    fahrenheit: bool,
    data: Data,
}

/// The month on screen and whether it is shown as a yearly total.
pub type View = (i32, u8, bool);

/// What the host knows about an installation besides its provider's data.
pub struct Live<'a> {
    pub feeds: &'a Value,
    pub status: &'a Value,
    pub saved: &'a Value,
    /// What the messages of an open connection added up to so far, and new ones.
    pub live: &'a Value,
    pub messages: &'a [Value],
    pub history: Option<View>,
}

impl Default for Live<'_> {
    fn default() -> Self {
        Self {
            feeds: &Value::Null,
            status: &Value::Null,
            saved: &Value::Null,
            live: &Value::Null,
            messages: &[],
            history: None,
        }
    }
}

fn binding(manifest: &Manifest) -> Option<HomeWidget> {
    let n = manifest.instance;
    Some(match manifest.provider {
        None | Some(Provider::Apps | Provider::Inputs) => return None,
        Some(Provider::Greeting) => HomeWidget::Greeting,
        Some(Provider::Weather) => {
            if n == 0 {
                HomeWidget::Weather
            } else {
                HomeWidget::ExtraWeather(n - 1)
            }
        }
        Some(Provider::Stocks) => {
            if n == 0 {
                HomeWidget::Stocks
            } else {
                HomeWidget::ExtraStocks(n - 1)
            }
        }
        Some(Provider::Crypto) => {
            if n == 0 {
                HomeWidget::Crypto
            } else {
                HomeWidget::ExtraCrypto(n - 1)
            }
        }
    })
}

fn has_subscriber(
    prefs: &crate::model::Preferences,
    widget: HomeWidget,
    forecast_only: bool,
) -> bool {
    if widget == HomeWidget::Weather && prefs.show_weather_forecast {
        return true;
    }
    prefs.lua_widgets.values().any(|w| {
        w.enabled
            && (!forecast_only || w.manifest.forecast)
            && w.source.url.is_empty()
            && binding(&w.manifest) == Some(widget)
    })
}

pub fn subscribed(prefs: &crate::model::Preferences, widget: HomeWidget) -> bool {
    has_subscriber(prefs, widget, false)
}

pub fn extended(prefs: &crate::model::Preferences, widget: HomeWidget) -> bool {
    has_subscriber(prefs, widget, true)
}

pub fn valid_binding(prefs: &crate::model::Preferences, manifest: &Manifest) -> bool {
    match binding(manifest) {
        Some(HomeWidget::ExtraWeather(i)) => usize::from(i) < prefs.extra_weather.len(),
        Some(HomeWidget::ExtraStocks(i)) => usize::from(i) < prefs.extra_stocks.len(),
        Some(HomeWidget::ExtraCrypto(i)) => usize::from(i) < prefs.extra_crypto.len(),
        _ => manifest.instance == 0,
    }
}

impl Snapshot {
    pub fn defaults(settings: &crate::web_settings::Settings) -> Self {
        Self {
            language: settings.language,
            date_format: settings.date_format,
            fahrenheit: settings.temperature_unit == weather::Unit::Fahrenheit,
            data: Data::None,
        }
    }

    pub fn for_script(state: &State, manifest: &Manifest) -> Option<Self> {
        if !valid_binding(&state.preferences, manifest) {
            return None;
        }
        Some(Self::capture(
            state,
            binding(manifest),
            None,
            manifest.forecast,
        ))
    }

    pub(super) fn unavailable(&self, source: &Source) -> bool {
        if !source.url.is_empty() {
            return source.mirror
                && matches!(&self.data, Data::Weather { config, .. } if config.location.is_none());
        }
        match &self.data {
            Data::Weather {
                reading, failed, ..
            } => *failed || reading.is_none(),
            Data::Market { quote, failed, .. } => *failed || quote.is_none(),
            _ => false,
        }
    }

    pub fn mirror_url(&self, source: &Source, manifest: &Manifest) -> Option<String> {
        if !source.mirror
            || source.lan
            || manifest.provider != Some(Provider::Weather)
            || !luma_widget_runtime::validate_mirror(&source.url)
        {
            return None;
        }
        let Data::Weather { config, .. } = &self.data else {
            return None;
        };
        let place = config.location.as_ref().filter(|p| p.valid_coordinates())?;
        let latitude = place.latitude.to_string();
        let longitude = place.longitude.to_string();
        let query = weather_service::forecast_query(&latitude, &longitude, manifest.forecast);
        // Only decimal coordinates and fixed Open-Meteo tokens enter the query.
        let mut url = source.url.clone();
        let mut separator = '?';
        for (key, value) in query {
            write!(url, "{separator}{key}={value}").unwrap();
            separator = '&';
        }
        luma_widget_runtime::validate_url(&url, false).then_some(url)
    }

    fn capture(
        state: &State,
        widget: Option<HomeWidget>,
        preview: Option<WeatherStyle>,
        forecast: bool,
    ) -> Self {
        let p = &state.preferences;
        let mut input = Self {
            language: p.language,
            date_format: p.date_format,
            fahrenheit: p.temperature_unit == weather::Unit::Fahrenheit,
            data: Data::None,
        };
        let Some(widget) = widget else { return input };
        input.data = match widget.kind() {
            HomeWidget::Greeting => Data::Greeting {
                name: p.greeting_name.clone(),
                show_date: p.show_date,
            },
            HomeWidget::Weather | HomeWidget::WeatherForecast => {
                let mut config = p.weather_settings(widget);
                input.fahrenheit = config.unit == weather::Unit::Fahrenheit;
                let service = state.widget_weather(widget);
                let reading = if let Some(style) = preview {
                    config.style = style;
                    config.small = false;
                    Some(weather::Reading {
                        temperature: 14.2,
                        code: 2,
                        is_day: true,
                    })
                } else {
                    config
                        .location
                        .as_ref()
                        .and_then(|location| service.reading(location))
                };
                if preview.is_some() {
                    config.location = Some(weather::Location {
                        name: "Vienna".into(),
                        region: String::new(),
                        country: String::new(),
                        latitude: 48.2085,
                        longitude: 16.3721,
                    });
                }
                Data::Weather {
                    forecast,
                    details: if forecast && reading.is_some() {
                        service.details.clone()
                    } else {
                        None
                    },
                    config,
                    reading,
                    loading: service.loading,
                    failed: preview.is_none() && service.failed,
                }
            }
            HomeWidget::Crypto | HomeWidget::Stocks => {
                let slot = &state.markets.slots[markets::index(widget)];
                let quote = slot.quote.clone();
                let age_minute = quote.as_ref().map_or(0, |q| {
                    OffsetDateTime::now_utc()
                        .unix_timestamp()
                        .saturating_sub(q.timestamp)
                        .max(0)
                        / 60
                });
                Data::Market {
                    kind: widget.key(),
                    symbol: markets::settings(p, widget).symbol.clone(),
                    quote,
                    failed: slot.failed,
                    age_minute,
                }
            }
            _ => unreachable!(),
        };
        input
    }

    pub fn render(
        &self,
        source: &Source,
        now: OffsetDateTime,
        feed: Option<&Value>,
    ) -> Result<(Manifest, Vec<Line>), String> {
        self.render_with(source, now, feed, &Live::default())
    }

    pub fn render_with(
        &self,
        source: &Source,
        now: OffsetDateTime,
        feed: Option<&Value>,
        live: &Live,
    ) -> Result<(Manifest, Vec<Line>), String> {
        self.render_frame(source, now, feed, live)
            .map(|frame| (frame.manifest, frame.rows))
    }

    pub(super) fn render_frame(
        &self,
        source: &Source,
        now: OffsetDateTime,
        feed: Option<&Value>,
        live: &Live,
    ) -> Result<luma_widget_runtime::Frame, String> {
        let l = self.language;
        let mut data = match &self.data {
            Data::None => Value::Null,
            Data::Greeting { name, show_date } => {
                json!({"greeting":l.greeting(now.hour(),name),"show_date":show_date})
            }
            Data::Weather {
                config,
                forecast,
                details,
                reading,
                loading,
                failed,
            } => {
                let mut result = json!({"small":config.small,"style":config.style,"show_location":config.show_location,
                    "icons":config.visible_icon_style(),"loading":!source.mirror && *loading,"failed":!source.mirror && *failed});
                if let Some(place) = &config.location {
                    result["location"] = json!(place.name);
                    result["region"] = json!(place.region);
                    result["country"] = json!(place.country);
                    result["latitude"] = json!(place.latitude);
                    result["longitude"] = json!(place.longitude);
                }
                let current = match feed {
                    Some(raw) if source.mirror => {
                        let (reading, details) = weather_service::parse_forecast(raw, *forecast)?;
                        if *forecast {
                            result["forecast"] = details;
                        }
                        Some(reading)
                    }
                    None if source.mirror => None,
                    Some(raw) if raw.get("current").is_some() => {
                        result["failed"] = json!(false);
                        Some(weather::parse_reading(raw)?)
                    }
                    Some(_) => None,
                    None => {
                        if let Some(details) = details {
                            result["forecast"] = (**details).clone();
                        }
                        *reading
                    }
                };
                if let Some(reading) = current {
                    let condition = weather::condition(reading);
                    result["temperature"] = json!(reading.temperature);
                    result["formatted"] = json!(weather::format_temperature(
                        reading.temperature,
                        config.unit
                    ));
                    result["icon"] = json!(condition.icon);
                    result["condition"] = json!(l.t(condition.key));
                }
                result
            }
            Data::Market {
                kind,
                symbol,
                quote,
                failed,
                age_minute,
            } => {
                let mut result = json!({"kind":kind,"symbol":symbol,"configured":!symbol.is_empty(),"failed":failed});
                if let Some(q) = quote {
                    result["price"] = json!(q.price);
                    result["currency"] = json!(q.currency);
                    result["formatted"] = json!(markets::format_price(q));
                    result["age"] = json!(markets::relative_age(l, 0, age_minute * 60));
                    if let Some(change) = q.change_percent.filter(|c| c.is_finite()) {
                        result["change"] = json!(change);
                    }
                }
                result
            }
        };
        // Ordinary primary feeds expose raw JSON. Mirrors expose only the same
        // normalized, bounded fields as the native weather provider.
        if !source.mirror
            && let Some(raw) = feed
        {
            if matches!(self.data, Data::Weather { .. }) && raw.get("current").is_some() {
                for (key, value) in raw.as_object().unwrap() {
                    if data.get(key).is_none() {
                        data[key] = value.clone();
                    }
                }
            } else {
                data = raw.clone();
            }
        }
        source.render_frame(&clock(now), &data, &self.context(now, live))
    }

    /// The connection's requests and actions, built from the same context as the card.
    pub fn plan(
        &self,
        source: &Source,
        now: OffsetDateTime,
        live: &Live,
    ) -> Result<luma_widget_runtime::Plan, String> {
        source.plan(&clock(now), &self.context(now, live))
    }

    /// Shown instead of the script's card while it has nothing to work with.
    pub(super) fn notice(&self, manifest: &Manifest, key: &str, reason: Option<&str>) -> Vec<Line> {
        let line = |value: &str, size, weight, opacity| {
            Line::Row(Row {
                top: None,
                left: 0.,
                right: 0.,
                gap: 0.,
                fit: false,
                center: true,
                equal: false,
                items: vec![Span {
                    band: None,
                    kind: "text".into(),
                    value: value.into(),
                    size,
                    weight,
                    tracking: 0.,
                    leading: 1.5,
                    color: "#FFFFFF".into(),
                    opacity,
                    min: 14.,
                    width: None,
                    height: None,
                    offset: 0.,
                    wrap: false,
                    icons: String::new(),
                }],
            })
        };
        let message = line(self.language.t(key), 22., 400, 0.85);
        [line(&manifest.name, 24., 600, 1.), message]
            .into_iter()
            .chain(reason.map(|reason| line(reason, 18., 400, 0.65)))
            .collect()
    }

    fn context(&self, now: OffsetDateTime, live: &Live) -> Value {
        let l = self.language;
        let mut labels = json!({});
        for key in [
            "stocks",
            "crypto",
            "weather",
            "weatherForecast",
            "greeting",
            "marketChangeUnavailable",
            "configureInSettings",
            "notSet",
            "marketUnavailable",
            "marketLoading",
            "lastReading",
            "setWeatherLocation",
            "loadingWeather",
            "weatherUnavailable",
        ] {
            labels[key] = json!(l.t(key));
        }
        let mut context = json!({"labels":labels,"date":self.date_format.format(l,now),"fahrenheit":self.fahrenheit,
            "language":l.code(),"feeds":live.feeds,"status":live.status,"state":live.saved,"live":live.live});
        if !live.messages.is_empty() {
            context["messages"] = json!(live.messages);
        }
        if let Some((year, month, yearly)) = live.history {
            context["history"] = json!({"year":year,"month":month,"yearly":yearly});
        }
        context
    }
}

type Rows = Arc<[Line]>;
struct Work {
    widget: HomeWidget,
    size: Option<[u8; 2]>,
    input: Snapshot,
    now: OffsetDateTime,
    reply: mpsc::Sender<Rows>,
}

// Only packaged scripts enter this queue. Custom scripts use the separate
// refresh scheduler so a slow feed cannot delay the built-in clock or controls.
fn worker() -> &'static mpsc::SyncSender<Work> {
    static WORKER: OnceLock<mpsc::SyncSender<Work>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (send, recv) = mpsc::sync_channel::<Work>(64);
        std::thread::spawn(move || {
            while let Ok(job) = recv.recv() {
                let source = Source {
                    code: builtin(job.widget),
                    size: job.size,
                    ..Default::default()
                };
                let rows = match job.input.render(&source, job.now, None) {
                    Ok((_, lines)) => Some(lines),
                    Err(error) => {
                        eprintln!("Luma {:?}: {error}", job.widget);
                        None
                    }
                };
                if let Some(rows) = rows {
                    let _ = job.reply.send(rows.into());
                }
            }
        });
        send
    })
}

struct Entry {
    widget: HomeWidget,
    preview: Option<WeatherStyle>,
    input: Snapshot,
    hour: i64,
    pending: Option<mpsc::Receiver<Rows>>,
    rows: Rows,
}

#[derive(Default)]
pub struct Builtins(RefCell<Vec<Entry>>);

impl Builtins {
    pub fn poll(&self) -> bool {
        let mut changed = false;
        for entry in self.0.borrow_mut().iter_mut() {
            if let Some(rx) = &entry.pending {
                match rx.try_recv() {
                    Ok(rows) => entry.rows = rows,
                    Err(mpsc::TryRecvError::Empty) => continue,
                    Err(mpsc::TryRecvError::Disconnected) => entry.hour = i64::MIN,
                }
                entry.pending = None;
                changed = true;
            }
        }
        changed
    }

    pub fn rows(
        &self,
        state: &State,
        widget: HomeWidget,
        now: OffsetDateTime,
        preview: Option<WeatherStyle>,
    ) -> Rows {
        let forecast = widget == HomeWidget::WeatherForecast;
        let input = Snapshot::capture(state, Some(widget), preview, forecast);
        let hour = if widget == HomeWidget::Greeting {
            (now.unix_timestamp() + i64::from(now.offset().whole_seconds())).div_euclid(3600)
        } else {
            0
        };
        let mut entries = self.0.borrow_mut();
        let index = entries
            .iter()
            .position(|e| e.widget == widget && e.preview == preview);
        if let Some(i) = index
            && entries[i].input == input
            && entries[i].hour == hour
        {
            return entries[i].rows.clone();
        }
        let (reply, rx) = mpsc::channel();
        let work = Work {
            widget,
            size: forecast.then(|| state.preferences.widget_span(widget).into()),
            input: input.clone(),
            now,
            reply,
        };
        let mut entry = Entry {
            widget,
            preview,
            input,
            hour,
            pending: None,
            rows: Arc::default(),
        };
        if cfg!(test) {
            // Scene tests inspect a single frame with no event loop.
            worker().send(work).unwrap();
            entry.rows = rx.recv().unwrap();
        } else {
            if worker().try_send(work).is_err() {
                return Arc::default();
            }
            entry.pending = Some(rx);
            if let Some(i) = index
                && entries[i].input.language == entry.input.language
            {
                entry.rows = entries[i].rows.clone();
            }
        }
        let result = entry.rows.clone();
        if let Some(i) = index {
            entries[i] = entry;
        } else {
            entries.push(entry);
        }
        result
    }
}

#[cfg(test)]
#[path = "weather-tests.rs"]
mod weather_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::Preferences, web_settings::WebWidget, widgets::Installed};

    #[test]
    fn exports_preserve_instance_size_and_provider_when_original_is_hidden() {
        let mut prefs = Preferences::default();
        prefs.extra_weather.push(WeatherWidgetSettings {
            small: true,
            ..Default::default()
        });
        prefs.extra_stocks.push(Default::default());
        prefs.extra_crypto.push(Default::default());
        let state = State::new(prefs.clone());
        let entries = WebWidget::all(&prefs);
        for widget in prefs.widgets() {
            let entry = entries.iter().find(|e| e.widget == widget).unwrap();
            let source = Source {
                code: export_source(entry),
                ..Default::default()
            };
            let manifest = source.inspect().unwrap();
            let provider = if widget == HomeWidget::WeatherForecast {
                HomeWidget::Weather
            } else {
                widget
            };
            assert_eq!(binding(&manifest), Some(provider));
            assert_eq!((manifest.width, manifest.height), prefs.widget_span(widget));
            let input = Snapshot::for_script(&state, &manifest).unwrap();
            let (_, rows) = input
                .render(&source, OffsetDateTime::UNIX_EPOCH, None)
                .unwrap();
            assert!(!rows.is_empty());
            prefs.set_widget_present(widget, false);
            prefs.lua_widgets.insert(
                0,
                Installed {
                    origin: None,
                    source,
                    manifest,
                    enabled: true,
                    position: Default::default(),
                    revision: "12345678".into(),
                },
            );
            assert!(subscribed(&prefs, provider));
            prefs.lua_widgets.get_mut(&0).unwrap().source.url =
                "https://mirror.invalid/status".into();
            assert!(!subscribed(&prefs, provider));
            prefs.lua_widgets.get_mut(&0).unwrap().source.url.clear();
            prefs.set_widget_present(HomeWidget::Lua(0), false);
            assert!(!subscribed(&prefs, provider));
        }
    }

    #[test]
    fn weather_copy_uses_mirror_reading_and_local_units() {
        let state = State::new(Preferences {
            temperature_unit: weather::Unit::Fahrenheit,
            ..Default::default()
        });
        let source = Source {
            code: builtin(HomeWidget::Weather),
            ..Default::default()
        };
        let input = Snapshot::for_script(&state, &source.inspect().unwrap()).unwrap();
        let feed = json!({"current":{"temperature_2m":10,"weather_code":0,"is_day":1}});
        let (_, rows) = input
            .render(&source, OffsetDateTime::UNIX_EPOCH, Some(&feed))
            .unwrap();
        assert!(
            rows.iter()
                .any(|r| matches!(r,Line::Row(row) if row.items.iter().any(|s|s.value=="50°F")))
        );
        assert!(
            input
                .render(
                    &source,
                    OffsetDateTime::UNIX_EPOCH,
                    Some(&json!({"current":{}}))
                )
                .is_err()
        );
    }
}
