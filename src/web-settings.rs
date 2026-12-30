//! The launcher settings a paired phone or computer may change, and how the page labels them.
//! Labels come from the TV's own message catalog, so the page reads like Settings on the TV.
use crate::discovery::playback::Handoff;
use crate::i18n::Language;
use crate::model::{
    AppDrawerStyle, AppSorting, DateFormat, HomeWidget, INPUT_ICONS, InputMode, JellyfinHomeRows,
    Preferences, SwitcherStyle, WeatherIconStyle, WeatherStyle,
};
use crate::text_rendering::TextRendering;
use crate::weather::Unit;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Unique per launcher process so paired pages reset revision tracking after a TV restart.
pub fn content_epoch() -> &'static str {
    static EPOCH: OnceLock<String> = OnceLock::new();
    EPOCH.get_or_init(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        format!("{}-{nanos}", std::process::id())
    })
}

/// The preferences a companion page may change. Lists the launcher keeps itself (favorites,
/// hidden apps, launch counts, tiles, wallpapers) stay out, so a page can never replace them.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub hour_24: Option<bool>,
    pub show_seconds: bool,
    pub language: Language,
    pub app_sorting: AppSorting,
    pub app_drawer_style: AppDrawerStyle,
    pub show_drawer_app_names: bool,
    /// The drawer grid turns opaque before its motion ends.
    pub smooth_drawer_fade: bool,
    pub reduced_motion: bool,
    /// Older pages may omit these settings. Each edit names just one field.
    pub switcher_style: Option<SwitcherStyle>,
    pub switcher_clock: Option<bool>,
    pub ui_sounds: bool,
    /// Older paired pages omit this switch. Only explicit edits may change it.
    #[serde(default)]
    pub show_whats_new: Option<bool>,
    pub update_notifications: Option<bool>,
    pub show_date: bool,
    pub date_format: DateFormat,
    /// The greeting's name; empty greets without one.
    pub greeting_name: String,
    pub temperature_unit: Unit,
    pub weather_style: WeatherStyle,
    /// The Home weather widget: 1 × 1 instead of 2 × 2.
    pub weather_small: bool,
    pub weather_show_location: bool,
    pub weather_show_icon: bool,
    pub weather_icons: WeatherIconStyle,
    /// One of the backgrounds in the catalog; the launcher ignores any other id.
    pub background: String,
    pub wallpaper_cycle: bool,
    /// Omitted by older paired pages, which only toggle rotation.
    pub wallpaper_interval_minutes: Option<crate::wallpaper_cycle::Interval>,
    pub wallpaper_gradient: bool,
    /// With the gradient on: the subtle, photo-aware one for uploaded photos.
    pub subtle_photo_gradient: bool,
    pub text_rendering: TextRendering,
    /// Remote control for the whole TV; the TV itself asks for permission once.
    pub tv_remote: bool,
    /// Disabling access disconnects every browser, but retains trusted devices.
    #[serde(default)]
    pub web_access: bool,
    /// Only the sharing switch is public to paired devices, never network credentials.
    #[serde(default)]
    pub guest_wifi: bool,
}

impl Settings {
    pub fn of(preferences: &Preferences) -> Self {
        Self {
            hour_24: preferences.clock_hour_24,
            show_seconds: preferences.show_seconds,
            language: preferences.language,
            app_sorting: preferences.app_sorting,
            app_drawer_style: preferences.app_drawer_style,
            show_drawer_app_names: preferences.show_drawer_app_names,
            smooth_drawer_fade: preferences.smooth_drawer_fade,
            reduced_motion: preferences.reduced_motion,
            switcher_style: Some(preferences.switcher_style),
            switcher_clock: Some(preferences.switcher_clock),
            ui_sounds: preferences.ui_sounds,
            show_whats_new: Some(preferences.show_whats_new),
            update_notifications: Some(preferences.update_notifications),
            show_date: preferences.show_date,
            date_format: preferences.date_format,
            greeting_name: preferences.greeting_name.clone(),
            temperature_unit: preferences.temperature_unit,
            weather_style: preferences.weather_style,
            weather_small: preferences.weather_small,
            weather_show_location: preferences.weather_show_location,
            weather_show_icon: preferences.weather_show_icon,
            weather_icons: preferences.weather_icons,
            background: preferences.background.clone(),
            wallpaper_cycle: preferences.wallpaper_cycle,
            wallpaper_interval_minutes: Some(preferences.wallpaper_interval_minutes),
            wallpaper_gradient: preferences.wallpaper_gradient,
            subtle_photo_gradient: preferences.subtle_photo_gradient,
            text_rendering: preferences.text_rendering,
            tv_remote: preferences.tv_remote,
            web_access: preferences.web_access,
            guest_wifi: preferences.guest_wifi,
        }
    }

    /// The greeting name is the only free text: cleaned as the TV's keyboard cleans it. The
    /// icon style is one of those the TV offers ("no icon" is the separate icon switch).
    pub fn cleaned(mut self) -> Self {
        self.greeting_name = crate::model::clean_input_name(&self.greeting_name);
        if !WeatherIconStyle::ALL.contains(&self.weather_icons) {
            self.weather_icons = WeatherIconStyle::default();
        }
        self
    }
}

/// A background the page can show and choose, with the TV's own thumbnail.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Background {
    pub id: String,
    /// Empty for the owner's own photos.
    pub name: String,
    #[serde(skip)]
    pub thumbnail: PathBuf,
}

/// The apps the page can arrange: every app and shortcut in the order the page shows them (and
/// the tile sheets are drawn in), the Home favorites in their order, and the hidden ones.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Library {
    pub apps: Vec<LibraryApp>,
    pub favorites: Vec<String>,
    pub hidden: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LibraryApp {
    pub id: String,
    pub title: String,
}

/// A TV input as Settings › Widgets › Inputs shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WebInput {
    pub id: String,
    /// The TV's port name ("HDMI 2"), shown when no custom name is saved.
    pub port: String,
    pub name: String,
    pub mode: InputMode,
    /// The chosen icon, or empty for automatic.
    pub icon: String,
    /// What automatic picks right now.
    pub auto_icon: String,
}

/// One input's name, visibility and icon from the page.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputChange {
    pub id: String,
    pub name: String,
    pub mode: InputMode,
    pub icon: String,
}

/// Jellyfin's connection state as the paired page shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentStatus {
    #[default]
    NotConnected,
    Connected,
    SessionExpired,
}

/// One installed compatible playback app, with its honest launch handoff.
#[derive(Clone, Debug, PartialEq)]
pub struct ContentApp {
    pub id: String,
    pub name: String,
    pub handoff: Handoff,
}

/// Jellyfin Content status and controls shared with the paired page. Never holds credentials,
/// tokens, account IDs or cache data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Content {
    pub status: ContentStatus,
    pub server_name: String,
    pub account_name: String,
    /// Saved preference; empty means the first compatible app is the effective default.
    pub playback_app: String,
    pub playback_missing: bool,
    pub playback_apps: Vec<ContentApp>,
    pub home_rows: JellyfinHomeRows,
}

/// Playback default change from the page; epoch and revision must match the
/// current launcher process and Content revision.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PlaybackChange {
    pub app_id: String,
    pub epoch: String,
    pub revision: u64,
}

/// Jellyfin Home row toggles from the page; epoch and revision must match the
/// current launcher process and Content revision.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HomeRowsChange {
    pub continue_watching: bool,
    pub next_up: bool,
    pub recently_added: bool,
    pub epoch: String,
    pub revision: u64,
}

/// Everything besides plain settings the page lists, kept current by the launcher.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Catalog {
    /// Local only: resolve bundled guide screenshots without exposing a filesystem path.
    pub assets_root: PathBuf,
    pub backgrounds: Vec<Background>,
    pub library: Library,
    pub inputs: Vec<WebInput>,
    /// Whether the initial TV input/USB inventory read has completed and been merged.
    pub inputs_ready: bool,
    pub weather_location: Option<crate::weather::Location>,
    pub tiles: Vec<crate::model::CustomTile>,
    pub system: SystemStatus,
    pub widgets: Vec<WebWidget>,
    pub tv_remote: crate::tv_remote::Status,
    pub content: Content,
    pub tv_remote_error: Option<String>,
}

/// A Home widget on the 6×4 grid, or off it. Extra weather, crypto and stocks widgets are listed
/// too, plus one not yet created per kind while there is room for another.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WebWidget {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lua: Option<crate::widgets::Summary>,
    pub widget: HomeWidget,
    /// 1 for the first widget of a kind, 2 for the next. Only the order, never shown.
    pub number: u8,
    pub present: bool,
    /// Off Home, but a script still shows its data, so its settings matter.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub used: bool,
    pub column: u8,
    pub row: u8,
    pub width: u8,
    pub height: u8,
    /// A weather widget's own settings; for the first one they are also plain settings.
    pub weather: Option<WebWeather>,
    pub market: Option<WebMarket>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WebWeather {
    pub location: Option<crate::weather::Location>,
    pub unit: Unit,
    pub style: WeatherStyle,
    pub small: bool,
    pub show_location: bool,
    pub show_icon: bool,
    pub icons: WeatherIconStyle,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WebMarket {
    pub symbol: String,
    pub currency: String,
}

impl WebWidget {
    pub fn all(preferences: &Preferences) -> Vec<Self> {
        let next = [HomeWidget::Weather, HomeWidget::Crypto, HomeWidget::Stocks]
            .into_iter()
            .filter_map(|kind| preferences.available_widget(kind))
            .filter(|widget| !preferences.widgets().contains(widget));
        preferences
            .widgets()
            .into_iter()
            .map(|widget| Self::of(preferences, widget, true))
            .chain(next.map(|widget| Self::of(preferences, widget, false)))
            .collect()
    }

    /// `exists`: false for the next extra widget, which has no settings until it is added.
    fn of(preferences: &Preferences, widget: HomeWidget, exists: bool) -> Self {
        let position = if exists {
            preferences.widget_position(widget)
        } else {
            crate::model::WidgetPosition { column: 0, row: 0 }
        };
        let (width, height) = if exists {
            preferences.widget_span(widget)
        } else {
            widget.span()
        };
        let number = match widget {
            HomeWidget::ExtraWeather(i)
            | HomeWidget::ExtraCrypto(i)
            | HomeWidget::ExtraStocks(i) => i.saturating_add(2),
            _ => 1,
        };
        let weather = (exists && widget.kind() == HomeWidget::Weather).then(|| {
            let config = preferences.weather_settings(widget);
            WebWeather {
                location: config.location,
                unit: config.unit,
                style: config.style,
                small: config.small,
                show_location: config.show_location,
                show_icon: config.show_icon,
                icons: config.icons,
            }
        });
        let market = (exists && matches!(widget.kind(), HomeWidget::Crypto | HomeWidget::Stocks))
            .then(|| {
                let config = crate::markets::settings(preferences, widget);
                WebMarket {
                    symbol: config.symbol.clone(),
                    currency: config.currency.clone(),
                }
            });
        Self {
            shortcut: if let HomeWidget::Shortcut(i) = widget {
                preferences.shortcut(i).map(|t| t.id.clone())
            } else {
                None
            },
            lua: if let HomeWidget::Lua(i) = widget {
                preferences
                    .lua_widgets
                    .get(&i)
                    .map(crate::widgets::Summary::from)
            } else {
                None
            },
            widget,
            number,
            present: exists && preferences.has_widget(widget),
            used: exists && crate::widgets::subscribed(preferences, widget),
            column: position.column,
            row: position.row,
            width,
            height,
            weather,
            market,
        }
    }
}

/// A layout change from the page, checked by the launcher with the TV's placement rules.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, tag = "action", rename_all = "snake_case")]
pub enum WidgetChange {
    Move {
        widget: HomeWidget,
        column: u8,
        row: u8,
    },
    Add {
        widget: HomeWidget,
        column: u8,
        row: u8,
    },
    Remove {
        widget: HomeWidget,
    },
    Reset,
    /// The forecast has its own footprint, but uses the first Weather widget's data.
    WeatherForecast {
        small: bool,
    },
    /// Any weather widget's own settings (the place has its own request).
    Weather {
        widget: HomeWidget,
        unit: Unit,
        style: WeatherStyle,
        small: bool,
        show_location: bool,
        show_icon: bool,
        icons: WeatherIconStyle,
    },
    /// A crypto or stocks widget's symbol (checked as the TV checks typed ones) and currency.
    Market {
        widget: HomeWidget,
        symbol: String,
        currency: String,
    },
}

/// Live status for Settings › System and Settings › Remote.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SystemStatus {
    pub update_title: String,
    pub update_detail: String,
    pub update_action: String,
    /// An update check, download or install is running.
    pub update_busy: bool,
    /// Apps and inputs are being read again.
    pub refreshing: bool,
    /// Whether LG lists Luma as a TV input.
    pub tv_input: TvInputStatus,
    /// Remote button key or temporary status reported by the TV.
    pub shortcut: String,
    pub switcher: String,
    pub switcher_notice: String,
    pub quick: String,
    pub quick_notice: String,
    pub advanced: String,
    pub advanced_notice: String,
    pub button_mapper: serde_json::Value,
}

/// Shared by the TV picker, paired page and System action allowlist.
/// Language::t returns the brand names unchanged.
pub const SHORTCUT_OPTIONS: &[(&str, &str)] = &[
    ("off", "stateOff"),
    ("red", "shortcutRed"),
    ("green", "shortcutGreen"),
    ("yellow", "shortcutYellow"),
    ("blue", "shortcutBlue"),
    ("netflix", "Netflix"),
    ("prime", "Prime Video"),
    ("disney", "Disney+"),
    ("lg_channels", "LG Channels"),
    ("rakuten", "Rakuten TV"),
    ("alexa", "Alexa"),
    ("home", "webHomeKey"),
];

fn switcher_label(language: crate::i18n::Language, button: &str, press: &str) -> String {
    format!("{} ({})", language.t(button), language.t(press))
}

pub fn switcher_options(language: crate::i18n::Language) -> Vec<(String, String)> {
    use luma_tv_helper::shortcut_setting::switcher::{GESTURES, valid};
    let mut options = vec![("off".into(), language.t("stateOff").to_owned())];
    for (button, label) in [
        ("back", "back"),
        ("settings", "settings"),
        ("code_241", "inputs"),
    ]
    .into_iter()
    .chain(SHORTCUT_OPTIONS[1..].iter().copied())
    {
        for &(gesture, press) in GESTURES {
            let key = format!("{button}_{gesture}");
            if valid(&key) {
                options.push((key, switcher_label(language, label, press)));
            }
        }
    }
    options
}

/// Settings › System › Show as TV input, as the page shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TvInputStatus {
    /// Not read yet; the page asks the TV to read it.
    #[default]
    Unknown,
    Busy,
    On,
    Off,
    /// The TV could not say; turning it on still tries.
    Unavailable,
}

impl TvInputStatus {
    pub fn of(input: crate::state::TvInput) -> Self {
        match input {
            crate::state::TvInput::Unknown => Self::Unknown,
            crate::state::TvInput::Busy => Self::Busy,
            crate::state::TvInput::Known(true) => Self::On,
            crate::state::TvInput::Known(false) => Self::Off,
            crate::state::TvInput::Unavailable => Self::Unavailable,
        }
    }
}

/// A new arrangement from the page. Unknown ids are dropped by the launcher.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arrangement {
    pub favorites: Vec<String>,
    pub hidden: Vec<String>,
}

fn choice<T: Serialize>(value: T, label: &str) -> serde_json::Value {
    serde_json::json!({ "value": value, "label": label })
}

/// Page text that is not a setting, in the TV's language. Needed before pairing too.
pub fn strings(language: Language) -> serde_json::Value {
    let t = |key| language.t(key);
    let mut words = serde_json::json!({
        "lang": serde_json::to_value(language).unwrap_or_default(),
        "preview": t("webPreview"),
        "previewUnavailable": t("webPreviewUnavailable"),
        "previewBackground": t("webPreviewBackground"),
        "saving": t("webSaving"),
        "saved": t("webSaved"),
        "offline": t("webOffline"),
        "notConnected": t("webNotConnected"),
        "reconnect": t("webReconnect"),
        "timeout": t("webTimeout"),
        "pairTitle": t("webPairTitle"),
        "pairIntro": t("webPairIntro"),
        "pair": t("webPair"),
        "pairing": t("webPairing"),
        "pairedAs": t("webPairedAs"),
        "unpair": t("webUnpair"),
        "unpaired": t("webUnpaired"),
        "restart": t("textRenderingRestart"),
        "custom": t("webCustomPhoto"),
        "addPhoto": t("webAddPhoto"),
        "cropTitle": t("webCropTitle"),
        "cropHint": t("webCropHint"),
        "uploading": t("webUploading"),
        "deletePhoto": t("webDeletePhoto"),
        "remote": t("webRemote"),
        "moreControls": t("webMoreControls"),
        "tapHint": t("webTapHint"),
        "open": t("open"),
        "back": t("back"),
        // The remote's house button, named as printed on LG remotes where "Start" would not be.
        "home": t("webHomeKey"),
        "options": t("options"),
    });
    for (name, key) in [
        ("livePreview", "webLivePreview"),
        ("select", "select"),
        ("movePreview", "webMovePreview"),
        ("resizePreview", "webResizePreview"),
        ("closePreview", "webClosePreview"),
        ("keyboard", "webRemoteKeyboard"),
        ("powerMenu", "webRemotePower"),
        ("up", "webRemoteUp"),
        ("down", "webRemoteDown"),
        ("left", "webRemoteLeft"),
        ("right", "webRemoteRight"),
        ("volumeUp", "webRemoteVolumeUp"),
        ("volumeDown", "webRemoteVolumeDown"),
        ("play", "webRemotePlay"),
        ("pause", "webRemotePause"),
    ] {
        words[name] = t(key).into();
    }
    words
}

/// Page labels and the message keys the TV uses for the same words.
const LABELS: &[(&str, &str)] = &[
    ("stateOn", "stateOn"),
    ("stateOff", "stateOff"),
    ("stateUnknown", "advUnavailable"),
    ("homeScreen", "webHomeScreen"),
    ("homeScreenIos", "webHomeScreenIos"),
    ("homeScreenAndroid", "webHomeScreenAndroid"),
    ("done", "done"),
    ("apps", "apps"),
    ("favorites", "favorites"),
    ("addFavorite", "addFavorite"),
    ("removeFavorite", "removeFavorite"),
    ("hideApp", "hideApp"),
    ("showApp", "showApp"),
    ("hidden", "hiddenLabel"),
    ("makeFavorites", "makeFavorites"),
    ("inputs", "inputs"),
    ("inputName", "inputName"),
    ("inputNameHint", "inputNameHint"),
    ("inputIcon", "inputIcon"),
    ("inputVisibility", "webInputVisibility"),
    ("location", "location"),
    ("cityPostcode", "cityPostcode"),
    ("searchLocations", "searchLocations"),
    ("removeWeatherLocation", "removeWeatherLocation"),
    ("noLocations", "noLocations"),
    ("searching", "searching"),
    ("setWeatherLocation", "setWeatherLocation"),
    ("shortcuts", "shortcuts"),
    ("invokeEndpoint", "invokeEndpoint"),
    ("configure", "configure"),
    ("noTiles", "noTiles"),
    ("addTile", "addTile"),
    ("newTile", "newTile"),
    ("tileName", "tileName"),
    ("tileNameHint", "tileNameHint"),
    ("tileUrl", "tileUrl"),
    ("tileUrlHint", "tileUrlHint"),
    ("requestMethod", "requestMethod"),
    ("removeTile", "removeTile"),
    ("testShortcut", "testShortcut"),
    ("tileSent", "tileSent"),
    ("tileFailed", "tileFailed"),
    ("tileIncomplete", "tileIncomplete"),
    ("tileLimit", "tileLimit"),
    ("icon", "icon"),
    ("save", "webSave"),
    ("open", "open"),
    ("webAccess", "webAccess"),
    ("controlCenter", "controlCenter"),
    ("webAccessToggle", "webAccessToggle"),
    ("webAccessToggleHint", "webAccessToggleHint"),
    ("guestWifi", "guestWifi"),
    ("controlCenterPrivate", "webControlCenterPrivate"),
    ("disableWebAccess", "webDisableAccess"),
    ("webAccessDisabled", "webAccessDisabled"),
    ("tvRemote", "webTvRemote"),
    ("tvRemoteHint", "webTvRemoteHint"),
    ("tvRemoteConfirm", "webTvRemoteConfirm"),
    ("tvRemoteDenied", "webTvRemoteDenied"),
    ("tvRemoteUnavailable", "webTvRemoteUnavailable"),
    ("tvRemoteReady", "webTvRemoteReady"),
    ("powerOff", "webPowerOff"),
    ("volume", "webVolume"),
    ("screenOff", "webScreenOff"),
    ("screenOn", "webScreenOn"),
    ("screenOffHint", "webScreenOffHint"),
    ("sleepTimer", "webSleepTimer"),
    ("sleepOff", "webSleepOff"),
    ("minutes", "webMinutes"),
    ("sleepLeft", "webSleepLeft"),
    ("keyboardHint", "webKeyboardHint"),
    ("undo", "webUndo"),
    ("photoDeleted", "webPhotoDeleted"),
    ("keepUrl", "webKeepUrl"),
    ("favoriteRemoved", "webFavoriteRemoved"),
    ("uploadingCount", "webUploadingCount"),
    ("photosAdded", "webPhotosAdded"),
    ("mute", "webMute"),
    ("sendText", "webSendText"),
    ("textPlaceholder", "webTextPlaceholder"),
    ("refreshApps", "refreshApps"),
    ("refreshNotice", "refreshNotice"),
    ("resetIconCache", "resetIconCache"),
    ("cancel", "cancel"),
    ("general", "interface"),
    ("settings", "settings"),
    ("background", "background"),
    ("widgets", "widgets"),
    ("luaWidgets", "luaWidgets"),
    ("luaImport", "luaImport"),
    ("luaExport", "luaExport"),
    ("luaCustomize", "luaCustomize"),
    ("luaCopy", "luaCopy"),
    ("luaHint", "luaHint"),
    ("luaMirrorHint", "luaMirrorHint"),
    ("historyNow", "historyNow"),
    ("luaConnection", "advConnection"),
    ("luaConnectionHint", "luaConnectionHint"),
    ("luaCopyPrompt", "luaCopyPrompt"),
    ("luaEditScript", "luaEditScript"),
    ("jsonInvalid", "jsonInvalid"),
    ("connected", "connected"),
    ("disconnect", "connectionDisconnect"),
    ("luaSample", "luaSample"),
    ("delete", "delete"),
    ("system", "system"),
    ("whatsNew", "whatsNew"),
    ("whatsNewAutomatic", "whatsNewAutomatic"),
    ("updateNotifications", "updateNotifications"),
    ("whatsNewPrevious", "whatsNewPrevious"),
    ("whatsNewNext", "whatsNewNext"),
    ("whatsNewFinish", "whatsNewFinish"),
    ("whatsNewExit", "whatsNewExit"),
    ("remote", "webRemote"),
    ("clock", "clock"),
    ("clockFormat", "clockFormat"),
    ("timeFormat", "timeFormat"),
    ("language", "language"),
    ("appSorting", "appSorting"),
    ("reducedMotion", "reducedMotion"),
    ("uiSounds", "uiSounds"),
    ("greeting", "greeting"),
    ("add", "webWidgetAdd"),
    ("addWidget", "addWidget"),
    ("reset", "webWidgetReset"),
    ("resetWidgetsHint", "webWidgetResetHint"),
    ("removeWidget", "removeWidget"),
    ("resetWidgets", "resetWidgets"),
    ("allWidgetsAdded", "allWidgetsAdded"),
    ("widgetPosition", "widgetPosition"),
    ("widgetPick", "webWidgetPick"),
    ("widgetPlace", "webWidgetPlace"),
    ("move", "move"),
    ("showWidget", "showWidget"),
    ("date", "date"),
    ("dateFormat", "dateFormat"),
    ("weather", "weather"),
    ("weatherForecast", "weatherForecast"),
    ("temperature", "temperature"),
    ("weatherStyle", "weatherStyle"),
    ("wallpaperCycle", "wallpaperCycle"),
    ("wallpaperGradient", "wallpaperGradient"),
    ("textRendering", "textRendering"),
    ("appDrawer", "appDrawer"),
    ("drawerStyle", "style"),
    ("showAppNames", "showAppNames"),
    ("smoothDrawerFade", "smoothDrawerFade"),
    ("appSwitcher", "appSwitcher"),
    ("switcherAnimation", "switcherAnimation"),
    ("switcherClock", "switcherClock"),
    ("tvInput", "tvInput"),
    ("remoteShortcut", "remoteShortcut"),
    ("remoteSwitcher", "remoteSwitcher"),
    ("remoteQuick", "remoteQuick"),
    ("remoteAdvanced", "remoteAdvanced"),
    ("advancedSettings", "whatsNewAdvanced"),
    ("quickSettings", "whatsNewQuick"),
    ("pleaseWait", "pleaseWait"),
    ("mapperSearch", "mapperSearch"),
    ("mapperNoMatches", "mapperNoMatches"),
    ("mapperResetHint", "mapperResetHint"),
    ("close", "close"),
    ("mapperTextTooLong", "mapperTextTooLong"),
    ("remoteShortcutHelp", "remoteShortcutHelp"),
    ("shortcutConflict", "shortcutConflict"),
    ("shortcutBlocked", "shortcutBlocked"),
    ("shortcutInactive", "shortcutInactive"),
    ("shortcutUnavailable", "shortcutUnavailable"),
    ("greetingName", "name"),
    ("widgetSize", "widgetSize"),
    ("weatherShowLocation", "weatherShowLocation"),
    ("weatherShowIcon", "weatherShowIcon"),
    ("weatherIconStyle", "weatherIconStyle"),
    ("crypto", "crypto"),
    ("stocks", "stocks"),
    ("marketSymbol", "marketSymbol"),
    ("stockSearch", "stockSearch"),
    ("stockSearchFailed", "stockSearchFailed"),
    ("stockNoResults", "stockNoResults"),
    ("currency", "marketCurrency"),
    ("invalidMarketSymbol", "invalidMarketSymbol"),
    ("content", "content"),
    ("contentDirectPlay", "contentDirectPlay"),
    ("contentAppOnly", "contentAppOnly"),
    ("jellyfin", "jellyfin"),
    ("connected", "connected"),
    ("jellyfinNotConnected", "jellyfinNotConnected"),
    ("jellyfinSessionExpired", "jellyfinSessionExpired"),
    ("jellyfinPlaybackApp", "jellyfinPlaybackApp"),
    ("jellyfinHomeRows", "jellyfinHomeRows"),
    ("jellyfinContinueWatching", "jellyfinContinueWatching"),
    ("jellyfinNextUp", "jellyfinNextUp"),
    ("jellyfinRecentlyAdded", "jellyfinRecentlyAdded"),
    ("jellyfinSignOut", "jellyfinSignOut"),
    ("jellyfinNotInstalled", "jellyfinNotInstalled"),
    ("jellyfinChooseAnother", "jellyfinChooseAnother"),
    ("jellyfinChooseApp", "mapperChooseApp"),
    ("jellyfinNoCompatibleApp", "jellyfinNoCompatibleApp"),
    ("jellyfinConnectHint", "jellyfinConnectHint"),
    ("jellyfinServerLine", "jellyfinServerLine"),
    ("jellyfinAccountLine", "jellyfinAccountLine"),
    ("connectOnTv", "webConnectOnTv"),
    ("signInOnTv", "webSignInOnTv"),
    ("jellyfinTvOnly", "webJellyfinTvOnly"),
    ("jellyfinSignOutConfirm", "webJellyfinSignOutConfirm"),
    ("jellyfinStale", "webJellyfinStale"),
    ("jellyfinSignedOut", "webJellyfinSignedOut"),
];

/// The page's whole view of the TV: current values plus every label in the TV's language, so the
/// page reads like the Settings the owner already knows.
pub fn listing(settings: &Settings, catalog: &Catalog, content_revision: u64) -> serde_json::Value {
    let language = settings.language;
    let t = |key| language.t(key);
    let labels: serde_json::Map<_, _> = LABELS
        .iter()
        .map(|(name, key)| ((*name).to_owned(), serde_json::json!(t(key))))
        .collect();
    let weather_sizes = |widget: HomeWidget| {
        [false, true].map(|small| choice(small, widget.weather_size_label(small)))
    };
    let choices = serde_json::json!({
        "hour_24": crate::model::CLOCK_FORMATS.map(|(value, key)| choice(value, t(key))),
        "show_seconds": [choice(false, "HH:MM"), choice(true, "HH:MM:SS")],
        "language": Language::ALL
            .iter()
            .map(|item| choice(item, item.name()))
            .collect::<Vec<_>>(),
        "app_sorting": AppSorting::ALL
            .iter()
            .map(|item| choice(item, t(item.label_key())))
            .collect::<Vec<_>>(),
        "date_format": DateFormat::ALL
            .iter()
            .map(|item| choice(item, item.label(language)))
            .collect::<Vec<_>>(),
        "temperature_unit": [
            choice(Unit::Celsius, t("celsius")),
            choice(Unit::Fahrenheit, t("fahrenheit")),
        ],
        "weather_style": WeatherStyle::ALL
            .iter()
            .map(|item| choice(item, t(item.label_key())))
            .collect::<Vec<_>>(),
        "input_mode": [
            serde_json::json!({ "value": InputMode::On, "label": t("stateOn"), "hint": t("inputAlways") }),
            serde_json::json!({ "value": InputMode::Off, "label": t("stateOff"), "hint": t("inputNever") }),
            serde_json::json!({ "value": InputMode::Auto, "label": t("stateAuto"), "hint": t("inputWhenConnected") }),
        ],
        "input_icon": std::iter::once(choice("", t("inputIconAutomatic")))
            .chain(INPUT_ICONS.iter().map(|(icon, key)| choice(icon, t(key))))
            .collect::<Vec<_>>(),
        "app_drawer_style": AppDrawerStyle::ALL
            .iter()
            .map(|item| choice(item, t(item.label_key())))
            .collect::<Vec<_>>(),
        "switcher_style": SwitcherStyle::ALL.map(|style| choice(style, t(style.label_key()))),
        "weather_small": weather_sizes(HomeWidget::Weather),
        "weather_forecast_small": weather_sizes(HomeWidget::WeatherForecast),
        "weather_icons": WeatherIconStyle::ALL
            .iter()
            .map(|item| choice(item, item.label()))
            .collect::<Vec<_>>(),
        "currency": crate::markets::CURRENCIES
            .iter()
            .map(|item| choice(item, item))
            .collect::<Vec<_>>(),
        "wallpaper_rotation": crate::wallpaper_cycle::Interval::choices()
            .map(|interval| choice(interval, &interval.map_or_else(|| t("stateOff").to_owned(), |i| i.label(language))))
            .collect::<Vec<_>>(),
        "wallpaper_cycle": [
            {"value":true,"label":t("stateOn")},
            {"value":false,"label":t("stateOff")}
        ],
        // One row for the two gradient settings, in the TV's order: on, subtle, off.
        "gradient": [
            choice("on", t("stateOn")),
            choice("subtle", t("gradientSubtle")),
            choice("off", t("stateOff")),
        ],
        "shortcut": SHORTCUT_OPTIONS.iter()
            .map(|&(button, label)| choice(button, t(label)))
            .collect::<Vec<_>>(),
        "text_rendering": TextRendering::ALL
            .iter()
            .map(|item| choice(item, t(item.label_key())))
            .collect::<Vec<_>>(),
    });
    let playback_apps: Vec<_> = catalog
        .content
        .playback_apps
        .iter()
        .map(|app| {
            let handoff = match app.handoff {
                Handoff::Item => "item",
                Handoff::AppOnly => "app_only",
            };
            let handoff_label = t(match app.handoff {
                Handoff::Item => "jellyfinOpensItem",
                Handoff::AppOnly => "jellyfinOpensAppOnlyNoHandoff",
            });
            let capability = match app.handoff {
                Handoff::Item => "direct_play",
                Handoff::AppOnly => "app_only",
            };
            let capability_label = t(match app.handoff {
                Handoff::Item => "contentDirectPlay",
                Handoff::AppOnly => "contentAppOnly",
            });
            serde_json::json!({
                "id": app.id,
                "name": app.name,
                "handoff": handoff,
                "handoffLabel": handoff_label,
                "capability": capability,
                "capabilityLabel": capability_label,
                "label": format!("{} — {}", app.name, handoff_label),
            })
        })
        .collect();
    let playback_app = if catalog.content.playback_app.is_empty() {
        catalog
            .content
            .playback_apps
            .first()
            .map_or_else(String::new, |app| app.id.clone())
    } else {
        catalog.content.playback_app.clone()
    };
    let content = serde_json::json!({
        "epoch": content_epoch(),
        "revision": content_revision,
        "status": catalog.content.status,
        "serverName": catalog.content.server_name,
        "accountName": catalog.content.account_name,
        "playbackApp": playback_app,
        "playbackMissing": catalog.content.playback_missing,
        "playbackApps": playback_apps,
        "homeRows": {
            "continueWatching": catalog.content.home_rows.continue_watching,
            "nextUp": catalog.content.home_rows.next_up,
            "recentlyAdded": catalog.content.home_rows.recently_added,
        },
    });
    let choices = {
        let mut choices = choices;
        choices["switcher"] = serde_json::Value::Array(
            switcher_options(language)
                .into_iter()
                .map(|(key, label)| choice(key, &label))
                .collect(),
        );
        choices
    };
    serde_json::json!({
        "settings": settings,
        "strings": strings(language),
        "content": content,
        "backgrounds": catalog.backgrounds,
        "library": catalog.library,
        "inputs": catalog.inputs,
        "inputsReady": catalog.inputs_ready,
        "weatherLocation": catalog.weather_location,
        "tiles": catalog.tiles.iter().map(|tile| serde_json::json!({
            "id": tile.id, "title": tile.title, "method": tile.method, "icon": tile.icon,
        })).collect::<Vec<_>>(),
        "tileIcons": crate::model::TILE_ICONS
            .iter()
            .map(|(icon, name)| serde_json::json!({ "id": icon, "name": t(name) }))
            .collect::<Vec<_>>(),
        "tileLimit": crate::model::TILE_LIMIT,
        "system": catalog.system,
        "widgets": catalog.widgets,
        "tvRemote": catalog.tv_remote,
        "tvRemoteError": catalog.tv_remote_error,
        "grid": { "columns": crate::model::HOME_GRID_COLUMNS, "rows": crate::model::HOME_GRID_ROWS },
        "sheet": { "tiles": crate::view::SHEET_TILES, "columns": crate::view::SHEET_COLUMNS },
        "labels": labels,
        "choices": choices,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_listing_is_localized_and_never_contains_secrets() {
        let content = Content {
            status: ContentStatus::Connected,
            server_name: "Living Room".into(),
            account_name: "Alex".into(),
            playback_app: "org.litefin.app".into(),
            playback_missing: false,
            playback_apps: vec![
                ContentApp {
                    id: "org.litefin.app".into(),
                    name: "Litefin".into(),
                    handoff: Handoff::Item,
                },
                ContentApp {
                    id: "org.jellyfin.webos".into(),
                    name: "Jellyfin for webOS".into(),
                    handoff: Handoff::AppOnly,
                },
            ],
            home_rows: JellyfinHomeRows {
                continue_watching: true,
                next_up: false,
                recently_added: true,
            },
        };
        let catalog = Catalog {
            content,
            ..Catalog::default()
        };
        let settings = Settings::of(&Preferences::default());
        let listing = listing(&settings, &catalog, 7);
        assert_eq!(listing["content"]["revision"], 7);
        assert!(
            listing["content"]["epoch"]
                .as_str()
                .is_some_and(|epoch| !epoch.is_empty())
        );
        assert_eq!(listing["content"]["status"], "connected");
        assert_eq!(listing["content"]["serverName"], "Living Room");
        assert_eq!(listing["content"]["accountName"], "Alex");
        assert_eq!(listing["content"]["playbackApp"], "org.litefin.app");
        assert_eq!(
            listing["content"]["playbackApps"][0]["handoffLabel"],
            "Opens selected item"
        );
        assert_eq!(
            listing["content"]["playbackApps"][0]["capability"],
            "direct_play"
        );
        assert_eq!(
            listing["content"]["playbackApps"][0]["capabilityLabel"],
            "Direct play"
        );
        assert_eq!(
            listing["content"]["playbackApps"][1]["handoffLabel"],
            "Opens app only (no item handoff)"
        );
        assert_eq!(
            listing["content"]["playbackApps"][1]["capability"],
            "app_only"
        );
        assert_eq!(
            listing["content"]["playbackApps"][1]["capabilityLabel"],
            "App only"
        );
        assert_eq!(listing["content"]["homeRows"]["nextUp"], false);
        assert_eq!(listing["labels"]["content"], "Content");
        assert_eq!(listing["labels"]["contentDirectPlay"], "Direct play");
        assert_eq!(listing["labels"]["contentAppOnly"], "App only");
        assert_eq!(
            listing["labels"]["jellyfinTvOnly"],
            "Sign in, Quick Connect and changing the server stay on the TV."
        );
        let text = listing["content"].to_string();
        for forbidden in [
            "accountId",
            "account_id",
            "serverUrl",
            "server_url",
            "token",
            "password",
            "secret",
            "cache",
            "credentials",
            "Alex's ID",
        ] {
            assert!(!text.contains(forbidden), "content leaked {forbidden}");
        }
        assert!(listing["content"].get("serverUrl").is_none());
        assert!(!listing.to_string().contains("serverUrl"));
        assert!(!listing.to_string().contains("server_url"));
    }

    #[test]
    fn every_page_label_exists_in_every_language() {
        for (name, key) in LABELS {
            for language in Language::ALL {
                assert!(
                    !language.t(key).is_empty() && language.t(key) != *key,
                    "missing label {name} -> {key} for {}",
                    language.code()
                );
            }
        }
    }

    #[test]
    fn listing_reports_initial_input_readiness() {
        let settings = Settings::default();
        let pending = listing(&settings, &Catalog::default(), 0);
        assert_eq!(pending["inputsReady"], false);
        assert_eq!(pending["inputs"], serde_json::json!([]));

        let ready = listing(
            &settings,
            &Catalog {
                inputs_ready: true,
                inputs: vec![WebInput {
                    id: "com.webos.app.hdmi1".into(),
                    port: "HDMI 1".into(),
                    name: String::new(),
                    mode: InputMode::Auto,
                    icon: String::new(),
                    auto_icon: "hdmi".into(),
                }],
                ..Catalog::default()
            },
            0,
        );
        assert_eq!(ready["inputsReady"], true);
        assert_eq!(ready["inputs"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn paired_rotation_lists_off_and_the_tv_intervals() {
        let settings = Settings::of(&Preferences::default());
        let listing = listing(&settings, &Catalog::default(), 0);
        let choices = listing["choices"]["wallpaper_rotation"].as_array().unwrap();
        assert_eq!(
            choices[0],
            choice(None::<u16>, settings.language.t("stateOff"))
        );
        assert_eq!(choices.len(), 9);
        for (item, minutes) in choices[1..].iter().zip([1, 5, 15, 30, 60, 180, 360, 1440]) {
            assert_eq!(item["value"], minutes);
            assert!(!item["label"].as_str().unwrap().contains("{n}"));
        }
    }

    #[test]
    fn paired_language_picker_and_tile_editor_follow_the_tv_locale() {
        for language in Language::ALL {
            let listing = listing(
                &Settings {
                    language,
                    ..Settings::default()
                },
                &Catalog::default(),
                0,
            );
            assert_eq!(listing["strings"]["lang"], language.code());
            assert_eq!(
                listing["choices"]["language"][language.index()],
                choice(language, language.name())
            );
            for (index, (_, key)) in crate::model::TILE_ICONS.iter().enumerate() {
                assert_eq!(listing["tileIcons"][index]["name"], language.t(key));
            }
        }
    }

    #[test]
    fn paired_widget_actions_use_the_selected_language() {
        for language in Language::ALL {
            let listing = listing(
                &Settings {
                    language,
                    ..Settings::default()
                },
                &Catalog::default(),
                0,
            );
            for (label, key) in [
                ("add", "webWidgetAdd"),
                ("reset", "webWidgetReset"),
                ("resetWidgetsHint", "webWidgetResetHint"),
            ] {
                assert_eq!(listing["labels"][label], language.t(key));
            }
        }
    }

    #[test]
    fn paired_switcher_offers_only_the_tv_animation_and_clock() {
        for language in Language::ALL {
            let settings = Settings::of(&Preferences {
                language,
                ..Default::default()
            });
            let listing = listing(&settings, &Catalog::default(), 0);
            for key in ["appSwitcher", "switcherAnimation", "switcherClock"] {
                assert_eq!(listing["labels"][key], language.t(key));
            }
            let fields = listing["settings"].as_object().unwrap();
            assert_eq!(
                fields
                    .keys()
                    .filter(|key| key.starts_with("switcher_"))
                    .count(),
                2
            );
            assert_eq!(fields["switcher_clock"], false);
            assert_eq!(fields["switcher_style"], "tvos");
            assert_eq!(
                listing["choices"]["switcher_style"],
                serde_json::json!([
                    choice("tvos", language.t("appDrawerTvos")),
                    choice("wings", language.t("switcherWings")),
                    choice("cover_flow", language.t("switcherCoverFlow")),
                ])
            );
        }
    }

    #[test]
    fn paired_shortcuts_use_the_tv_options_and_stay_out_of_preferences() {
        let mut catalog = Catalog::default();
        catalog.system.shortcut = "lg_channels".into();
        for language in Language::ALL {
            let listing = listing(
                &Settings {
                    language,
                    ..Settings::default()
                },
                &catalog,
                0,
            );
            assert_eq!(listing["system"]["shortcut"], "lg_channels");
            {
                assert_eq!(
                    listing["labels"]["remoteSwitcher"],
                    language.t("remoteSwitcher")
                );
                assert_eq!(listing["labels"]["remoteQuick"], language.t("remoteQuick"));
                assert_eq!(
                    listing["labels"]["remoteAdvanced"],
                    language.t("remoteAdvanced")
                );
                assert_eq!(
                    listing["labels"]["advancedSettings"],
                    language.t("whatsNewAdvanced")
                );
                assert_eq!(
                    listing["labels"]["quickSettings"],
                    language.t("whatsNewQuick")
                );
                let options = listing["choices"]["switcher"].as_array().unwrap();
                for key in ["settings_short", "code_241_short"] {
                    assert!(options.iter().any(|option| option["value"] == key));
                }
                assert_eq!(options[0]["value"], "off");
                assert_eq!(options[1]["value"], "back_long");
                assert_eq!(
                    options[1]["label"],
                    format!("{} ({})", language.t("back"), language.t("mapperLong"))
                );
                for option in options {
                    assert!(luma_tv_helper::shortcut_setting::switcher::valid(
                        option["value"].as_str().unwrap()
                    ));
                }
            }
            assert!(listing["settings"].get("shortcut").is_none());
            assert!(listing["system"]["button_mapper"].is_null());
            for key in [
                "close",
                "mapperTextTooLong",
                "done",
                "pleaseWait",
                "mapperResetHint",
            ] {
                assert_eq!(listing["labels"][key], language.t(key));
            }
            assert!(listing["settings"].get("mapper").is_none());
            let choices = listing["choices"]["shortcut"].as_array().unwrap();
            assert_eq!(choices.len(), 12);
            assert_eq!(choices[11], choice("home", language.t("webHomeKey")));
            assert_eq!(choices[0], choice("off", language.t("stateOff")));
            assert_eq!(choices[1], choice("red", language.t("shortcutRed")));
            assert_eq!(choices[8], choice("lg_channels", "LG Channels"));
            assert_eq!(
                listing["labels"]["remoteShortcut"],
                language.t("remoteShortcut")
            );
        }
    }
}
