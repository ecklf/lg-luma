use crate::i18n::Language;
use crate::weather::{Location, Unit};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const BACKGROUNDS: [(&str, &str); 1] = [("midnight", "Midnight")];
pub const DEFAULT_BACKGROUND: &str = "midnight";

// Generic fallbacks use delimited words, so "game" does not match "endgame".
// Non-ASCII bytes count as boundaries for localized titles. Curated vector
// branding is selected separately by exact ID in branding.rs.
fn contains_word(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    haystack.match_indices(needle).any(|(start, matched)| {
        let end = start + matched.len();
        let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        before_ok && after_ok
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct App {
    pub id: String,
    pub title: String,
    pub brand: String,
    #[serde(skip)]
    pub icon: Option<crate::app_artwork::Source>,
    /// Installed Breezyfin manifest marker when inventory could read it.
    #[serde(skip)]
    pub breezyfin_launch_version: Option<u32>,
}

impl App {
    pub fn new(id: &str, title: &str) -> Self {
        let brand = crate::branding::for_app(id)
            .map(|brand| brand.key)
            .unwrap_or_else(|| {
                let identity = format!("{id} {title}").to_lowercase();
                [
                    ("kodi", "kodi"),
                    ("moonlight", "moonlight"),
                    ("limelight", "moonlight"),
                    ("game", "gaming"),
                    ("hbchannel", "homebrew"),
                ]
                .into_iter()
                .find_map(|(needle, brand)| contains_word(&identity, needle).then_some(brand))
                .unwrap_or("generic")
            });
        Self {
            id: id.into(),
            title: title.into(),
            brand: brand.into(),
            icon: None,
            breezyfin_launch_version: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Input {
    pub id: String,
    pub title: String,
    pub port: String,
    pub connected: Option<bool>,
    /// Optional signal information; never overrides the cable state or Auto visibility.
    pub signal: Option<bool>,
}

impl Input {
    /// A storage identity, not an application ID or a TV input source.
    pub fn is_usb_storage(&self) -> bool {
        self.id.starts_with("luma.usb.")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub apps: Vec<App>,
    pub inputs: Vec<Input>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
pub enum InputMode {
    #[default]
    Auto,
    On,
    Off,
}

/// POST is the default because Home Assistant webhooks accept only POST and PUT
/// unless GET is enabled on the trigger.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "UPPERCASE")]
pub enum TileMethod {
    Get,
    #[default]
    Post,
}

impl TileMethod {
    pub fn label(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
        }
    }
}

/// A shortcut's webhook configuration, independent of its Home placement.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct CustomTile {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub method: TileMethod,
    /// One of `TILE_ICONS`; empty shows the first.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
}

impl CustomTile {
    pub fn icon(&self) -> &'static str {
        TILE_ICONS
            .iter()
            .find(|(icon, _)| *icon == self.icon)
            .map_or(TILE_ICONS[0].0, |(icon, _)| icon)
    }
}

/// Interface icons a shortcut tile can show, with their message keys.
pub const TILE_ICONS: [(&str, &str); 15] = [
    ("weather-moon", "iconMoon"),
    ("weather-sun", "iconSun"),
    ("weather-cloud", "iconCloud"),
    ("tv", "iconTv"),
    ("power", "iconPower"),
    ("globe", "iconGlobe"),
    ("clock", "iconClock"),
    ("coffee", "iconCoffee"),
    ("gaming", "iconGaming"),
    ("heart", "iconHeart"),
    ("location", "iconLocation"),
    ("thermometer", "iconThermometer"),
    ("sparkles", "iconSparkles"),
    ("alert", "iconAlert"),
    ("eye", "iconEye"),
];

pub const CUSTOM_TILE_PREFIX: &str = "custom.";
pub const TILE_LIMIT: usize = 64;
pub const TILE_URL_LIMIT: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DateFormat {
    #[default]
    Localized,
    DayMonthYear,
    MonthDayYear,
    YearMonthDay,
}

impl DateFormat {
    pub const ALL: [Self; 4] = [
        Self::Localized,
        Self::DayMonthYear,
        Self::MonthDayYear,
        Self::YearMonthDay,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|format| *format == self).unwrap()
    }

    pub fn label(self, language: Language) -> &'static str {
        match self {
            Self::Localized => language.t("dateLocalized"),
            Self::DayMonthYear => "DD.MM.YYYY",
            Self::MonthDayYear => "MM/DD/YYYY",
            Self::YearMonthDay => "YYYY-MM-DD",
        }
    }

    pub fn format(self, language: Language, now: time::OffsetDateTime) -> String {
        let (year, month, day) = (now.year(), now.month() as u8, now.day());
        match self {
            Self::Localized => language.date(now),
            Self::DayMonthYear => format!("{day:02}.{month:02}.{year:04}"),
            Self::MonthDayYear => format!("{month:02}/{day:02}/{year:04}"),
            Self::YearMonthDay => format!("{year:04}-{month:02}-{day:02}"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppDrawerStyle {
    #[default]
    #[serde(rename = "tvos")]
    Tvos,
    Minimal,
}

impl AppDrawerStyle {
    pub const ALL: [Self; 2] = [Self::Tvos, Self::Minimal];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Tvos => "appDrawerTvos",
            Self::Minimal => "appDrawerMinimal",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitcherStyle {
    #[default]
    #[serde(rename = "tvos")]
    TvOs,
    Wings,
    CoverFlow,
}

impl SwitcherStyle {
    pub const ALL: [Self; 3] = [Self::TvOs, Self::Wings, Self::CoverFlow];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::TvOs => "appDrawerTvos",
            Self::Wings => "switcherWings",
            Self::CoverFlow => "switcherCoverFlow",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppSorting {
    #[default]
    Alphabetical,
    Usage,
}

impl AppSorting {
    pub const ALL: [Self; 2] = [Self::Alphabetical, Self::Usage];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Alphabetical => "appSortingAlphabetical",
            Self::Usage => "appSortingUsage",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WeatherStyle {
    Standard,
    NoIcon,
    Compact,
    #[default]
    OneLine,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WeatherIconStyle {
    Breezy,
    Lucide,
    Kickstand,
    #[default]
    Kuankuan,
    None,
}

impl WeatherIconStyle {
    pub const ALL: [Self; 4] = [Self::Kuankuan, Self::Breezy, Self::Lucide, Self::Kickstand];

    pub fn label(self) -> &'static str {
        match self {
            Self::Breezy => "Breezy",
            Self::Lucide => "Lucide",
            Self::Kickstand => "Kickstand",
            Self::Kuankuan => "Kuankuan",
            Self::None => "No icon",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|style| *style == self).unwrap()
    }

    pub fn asset(self, condition: &str) -> String {
        match self {
            Self::Breezy => format!("weather/{condition}.png"),
            Self::Lucide => format!("ui-icons/weather-{condition}.lvec"),
            Self::Kickstand => format!(
                "ui-icons/weather-kickstand-{}.lvec",
                if condition == "drizzle" {
                    "rain"
                } else {
                    condition
                }
            ),
            Self::Kuankuan => format!("ui-icons/weather-kuankuan-{condition}.lvec"),
            Self::None => String::new(),
        }
    }

    pub fn monochrome(self) -> bool {
        matches!(self, Self::Lucide | Self::Kickstand)
    }
}

impl WeatherStyle {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Compact, Self::OneLine];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Standard => "weatherStyleStandard",
            Self::NoIcon => "weatherStyleNoIcon",
            Self::Compact => "weatherStyleCompact",
            Self::OneLine => "weatherStyleOneLine",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|style| *style == self).unwrap()
    }
}

pub const HOME_GRID_COLUMNS: usize = 6;
pub const HOME_GRID_ROWS: usize = 4;
pub const HOME_GRID_CELLS: usize = HOME_GRID_COLUMNS * HOME_GRID_ROWS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HomeWidget {
    Weather,
    WeatherForecast,
    Greeting,
    Crypto,
    Stocks,
    ExtraWeather(u8),
    ExtraCrypto(u8),
    ExtraStocks(u8),
    Lua(u32),
    Shortcut(u8),
}

impl HomeWidget {
    pub fn kind(self) -> Self {
        match self {
            Self::ExtraWeather(_) => Self::Weather,
            Self::ExtraCrypto(_) => Self::Crypto,
            Self::ExtraStocks(_) => Self::Stocks,
            kind => kind,
        }
    }

    pub const ALL: [Self; 5] = [
        Self::Greeting,
        Self::Weather,
        Self::WeatherForecast,
        Self::Crypto,
        Self::Stocks,
    ];

    pub fn is_weather(self) -> bool {
        matches!(self.kind(), Self::Weather | Self::WeatherForecast)
    }

    pub fn weather_size_label(self, small: bool) -> &'static str {
        match (self, small) {
            (Self::WeatherForecast, false) => "4 × 2",
            (Self::WeatherForecast, true) | (_, false) => "2 × 2",
            (_, true) => "1 × 1",
        }
    }

    pub fn span(self) -> (u8, u8) {
        match self.kind() {
            Self::Greeting => (4, 1),
            Self::Weather => (2, 2),
            Self::WeatherForecast => (4, 2),
            Self::Crypto | Self::Stocks => (1, 1),
            Self::Lua(_) | Self::Shortcut(_) => (1, 1),
            _ => unreachable!(),
        }
    }

    pub fn key(self) -> &'static str {
        match self.kind() {
            Self::Weather => "weather",
            Self::WeatherForecast => "weatherForecast",
            Self::Greeting => "greeting",
            Self::Crypto => "crypto",
            Self::Stocks => "stocks",
            Self::Lua(_) => "luaWidgets",
            Self::Shortcut(_) => "invokeEndpoint",
            _ => unreachable!(),
        }
    }

    pub fn default_position(self) -> WidgetPosition {
        WidgetPosition {
            column: match self.kind() {
                Self::Greeting => 0,
                Self::Weather => 0,
                Self::WeatherForecast => 2,
                Self::Crypto => 0,
                Self::Stocks => 1,
                Self::Lua(_) | Self::Shortcut(_) => 0,
                _ => unreachable!(),
            },
            row: match self.kind() {
                Self::Weather | Self::WeatherForecast => 1,
                Self::Crypto | Self::Stocks => 2,
                _ => 0,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct WeatherWidgetSettings {
    pub enabled: bool,
    pub position: WidgetPosition,
    #[serde(deserialize_with = "crate::weather::deserialize_location")]
    pub location: Option<Location>,
    #[serde(deserialize_with = "crate::weather::deserialize_unit")]
    pub unit: Unit,
    pub small: bool,
    pub style: WeatherStyle,
    pub show_location: bool,
    pub show_icon: bool,
    pub icons: WeatherIconStyle,
}

impl Default for WeatherWidgetSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            position: HomeWidget::Weather.default_position(),
            location: None,
            unit: Unit::default(),
            small: false,
            style: WeatherStyle::default(),
            show_location: true,
            show_icon: true,
            icons: WeatherIconStyle::default(),
        }
    }
}

impl WeatherWidgetSettings {
    pub fn visible_icon_style(&self) -> WeatherIconStyle {
        if self.show_icon {
            self.icons
        } else {
            WeatherIconStyle::None
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct WidgetPosition {
    pub column: u8,
    pub row: u8,
}

impl WidgetPosition {
    pub fn from_cell(cell: usize) -> Option<Self> {
        (cell < HOME_GRID_CELLS).then_some(Self {
            column: (cell % HOME_GRID_COLUMNS) as u8,
            row: (cell / HOME_GRID_COLUMNS) as u8,
        })
    }

    pub fn cell(self) -> usize {
        usize::from(self.row) * HOME_GRID_COLUMNS + usize::from(self.column)
    }

    pub fn fits(self, widget: HomeWidget) -> bool {
        let (width, height) = widget.span();
        usize::from(self.column) + usize::from(width) <= HOME_GRID_COLUMNS
            && usize::from(self.row) + usize::from(height) <= HOME_GRID_ROWS
    }

    fn overlaps(self, (w, h): (u8, u8), other: Self, (ow, oh): (u8, u8)) -> bool {
        u16::from(self.column) < u16::from(other.column) + u16::from(ow)
            && u16::from(other.column) < u16::from(self.column) + u16::from(w)
            && u16::from(self.row) < u16::from(other.row) + u16::from(oh)
            && u16::from(other.row) < u16::from(self.row) + u16::from(h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct JellyfinHomeRows {
    pub continue_watching: bool,
    pub next_up: bool,
    pub recently_added: bool,
}

impl Default for JellyfinHomeRows {
    fn default() -> Self {
        Self {
            continue_watching: true,
            next_up: true,
            recently_added: true,
        }
    }
}

impl<'de> Deserialize<'de> for JellyfinHomeRows {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let Some(fields) = value.as_object() else {
            return Ok(Self::default());
        };
        let flag = |key: &str| fields.get(key).and_then(serde_json::Value::as_bool);
        Ok(Self {
            continue_watching: flag("continue_watching").unwrap_or(true),
            next_up: flag("next_up").unwrap_or(true),
            recently_added: flag("recently_added").unwrap_or(true),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ShortcutPlacement {
    pub id: String,
    pub enabled: bool,
    position: WidgetPosition,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    // A missing field in an existing file predates the first guide. A new
    // installation starts at the current edition without acknowledging it.
    #[serde(default)]
    pub whats_new: crate::whats_new::Receipt,
    pub show_whats_new: bool,
    pub update_notifications: bool,
    #[serde(
        rename = "endpoint_positions",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub shortcut_widgets: BTreeMap<u8, ShortcutPlacement>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub lua_widgets: std::collections::BTreeMap<u32, crate::widgets::Installed>,
    pub extra_crypto: Vec<crate::markets::Settings>,
    pub extra_stocks: Vec<crate::markets::Settings>,
    pub extra_weather: Vec<WeatherWidgetSettings>,
    #[serde(deserialize_with = "crate::markets::deserialize_settings")]
    pub crypto: crate::markets::Settings,
    #[serde(deserialize_with = "crate::markets::deserialize_settings")]
    pub stocks: crate::markets::Settings,
    // Weather Forecast shares the primary Weather provider, not its layout.
    pub show_weather_forecast: bool,
    pub weather_forecast_position: WidgetPosition,
    pub weather_forecast_small: bool,
    pub weather_small: bool,
    pub weather_show_location: bool,
    pub weather_show_icon: bool,
    pub weather_icons: WeatherIconStyle,
    pub weather_style: WeatherStyle,
    pub app_sorting: AppSorting,
    pub app_drawer_style: AppDrawerStyle,
    pub show_drawer_app_names: bool,
    /// The drawer grid turns opaque at 70% of its motion, which keeps the animation at 60 fps
    /// on webOS 5 TVs; off, it fades in over the whole motion.
    pub smooth_drawer_fade: bool,
    /// Opt-in TV compatibility mode for physical keyboards that never send native text commits.
    pub keyboard_keycode_text: bool,
    pub app_launch_counts: BTreeMap<String, u64>,
    pub greeting_position: WidgetPosition,
    pub weather_position: WidgetPosition,
    /// Read-only marker for migrating the short-lived separate-Date draft.
    #[serde(rename = "date_position", skip_serializing)]
    pub legacy_date_position: Option<WidgetPosition>,
    pub favorites: Option<Vec<String>>,
    // Legacy custom_tiles were app entries, not user-configured endpoint widgets.
    #[serde(rename = "endpoints")]
    pub custom_tiles: Vec<CustomTile>,
    pub hidden: Vec<String>,
    pub background: String,
    pub deleted_backgrounds: Vec<String>,
    /// The chosen clock format, if any; `None` follows the TV's setting/region, then the language.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_hour_24: Option<bool>,
    /// Read-only legacy key from versions that always wrote `"hour_24": false` as the default.
    #[serde(rename = "hour_24", skip_serializing)]
    pub legacy_hour_24: Option<bool>,
    pub reduced_motion: bool,
    pub switcher_style: SwitcherStyle,
    pub switcher_clock: bool,
    pub ui_sounds: bool,
    pub show_seconds: bool,
    pub show_greeting: bool,
    pub greeting_name: String,
    pub show_date: bool,
    pub date_format: DateFormat,
    pub input_modes: BTreeMap<String, InputMode>,
    /// Custom names by input app ID; the TV's port and label stay visible as detail.
    pub input_names: BTreeMap<String, String>,
    /// Bundled input icon overrides by input app ID; absent means automatic detection.
    pub input_icons: BTreeMap<String, String>,
    /// Preferred playback app by discovered content item ID (legacy mock discovery prototype).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub discovery_preferred_apps: BTreeMap<String, String>,
    pub jellyfin_server_url: String,
    pub jellyfin_server_name: String,
    /// Non-secret Jellyfin server identifier from the worker session; never exposed to the web UI.
    #[serde(default)]
    pub jellyfin_server_id: String,
    pub jellyfin_account_name: String,
    pub jellyfin_account_id: String,
    pub jellyfin_playback_app: String,
    pub jellyfin_home_rows: JellyfinHomeRows,
    /// Non-secret sign-out marker saved from the provider worker. Legacy mock
    /// JSON values are migrated on load and sanitize.
    pub jellyfin_signed_out: bool,
    /// Non-secret session-expired marker set when the worker rejects a token.
    pub jellyfin_session_expired: bool,
    /// A local credential deletion failed after expiry; retried on restart/auth.
    pub jellyfin_credential_delete_failed: bool,
    /// A cache clear/invalidation did not fully complete and remains gated.
    pub jellyfin_cache_stale: bool,
    #[serde(deserialize_with = "crate::weather::deserialize_enabled")]
    pub show_weather: bool,
    #[serde(deserialize_with = "crate::weather::deserialize_location")]
    pub weather_location: Option<Location>,
    #[serde(deserialize_with = "crate::weather::deserialize_unit")]
    pub temperature_unit: Unit,
    #[serde(deserialize_with = "crate::i18n::deserialize_language")]
    pub language: Language,
    /// Applied at launch because MSAA is selected when SDL creates the GL window.
    #[serde(deserialize_with = "crate::text_rendering::deserialize")]
    pub text_rendering: crate::text_rendering::TextRendering,
    /// Applied at launch. None selects the platform default, false forces full redraw.
    pub partial_redraw: Option<bool>,
    #[serde(deserialize_with = "crate::wallpaper_cycle::deserialize")]
    pub wallpaper_cycle: bool,
    #[serde(deserialize_with = "crate::wallpaper_cycle::deserialize_interval")]
    pub wallpaper_interval_minutes: crate::wallpaper_cycle::Interval,
    pub wallpaper_gradient: bool,
    /// With the gradient on: uploaded photos get the subtle, photo-aware one instead.
    pub subtle_photo_gradient: bool,
    /// Unix seconds of the last automatic or chosen wallpaper change, for the timed modes.
    pub wallpaper_changed: u64,
    /// Settings › Control Center › Device Pairing: paired devices may change settings.
    pub web_access: bool,
    /// Local-only guest network credentials; never exposed through companion settings.
    pub guest_wifi: bool,
    pub guest_wifi_ssid: String,
    pub guest_wifi_password: String,
    /// Device Pairing › Full Control, through the TV's remote-app interface.
    pub tv_remote: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            whats_new: crate::whats_new::Receipt::fresh(),
            show_whats_new: true,
            update_notifications: true,
            extra_crypto: vec![],
            extra_stocks: vec![],
            lua_widgets: Default::default(),
            extra_weather: vec![],
            weather_style: WeatherStyle::default(),
            crypto: crate::markets::Settings::default(),
            stocks: crate::markets::Settings {
                position: HomeWidget::Stocks.default_position(),
                ..Default::default()
            },
            show_weather_forecast: false,
            weather_forecast_position: HomeWidget::WeatherForecast.default_position(),
            weather_forecast_small: false,
            weather_small: false,
            weather_show_location: true,
            weather_show_icon: true,
            weather_icons: WeatherIconStyle::default(),
            app_sorting: AppSorting::default(),
            app_drawer_style: AppDrawerStyle::default(),
            show_drawer_app_names: false,
            smooth_drawer_fade: true,
            keyboard_keycode_text: false,
            app_launch_counts: BTreeMap::new(),
            greeting_position: HomeWidget::Greeting.default_position(),
            weather_position: HomeWidget::Weather.default_position(),
            legacy_date_position: None,
            favorites: None,
            custom_tiles: vec![],
            shortcut_widgets: Default::default(),
            hidden: vec![],
            background: DEFAULT_BACKGROUND.into(),
            deleted_backgrounds: vec![],
            clock_hour_24: None,
            legacy_hour_24: None,
            reduced_motion: false,
            switcher_style: SwitcherStyle::default(),
            switcher_clock: false,
            ui_sounds: false,
            show_seconds: false,
            show_greeting: true,
            greeting_name: String::new(),
            show_date: true,
            date_format: DateFormat::default(),
            input_modes: BTreeMap::new(),
            input_names: BTreeMap::new(),
            input_icons: BTreeMap::new(),
            discovery_preferred_apps: BTreeMap::new(),
            jellyfin_server_url: String::new(),
            jellyfin_server_name: String::new(),
            jellyfin_server_id: String::new(),
            jellyfin_account_name: String::new(),
            jellyfin_account_id: String::new(),
            jellyfin_playback_app: String::new(),
            jellyfin_home_rows: JellyfinHomeRows::default(),
            jellyfin_signed_out: false,
            jellyfin_session_expired: false,
            jellyfin_credential_delete_failed: false,
            jellyfin_cache_stale: false,
            show_weather: true,
            weather_location: None,
            temperature_unit: Unit::Celsius,
            language: Language::En,
            text_rendering: crate::text_rendering::TextRendering::default(),
            partial_redraw: None,
            wallpaper_cycle: false,
            wallpaper_interval_minutes: Default::default(),
            wallpaper_gradient: true,
            subtle_photo_gradient: false,
            wallpaper_changed: 0,
            web_access: false,
            guest_wifi: false,
            guest_wifi_ssid: String::new(),
            guest_wifi_password: String::new(),
            tv_remote: false,
        }
    }
}

/// Preference keys omitted from state dumps because they hold credentials, IDs or secrets.
pub(crate) fn sensitive_preference_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    let sensitive_part = |part: &str| {
        matches!(
            part,
            "password" | "token" | "secret" | "credential" | "credentials" | "code"
        )
    };
    key == "jellyfin_account_id"
        || key == "jellyfin_server_id"
        || key.ends_with("_account_id")
        || key.split(['_', '-']).any(sensitive_part)
        || key.ends_with("code")
        || key.contains("credential")
}

impl Preferences {
    /// JSON for state dumps: non-secret preferences only, without account IDs or credentials.
    pub fn redacted_dump(&self) -> serde_json::Value {
        let mut value = serde_json::to_value(self).unwrap_or(serde_json::Value::Null);
        if let Some(fields) = value.as_object_mut() {
            fields.retain(|key, _| !sensitive_preference_key(key));
        }
        value
    }

    pub fn hour_24_clock(&self, tv_hour_24: Option<bool>) -> bool {
        self.clock_hour_24
            .or(tv_hour_24)
            .unwrap_or(self.language != crate::i18n::Language::En)
    }

    /// Standard Wi-Fi QR payload. Escape every delimiter, including quotes and backslashes.
    pub fn guest_wifi_payload(&self) -> Option<String> {
        let ssid = &self.guest_wifi_ssid;
        let password = &self.guest_wifi_password;
        if !self.guest_wifi
            || ssid.is_empty()
            || ssid.len() > 32
            || ssid.chars().any(char::is_control)
            || (!password.is_empty()
                && (password.len() < 8
                    || password.len() > 63
                    || !password.is_ascii()
                    || password.chars().any(char::is_control)))
        {
            return None;
        }
        let escape = |value: &str| {
            let mut escaped = String::new();
            for ch in value.chars() {
                if matches!(ch, '\\' | ';' | ',' | ':' | '"') {
                    escaped.push('\\');
                }
                escaped.push(ch);
            }
            escaped
        };
        Some(format!(
            "WIFI:T:{};S:{};P:{};;",
            if password.is_empty() { "nopass" } else { "WPA" },
            escape(ssid),
            escape(password)
        ))
    }

    pub fn widgets(&self) -> Vec<HomeWidget> {
        HomeWidget::ALL
            .into_iter()
            .chain((0..self.extra_crypto.len()).map(|i| HomeWidget::ExtraCrypto(i as u8)))
            .chain((0..self.extra_stocks.len()).map(|i| HomeWidget::ExtraStocks(i as u8)))
            .chain((0..self.extra_weather.len()).map(|i| HomeWidget::ExtraWeather(i as u8)))
            .chain(self.lua_widgets.keys().copied().map(HomeWidget::Lua))
            .chain(
                self.shortcut_widgets
                    .keys()
                    .copied()
                    .map(HomeWidget::Shortcut),
            )
            .collect()
    }

    pub fn addable_widgets(&self) -> impl Iterator<Item = HomeWidget> + '_ {
        HomeWidget::ALL
            .into_iter()
            .filter_map(|kind| self.available_widget(kind))
            .chain(
                self.lua_widgets
                    .iter()
                    .filter(|(_, s)| !s.enabled)
                    .map(|(&i, _)| HomeWidget::Lua(i)),
            )
            .chain(
                self.shortcut_widgets
                    .iter()
                    .filter(|(_, s)| !s.enabled)
                    .map(|(&i, _)| HomeWidget::Shortcut(i)),
            )
    }

    pub fn weather_settings(&self, widget: HomeWidget) -> WeatherWidgetSettings {
        if let HomeWidget::ExtraWeather(i) = widget {
            return self.extra_weather[usize::from(i)].clone();
        }
        WeatherWidgetSettings {
            enabled: self.has_widget(widget),
            position: self.widget_position(widget),
            location: self.weather_location.clone(),
            unit: self.temperature_unit,
            small: if widget == HomeWidget::WeatherForecast {
                self.weather_forecast_small
            } else {
                self.weather_small
            },
            style: self.weather_style,
            show_location: self.weather_show_location,
            show_icon: self.weather_show_icon,
            icons: self.weather_icons,
        }
    }

    pub fn edit_weather(
        &mut self,
        widget: HomeWidget,
        edit: impl FnOnce(&mut WeatherWidgetSettings),
    ) {
        let mut config = self.weather_settings(widget);
        edit(&mut config);
        if let HomeWidget::ExtraWeather(i) = widget {
            self.extra_weather[usize::from(i)] = config;
        } else {
            self.set_widget_present(widget, config.enabled);
            self.set_widget_position(widget, config.position);
            self.weather_location = config.location;
            self.temperature_unit = config.unit;
            if widget == HomeWidget::WeatherForecast {
                self.weather_forecast_small = config.small;
            } else {
                self.weather_small = config.small;
            }
            self.weather_style = config.style;
            self.weather_show_location = config.show_location;
            self.weather_show_icon = config.show_icon;
            self.weather_icons = config.icons;
        }
    }

    pub fn available_widget(&self, kind: HomeWidget) -> Option<HomeWidget> {
        self.widgets()
            .into_iter()
            .find(|widget| widget.kind() == kind && !self.has_widget(*widget))
            .or(match kind {
                HomeWidget::Weather if self.extra_weather.len() < HOME_GRID_CELLS => {
                    Some(HomeWidget::ExtraWeather(self.extra_weather.len() as u8))
                }
                HomeWidget::Crypto if self.extra_crypto.len() < HOME_GRID_CELLS => {
                    Some(HomeWidget::ExtraCrypto(self.extra_crypto.len() as u8))
                }
                HomeWidget::Stocks if self.extra_stocks.len() < HOME_GRID_CELLS => {
                    Some(HomeWidget::ExtraStocks(self.extra_stocks.len() as u8))
                }
                _ => None,
            })
    }

    pub fn prepare_widget(&mut self, widget: HomeWidget) {
        match widget {
            HomeWidget::ExtraWeather(i) if usize::from(i) == self.extra_weather.len() => {
                self.extra_weather.push(WeatherWidgetSettings::default())
            }
            HomeWidget::ExtraCrypto(i) if usize::from(i) == self.extra_crypto.len() => {
                self.extra_crypto.push(Default::default())
            }
            HomeWidget::ExtraStocks(i) if usize::from(i) == self.extra_stocks.len() => {
                self.extra_stocks.push(Default::default())
            }
            _ => {}
        }
    }

    pub fn widget_span(&self, widget: HomeWidget) -> (u8, u8) {
        if let HomeWidget::Lua(i) = widget
            && let Some(s) = self.lua_widgets.get(&i)
        {
            return (s.manifest.width, s.manifest.height);
        }
        if widget == HomeWidget::WeatherForecast && self.weather_forecast_small {
            return (2, 2);
        }
        if widget.kind() == HomeWidget::Weather {
            let config = self.weather_settings(widget);
            if config.small {
                (1, 1)
            } else if config.style == WeatherStyle::OneLine {
                (2, 1)
            } else {
                widget.span()
            }
        } else {
            widget.span()
        }
    }

    pub fn widget_fits(&self, widget: HomeWidget, position: WidgetPosition) -> bool {
        if !widget.is_weather() && !matches!(widget, HomeWidget::Lua(_)) {
            return position.fits(widget);
        }
        let (w, h) = self.widget_span(widget);
        usize::from(position.column) + usize::from(w) <= HOME_GRID_COLUMNS
            && usize::from(position.row) + usize::from(h) <= HOME_GRID_ROWS
    }

    #[cfg(test)]
    pub fn toggle_weather_size(&mut self) {
        self.toggle_weather_widget_size(HomeWidget::Weather);
    }

    pub fn toggle_weather_widget_size(&mut self, widget: HomeWidget) {
        self.edit_weather(widget, |config| config.small = !config.small);
        if !self.relocate_weather_widget(widget) {
            self.edit_weather(widget, |config| config.small = !config.small);
        }
    }

    pub fn set_weather_widget_style(&mut self, widget: HomeWidget, style: WeatherStyle) {
        let previous = self.weather_settings(widget).style;
        self.edit_weather(widget, |config| config.style = style);
        if !self.relocate_weather_widget(widget) {
            self.edit_weather(widget, |config| config.style = previous);
        }
    }

    fn relocate_weather_widget(&mut self, widget: HomeWidget) -> bool {
        // Expanding at an edge or beside Greeting needs a new valid anchor.
        if !self.can_place_widget(widget, self.widget_position(widget)) {
            if let Some(position) = (0..HOME_GRID_CELLS)
                .filter_map(WidgetPosition::from_cell)
                .find(|position| self.can_place_widget(widget, *position))
            {
                self.set_widget_position(widget, position);
            } else {
                return false;
            }
        }
        true
    }

    pub fn app_sort_key<'a>(&self, app: &'a App) -> (std::cmp::Reverse<u64>, String, &'a str) {
        let count = match self.app_sorting {
            AppSorting::Alphabetical => 0,
            AppSorting::Usage => self.app_launch_counts.get(&app.id).copied().unwrap_or(0),
        };
        (std::cmp::Reverse(count), app.title.to_lowercase(), &app.id)
    }

    pub fn weather_visible(&self) -> bool {
        self.show_weather || self.show_weather_forecast
    }

    pub fn widget_position(&self, widget: HomeWidget) -> WidgetPosition {
        match widget {
            HomeWidget::Greeting => self.greeting_position,
            HomeWidget::Weather => self.weather_position,
            HomeWidget::WeatherForecast => self.weather_forecast_position,
            HomeWidget::Crypto => self.crypto.position,
            HomeWidget::Stocks => self.stocks.position,
            HomeWidget::Shortcut(i) => self
                .shortcut_widgets
                .get(&i)
                .map_or_else(WidgetPosition::default, |s| s.position),
            HomeWidget::Lua(i) => self
                .lua_widgets
                .get(&i)
                .map_or_else(WidgetPosition::default, |s| s.position),
            HomeWidget::ExtraWeather(i) => self.extra_weather[usize::from(i)].position,
            HomeWidget::ExtraCrypto(i) => self.extra_crypto[usize::from(i)].position,
            HomeWidget::ExtraStocks(i) => self.extra_stocks[usize::from(i)].position,
        }
    }

    pub fn has_widget(&self, widget: HomeWidget) -> bool {
        match widget {
            HomeWidget::Greeting => self.show_greeting,
            HomeWidget::Weather => self.show_weather,
            HomeWidget::WeatherForecast => self.show_weather_forecast,
            HomeWidget::Crypto => self.crypto.enabled,
            HomeWidget::Stocks => self.stocks.enabled,
            HomeWidget::Shortcut(i) => self.shortcut_widgets.get(&i).is_some_and(|s| s.enabled),
            HomeWidget::Lua(i) => self.lua_widgets.get(&i).is_some_and(|s| s.enabled),
            HomeWidget::ExtraWeather(i) => self
                .extra_weather
                .get(usize::from(i))
                .is_some_and(|s| s.enabled),
            HomeWidget::ExtraCrypto(i) => self
                .extra_crypto
                .get(usize::from(i))
                .is_some_and(|s| s.enabled),
            HomeWidget::ExtraStocks(i) => self
                .extra_stocks
                .get(usize::from(i))
                .is_some_and(|s| s.enabled),
        }
    }

    /// Restore widget membership and placement without discarding configuration.
    pub fn reset_widgets(&mut self) -> bool {
        let changed = self.widgets().into_iter().any(|widget| {
            self.has_widget(widget) != matches!(widget, HomeWidget::Greeting | HomeWidget::Weather)
                || self.widget_position(widget) != widget.default_position()
        });
        for widget in self.widgets() {
            self.set_widget_present(
                widget,
                matches!(widget, HomeWidget::Greeting | HomeWidget::Weather),
            );
            self.set_widget_position(widget, widget.default_position());
        }
        self.legacy_date_position = None;
        changed
    }

    pub fn set_widget_present(&mut self, widget: HomeWidget, present: bool) {
        match widget {
            HomeWidget::Greeting => self.show_greeting = present,
            HomeWidget::Weather => self.show_weather = present,
            HomeWidget::WeatherForecast => self.show_weather_forecast = present,
            HomeWidget::Crypto => self.crypto.enabled = present,
            HomeWidget::Stocks => self.stocks.enabled = present,
            HomeWidget::Shortcut(i) => {
                if let Some(s) = self.shortcut_widgets.get_mut(&i) {
                    s.enabled = present;
                }
            }
            HomeWidget::Lua(i) => {
                if let Some(s) = self.lua_widgets.get_mut(&i) {
                    s.enabled = present;
                }
            }
            HomeWidget::ExtraWeather(i) => self.extra_weather[usize::from(i)].enabled = present,
            HomeWidget::ExtraCrypto(i) => self.extra_crypto[usize::from(i)].enabled = present,
            HomeWidget::ExtraStocks(i) => self.extra_stocks[usize::from(i)].enabled = present,
        }
    }

    pub fn widget_at(&self, position: WidgetPosition) -> Option<HomeWidget> {
        self.widgets().into_iter().find(|widget| {
            let anchor = self.widget_position(*widget);
            let (w, h) = self.widget_span(*widget);
            self.has_widget(*widget)
                && position.column >= anchor.column
                && position.row >= anchor.row
                && u16::from(position.column) < u16::from(anchor.column) + u16::from(w)
                && u16::from(position.row) < u16::from(anchor.row) + u16::from(h)
        })
    }

    pub fn can_place_widget(&self, widget: HomeWidget, position: WidgetPosition) -> bool {
        self.widget_fits(widget, position)
            && self
                .widgets()
                .into_iter()
                .filter(|other| *other != widget && self.has_widget(*other))
                .all(|other| {
                    !position.overlaps(
                        self.widget_span(widget),
                        self.widget_position(other),
                        self.widget_span(other),
                    )
                })
    }

    pub fn place_widget(&mut self, widget: HomeWidget, position: WidgetPosition) -> bool {
        if !self.can_place_widget(widget, position) || self.widget_position(widget) == position {
            return false;
        }
        self.set_widget_position(widget, position);
        true
    }

    fn set_widget_position(&mut self, widget: HomeWidget, position: WidgetPosition) {
        match widget {
            HomeWidget::Greeting => self.greeting_position = position,
            HomeWidget::Weather => self.weather_position = position,
            HomeWidget::WeatherForecast => self.weather_forecast_position = position,
            HomeWidget::Crypto => self.crypto.position = position,
            HomeWidget::Stocks => self.stocks.position = position,
            HomeWidget::Shortcut(i) => {
                if let Some(s) = self.shortcut_widgets.get_mut(&i) {
                    s.position = position;
                }
            }
            HomeWidget::Lua(i) => {
                if let Some(s) = self.lua_widgets.get_mut(&i) {
                    s.position = position;
                }
            }
            HomeWidget::ExtraWeather(i) => self.extra_weather[usize::from(i)].position = position,
            HomeWidget::ExtraCrypto(i) => self.extra_crypto[usize::from(i)].position = position,
            HomeWidget::ExtraStocks(i) => self.extra_stocks[usize::from(i)].position = position,
        }
    }

    pub fn favorites(&self, apps: &[App]) -> Vec<String> {
        self.favorites.clone().unwrap_or_else(|| {
            let mut ids = Vec::new();
            for brand in [
                "netflix",
                "youtube",
                "apple-tv",
                "disney-plus",
                "prime-video",
                "live-tv",
            ] {
                if let Some(app) = apps.iter().find(|app| app.brand == brand) {
                    ids.push(app.id.clone());
                }
            }
            for app in apps {
                if ids.len() >= 6 {
                    break;
                }
                if !ids.contains(&app.id) {
                    ids.push(app.id.clone());
                }
            }
            ids
        })
    }

    pub fn shortcut(&self, index: u8) -> Option<&CustomTile> {
        self.custom_tile(&self.shortcut_widgets.get(&index)?.id)
    }

    pub fn shortcut_visible(&self, id: &str) -> bool {
        self.shortcut_widgets
            .values()
            .any(|s| s.id == id && s.enabled)
    }

    // Keep slot identities stable across companion edits and deletions. Only
    // newly discovered shortcuts are placed. A hidden or unplaced one stays so.
    fn sync_shortcuts(&mut self) {
        let mut known = HashSet::new();
        self.shortcut_widgets.retain(|_, s| {
            self.custom_tiles.iter().any(|t| t.id == s.id) && known.insert(s.id.clone())
        });
        let new: Vec<_> = self
            .custom_tiles
            .iter()
            .filter(|t| !known.contains(&t.id))
            .map(|t| t.id.clone())
            .collect();
        for id in new {
            let Some(slot) = (0..=u8::MAX).find(|i| !self.shortcut_widgets.contains_key(i)) else {
                break;
            };
            let free = (0..HOME_GRID_CELLS)
                .filter_map(WidgetPosition::from_cell)
                .find(|p| self.can_place_widget(HomeWidget::Shortcut(slot), *p));
            self.shortcut_widgets.insert(
                slot,
                ShortcutPlacement {
                    enabled: free.is_some(),
                    id,
                    position: free.unwrap_or_default(),
                },
            );
        }
        if let Some(ids) = &mut self.favorites {
            ids.retain(|id| !id.starts_with(CUSTOM_TILE_PREFIX));
        }
        self.hidden.retain(|id| !id.starts_with(CUSTOM_TILE_PREFIX));
    }

    pub fn custom_tile(&self, id: &str) -> Option<&CustomTile> {
        self.custom_tiles.iter().find(|tile| tile.id == id)
    }

    pub fn remove_tile(&mut self, id: &str) -> Option<CustomTile> {
        let index = self.custom_tiles.iter().position(|tile| tile.id == id)?;
        self.shortcut_widgets.retain(|_, s| s.id != id);
        Some(self.custom_tiles.remove(index))
    }

    pub fn input_visible(&self, input: &Input) -> bool {
        match self.input_modes.get(&input.id).copied().unwrap_or_default() {
            InputMode::On => true,
            InputMode::Off => false,
            InputMode::Auto => input.connected == Some(true),
        }
    }

    pub fn input_name(&self, input: &Input) -> Option<&str> {
        self.input_names.get(&input.id).map(String::as_str)
    }

    /// The custom name, otherwise the TV input port or the storage device's name.
    pub fn input_title<'a>(&'a self, input: &'a Input) -> &'a str {
        self.input_name(input).unwrap_or(if input.is_usb_storage() {
            &input.title
        } else {
            &input.port
        })
    }

    /// Saves a cleaned name; an empty name restores the port title.
    pub fn set_input_name(&mut self, id: &str, name: &str) -> bool {
        if !valid_app_id(id) {
            return false;
        }
        let name = clean_input_name(name);
        if name.is_empty() {
            self.input_names.remove(id).is_some()
        } else {
            self.input_names.insert(id.into(), name.clone()) != Some(name)
        }
    }

    pub fn input_icon(&self, id: &str) -> Option<&'static str> {
        self.input_icons.get(id).and_then(|saved| {
            INPUT_ICONS
                .iter()
                .find(|(icon, _)| *icon == saved)
                .map(|(icon, _)| *icon)
        })
    }

    /// An empty icon restores automatic detection. Unknown assets are never saved.
    pub fn set_input_icon(&mut self, id: &str, icon: &str) -> bool {
        if !valid_app_id(id) {
            return false;
        }
        if icon.is_empty() {
            return self.input_icons.remove(id).is_some();
        }
        if !INPUT_ICONS.iter().any(|(known, _)| *known == icon) {
            return false;
        }
        self.input_icons.insert(id.into(), icon.into()) != Some(icon.into())
    }

    pub fn sanitize(&mut self) {
        if self.weather_style == WeatherStyle::NoIcon {
            self.weather_style = WeatherStyle::Standard;
            self.weather_icons = WeatherIconStyle::None;
        }
        if self.weather_icons == WeatherIconStyle::None {
            self.weather_icons = WeatherIconStyle::default();
            self.weather_show_icon = false;
        }
        for config in &mut self.extra_weather {
            if config.style == WeatherStyle::NoIcon {
                config.style = WeatherStyle::Standard;
                config.icons = WeatherIconStyle::None;
            }
            if config.icons == WeatherIconStyle::None {
                config.icons = WeatherIconStyle::default();
                config.show_icon = false;
            }
        }
        self.greeting_name = clean_input_name(&self.greeting_name);
        self.extra_crypto.truncate(HOME_GRID_CELLS);
        self.extra_stocks.truncate(HOME_GRID_CELLS);
        self.extra_weather.truncate(HOME_GRID_CELLS);
        self.lua_widgets.retain(|_, s| s.valid());
        for widget in self.lua_widgets.values_mut() {
            widget.upgrade_solar();
            let m = &mut widget.manifest;
            if m.sizes.is_empty() {
                m.sizes.push([m.width, m.height]);
            }
        }
        for config in &mut self.extra_crypto {
            config.sanitize(HomeWidget::Crypto);
        }
        for config in &mut self.extra_stocks {
            config.sanitize(HomeWidget::Stocks);
        }
        self.crypto.sanitize(HomeWidget::Crypto);
        self.stocks.sanitize(HomeWidget::Stocks);
        // Collapse the previous draft's untouched separate-Date arrangement.
        // Custom Greeting/Weather anchors remain unchanged.
        if self.legacy_date_position.take().is_some()
            && self.show_greeting
            && self.show_weather
            && self.greeting_position == (WidgetPosition { column: 0, row: 1 })
            && self.weather_position == (WidgetPosition { column: 0, row: 2 })
        {
            self.greeting_position = HomeWidget::Greeting.default_position();
            self.weather_position = HomeWidget::Weather.default_position();
        }
        // Older versions always serialized `"hour_24": false` as the default, so only
        // legacy `true` carries an unambiguous user choice; `false` migrates to `None`.
        if self.legacy_hour_24.take() == Some(true) && self.clock_hour_24.is_none() {
            self.clock_hour_24 = Some(true);
        }
        let mut placed = Vec::new();
        for widget in self.widgets() {
            if !self.has_widget(widget) {
                if !self.widget_fits(widget, self.widget_position(widget)) {
                    self.set_widget_position(widget, widget.default_position());
                }
                continue;
            }
            let valid = |position: WidgetPosition| {
                self.widget_fits(widget, position)
                    && placed.iter().all(|other| {
                        !position.overlaps(
                            self.widget_span(widget),
                            self.widget_position(*other),
                            self.widget_span(*other),
                        )
                    })
            };
            if !valid(self.widget_position(widget)) {
                let position = std::iter::once(widget.default_position())
                    .chain((0..HOME_GRID_CELLS).filter_map(WidgetPosition::from_cell))
                    .find(|position| valid(*position));
                let Some(position) = position else {
                    self.set_widget_present(widget, false);
                    continue;
                };
                self.set_widget_position(widget, position);
            }
            placed.push(widget);
        }
        if !BACKGROUNDS.iter().any(|(id, _)| *id == self.background)
            && !crate::wallpapers::valid_id(&self.background)
        {
            self.background = DEFAULT_BACKGROUND.into();
        }
        let mut seen = HashSet::new();
        self.deleted_backgrounds.retain(|id| {
            id != &self.background
                && BACKGROUNDS.iter().any(|(known, _)| *known == id)
                && seen.insert(id.clone())
        });
        fn clean(ids: &mut Vec<String>) {
            let mut seen = HashSet::new();
            ids.retain(|id| valid_app_id(id) && seen.insert(id.clone()));
            ids.truncate(1000);
        }
        if let Some(ids) = &mut self.favorites {
            clean(ids);
        }
        clean(&mut self.hidden);
        {
            let mut seen = HashSet::new();
            for tile in &mut self.custom_tiles {
                tile.title = clean_input_name(&tile.title);
                tile.url = tile.url.trim().into();
                if tile.icon() != tile.icon {
                    tile.icon.clear();
                }
            }
            self.custom_tiles.retain(|tile| {
                valid_app_id(&tile.id)
                    && tile.id.starts_with(CUSTOM_TILE_PREFIX)
                    && !tile.title.is_empty()
                    && valid_tile_url(&tile.url)
                    && seen.insert(tile.id.clone())
            });
            self.custom_tiles.truncate(TILE_LIMIT);
        }
        self.sync_shortcuts();
        self.input_icons.retain(|id, icon| {
            valid_app_id(id) && INPUT_ICONS.iter().any(|(known, _)| *known == icon)
        });
        if !self.jellyfin_playback_app.is_empty()
            && !crate::discovery::playback::valid_jellyfin_playback_app(&self.jellyfin_playback_app)
        {
            self.jellyfin_playback_app.clear();
        }
        if self.jellyfin_playback_app.is_empty() {
            let mut jellyfin_apps = self
                .discovery_preferred_apps
                .iter()
                .filter(|(key, _)| key.starts_with("jellyfin:"))
                .map(|(key, app)| {
                    (crate::discovery::model::valid_preference_key(key)
                        && crate::discovery::playback::valid_jellyfin_playback_app(app))
                    .then_some(app.as_str())
                });
            if let Some(first) = jellyfin_apps.next()
                && first.is_some()
                && jellyfin_apps.all(|app| app == first)
            {
                self.jellyfin_playback_app = first.unwrap().to_owned();
            }
        }
        self.discovery_preferred_apps.clear();
        self.jellyfin_server_url = self
            .jellyfin_server_url
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(2048)
            .collect();
        self.jellyfin_server_name = clean_input_name(&self.jellyfin_server_name);
        self.jellyfin_server_id = self
            .jellyfin_server_id
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(128)
            .collect();
        self.jellyfin_account_name = clean_input_name(&self.jellyfin_account_name);
        self.jellyfin_account_id = self
            .jellyfin_account_id
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(128)
            .collect();
        if self.jellyfin_account_id.is_empty() {
            self.jellyfin_account_name.clear();
            self.jellyfin_server_id.clear();
        }
        // Legacy Phase 6 mock/demo values are migration-only and never a real session.
        if self.jellyfin_signed_out || self.jellyfin_account_id == "demo-account" {
            self.jellyfin_account_id.clear();
            self.jellyfin_account_name.clear();
            self.jellyfin_server_id.clear();
            if self.jellyfin_signed_out {
                self.jellyfin_session_expired = false;
                self.jellyfin_credential_delete_failed = false;
            }
        }
        if self.jellyfin_session_expired {
            // Expired sessions never keep account metadata connected.
            self.jellyfin_account_id.clear();
            self.jellyfin_account_name.clear();
            self.jellyfin_server_id.clear();
            self.jellyfin_signed_out = false;
        }
        if self.jellyfin_server_url == "http://jellyfin.local"
            && self.jellyfin_server_name == "Demo Jellyfin"
        {
            self.jellyfin_server_url.clear();
            self.jellyfin_server_name.clear();
            self.jellyfin_server_id.clear();
        }
        self.input_modes.retain(|id, _| valid_app_id(id));
        self.input_names = std::mem::take(&mut self.input_names)
            .into_iter()
            .filter(|(id, _)| valid_app_id(id))
            .map(|(id, name)| (id, clean_input_name(&name)))
            .filter(|(_, name)| !name.is_empty())
            .take(128)
            .collect();
    }
}

/// Every bundled device SVG offered by the native input icon picker.
pub const INPUT_ICONS: [(&str, &str); 16] = [
    ("hdmi", "inputIconHdmi"),
    ("usb", "inputIconUsb"),
    ("apple-tv", "inputIconAppleTv"),
    ("computer", "inputIconComputer"),
    ("console", "inputIconConsole"),
    ("playstation", "inputIconPlaystation"),
    ("shield", "inputIconShield"),
    ("steam", "inputIconSteam"),
    ("streamer", "inputIconStreamer"),
    ("switch", "inputIconSwitch"),
    ("switch2", "inputIconSwitch2"),
    ("sony", "inputIconSony"),
    ("dvd", "inputIconDvd"),
    ("blu-ray", "inputIconBluRay"),
    ("disk", "inputIconDisk"),
    ("xbox", "inputIconXbox"),
];

pub const INPUT_NAME_LIMIT: usize = 40;

pub fn clean_input_name(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control()).collect();
    let clean: String = clean.trim().chars().take(INPUT_NAME_LIMIT).collect();
    clean.trim_end().into()
}

/// The id for a new tile titled `title`, unique among `tiles`.
pub fn new_tile_id(tiles: &[CustomTile], title: &str) -> String {
    let slug: String = title
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(48)
        .collect();
    let slug = match slug.trim_end_matches('-') {
        "" => "tile",
        slug => slug,
    };
    let base = format!("{CUSTOM_TILE_PREFIX}{slug}");
    (1..)
        .map(|n| {
            if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            }
        })
        .find(|id| !tiles.iter().any(|tile| &tile.id == id))
        .unwrap()
}

/// Whether the URL uses https, and the address after the scheme.
pub fn split_tile_url(url: &str) -> Option<(bool, &str)> {
    let start = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    if start.starts_with("https://") {
        Some((true, &url[8..]))
    } else if start.starts_with("http://") {
        Some((false, &url[7..]))
    } else {
        None
    }
}

/// Whether the URL can be sent as typed. It must parse with the request
/// client's URI rules and name a host, so a tile never saves with an address
/// that only fails once it is pressed.
pub fn valid_tile_url(url: &str) -> bool {
    split_tile_url(url).is_some()
        && url.chars().count() <= TILE_URL_LIMIT
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
        && url.parse::<ureq::http::Uri>().is_ok_and(|uri| {
            uri.authority()
                .is_some_and(|authority| valid_tile_authority(authority.as_str()))
        })
}

/// Host and optional port after any user info: a host name, an IPv4 address
/// or a bracketed IPv6 address, then a port from 1 to 65535.
fn valid_tile_authority(authority: &str) -> bool {
    let address = authority.rsplit('@').next().unwrap_or_default();
    let (host, port) = match address.strip_prefix('[') {
        Some(rest) => match rest.split_once(']') {
            Some((ip, port)) if ip.parse::<std::net::Ipv6Addr>().is_ok() => (None, port),
            _ => return false,
        },
        None => match address.find(':') {
            Some(colon) => (Some(&address[..colon]), &address[colon..]),
            None => (Some(address), ""),
        },
    };
    let valid_port = port.is_empty()
        || port.strip_prefix(':').is_some_and(|digits| {
            !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && digits.parse::<u16>().is_ok_and(|port| port != 0)
        });
    valid_port && host.is_none_or(valid_host_name)
}

/// DNS-style labels, or a dotted IPv4 address when every label is a number.
fn valid_host_name(host: &str) -> bool {
    let labels: Vec<_> = host.split('.').collect();
    if labels
        .iter()
        .all(|label| !label.is_empty() && label.bytes().all(|b| b.is_ascii_digit()))
    {
        return host.parse::<std::net::Ipv4Addr>().is_ok();
    }
    host.len() <= 253
        && labels.iter().all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

pub fn valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .split(['.', '_', '-'])
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
}

pub fn demo_inventory() -> Inventory {
    let mut inventory = Inventory {
        apps: [
            ("com.webos.app.livetv", "Live TV"),
            ("netflix", "Netflix"),
            ("youtube.leanback.v4", "YouTube"),
            ("com.apple.appletv", "Apple TV"),
            ("com.disney.disneyplus-prod", "Disney+"),
            ("amazon", "Prime Video"),
            ("plex", "Plex"),
            ("spotify-beehive", "Spotify"),
            ("org.jellyfin.webos", "Jellyfin"),
            ("org.xbmc.kodi", "Kodi"),
            ("com.limelight.webos", "Moonlight"),
            ("org.webosbrew.hbchannel", "Homebrew Channel"),
            ("com.webos.app.browser", "Web Browser"),
            ("com.arte.tv", "ARTE"),
            ("de.zdf.app.zdfm3", "ZDF"),
            ("ard.mediathek", "Das Erste"),
            ("coupangplay", "Coupang Play"),
            ("com.frograms.watchaplay.webos", "Watcha Play"),
            ("pooq", "Wavve"),
            ("com.cmb.rainbowtv", "Rainbow TV"),
            ("com.lgtvod.kr.app", "LG TV VOD"),
            ("com.webos.app.igallery", "올레드 갤러리"),
            ("com.webos.app.roomconnect", "룸투룸 셰어"),
        ]
        .into_iter()
        .map(|(id, title)| App::new(id, title))
        .collect(),
        inputs: vec![
            Input {
                id: "com.webos.app.hdmi1".into(),
                title: "PlayStation 5".into(),
                port: "HDMI 1".into(),
                connected: Some(true),
                signal: None,
            },
            Input {
                id: "com.webos.app.hdmi2".into(),
                title: "Apple TV".into(),
                port: "HDMI 2".into(),
                connected: Some(true),
                signal: None,
            },
            Input {
                id: "com.webos.app.hdmi3".into(),
                title: "HDMI 3".into(),
                port: "HDMI 3".into(),
                connected: Some(false),
                signal: None,
            },
        ],
    };
    // Desktop-only artwork gallery. TV inventory is always read from services.
    for brand in crate::branding::BRANDS {
        if !inventory.apps.iter().any(|app| app.brand == brand.key) {
            inventory.apps.push(App::new(brand.ids[0], brand.title));
        }
    }
    inventory
}

/// Shared picker order for the TV and companion. None follows the TV.
pub const CLOCK_FORMATS: [(Option<bool>, &str); 3] = [
    (None, "stateAuto"),
    (Some(false), "hour12"),
    (Some(true), "hour24"),
];

/// Regions whose preferred hour cycle is 12-hour (`_preferred` `h`) in CLDR 49 `timeData`, sorted.
pub(crate) const TWELVE_HOUR_REGIONS: [&str; 99] = [
    "AE", "AG", "AL", "AS", "AU", "BB", "BD", "BH", "BM", "BN", "BO", "BS", "BT", "CA", "CO", "CR",
    "CU", "CY", "DJ", "DM", "DO", "DZ", "EC", "EG", "EH", "ER", "ET", "FJ", "FM", "GD", "GH", "GM",
    "GR", "GT", "GU", "GY", "HK", "HN", "IN", "IQ", "JM", "JO", "KH", "KI", "KN", "KP", "KR", "KW",
    "KY", "LB", "LC", "LR", "LS", "LY", "MH", "MO", "MP", "MR", "MW", "MX", "MY", "NA", "NI", "NZ",
    "OM", "PA", "PE", "PG", "PH", "PK", "PR", "PS", "PW", "QA", "SA", "SB", "SD", "SG", "SL", "SO",
    "SS", "SV", "SY", "SZ", "TC", "TD", "TN", "TO", "TT", "TW", "UM", "US", "VC", "VE", "VG", "VI",
    "VU", "WS", "YE",
];

fn locale_region(tag: &str) -> Option<&str> {
    let base = tag.split(['.', '@']).next()?;
    let mut subtags = base.split(['-', '_']);
    if subtags.next().is_none_or(str::is_empty) {
        return None;
    }
    subtags
        .take_while(|subtag| subtag.len() != 1)
        .find(|subtag| subtag.len() == 2 && subtag.bytes().all(|b| b.is_ascii_alphabetic()))
}

/// The clock format in the TV's `localeInfo` setting: webOS's own 12/24 choice, else the
/// region of the formatting locale (`FMT`, which can differ from the menu language), else
/// of the menu locale, whichever first names a region. None when neither does.
pub fn tv_hour_24(locale_info: &serde_json::Value) -> Option<bool> {
    match locale_info.get("clock").and_then(|clock| clock.as_str()) {
        Some("12") => return Some(false),
        Some("24") => return Some(true),
        _ => {}
    }
    let locales = locale_info.get("locales")?;
    let region = ["FMT", "UI"]
        .iter()
        .find_map(|key| locale_region(locales.get(key)?.as_str()?))?;
    Some(
        TWELVE_HOUR_REGIONS
            .binary_search(&region.to_ascii_uppercase().as_str())
            .is_err(),
    )
}
