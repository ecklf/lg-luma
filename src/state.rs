use crate::i18n::Language;
use crate::model::{
    App, BACKGROUNDS, CUSTOM_TILE_PREFIX, CustomTile, HOME_GRID_CELLS, HOME_GRID_COLUMNS,
    HomeWidget, INPUT_NAME_LIMIT, InputMode, Inventory, Preferences, WidgetPosition,
    clean_input_name,
};
use crate::switcher::Destination;
use crate::text_rendering::TextRendering;
use crate::weather::{self, Unit};
use serde::Serialize;
use std::time::{Duration, Instant};

mod history;
mod lua_items;
pub use history::{HistoryControl, HistoryCursor, HistoryPage};
pub use lua_items::LuaSelection;

pub const WIDGETS_SECTION: usize = 2;
pub const WIDGET_PAGE: usize = 7;
pub const SYSTEM_SECTION: usize = 3;
/// Settings › Control Center › Device Pairing.
pub const WEB_ACCESS_SETTING: usize = 17;
pub const APPS_SECTION: usize = 4;
pub const INPUTS_SECTION: usize = 5;
pub const CONTROL_CENTER_SECTION: usize = 6;
pub const REMOTE_SECTION: usize = 7;
pub const CONTENT_SECTION: usize = 8;
pub const CONTROL_CENTER_COLUMNS: usize = 4;
pub const CONTROL_CENTER_TILE_COLUMNS: usize = 2;
pub const CONTROL_CENTER_CELL: f32 = 76.;
pub const CONTROL_CENTER_GAP: f32 = 12.;
pub const SECTION_COUNT: usize = 9;
pub const SETTINGS_ORDER: [usize; SECTION_COUNT] = [
    0,
    CONTROL_CENTER_SECTION,
    APPS_SECTION,
    INPUTS_SECTION,
    CONTENT_SECTION,
    1,
    WIDGETS_SECTION,
    REMOTE_SECTION,
    SYSTEM_SECTION,
];
// Match the header's safe area. The detail column also fits three 360px cards
// with 20px gutters and a 16:9 widget preview. Mirror both columns for RTL.
pub const SETTINGS_MARGIN: f32 = 84.;
pub const SETTINGS_RIGHT: f32 = 1920. - SETTINGS_MARGIN;
pub const SETTINGS_WIDTH: f32 = 1120.;
pub const SETTINGS_X: f32 = SETTINGS_RIGHT - SETTINGS_WIDTH;
pub const SETTINGS_BOTTOM_PADDING: f32 = 64.;
pub const SETTINGS_LIST_BOTTOM_PADDING: f32 = 48.;
pub const REMOTE_SHORTCUT_ROW: usize = 20;
pub const SWITCHER_ROW: usize = 21;
pub const QUICK_ROW: usize = 22;
pub const ADVANCED_ROW: usize = 23;
/// General › App Switcher, separate from the Remote button binding.
pub const APP_SWITCHER_SETTING: usize = 24;
/// System row registering Luma as a TV input (luma-helper tv-input).
pub const TV_INPUT_ROW: usize = 18;
/// App drawer row: the grid turns opaque before the motion ends (smooth_drawer_fade).
pub const SMOOTH_DRAWER_FADE_SETTING: usize = 19;
pub const APPS_COLUMNS: usize = 6;
pub const DRAWER_PADDING: f32 = 24.;
pub const DRAWER_NAME_TOP: f32 = 12.;
pub const DRAWER_NAME_HEIGHT: f32 = 28.;
/// Automatic inventory retries before the error shows: with the 6.5 s Luna timeout about 50 s.
pub const INVENTORY_RETRIES: u32 = 5;
pub const INVENTORY_RETRY_DELAY: Duration = Duration::from_secs(2);
pub const HOME_STRIP_LEFT: f32 = 84.;
// Six favourites in full inside the glass card, which keeps 24 px around them.
pub const HOME_STRIP_RIGHT: f32 = 1836.;
pub const HOME_TILE_WIDTH: f32 = 270.;
pub const HOME_TILE_HEIGHT: f32 = 154.4;
pub const HOME_TILE_PITCH: f32 = 296.4;
pub const HOME_DOCK_SLOTS: usize = 6;
pub const HOME_DOCK_PADDING: f32 = 24.;
/// Height of the floating Favourites dock cards (`view::favorites_dock`).
pub const HOME_DOCK_CARD_HEIGHT: f32 = 154.4;
pub const BACKGROUND_FADE: f32 = 0.4;
pub const CYCLE_FADE: f32 = 1.6;
pub const HOME_BACKDROP_FADE: f32 = 0.35;
pub const HOME_FEED_SECTION_GAP: f32 = 36.;
pub const HOME_FEED_ROW_HEADER: f32 = 42.;
pub const HOME_FEED_CARD_HEIGHT: f32 = 180.;
pub const HOME_FEED_CARD_META: f32 = 84.;
pub const HOME_FEED_ERROR_HEIGHT: f32 = 108.;
/// A focused Home card must stay put this long before its backdrop is fetched.
const HOME_BACKDROP_PREVIEW_DELAY: Duration = Duration::from_millis(280);
/// Pointer hover waits longer so sweeping the cursor does not request every card.
const HOME_BACKDROP_HOVER_DELAY: Duration = Duration::from_millis(500);

fn artwork_request_key(item_id: &str, kind: crate::jellyfin::ArtworkKind) -> String {
    use crate::jellyfin::ArtworkKind;
    let suffix = match kind {
        ArtworkKind::Primary => "p",
        ArtworkKind::Backdrop => "b",
        ArtworkKind::Thumb => "t",
    };
    format!("{item_id}:{suffix}")
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Whether LG lists Luma as a TV input. Read once when the System section first shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TvInput {
    #[default]
    Unknown,
    /// A status read or a change is running on the platform worker.
    Busy,
    Known(bool),
    /// The status read failed (e.g. no Homebrew root); selecting the row still tries to add it.
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum Page {
    Home,
    Apps,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Target {
    MarketSymbol(HomeWidget),
    StockSearch,
    MapperSearch,
    StockResult(String),
    MarketCurrency,
    Nav(usize),
    InputsMenu,
    SettingsMenu,
    LumaSettings,
    TvSettings,
    PairingShortcut,
    GuestWifiShortcut,
    GuestWifiSettings,
    GuestWifiToggle,
    GuestWifiSsid,
    GuestWifiPassword,
    GuestWifiClearPassword,
    InstallUpdate,
    ConfirmUpdate,
    CheckUpdates,
    UpdateNotifications,
    WhatsNew,
    WhatsNewAutomatic,
    WhatsNewPage(usize),
    WhatsNewNext(usize),
    WhatsNewPrevious,
    WhatsNewExit,
    WhatsNewFinish,
    App(String),
    DockApp(String),
    Input(String),
    Sidebar(usize),
    Setting(usize),
    SwitcherStyle,
    SwitcherClock,
    WidgetCell(usize),
    WidgetAdd,
    WidgetReset,
    AddWidget(HomeWidget),
    WidgetPage(usize),
    ShortcutCatalog,
    NewShortcut,
    ShortcutName,
    ShortcutUrl,
    ShortcutMethod,
    ShortcutIcon,
    SaveShortcut,
    HomeShortcut(String),
    LuaItem(u32, #[serde(skip)] Box<LuaSelection>),
    LuaHistory(u32, #[serde(skip)] HistoryControl),
    LuaAction(u32, #[serde(skip)] String),
    LuaPrevious,
    LuaNext,
    ConfigureWidget(HomeWidget),
    LuaSize(u32),
    LuaField(u32, usize),
    Connection(u32),
    ConnectionField(crate::connections::Field),
    ConnectionConnect,
    ConnectionAccount(usize),
    ConnectionAllow,
    ConnectionDisconnect,
    RemoveWidget(HomeWidget),
    MoveWidget(HomeWidget),
    DateToggle,
    GreetingName,
    GreetingNameReset,
    DateFormat,
    ClockFormat,
    ClockTimeFormat,
    Background(usize),
    UploadWallpaper,
    WallpaperCycle,
    WallpaperGradient,
    UseBackground,
    DeleteBackground,
    InputMode(String),
    InputRename,
    InputIcon,
    InputNameReset,
    Choice(usize),
    CloseDialog,
    Retry,
    DismissNotice,
    Option(usize),
    OpenApp,
    MoveApp,
    ConfirmDelete,
    CancelDelete,
    Key(usize),
    WeatherConfigure,
    WeatherLocation,
    WeatherTemperature,
    WeatherStyle,
    WeatherSize,
    WeatherShowLocation,
    WeatherShowIcon,
    WeatherIcons,
    Attributions,
    AttributionText,
    WeatherQuery,
    WeatherSearch,
    WeatherClear,
    WeatherResult(usize),
    Tile(String),
    TileTest(String),
    TileRemove(String),
    TileEditor,
    WebAccessToggle,
    TvRemoteToggle,
    WebAccessPair,
    WebAccessDevice(String),
    WebAccessRevokeAll,
    DiscoverItem(String),
    DiscoverApp(String),
    DiscoverBack,
    DiscoverClose,
    DiscoverRetry,
    HomeRowItem(usize, String),
    HomeRowRetry(usize),
    ContentJellyfin,
    JellyfinPlayback,
    JellyfinHomeRow(crate::discovery::home::JellyfinHomeRow),
    JellyfinSignOut,
    JellyfinChangeServer,
    JellyfinConnect,
    JellyfinServer,
    JellyfinUsePassword,
    JellyfinUsername,
    JellyfinPassword,
    JellyfinSignIn,
    JellyfinNewCode,
    JellyfinDiscovered(usize),
    JellyfinRefreshServers,
    ContentClose,
    ContentApp(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub const fn settings_row(y: f32, height: f32) -> Self {
        Self::new(SETTINGS_X, y, SETTINGS_WIDTH, height)
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn center(self) -> (f32, f32) {
        (self.x + self.w / 2., self.y + self.h / 2.)
    }
    pub fn mirror(&mut self) {
        self.x = 1920. - self.x - self.w;
    }
    pub fn inset(self, n: f32) -> Self {
        Self::new(self.x + n, self.y + n, self.w - 2. * n, self.h - 2. * n)
    }
}

#[derive(Clone, Debug)]
pub struct Control {
    pub target: Target,
    pub rect: Rect,
    pub scrollable: bool,
}

#[derive(Clone, Debug)]
pub enum Overlay {
    WhatsNew {
        page: usize,
        indicator_from: crate::whats_new::Indicators,
        confirming: bool,
    },
    UpdateConfirmation {
        version: String,
    },
    MapperReset {
        index: usize,
    },
    Inputs,
    Settings,
    Options {
        id: String,
        restore: Target,
    },
    Delete {
        id: String,
        restore: Target,
    },
    Keyboard,
    SystemKeyboard,
    HardwareKeyboard,
    WallpaperUpload,
    TileEditor,
    WebAccessPair,
    GuestWifi {
        session: crate::companion::Session,
    },
    BackgroundOptions {
        id: String,
        restore: Target,
    },
    BackgroundDelete {
        id: String,
        restore: Target,
    },
    LuaDetail {
        widget: u32,
        selection: Box<LuaSelection>,
    },
    WidgetOptions {
        cell: usize,
    },
    WidgetCatalog {
        shortcuts: bool,
        cell: usize,
        restore: Target,
        offset: usize,
    },
    Discover,
    ContentDetails,
    JellyfinSignOut,
    JellyfinChangeServer,
    JellyfinHttpConsent,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Subpage {
    WallpaperRotation,
    Market(HomeWidget),
    WidgetPosition(HomeWidget),
    Lua(u32),
    Connection(u32),
    Greeting,
    DateFormat,
    Weather,
    ShortcutEdit {
        cell: usize,
        #[serde(skip)]
        draft: CustomTile,
    },
    Clock,
    ClockFormat,
    TimeFormat,
    Input(String),
    InputIcons(String),
    WeatherLocation,
    Temperature,
    WeatherStyle,
    Language,
    AppSorting,
    AppDrawerStyle,
    AppDrawer,
    AppSwitcher,
    SwitcherStyle,
    RemoteShortcut,
    SwitcherShortcut,
    QuickShortcut,
    AdvancedShortcut,
    TextRendering,
    WebAccess,
    GuestWifi,
    WeatherIcons,
    Attributions,
    Jellyfin,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum TextField {
    Lua(u32, usize),
    Connection(crate::connections::Field),
    ShortcutName,
    ShortcutUrl,
    GuestWifiSsid,
    GuestWifiPassword,
    GreetingName,
    Market(HomeWidget),
    StockSearch,
    MapperSearch,
    Location,
    InputName,
    JellyfinServer,
    JellyfinUsername,
    JellyfinPassword,
}

impl TextField {
    pub fn target(self) -> Target {
        match self {
            TextField::Lua(id, index) => Target::LuaField(id, index),
            TextField::Connection(field) => Target::ConnectionField(field),
            TextField::ShortcutName => Target::ShortcutName,
            TextField::ShortcutUrl => Target::ShortcutUrl,
            TextField::Location => Target::WeatherQuery,
            TextField::InputName => Target::InputRename,
            TextField::GreetingName => Target::GreetingName,
            TextField::GuestWifiSsid => Target::GuestWifiSsid,
            TextField::GuestWifiPassword => Target::GuestWifiPassword,
            TextField::Market(kind) => Target::MarketSymbol(kind),
            TextField::StockSearch => Target::StockSearch,
            TextField::MapperSearch => Target::MapperSearch,
            TextField::JellyfinServer => Target::JellyfinServer,
            TextField::JellyfinUsername => Target::JellyfinUsername,
            TextField::JellyfinPassword => Target::JellyfinPassword,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    fn widget_cell(self, index: usize) -> usize {
        match self {
            Direction::Left if !index.is_multiple_of(HOME_GRID_COLUMNS) => index - 1,
            Direction::Right if index % HOME_GRID_COLUMNS + 1 < HOME_GRID_COLUMNS => index + 1,
            Direction::Up if index >= HOME_GRID_COLUMNS => index - HOME_GRID_COLUMNS,
            Direction::Down if index + HOME_GRID_COLUMNS < HOME_GRID_CELLS => {
                index + HOME_GRID_COLUMNS
            }
            _ => index,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Effect {
    Save,
    /// Read the app inventory again, keeping decoded icons of unchanged apps.
    Refresh,
    /// Refresh apps: read the inventory and every app icon again.
    Reload,
    Launch(String),
    /// Launch a content-selected playback app with adapter-built params.
    LaunchContent {
        app_id: String,
        params: serde_json::Value,
    },
    Uninstall(String),
    DeleteWallpaper(String),
    /// Uploads from before the subtle gradient get their variant in the background.
    PrepareSubtleWallpapers,
    /// Fire-and-forget HTTP request for a custom tile, off the SDL thread.
    FireWebhook(CustomTile),
    Quit,
    Weather(weather::Command),
    Jellyfin(crate::jellyfin::Command),
    ButtonMapper(bool),
    Shortcut(String),
    /// Read (`None`) or change Luma's TV input registration.
    TvInput(Option<bool>),
    UpdateDownload(String),
}

pub const KEYS: [&str; 40] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S",
    "T", "U", "V", "W", "X", "Y", "Z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "Space",
    "Delete", "Clear", "Done",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum JellyfinStatus {
    Connected,
    NotConnected,
    SessionExpired,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JellyfinAuthStage {
    #[default]
    Closed,
    Server,
    Validating,
    QuickConnectStarting,
    QuickConnect,
    QuickConnectExpired,
    Password,
    PasswordPending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JellyfinAfterValidate {
    QuickConnect,
    Password,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JellyfinSignOutMode {
    SignOut,
    ChangeServer,
    Web,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JellyfinPending {
    Restore,
    Validate(JellyfinAfterValidate),
    QuickConnect,
    Password,
    SignOut(JellyfinSignOutMode),
    TokenRejected,
}

#[derive(Clone, Debug)]
pub struct HomeRowLayout {
    pub row: crate::discovery::home::ContentRowPreview,
    pub header_y: f32,
    pub cards_y: f32,
}

pub struct State {
    pub widget_position_cell: usize,
    pub active_weather: HomeWidget,
    pub extra_weather: Vec<weather::Weather>,
    pub stock_search: crate::markets::StockSearch,
    pub markets: crate::markets::Markets,
    pub lua_cards: crate::widgets::Cards,
    pub connections: crate::connections::Connections,
    pub builtin_cards: crate::widgets::Builtins,
    pub page: Page,
    pub focus: Target,
    pub inventory: Inventory,
    pub preferences: Preferences,
    pub section: usize,
    pub subpage: Option<Subpage>,
    pub scroll: f32,
    pub home_scroll: f32,
    pub home_row_starts: [usize; 3],
    pub home_row_focus: [Option<String>; 3],
    /// Anchor storage for provider-neutral rows outside the fixed Jellyfin slots.
    extra_home_row_starts: std::collections::BTreeMap<usize, usize>,
    pub jellyfin_session_expired: bool,
    pub drawer_visibility: f32,
    drawer_updated: Instant,
    input_status_visibility: std::collections::BTreeMap<String, f32>,
    pub overlay: Option<Overlay>,
    pub moving: Option<String>,
    pub loading: bool,
    /// Set by Refresh apps: the next inventory also reloads every app icon.
    pub reload_artwork: bool,
    /// System action consumed by the SDL loop, with disk work delegated to artwork's worker.
    pub reset_icon_cache: bool,
    pub launching: bool,
    pub uninstalling: Option<String>,
    pub notice: Option<(String, Instant)>,
    pub error: Option<String>,
    pub available_update: Option<String>,
    pub update_status: crate::update::Status,
    pub update_check_requested: bool,
    /// Inventory loads that failed in a row while no apps were shown yet.
    pub inventory_failures: u32,
    pub dirty: bool,
    pub pointer: bool,
    /// The control under the pointer right now; unlike focus, cleared when it leaves.
    pub hover: Option<Target>,
    pub pressed: Option<Target>,
    pub previous_background: Option<(String, Instant)>,
    pub background_fade: f32,
    pub wallpapers: Vec<crate::wallpapers::Wallpaper>,
    pub deleting_wallpaper: Option<String>,
    pub wallpaper_upload: Option<Result<crate::wallpapers::Session, String>>,
    pub tile_editor: Option<Result<crate::companion::Session, String>>,
    pub web_access_pairing: Option<Result<crate::web_access::Pairing, String>>,
    /// Paired phones and computers, as the web access worker last reported them.
    pub web_devices: Vec<crate::web_access::Device>,
    /// The whole-TV remote's connection, as the worker last reported it.
    pub tv_remote: crate::tv_remote::Status,
    /// Devices removed in Settings, for the main loop to revoke.
    pub forget_web_devices: Vec<Option<String>>,
    /// Luma update (Settings → System), driven by the update worker.
    pub update: crate::update::InstallStatus,
    pub panel_started: Option<Instant>,
    pub weather: weather::Weather,
    pub keyboard_field: TextField,
    pub hardware_keyboard_connected: bool,
    pub text_editor: crate::text_input::Editor,
    pub input_name: String,
    /// Only a save submitted during this visit to the TV picker can dismiss it.
    saving_shortcut: bool,
    pub shortcut: String,
    pub switcher_shortcut: String,
    pub switcher_notice: Option<&'static str>,
    pub quick_shortcut: String,
    pub quick_notice: Option<&'static str>,
    pub advanced_shortcut: String,
    pub advanced_notice: Option<&'static str>,
    pub buttons: crate::button_mapper::Session,
    pub web_buttons: crate::button_mapper::Session,
    pub tv_input: TvInput,
    pub discovery: crate::discovery::DiscoveryState,
    pub jellyfin_stage: JellyfinAuthStage,
    jellyfin_pending: Option<JellyfinPending>,
    pub(crate) jellyfin_server_input: String,
    pub(crate) jellyfin_username: String,
    jellyfin_password: crate::jellyfin::SecretString,
    pub(crate) jellyfin_quick_code: crate::jellyfin::SecretString,
    jellyfin_error: Option<&'static str>,
    jellyfin_server: Option<crate::jellyfin::ServerInfo>,
    jellyfin_consent_next: Option<JellyfinAfterValidate>,
    jellyfin_generation: u64,
    jellyfin_web_restore: Option<(Target, bool, bool)>,
    pub(crate) jellyfin_discovering: bool,
    pub(crate) jellyfin_discovered: Vec<crate::jellyfin::ServerInfo>,
    pub(crate) jellyfin_discovery_failed: bool,
    deferred_effects: Vec<Effect>,
    pub content_detail: Option<ContentDetail>,
    pub(crate) content_row_items: [Vec<crate::discovery::model::ContentItem>; 3],
    pub(crate) content_row_totals: [Option<usize>; 3],
    content_row_next_offset: [Option<usize>; 3],
    pub(crate) content_row_loading: [bool; 3],
    pub(crate) content_row_errors: [Option<&'static str>; 3],
    pub(crate) content_primary_art: std::collections::BTreeMap<String, String>,
    pub(crate) content_backdrop_art: std::collections::BTreeMap<String, String>,
    pub(crate) content_thumb_art: std::collections::BTreeMap<String, String>,
    content_art_requested: std::collections::BTreeSet<String>,
    /// Speculative Home backdrop requests, tracked apart from activation/busy artwork.
    preview_art_requested: std::collections::BTreeSet<String>,
    home_backdrop_preview: Option<HomeBackdropPreview>,
    pub home_background: Option<HomeBackgroundLayer>,
    pub home_background_transition: Option<HomeBackgroundTransition>,
    pub content_library_active: bool,
    /// Test-only provider row injection ahead of Jellyfin to exercise the shared
    /// provider-neutral descriptor path in drawer and peek rendering.
    #[cfg(test)]
    pub(crate) test_content_rows: Vec<crate::discovery::home::ContentRowPreview>,
    /// Runtime-only clock format read from the TV; never written to preferences.
    pub tv_hour_24: Option<bool>,
    /// True while waiting for an initial async TV clock fallback read (before timeout).
    pub tv_clock_pending: bool,
}

#[derive(Clone, Debug)]
pub struct ContentDetail {
    pub row: usize,
    pub item_id: String,
    item: crate::discovery::model::ContentItem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeBackgroundLayer {
    Wallpaper(String),
    Backdrop(String),
}

#[derive(Clone, Debug)]
pub struct HomeBackgroundTransition {
    pub from: HomeBackgroundLayer,
    pub to: HomeBackgroundLayer,
    pub started: Instant,
    /// Frozen visible stack from earlier retargets, bottom to top.
    pub base: Vec<(HomeBackgroundLayer, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HomeBackdropReadiness {
    Ready,
    Pending,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HomeBackdropPreviewState {
    Waiting,
    Requested,
    Ready,
    Failed,
}

#[derive(Clone, Debug)]
struct HomeBackdropPreview {
    source_id: String,
    since: Instant,
    delay: Duration,
    state: HomeBackdropPreviewState,
}

impl State {
    pub fn widget_weather(&self, widget: HomeWidget) -> &weather::Weather {
        match widget {
            HomeWidget::ExtraWeather(i) => &self.extra_weather[usize::from(i)],
            _ => &self.weather,
        }
    }
    pub fn widget_weather_mut(&mut self, widget: HomeWidget) -> &mut weather::Weather {
        match widget {
            HomeWidget::ExtraWeather(i) => &mut self.extra_weather[usize::from(i)],
            _ => &mut self.weather,
        }
    }
    pub fn new(preferences: Preferences) -> Self {
        Self {
            page: Page::Home,
            focus: Target::Nav(0),
            inventory: Inventory::default(),
            preferences,
            section: 0,
            subpage: None,
            scroll: 0.,
            home_scroll: 0.,
            home_row_starts: [0; 3],
            home_row_focus: [None, None, None],
            extra_home_row_starts: std::collections::BTreeMap::new(),
            jellyfin_session_expired: false,
            drawer_visibility: 0.,
            drawer_updated: Instant::now(),
            input_status_visibility: std::collections::BTreeMap::new(),
            overlay: None,
            moving: None,
            loading: false,
            reload_artwork: false,
            reset_icon_cache: false,
            launching: false,
            uninstalling: None,
            notice: None,
            error: None,
            available_update: None,
            update_status: crate::update::Status::Unchecked,
            update_check_requested: false,
            inventory_failures: 0,
            dirty: true,
            pointer: false,
            hover: None,
            pressed: None,
            previous_background: None,
            background_fade: BACKGROUND_FADE,
            wallpapers: vec![],
            deleting_wallpaper: None,
            wallpaper_upload: None,
            tile_editor: None,
            web_access_pairing: None,
            web_devices: vec![],
            forget_web_devices: vec![],
            tv_remote: crate::tv_remote::Status::default(),
            update: crate::update::InstallStatus::default(),
            panel_started: None,
            weather: weather::Weather::default(),
            markets: crate::markets::Markets::default(),
            lua_cards: Default::default(),
            connections: Default::default(),
            builtin_cards: Default::default(),
            stock_search: Default::default(),
            active_weather: HomeWidget::Weather,
            widget_position_cell: 0,
            extra_weather: (0..HOME_GRID_CELLS)
                .map(|_| weather::Weather::default())
                .collect(),
            keyboard_field: TextField::Location,
            hardware_keyboard_connected: false,
            text_editor: crate::text_input::Editor::default(),
            input_name: String::new(),
            saving_shortcut: false,
            shortcut: "unknown".into(),
            switcher_shortcut: "off".into(),
            switcher_notice: None,
            quick_shortcut: "off".into(),
            quick_notice: None,
            advanced_shortcut: "off".into(),
            advanced_notice: None,
            buttons: Default::default(),
            web_buttons: Default::default(),
            tv_input: TvInput::Unknown,
            discovery: crate::discovery::DiscoveryState::default(),
            jellyfin_stage: JellyfinAuthStage::Closed,
            jellyfin_pending: None,
            jellyfin_server_input: String::new(),
            jellyfin_username: String::new(),
            jellyfin_password: crate::jellyfin::SecretString::default(),
            jellyfin_quick_code: crate::jellyfin::SecretString::default(),
            jellyfin_error: None,
            jellyfin_server: None,
            jellyfin_consent_next: None,
            jellyfin_generation: 0,
            jellyfin_web_restore: None,
            jellyfin_discovering: false,
            jellyfin_discovered: Vec::new(),
            jellyfin_discovery_failed: false,
            deferred_effects: Vec::new(),
            content_detail: None,
            content_row_items: [Vec::new(), Vec::new(), Vec::new()],
            content_row_totals: [None, None, None],
            content_row_next_offset: [None, None, None],
            content_row_loading: [false; 3],
            content_row_errors: [None; 3],
            content_primary_art: std::collections::BTreeMap::new(),
            content_backdrop_art: std::collections::BTreeMap::new(),
            content_thumb_art: std::collections::BTreeMap::new(),
            content_art_requested: std::collections::BTreeSet::new(),
            preview_art_requested: std::collections::BTreeSet::new(),
            home_backdrop_preview: None,
            home_background: None,
            home_background_transition: None,
            content_library_active: false,
            #[cfg(test)]
            test_content_rows: Vec::new(),
            tv_hour_24: None,
            tv_clock_pending: false,
        }
    }

    /// Effective clock format: user's saved choice, else the TV's runtime setting/region,
    /// else 12-hour for English and 24-hour for the other interface languages.
    pub fn hour_24_clock(&self) -> bool {
        self.preferences.hour_24_clock(self.tv_hour_24)
    }

    /// Hide the header clock text only while the effective format would fall back to the
    /// interface language and an initial async TV clock read is still pending.
    pub fn hide_header_clock(&self) -> bool {
        self.tv_clock_pending
            && self.preferences.clock_hour_24.is_none()
            && self.tv_hour_24.is_none()
    }

    pub fn set_tv_clock_pending(&mut self, pending: bool) {
        if self.tv_clock_pending != pending {
            self.tv_clock_pending = pending;
            self.dirty = true;
        }
    }

    pub fn tv_clock_response(&mut self, hour_24: Option<bool>) {
        if let Some(hour_24) = hour_24
            && self.tv_hour_24 != Some(hour_24)
        {
            self.tv_hour_24 = Some(hour_24);
            if self.preferences.clock_hour_24.is_none() {
                self.dirty = true;
            }
        }
    }

    pub fn update_web_devices(&mut self, devices: Vec<crate::web_access::Device>) {
        let lost_focus = match &self.focus {
            Target::WebAccessDevice(id) => !devices.iter().any(|d| d.id == *id),
            Target::WebAccessRevokeAll => devices.is_empty(),
            _ => false,
        };
        if lost_focus {
            self.focus = Target::WebAccessPair;
            self.scroll = 0.;
            self.pressed = None;
        }
        self.web_devices = devices;
        self.dirty |= self.subpage == Some(Subpage::WebAccess);
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
        self.dirty = true;
    }

    pub fn update_target(&self) -> Target {
        if self.available_update.is_some() {
            Target::InstallUpdate
        } else {
            Target::CheckUpdates
        }
    }

    pub fn update_response(&mut self, result: Result<Option<String>, String>) {
        match result {
            Ok(latest) => {
                let announce = latest.is_some() && latest != self.available_update;
                self.available_update = latest;
                self.update_status = crate::update::Status::Checked;
                if announce && self.preferences.update_notifications {
                    self.notify(self.preferences.language.t("updateAvailable"));
                }
            }
            Err(error) => {
                eprintln!("Luma update check: {error}");
                self.update_status = crate::update::Status::Failed;
            }
        }
        if matches!(self.focus, Target::CheckUpdates | Target::InstallUpdate) {
            let target = self.update_target();
            if self.focus != target {
                self.focus = target;
                self.pressed = None;
            }
        }
        self.dirty = true;
    }

    pub fn update_busy(&self) -> bool {
        self.update_status == crate::update::Status::Checking
            || matches!(
                self.update,
                crate::update::InstallStatus::Downloading(_)
                    | crate::update::InstallStatus::Installing(_)
            )
    }

    pub fn install_response(&mut self, response: crate::update::Response) {
        use crate::update::{InstallStatus, Response};
        match response {
            Response::Progress(percent) => self.update = InstallStatus::Downloading(percent),
            Response::Installing(version) => {
                self.update = InstallStatus::Installing(version);
                self.notify(self.preferences.language.t("updateRestart"));
            }
            Response::Finished(result) => {
                self.available_update = None;
                match result {
                    Ok(()) => {
                        self.update = InstallStatus::Idle;
                        // This process may still run the old executable. Recheck rather
                        // than claim that its in-memory version was replaced.
                        self.update_status = crate::update::Status::Unchecked;
                    }
                    Err(error) => {
                        eprintln!("Luma update: {error}");
                        self.update = InstallStatus::Failed(error);
                        self.update_status = crate::update::Status::Failed;
                        self.notify(self.preferences.language.t("updateError"));
                    }
                }
                if self.focus == Target::InstallUpdate {
                    self.focus = Target::CheckUpdates;
                    self.pressed = None;
                }
            }
        }
        self.dirty = true;
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        let goal = if self.page == Page::Apps { 1. } else { 0. };
        let dt = now
            .duration_since(self.drawer_updated)
            .as_secs_f32()
            .min(0.05);
        self.drawer_updated = now;
        self.animate_input_status(dt);
        if self.drawer_visibility != goal {
            self.drawer_visibility = if self.preferences.reduced_motion {
                goal
            } else {
                let step = dt / 0.3;
                if goal > self.drawer_visibility {
                    (self.drawer_visibility + step).min(goal)
                } else {
                    (self.drawer_visibility - step).max(goal)
                }
            };
            self.dirty = true;
        }
        if let Some(start) = self.panel_started {
            self.dirty = true;
            let duration = match self.overlay {
                Some(Overlay::WhatsNew { .. }) => crate::whats_new::INDICATOR_DURATION,
                Some(_) => Duration::from_millis(120),
                None => Duration::from_millis(150),
            };
            if self.preferences.reduced_motion || start.elapsed() >= duration {
                self.panel_started = None;
            }
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, start)| start.elapsed() < Duration::from_millis(120))
            && !self.preferences.reduced_motion
        {
            self.dirty = true;
        }
        if let Some((_, start)) = &self.previous_background {
            self.dirty = true;
            if self.preferences.reduced_motion
                || start.elapsed().as_secs_f32() >= self.background_fade
            {
                self.previous_background = None;
            }
        }
        if let Some(transition) = &self.home_background_transition {
            self.dirty = true;
            if self.preferences.reduced_motion
                || now
                    .saturating_duration_since(transition.started)
                    .as_secs_f32()
                    >= HOME_BACKDROP_FADE
            {
                self.home_background = Some(transition.to.clone());
                self.home_background_transition = None;
            }
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, start)| start.elapsed() > Duration::from_secs(5))
        {
            self.notice = None;
            self.dirty = true;
        }
        if let Some(effect) = self.home_backdrop_preview_tick(now) {
            self.deferred_effects.push(effect);
        }
    }

    pub fn input_status_active(&self, id: &str) -> bool {
        let target = Target::Input(id.into());
        (!self.pointer && self.focus == target)
            || (self.pointer && self.hover.as_ref() == Some(&target))
            || self.pressed.as_ref() == Some(&target)
    }

    pub fn input_status_progress(&self, id: &str) -> f32 {
        let goal = if self.input_status_active(id) { 1. } else { 0. };
        let t = if self.preferences.reduced_motion {
            goal
        } else {
            self.input_status_visibility
                .get(id)
                .copied()
                .unwrap_or(goal)
        };
        t * t * (3. - 2. * t)
    }

    pub(crate) fn animate_input_status(&mut self, dt: f32) {
        self.input_status_visibility
            .retain(|id, _| self.inventory.inputs.iter().any(|input| &input.id == id));
        for input in &self.inventory.inputs {
            let goal = if self.input_status_active(&input.id) {
                1.
            } else {
                0.
            };
            let value = self
                .input_status_visibility
                .entry(input.id.clone())
                .or_insert(goal);
            if *value != goal {
                *value = if self.preferences.reduced_motion {
                    goal
                } else if goal > *value {
                    (*value + dt / 0.16).min(goal)
                } else {
                    (*value - dt / 0.16).max(goal)
                };
                self.dirty = true;
            }
        }
    }

    pub fn page_index(&self) -> usize {
        match self.page {
            Page::Home => 0,
            Page::Apps => 1,
            Page::Settings => 2,
        }
    }

    pub fn animating(&self) -> bool {
        (self.drawer_visibility != if self.page == Page::Apps { 1. } else { 0. })
            || (!self.preferences.reduced_motion
                && self.input_status_visibility.iter().any(|(id, value)| {
                    *value != if self.input_status_active(id) { 1. } else { 0. }
                }))
            || self.previous_background.is_some()
            || (!self.preferences.reduced_motion && self.home_background_transition.is_some())
            || self.panel_started.is_some()
            || (!self.preferences.reduced_motion
                && self
                    .notice
                    .as_ref()
                    .is_some_and(|(_, start)| start.elapsed() < Duration::from_millis(120)))
    }

    /// Home's lifecycle relaunch returns directly to Home, even from an overlay.
    pub fn return_home(&mut self) -> Vec<Effect> {
        // Commit keyboard drafts before open() clears their settings subpage.
        let mut pending = self.finish_text_input();
        if self.subpage == Some(Subpage::Jellyfin) {
            pending.extend(self.jellyfin_leave());
        }
        self.wallpaper_upload = None;
        self.pointer = false;
        self.hover = None;
        self.pressed = None;
        self.open(0);
        // A system relaunch reveals Home directly, not the previous app's drawer
        // closing over it. Ordinary navigation keeps its open/close animation.
        self.drawer_visibility = 0.;
        pending
    }

    pub fn take_deferred_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.deferred_effects)
    }

    pub fn open(&mut self, index: usize) {
        if self.subpage == Some(Subpage::Jellyfin) {
            let pending = self.jellyfin_leave();
            self.deferred_effects.extend(pending);
        }
        self.leave_sign_in();
        self.stock_search = Default::default();
        self.buttons.leave();
        self.weather.cancel_search();
        self.page = match index {
            1 => Page::Apps,
            2 => Page::Settings,
            _ => Page::Home,
        };
        self.focus = Target::Nav(self.page_index());
        self.scroll = 0.;
        if self.page == Page::Home {
            self.home_scroll = 0.;
        } else if self.page == Page::Apps {
            self.home_row_starts = [0; 3];
            self.home_row_focus = [None, None, None];
            self.extra_home_row_starts.clear();
        }
        self.overlay = None;
        self.discovery.selected_item = None;
        self.content_detail = None;
        self.moving = None;
        self.subpage = None;
        self.panel_started = None;
        if self.page == Page::Home || self.page == Page::Apps {
            self.focus = self.first_content();
        } else if self.page == Page::Settings {
            self.section = 0;
            self.focus = Target::Sidebar(0);
        }
        self.drawer_updated = Instant::now();
        if self.preferences.reduced_motion {
            self.drawer_visibility = if self.page == Page::Apps { 1. } else { 0. };
        }
        self.dirty = true;
    }

    pub fn set_discovery_scenario(&mut self, scenario: crate::discovery::Scenario) {
        if !crate::discovery::home::mock_enabled() {
            return;
        }
        self.discovery.scenario = scenario;
        self.discovery.selected_item = None;
        self.discovery.row_starts = [0; 3];
        self.dirty = true;
    }

    pub fn open_discovery(&mut self) {
        self.open_discovery_with(crate::discovery::home::mock_enabled());
    }

    pub fn open_discovery_with(&mut self, mock: bool) {
        if !crate::discovery::home::discovery_allowed(mock) {
            return;
        }
        self.pointer = false;
        self.discovery.selected_item = None;
        self.discovery.row_starts = [0; 3];
        self.overlay = Some(Overlay::Discover);
        self.focus = self.discovery_initial_focus();
        self.pressed = None;
        self.dirty = true;
    }

    fn discovery_initial_focus(&self) -> Target {
        use crate::discovery::{Scenario, providers};
        match self.discovery.scenario {
            Scenario::Loading => Target::DiscoverBack,
            Scenario::Empty => Target::DiscoverRetry,
            _ => providers::all_items(self.discovery.scenario)
                .into_iter()
                .next()
                .map_or(Target::DiscoverBack, |item| Target::DiscoverItem(item.id)),
        }
    }

    fn discovery_installed(&self) -> Vec<String> {
        crate::discovery::installed_app_ids(self.discovery.scenario)
    }

    pub(crate) fn discovery_choices(
        &self,
        item: &crate::discovery::model::ContentItem,
    ) -> Vec<crate::discovery::resolver::CompatibleApp> {
        let mut preferred = self.preferences.discovery_preferred_apps.clone();
        if item.provider == crate::discovery::model::Provider::Jellyfin
            && !self.preferences.jellyfin_playback_app.is_empty()
        {
            preferred.insert(
                crate::discovery::model::preference_key(item),
                self.preferences.jellyfin_playback_app.clone(),
            );
        }
        crate::discovery::resolver::resolve(item, &self.discovery_installed(), &preferred)
    }

    fn discovery_rows(&self) -> Vec<Vec<String>> {
        crate::discovery::providers::catalog(self.discovery.scenario)
            .into_iter()
            .filter_map(|row| match row.state {
                crate::discovery::providers::RowState::Ready(items) => {
                    Some(items.into_iter().map(|item| item.id).collect::<Vec<_>>())
                }
                _ => None,
            })
            .filter(|row| !row.is_empty())
            .collect()
    }

    fn discovery_focus(&mut self, target: Target, controls: &[Control]) {
        if let Target::DiscoverItem(id) = &target
            && let Some(item) = crate::discovery::providers::find_item(self.discovery.scenario, id)
        {
            let column = crate::discovery::providers::catalog(self.discovery.scenario)
                .into_iter()
                .find_map(|row| {
                    if row.provider != item.provider {
                        return None;
                    }
                    match row.state {
                        crate::discovery::providers::RowState::Ready(items) => {
                            items.iter().position(|candidate| candidate.id == item.id)
                        }
                        _ => None,
                    }
                });
            if let Some(column) = column {
                let start = &mut self.discovery.row_starts[item.provider.index()];
                if column < *start {
                    *start = column;
                } else if column >= *start + crate::discovery::VISIBLE_CARDS {
                    *start = column + 1 - crate::discovery::VISIBLE_CARDS;
                }
            }
        }
        self.focus(target, controls);
    }

    fn discovery_direction(&mut self, direction: Direction, controls: &[Control]) -> Vec<Effect> {
        use crate::discovery::providers;
        if let Some(selected) = self.discovery.selected_item.clone() {
            let targets: Vec<Target> = providers::find_item(self.discovery.scenario, &selected)
                .map(|item| self.discovery_choices(&item))
                .unwrap_or_default()
                .into_iter()
                .map(|app| Target::DiscoverApp(app.app_id))
                .chain(std::iter::once(Target::DiscoverClose))
                .collect();
            let index = targets
                .iter()
                .position(|target| *target == self.focus)
                .unwrap_or(0);
            let next = match direction {
                Direction::Up => index.saturating_sub(1),
                Direction::Down => (index + 1).min(targets.len() - 1),
                Direction::Left => targets.len() - 1,
                Direction::Right if self.focus == Target::DiscoverClose => 0,
                Direction::Right => index,
            };
            self.focus(targets[next].clone(), controls);
            return vec![];
        }
        match self.focus.clone() {
            Target::DiscoverBack => {
                let retry = matches!(
                    self.discovery.scenario,
                    crate::discovery::Scenario::Empty | crate::discovery::Scenario::ProviderError
                );
                let target = match direction {
                    Direction::Left if retry => Target::DiscoverRetry,
                    Direction::Down => self.discovery_initial_focus(),
                    _ => Target::DiscoverBack,
                };
                self.focus(target, controls);
            }
            Target::DiscoverRetry => {
                let target = match direction {
                    Direction::Right | Direction::Up => Target::DiscoverBack,
                    Direction::Down => providers::all_items(self.discovery.scenario)
                        .into_iter()
                        .next()
                        .map_or(self.focus.clone(), |item| Target::DiscoverItem(item.id)),
                    Direction::Left => self.focus.clone(),
                };
                self.discovery_focus(target, controls);
            }
            Target::DiscoverItem(id) => {
                let rows = self.discovery_rows();
                let Some((row_index, column_index)) = rows
                    .iter()
                    .enumerate()
                    .find_map(|(r, row)| row.iter().position(|item| *item == id).map(|c| (r, c)))
                else {
                    return vec![];
                };
                let target = match direction {
                    Direction::Left => rows[row_index]
                        .get(column_index.saturating_sub(1))
                        .map(|item| Target::DiscoverItem(item.clone())),
                    Direction::Right => rows[row_index]
                        .get((column_index + 1).min(rows[row_index].len() - 1))
                        .map(|item| Target::DiscoverItem(item.clone())),
                    Direction::Up if row_index == 0 => Some(Target::DiscoverBack),
                    Direction::Up => rows[row_index - 1]
                        .get(column_index.min(rows[row_index - 1].len() - 1))
                        .map(|item| Target::DiscoverItem(item.clone())),
                    Direction::Down => rows
                        .get(row_index + 1)
                        .and_then(|row| row.get(column_index.min(row.len() - 1)))
                        .map(|item| Target::DiscoverItem(item.clone())),
                };
                if let Some(target) = target {
                    self.discovery_focus(target, controls);
                }
            }
            _ => {}
        }
        vec![]
    }

    fn discovery_activate(&mut self) -> Vec<Effect> {
        use crate::discovery::providers;
        if let Some(selected) = self.discovery.selected_item.clone() {
            return match self.focus.clone() {
                Target::DiscoverClose => {
                    self.discovery.selected_item = None;
                    self.focus = Target::DiscoverItem(selected);
                    vec![]
                }
                Target::DiscoverApp(app_id) => {
                    let Some(item) = providers::find_item(self.discovery.scenario, &selected)
                    else {
                        return vec![];
                    };
                    let Some(app) = self
                        .discovery_choices(&item)
                        .into_iter()
                        .find(|app| app.app_id == app_id)
                    else {
                        return vec![];
                    };
                    let recorded = self.discovery.launcher.launch(&item, &app);
                    let changed = self
                        .preferences
                        .discovery_preferred_apps
                        .insert(
                            crate::discovery::model::preference_key(&item),
                            app.app_id.clone(),
                        )
                        .as_deref()
                        != Some(app.app_id.as_str());
                    self.discovery.selected_item = None;
                    self.focus = Target::DiscoverItem(item.id.clone());
                    self.notify(format!(
                        "Mock launch recorded: {} · {} (preferred)",
                        recorded.app_name, recorded.item_title
                    ));
                    if changed { vec![Effect::Save] } else { vec![] }
                }
                _ => vec![],
            };
        }
        match self.focus.clone() {
            Target::DiscoverBack => {
                self.discovery_back();
                vec![]
            }
            Target::DiscoverRetry => {
                self.set_discovery_scenario(crate::discovery::Scenario::Ready);
                self.focus = self.discovery_initial_focus();
                vec![]
            }
            Target::DiscoverItem(id) => {
                let Some(item) = providers::find_item(self.discovery.scenario, &id) else {
                    return vec![];
                };
                let choices = self.discovery_choices(&item);
                self.discovery.selected_item = Some(id);
                self.focus = choices
                    .iter()
                    .find(|app| app.preferred)
                    .or_else(|| choices.first())
                    .map_or(Target::DiscoverClose, |app| {
                        Target::DiscoverApp(app.app_id.clone())
                    });
                self.dirty = true;
                vec![]
            }
            _ => vec![],
        }
    }

    fn discovery_back(&mut self) {
        if let Some(id) = self.discovery.selected_item.take() {
            self.focus = Target::DiscoverItem(id);
        } else {
            self.overlay = None;
            self.focus = self.first_content();
            self.pressed = None;
        }
        self.dirty = true;
    }

    pub fn content_primary_path(&self, item_id: &str) -> Option<&str> {
        self.content_primary_art.get(item_id).map(String::as_str)
    }

    pub fn content_backdrop_path(&self, item_id: &str) -> Option<&str> {
        self.content_backdrop_art.get(item_id).map(String::as_str)
    }

    pub fn content_thumb_path(&self, item_id: &str) -> Option<&str> {
        self.content_thumb_art.get(item_id).map(String::as_str)
    }

    pub fn content_item_backdrop_path(
        &self,
        item: &crate::discovery::model::ContentItem,
    ) -> Option<&str> {
        self.content_backdrop_path(item.backdrop_source_id())
    }

    /// Home card art prefers 16:9 Thumb, then Backdrop, then Primary poster.
    pub fn content_item_home_art_path(
        &self,
        item: &crate::discovery::model::ContentItem,
    ) -> Option<&str> {
        self.content_thumb_path(item.thumb_source_id())
            .or_else(|| self.content_backdrop_path(item.home_backdrop_source_id()))
            .or_else(|| self.content_primary_path(&item.id))
    }

    fn desired_home_background(&self) -> HomeBackgroundLayer {
        if let Some(path) = self.home_backdrop_path() {
            HomeBackgroundLayer::Backdrop(path.to_owned())
        } else {
            HomeBackgroundLayer::Wallpaper(self.preferences.background.clone())
        }
    }

    /// True while the highlighted card's backdrop is expected or being fetched/decoded.
    /// State keeps the committed backdrop visible during this window instead of fading to
    /// wallpaper and back. Explicit failure or absent artwork returns false so it fades out.
    fn home_backdrop_target_pending(&self) -> bool {
        let Some((item, _)) = self.home_highlighted_item() else {
            return false;
        };
        let source_id = item.backdrop_source_id();
        if source_id.is_empty() || !item.has_backdrop {
            return false;
        }
        if self.content_backdrop_art.contains_key(source_id) {
            return false;
        }
        if !self.content_library_active || !self.jellyfin_connected() {
            return false;
        }
        match self.home_backdrop_preview.as_ref() {
            Some(preview) if preview.source_id == source_id => matches!(
                preview.state,
                HomeBackdropPreviewState::Waiting | HomeBackdropPreviewState::Requested
            ),
            // Before the first tick creates a preview record, the retrieve is expected.
            _ => true,
        }
    }

    /// Backdrop layer to hold while the highlighted target preview is pending. Prefer the
    /// committed backdrop over a leave-to-wallpaper transition target; wallpapers always use
    /// the current preference so a paired-web wallpaper change is not overwritten with an old id.
    fn pending_home_background_target(&self) -> HomeBackgroundLayer {
        if let Some(layer @ HomeBackgroundLayer::Backdrop(_)) = &self.home_background {
            return layer.clone();
        }
        if let Some(layer @ HomeBackgroundLayer::Backdrop(_)) =
            self.home_background_transition.as_ref().map(|t| &t.to)
        {
            return layer.clone();
        }
        HomeBackgroundLayer::Wallpaper(self.preferences.background.clone())
    }

    pub fn home_backdrop_target_path(&self) -> Option<&str> {
        self.home_backdrop_path()
    }

    fn wallpaper_layers(&mut self, id: &str) {
        let update = |layer: &mut HomeBackgroundLayer| {
            if let HomeBackgroundLayer::Wallpaper(current) = layer {
                *current = id.to_owned();
            }
        };
        if let Some(layer) = &mut self.home_background {
            update(layer);
        }
        if let Some(transition) = &mut self.home_background_transition {
            update(&mut transition.from);
            for (layer, _) in &mut transition.base {
                update(layer);
            }
            update(&mut transition.to);
        }
    }

    /// Starts a ~350 ms crossfade once the current desired layer is renderer-ready.
    #[cfg(test)]
    pub(crate) fn sync_home_background_at(&mut self, now: Instant) {
        self.sync_home_background_with(now, HomeBackdropReadiness::Ready);
    }

    pub(crate) fn sync_home_background_with(
        &mut self,
        now: Instant,
        readiness: HomeBackdropReadiness,
    ) {
        let pending_target = self.home_backdrop_target_pending();
        let desired = if pending_target {
            self.pending_home_background_target()
        } else {
            self.desired_home_background()
        };
        let desired_ready = if pending_target {
            true
        } else {
            match &desired {
                HomeBackgroundLayer::Wallpaper(_) => true,
                HomeBackgroundLayer::Backdrop(_) => readiness == HomeBackdropReadiness::Ready,
            }
        };
        if self.home_background.is_none() {
            self.home_background = Some(HomeBackgroundLayer::Wallpaper(
                self.preferences.background.clone(),
            ));
            self.dirty = true;
        }
        if self.preferences.reduced_motion {
            if desired_ready {
                let changed = self.home_background.as_ref() != Some(&desired)
                    || self.home_background_transition.is_some();
                self.home_background = Some(desired);
                self.home_background_transition = None;
                if changed {
                    self.dirty = true;
                }
            } else if self.home_background_transition.is_some() {
                let to = self
                    .home_background_transition
                    .as_ref()
                    .map(|transition| transition.to.clone());
                self.home_background_transition = None;
                if let Some(to) = to {
                    self.home_background = Some(to);
                }
                self.dirty = true;
            }
            return;
        }
        if let Some(transition) = &self.home_background_transition
            && now
                .saturating_duration_since(transition.started)
                .as_secs_f32()
                >= HOME_BACKDROP_FADE
        {
            self.home_background = Some(transition.to.clone());
            self.home_background_transition = None;
            self.dirty = true;
        }
        if let HomeBackgroundLayer::Wallpaper(id) = &desired {
            let id = id.clone();
            self.wallpaper_layers(&id);
        }
        if !desired_ready {
            if self.home_background_transition.is_some() {
                self.dirty = true;
            }
            return;
        }
        let current_target = self
            .home_background_transition
            .as_ref()
            .map(|transition| transition.to.clone())
            .or_else(|| self.home_background.clone());
        let same = match (&current_target, &desired) {
            (Some(HomeBackgroundLayer::Wallpaper(_)), HomeBackgroundLayer::Wallpaper(_)) => true,
            _ => current_target.as_ref() == Some(&desired),
        };
        if same {
            if self.home_background_transition.is_some() {
                self.dirty = true;
            }
            return;
        }
        let mut base = if let Some(transition) = self.home_background_transition.take() {
            let progress = (now
                .saturating_duration_since(transition.started)
                .as_secs_f32()
                / HOME_BACKDROP_FADE)
                .clamp(0., 1.);
            let mut layers = transition.base;
            if progress > 0. {
                layers.push((transition.to, progress));
            }
            layers
        } else {
            let from = self.home_background.clone().unwrap_or_else(|| {
                HomeBackgroundLayer::Wallpaper(self.preferences.background.clone())
            });
            vec![(from, 1.)]
        };
        if base.len() > 4 {
            let first = base.first().cloned().unwrap_or_else(|| {
                (
                    HomeBackgroundLayer::Wallpaper(self.preferences.background.clone()),
                    1.,
                )
            });
            let tail = base.split_off(base.len() - 3);
            base = std::iter::once(first).chain(tail).collect();
        }
        let from = base
            .first()
            .map(|(layer, _)| layer.clone())
            .unwrap_or_else(|| desired.clone());
        self.home_background_transition = Some(HomeBackgroundTransition {
            from,
            to: desired,
            started: now,
            base,
        });
        self.dirty = true;
    }

    fn home_highlighted_item(&self) -> Option<(&crate::discovery::model::ContentItem, bool)> {
        if self.page != Page::Apps || self.overlay.is_some() || self.moving.is_some() {
            return None;
        }
        // Pointer mode follows what the pointer actually hits after scrolling, not a stale
        // focused card; remote focus keeps using the focused card.
        let target = if self.pointer {
            match self.hover.as_ref() {
                Some(target @ Target::HomeRowItem(..)) => target,
                _ => return None,
            }
        } else {
            match &self.focus {
                target @ Target::HomeRowItem(..) => target,
                _ => return None,
            }
        };
        let hovered = self.pointer;
        let Target::HomeRowItem(row, id) = target else {
            return None;
        };
        let item = self
            .content_row_items
            .get(*row)?
            .iter()
            .find(|item| &item.id == id)?;
        Some((item, hovered))
    }

    /// The active highlighted Home card's resolved backdrop path, if ready.
    pub fn home_backdrop_path(&self) -> Option<&str> {
        self.home_highlighted_item()
            .and_then(|(item, _)| self.content_item_backdrop_path(item))
    }

    /// How long the idle loop should wait before the next preview tick/debounce check.
    pub fn home_backdrop_preview_wait(&self) -> Option<Duration> {
        let preview = self.home_backdrop_preview.as_ref()?;
        match preview.state {
            HomeBackdropPreviewState::Waiting => Some(
                preview
                    .delay
                    .saturating_sub(preview.since.elapsed())
                    .max(Duration::from_millis(8)),
            ),
            HomeBackdropPreviewState::Requested => Some(Duration::from_millis(50)),
            HomeBackdropPreviewState::Ready | HomeBackdropPreviewState::Failed => None,
        }
    }

    /// Advances the debounced, speculative Home backdrop preview request.
    pub(crate) fn home_backdrop_preview_tick(&mut self, now: Instant) -> Option<Effect> {
        if !self.content_library_active || !self.jellyfin_connected() {
            self.preview_art_requested.clear();
            self.home_backdrop_preview = None;
            return None;
        }
        let Some((item, hovered)) = self.home_highlighted_item() else {
            self.home_backdrop_preview = None;
            return None;
        };
        let source_id = item.backdrop_source_id().to_owned();
        if source_id.is_empty() {
            self.home_backdrop_preview = None;
            return None;
        }
        if !item.has_backdrop {
            self.home_backdrop_preview = None;
            return None;
        }
        let same = self
            .home_backdrop_preview
            .as_ref()
            .is_some_and(|preview| preview.source_id == source_id);
        if !same {
            let state = if self.content_backdrop_art.contains_key(&source_id) {
                HomeBackdropPreviewState::Ready
            } else if self.preview_art_requested.contains(&source_id)
                || self.content_art_requested.contains(&artwork_request_key(
                    &source_id,
                    crate::jellyfin::ArtworkKind::Backdrop,
                ))
            {
                HomeBackdropPreviewState::Requested
            } else {
                HomeBackdropPreviewState::Waiting
            };
            self.home_backdrop_preview = Some(HomeBackdropPreview {
                source_id,
                since: now,
                delay: if hovered {
                    HOME_BACKDROP_HOVER_DELAY
                } else {
                    HOME_BACKDROP_PREVIEW_DELAY
                },
                state,
            });
            return None;
        }
        let (state, since, delay, item_id) = {
            let preview = self
                .home_backdrop_preview
                .as_ref()
                .expect("preview exists after equality check");
            (
                preview.state,
                preview.since,
                preview.delay,
                preview.source_id.clone(),
            )
        };
        if state != HomeBackdropPreviewState::Waiting
            || now.saturating_duration_since(since) < delay
        {
            return None;
        }
        if self.content_backdrop_art.contains_key(&item_id) {
            if let Some(preview) = self.home_backdrop_preview.as_mut() {
                preview.state = HomeBackdropPreviewState::Ready;
            }
            return None;
        }
        if self.preview_art_requested.contains(&item_id)
            || self.content_art_requested.contains(&artwork_request_key(
                &item_id,
                crate::jellyfin::ArtworkKind::Backdrop,
            ))
        {
            if let Some(preview) = self.home_backdrop_preview.as_mut() {
                preview.state = HomeBackdropPreviewState::Requested;
            }
            return None;
        }
        if self.jellyfin_generation == 0 {
            self.jellyfin_next_generation();
        }
        self.home_backdrop_preview = Some(HomeBackdropPreview {
            source_id: item_id.clone(),
            since,
            delay,
            state: HomeBackdropPreviewState::Requested,
        });
        self.preview_art_requested.insert(item_id.clone());
        let generation = self.jellyfin_generation;
        Some(Effect::Jellyfin(
            crate::jellyfin::Command::FetchArtworkPreview {
                generation,
                item_id,
            },
        ))
    }

    #[cfg(test)]
    pub(crate) fn preview_tracked(&self, item_id: &str) -> bool {
        self.preview_art_requested.contains(item_id)
    }

    #[cfg(test)]
    pub(crate) fn preview_tracking_empty(&self) -> bool {
        self.preview_art_requested.is_empty()
            && self.home_backdrop_preview.is_none()
            && self.content_art_requested.is_empty()
    }

    pub fn content_detail_item(&self) -> Option<&crate::discovery::model::ContentItem> {
        self.content_detail.as_ref().map(|detail| &detail.item)
    }

    pub fn content_detail_choices(&self) -> Vec<crate::discovery::resolver::CompatibleApp> {
        self.content_detail_item()
            .map(|item| self.content_choices(item))
            .unwrap_or_default()
    }

    pub fn content_row_error(&self, row: usize) -> Option<&'static str> {
        self.content_row_errors.get(row).copied().flatten()
    }

    pub fn content_row_loading(&self, row: usize) -> bool {
        self.content_row_loading.get(row).copied().unwrap_or(false)
    }

    pub fn content_row_total(&self, row: usize) -> Option<usize> {
        self.content_row_totals.get(row).copied().flatten()
    }

    pub fn content_row_items_len(&self, row: usize) -> usize {
        self.content_row_items.get(row).map(Vec::len).unwrap_or(0)
    }

    pub(crate) fn content_installed_ids(&self) -> Vec<String> {
        self.inventory
            .apps
            .iter()
            .map(|app| app.id.clone())
            .collect()
    }

    /// Fresh launch context for one resolution/activation; never persisted or exposed to web.
    pub(crate) fn content_launch_context(&self) -> crate::discovery::playback::LaunchContext {
        if !self.jellyfin_connected() {
            return crate::discovery::playback::LaunchContext::default();
        }
        let breezyfin_launch_version = self
            .inventory
            .apps
            .iter()
            .find(|app| app.id == crate::discovery::playback::BREEZYFIN_APP_ID)
            .and_then(|app| app.breezyfin_launch_version);
        crate::discovery::playback::LaunchContext {
            breezyfin_launch_version,
            jellyfin_server_id: self.preferences.jellyfin_server_id.clone(),
            jellyfin_server_url: self.preferences.jellyfin_server_url.clone(),
            jellyfin_user_id: self.preferences.jellyfin_account_id.clone(),
            request_id: crate::discovery::playback::fresh_request_id(),
        }
    }

    pub(crate) fn content_choices(
        &self,
        item: &crate::discovery::model::ContentItem,
    ) -> Vec<crate::discovery::resolver::CompatibleApp> {
        let mut preferred = std::collections::BTreeMap::new();
        if !self.preferences.jellyfin_playback_app.is_empty() {
            preferred.insert(
                crate::discovery::model::preference_key(item),
                self.preferences.jellyfin_playback_app.clone(),
            );
        }
        let context = self.content_launch_context();
        crate::discovery::resolver::resolve_with_context(
            item,
            &self.content_installed_ids(),
            &preferred,
            &context,
        )
    }

    fn content_enabled_rows(&self) -> [bool; 3] {
        let rows = &self.preferences.jellyfin_home_rows;
        [rows.continue_watching, rows.next_up, rows.recently_added]
    }

    fn content_artwork_command(
        &mut self,
        item_id: &str,
        kind: crate::jellyfin::ArtworkKind,
    ) -> Option<Effect> {
        if !self.content_library_active || !self.jellyfin_connected() {
            return None;
        }
        let key = artwork_request_key(item_id, kind);
        if self.content_art_requested.contains(&key) {
            return None;
        }
        let present = match kind {
            crate::jellyfin::ArtworkKind::Primary => self.content_primary_art.contains_key(item_id),
            crate::jellyfin::ArtworkKind::Backdrop => {
                self.content_backdrop_art.contains_key(item_id)
            }
            crate::jellyfin::ArtworkKind::Thumb => self.content_thumb_art.contains_key(item_id),
        };
        if present {
            return None;
        }
        if matches!(kind, crate::jellyfin::ArtworkKind::Backdrop)
            && self.preview_art_requested.contains(item_id)
        {
            self.content_art_requested.insert(key);
            return None;
        }
        self.content_art_requested.insert(key);
        if self.jellyfin_generation == 0 {
            self.jellyfin_next_generation();
        }
        Some(Effect::Jellyfin(crate::jellyfin::Command::FetchArtwork {
            generation: self.jellyfin_generation,
            item_id: item_id.to_owned(),
            kind,
        }))
    }

    fn clear_content_library(&mut self) {
        self.content_detail = None;
        self.content_row_items = [Vec::new(), Vec::new(), Vec::new()];
        self.content_row_totals = [None, None, None];
        self.content_row_next_offset = [None; 3];
        self.content_row_loading = [false; 3];
        self.content_row_errors = [None; 3];
        self.content_primary_art.clear();
        self.content_backdrop_art.clear();
        self.content_thumb_art.clear();
        self.content_art_requested.clear();
        self.preview_art_requested.clear();
        self.home_backdrop_preview = None;
        self.home_background_transition = None;
        self.home_background = Some(HomeBackgroundLayer::Wallpaper(
            self.preferences.background.clone(),
        ));
        self.content_library_active = false;
        self.home_row_starts = [0; 3];
        self.home_row_focus = [None, None, None];
        self.extra_home_row_starts.clear();
        self.reconcile_focus();
    }

    /// Fetches only enabled Jellyfin Home rows under a fresh worker generation.
    pub(crate) fn content_library_refresh(&mut self, refresh: bool) -> Vec<Effect> {
        if !self.jellyfin_connected() {
            self.preview_art_requested.clear();
            self.home_backdrop_preview = None;
            self.home_background_transition = None;
            self.home_background = Some(HomeBackgroundLayer::Wallpaper(
                self.preferences.background.clone(),
            ));
            return Vec::new();
        }
        self.content_library_active = true;
        let rows = self.content_enabled_rows();
        for (index, enabled) in rows.into_iter().enumerate() {
            self.content_row_next_offset[index] = None;
            if enabled {
                // Keep an existing error visible while a retry is in flight;
                // RowLoaded clears it on success.
                self.content_row_loading[index] = true;
            } else {
                self.content_row_items[index].clear();
                self.content_row_totals[index] = None;
                self.content_row_errors[index] = None;
                self.content_row_loading[index] = false;
            }
        }
        self.content_art_requested.clear();
        self.preview_art_requested.clear();
        self.home_backdrop_preview = None;
        self.jellyfin_next_generation();
        vec![Effect::Jellyfin(crate::jellyfin::Command::FetchLibrary {
            generation: self.jellyfin_generation,
            rows,
            refresh,
        })]
    }

    fn show_content_details(&mut self, row: usize, item: &crate::discovery::model::ContentItem) {
        self.content_detail = Some(ContentDetail {
            row,
            item_id: item.id.clone(),
            item: item.clone(),
        });
        self.overlay = Some(Overlay::ContentDetails);
        let choices = self.content_detail_choices();
        self.focus = choices
            .iter()
            .find(|app| app.preferred)
            .or_else(|| choices.first())
            .map_or(Target::ContentClose, |app| {
                Target::ContentApp(app.app_id.clone())
            });
        self.pressed = None;
        self.pointer = false;
        self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
        self.dirty = true;
    }

    fn close_content_details(&mut self, row: usize, id: &str) {
        self.overlay = None;
        self.content_detail = None;
        self.panel_started = None;
        self.focus = Target::HomeRowItem(row, id.to_owned());
        self.pressed = None;
        self.pointer = false;
        self.reconcile_focus();
        self.dirty = true;
    }

    fn launch_content_app(
        &mut self,
        row: usize,
        item: &crate::discovery::model::ContentItem,
        app_id: &str,
        save_default: bool,
    ) -> Vec<Effect> {
        let Some(app) = self
            .content_choices(item)
            .into_iter()
            .find(|app| app.app_id == app_id)
        else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        let changed = self.preferences.jellyfin_playback_app != app.app_id;
        if changed && save_default {
            self.preferences.jellyfin_playback_app = app.app_id.clone();
            effects.push(Effect::Save);
            self.notify(
                self.preferences
                    .language
                    .t("contentDefaultUpdated")
                    .to_owned(),
            );
        }
        self.overlay = None;
        self.content_detail = None;
        self.panel_started = None;
        self.focus = Target::HomeRowItem(row, item.id.clone());
        self.pressed = None;
        self.pointer = false;
        self.reconcile_focus();
        self.dirty = true;
        effects.push(Effect::LaunchContent {
            app_id: app.request.app_id,
            params: app.request.params,
        });
        effects
    }

    fn open_content_item(&mut self, row: usize, id: &str) -> Vec<Effect> {
        let Some(item) = self
            .content_row_previews()
            .into_iter()
            .find(|entry| entry.row_index == row)
            .and_then(|entry| entry.items.into_iter().find(|item| item.id == id))
        else {
            return Vec::new();
        };
        let choices = self.content_choices(&item);
        if let Some(preferred) = choices.iter().find(|app| app.preferred) {
            return self.launch_content_app(row, &item, &preferred.app_id, true);
        }
        if choices.len() == 1 && choices[0].handoff == crate::discovery::playback::Handoff::Item {
            return self.launch_content_app(row, &item, &choices[0].app_id, true);
        }
        let mut effects = Vec::new();
        if item.details_backdrop_available() {
            let backdrop_id = item.backdrop_source_id().to_owned();
            if let Some(effect) =
                self.content_artwork_command(&backdrop_id, crate::jellyfin::ArtworkKind::Backdrop)
            {
                effects.push(effect);
            }
        }
        if item.has_primary
            && let Some(effect) =
                self.content_artwork_command(&item.id, crate::jellyfin::ArtworkKind::Primary)
        {
            effects.push(effect);
        }
        self.show_content_details(row, &item);
        if choices.is_empty() {
            self.focus = Target::ContentClose;
        }
        effects
    }

    fn content_direction(&mut self, direction: Direction, controls: &[Control]) -> Vec<Effect> {
        let choices = self.content_detail_choices();
        let mut targets: Vec<Target> = choices
            .iter()
            .map(|app| Target::ContentApp(app.app_id.clone()))
            .collect();
        targets.push(Target::ContentClose);
        let index = targets
            .iter()
            .position(|target| *target == self.focus)
            .unwrap_or(0);
        let next = match direction {
            Direction::Up => index.saturating_sub(1),
            Direction::Down => (index + 1).min(targets.len() - 1),
            Direction::Left => targets.len() - 1,
            Direction::Right if self.focus == Target::ContentClose => 0,
            Direction::Right => index,
        };
        let target = targets[next].clone();
        self.focus(target, controls);
        Vec::new()
    }

    fn content_activate(&mut self) -> Vec<Effect> {
        let Some(detail) = self.content_detail.clone() else {
            return Vec::new();
        };
        match self.focus.clone() {
            Target::ContentClose => {
                self.close_content_details(detail.row, &detail.item_id);
                Vec::new()
            }
            Target::ContentApp(app_id) => {
                let Some(item) = self.content_detail_item().cloned() else {
                    return Vec::new();
                };
                let Some(app) = self
                    .content_choices(&item)
                    .into_iter()
                    .find(|app| app.app_id == app_id)
                else {
                    return Vec::new();
                };
                self.launch_content_app(detail.row, &item, &app.app_id, true)
            }
            _ => Vec::new(),
        }
    }

    fn content_back(&mut self) {
        let Some(detail) = self.content_detail.clone() else {
            self.overlay = None;
            return;
        };
        self.close_content_details(detail.row, &detail.item_id);
    }

    pub fn jellyfin_status(&self) -> JellyfinStatus {
        self.jellyfin_status_with(crate::discovery::home::mock_enabled())
    }

    /// Real persisted/worker session status. Review mocks never turn stale or
    /// demo metadata into a Connected session.
    pub fn jellyfin_status_with(&self, _mock: bool) -> JellyfinStatus {
        if self.jellyfin_session_expired || self.preferences.jellyfin_session_expired {
            JellyfinStatus::SessionExpired
        } else if !self.preferences.jellyfin_account_id.is_empty()
            && !self.preferences.jellyfin_signed_out
        {
            JellyfinStatus::Connected
        } else {
            JellyfinStatus::NotConnected
        }
    }

    pub fn jellyfin_connected(&self) -> bool {
        self.jellyfin_status() == JellyfinStatus::Connected
    }

    fn jellyfin_connected_with(&self, mock: bool) -> bool {
        self.jellyfin_status_with(mock) == JellyfinStatus::Connected
    }

    pub fn jellyfin_server_name(&self) -> String {
        self.jellyfin_server_name_with(crate::discovery::home::mock_enabled())
    }

    fn jellyfin_server_name_with(&self, _mock: bool) -> String {
        if !self.preferences.jellyfin_server_name.is_empty() {
            self.preferences.jellyfin_server_name.clone()
        } else if self.jellyfin_connected()
            && let Ok(server) =
                crate::jellyfin::normalize_server_url(&self.preferences.jellyfin_server_url)
        {
            server.host
        } else {
            String::new()
        }
    }

    pub fn jellyfin_server_url(&self) -> String {
        self.jellyfin_server_url_with(crate::discovery::home::mock_enabled())
    }

    fn jellyfin_server_url_with(&self, _mock: bool) -> String {
        self.preferences.jellyfin_server_url.trim().to_owned()
    }

    pub fn jellyfin_account_name(&self) -> String {
        self.jellyfin_account_name_with(crate::discovery::home::mock_enabled())
    }

    pub(crate) fn jellyfin_account_name_with(&self, mock: bool) -> String {
        if !self.jellyfin_connected_with(mock) {
            return String::new();
        }
        self.preferences.jellyfin_account_name.clone()
    }

    pub fn jellyfin_playback_apps(&self) -> Vec<crate::discovery::playback::PlaybackApp> {
        self.jellyfin_playback_apps_with(crate::discovery::home::mock_enabled())
    }

    pub fn jellyfin_playback_apps_with(
        &self,
        mock: bool,
    ) -> Vec<crate::discovery::playback::PlaybackApp> {
        if !self.jellyfin_connected_with(mock) {
            return Vec::new();
        }
        let installed: Vec<String> = self
            .inventory
            .apps
            .iter()
            .map(|app| app.id.clone())
            .collect();
        let context = self.content_launch_context();
        crate::discovery::playback::compatible_jellyfin_apps_with_context(
            &installed, mock, &context,
        )
    }

    /// The saved default, or the first compatible app before one is chosen.
    pub fn jellyfin_playback_app(&self) -> Option<crate::discovery::playback::PlaybackApp> {
        self.jellyfin_playback_app_with(crate::discovery::home::mock_enabled())
    }

    fn jellyfin_playback_app_with(
        &self,
        mock: bool,
    ) -> Option<crate::discovery::playback::PlaybackApp> {
        let apps = self.jellyfin_playback_apps_with(mock);
        if self.preferences.jellyfin_playback_app.is_empty() {
            return apps.first().copied();
        }
        apps.into_iter()
            .find(|app| app.app_id == self.preferences.jellyfin_playback_app)
    }

    pub fn jellyfin_playback_missing(&self) -> bool {
        self.jellyfin_playback_missing_with(crate::discovery::home::mock_enabled())
    }

    pub(crate) fn jellyfin_playback_missing_with(&self, mock: bool) -> bool {
        self.jellyfin_connected_with(mock)
            && !self.preferences.jellyfin_playback_app.is_empty()
            && self
                .jellyfin_playback_apps_with(mock)
                .iter()
                .all(|app| app.app_id != self.preferences.jellyfin_playback_app)
    }

    pub fn jellyfin_setting_targets(&self) -> Vec<Target> {
        if self.jellyfin_connected() {
            let mut targets = vec![Target::JellyfinPlayback];
            targets.extend(
                crate::discovery::home::JellyfinHomeRow::ALL
                    .into_iter()
                    .map(Target::JellyfinHomeRow),
            );
            targets.extend([Target::JellyfinSignOut, Target::JellyfinChangeServer]);
            return targets;
        }
        match self.jellyfin_stage {
            JellyfinAuthStage::Closed
            | JellyfinAuthStage::Server
            | JellyfinAuthStage::Validating => {
                let mut targets = vec![
                    Target::JellyfinServer,
                    Target::JellyfinConnect,
                    Target::JellyfinUsePassword,
                ];
                if !self.jellyfin_discovering {
                    targets.extend(
                        (0..self.jellyfin_discovered.len()).map(Target::JellyfinDiscovered),
                    );
                    targets.push(Target::JellyfinRefreshServers);
                }
                targets
            }
            JellyfinAuthStage::QuickConnectStarting | JellyfinAuthStage::QuickConnect => {
                if self.jellyfin_error.is_some() {
                    vec![Target::JellyfinNewCode, Target::JellyfinUsePassword]
                } else {
                    vec![Target::JellyfinUsePassword]
                }
            }
            JellyfinAuthStage::QuickConnectExpired => {
                vec![Target::JellyfinNewCode, Target::JellyfinUsePassword]
            }
            JellyfinAuthStage::Password | JellyfinAuthStage::PasswordPending => vec![
                Target::JellyfinUsername,
                Target::JellyfinPassword,
                Target::JellyfinSignIn,
            ],
        }
    }

    fn cycle_jellyfin_playback(&mut self) -> Vec<Effect> {
        let apps = self.jellyfin_playback_apps();
        if apps.is_empty() {
            return Vec::new();
        }
        let next = if self.preferences.jellyfin_playback_app.is_empty() {
            0
        } else {
            apps.iter()
                .position(|app| app.app_id == self.preferences.jellyfin_playback_app)
                .map_or(0, |index| (index + 1) % apps.len())
        };
        self.preferences.jellyfin_playback_app = apps[next].app_id.to_owned();
        self.dirty = true;
        vec![Effect::Save]
    }

    fn jellyfin_next_generation(&mut self) -> u64 {
        self.jellyfin_generation = self.jellyfin_generation.saturating_add(1).max(1);
        // A new command supersedes any pending LAN discovery event.
        self.jellyfin_discovering = false;
        // Cancelled worker artwork emits no ArtworkFinished event; reset speculative tracking.
        self.preview_art_requested.clear();
        self.home_backdrop_preview = None;
        self.jellyfin_generation
    }

    fn jellyfin_error_message_key(
        kind: crate::jellyfin::ErrorKind,
        password: bool,
    ) -> &'static str {
        use crate::jellyfin::ErrorKind as E;
        match kind {
            E::InvalidUrl => "jellyfinErrorInvalidUrl",
            E::HttpNotAllowed => "jellyfinErrorHttpRequired",
            E::Unreachable => {
                if password {
                    "jellyfinErrorNetwork"
                } else {
                    "jellyfinErrorUnreachable"
                }
            }
            E::Tls => "jellyfinErrorTls",
            E::Timeout => "jellyfinErrorTimeout",
            E::NotJellyfin => "jellyfinErrorNotJellyfin",
            E::QuickConnectDisabled => "jellyfinQuickConnectDisabled",
            E::QuickConnectExpired => "jellyfinQuickConnectExpired",
            E::Unauthorized | E::Forbidden => {
                if password {
                    "jellyfinErrorInvalidCredentials"
                } else {
                    "jellyfinErrorServer"
                }
            }
            E::Unavailable
            | E::ServerError
            | E::Redirect
            | E::InvalidResponse
            | E::ResponseTooLarge => {
                if password {
                    "jellyfinErrorNetwork"
                } else {
                    "jellyfinErrorServer"
                }
            }
            E::SignoutDeleteFailed => "jellyfinSignOutFailed",
            E::CredentialError => "jellyfinErrorCredential",
            E::Cancelled | E::Stale => "jellyfinErrorCancelled",
            E::CacheError => "jellyfinErrorCache",
        }
    }

    fn jellyfin_clear_transient(&mut self) {
        self.jellyfin_password.clear();
        self.jellyfin_quick_code.clear();
        self.jellyfin_username.clear();
        self.jellyfin_error = None;
        self.jellyfin_consent_next = None;
        self.jellyfin_server = None;
        self.jellyfin_discovering = false;
        self.jellyfin_discovered.clear();
        self.jellyfin_discovery_failed = false;
        if matches!(self.overlay, Some(Overlay::JellyfinHttpConsent)) {
            self.overlay = None;
        }
    }

    /// Cancels any in-flight auth command and returns to server entry.
    fn jellyfin_cancel_to_server(&mut self) -> Vec<Effect> {
        let discovered = std::mem::take(&mut self.jellyfin_discovered);
        let failed = self.jellyfin_discovery_failed;
        let generation = self.jellyfin_next_generation();
        self.jellyfin_pending = None;
        self.jellyfin_clear_transient();
        // Back from Quick Connect/password keeps the already-found list usable.
        self.jellyfin_discovered = discovered;
        self.jellyfin_discovery_failed = failed;
        self.jellyfin_stage = JellyfinAuthStage::Server;
        self.focus = Target::JellyfinConnect;
        self.pointer = false;
        self.pressed = None;
        self.dirty = true;
        vec![Effect::Jellyfin(crate::jellyfin::Command::CancelAuth {
            generation,
        })]
    }

    /// Clears drafts and cancels worker work when leaving the Jellyfin page.
    fn jellyfin_leave(&mut self) -> Vec<Effect> {
        let active = self.jellyfin_stage != JellyfinAuthStage::Closed
            || self.jellyfin_pending.is_some()
            || self.jellyfin_discovering
            || !self.jellyfin_quick_code.is_empty()
            || !self.jellyfin_password.is_empty()
            || matches!(self.overlay, Some(Overlay::JellyfinHttpConsent));
        let had_server = !self.jellyfin_server_input.is_empty() || self.jellyfin_server.is_some();
        self.jellyfin_pending = None;
        self.jellyfin_clear_transient();
        self.jellyfin_stage = JellyfinAuthStage::Closed;
        self.jellyfin_server_input.clear();
        self.jellyfin_web_restore = None;
        if active {
            let generation = self.jellyfin_next_generation();
            self.dirty = true;
            return vec![Effect::Jellyfin(crate::jellyfin::Command::CancelAuth {
                generation,
            })];
        }
        if had_server {
            self.dirty = true;
        }
        vec![]
    }

    fn jellyfin_prepare_entry(&mut self) -> Vec<Effect> {
        if self.jellyfin_connected() {
            self.jellyfin_stage = JellyfinAuthStage::Closed;
            self.jellyfin_clear_transient();
            self.jellyfin_pending = None;
            self.focus = Target::JellyfinPlayback;
            return vec![];
        }
        if self.jellyfin_stage == JellyfinAuthStage::Closed {
            self.jellyfin_stage = JellyfinAuthStage::Server;
        }
        if self.jellyfin_server_input.is_empty() {
            self.jellyfin_server_input = self.preferences.jellyfin_server_url.clone();
        }
        self.focus = match self.jellyfin_stage {
            JellyfinAuthStage::QuickConnectStarting | JellyfinAuthStage::QuickConnect => {
                Target::JellyfinUsePassword
            }
            JellyfinAuthStage::QuickConnectExpired => Target::JellyfinNewCode,
            JellyfinAuthStage::Password | JellyfinAuthStage::PasswordPending => {
                Target::JellyfinUsername
            }
            _ => Target::JellyfinConnect,
        };
        self.dirty = true;
        if matches!(
            self.jellyfin_stage,
            JellyfinAuthStage::Server | JellyfinAuthStage::Validating
        ) {
            return self.jellyfin_start_discovery();
        }
        vec![]
    }

    pub(crate) fn jellyfin_start_discovery(&mut self) -> Vec<Effect> {
        if self.jellyfin_discovering {
            return Vec::new();
        }
        let generation = self.jellyfin_next_generation();
        self.jellyfin_discovered.clear();
        self.jellyfin_discovering = true;
        self.jellyfin_discovery_failed = false;
        if matches!(
            self.focus,
            Target::JellyfinDiscovered(_) | Target::JellyfinRefreshServers
        ) {
            self.focus = Target::JellyfinConnect;
            self.pointer = false;
            self.scroll = 0.;
        }
        self.dirty = true;
        vec![Effect::Jellyfin(
            crate::jellyfin::Command::DiscoverServers {
                generation,
                saved_url: self.preferences.jellyfin_server_url.clone(),
            },
        )]
    }

    /// Startup restore request; generation 1 owns the credential read.
    pub fn jellyfin_startup_restore(&mut self) -> Vec<Effect> {
        let generation = self.jellyfin_next_generation();
        self.jellyfin_pending = Some(JellyfinPending::Restore);
        let mut effects = vec![Effect::Jellyfin(crate::jellyfin::Command::RestoreSession {
            generation,
        })];
        if self.preferences.jellyfin_cache_stale {
            // Retry clearing a cache whose revocation marker may not have been
            // written; the same generation keeps startup events ordered.
            effects.push(Effect::Jellyfin(crate::jellyfin::Command::ClearCache {
                generation,
            }));
        }
        effects
    }

    /// Ignore stale worker generations and apply only the active operation.
    pub fn jellyfin_event(&mut self, event: crate::jellyfin::Event) -> Vec<Effect> {
        use crate::jellyfin::{ErrorKind, Event};
        let generation = match &event {
            Event::ServerValidated { generation, .. }
            | Event::QuickConnectStarted { generation, .. }
            | Event::QuickConnectExpired { generation }
            | Event::QuickConnectFailed { generation, .. }
            | Event::PasswordFailed { generation, .. }
            | Event::AuthCancelled { generation }
            | Event::Connected { generation, .. }
            | Event::SessionRestored { generation, .. }
            | Event::SignedOut { generation, .. }
            | Event::SignOutFailed { generation, .. }
            | Event::SessionExpired { generation, .. }
            | Event::CacheSaved { generation, .. }
            | Event::CacheLoaded { generation, .. }
            | Event::CacheCleared { generation, .. }
            | Event::ServersDiscovered { generation, .. }
            | Event::LibraryLoaded { generation, .. }
            | Event::RowLoaded { generation, .. }
            | Event::RowFailed { generation, .. }
            | Event::ArtworkReady { generation, .. }
            | Event::ArtworkFailed { generation, .. }
            | Event::ArtworkEvicted { generation, .. }
            | Event::LibraryFailed { generation, .. } => *generation,
        };
        if generation != self.jellyfin_generation {
            return vec![];
        }
        self.dirty = true;
        match event {
            Event::ServerValidated { result, .. } => {
                let Some(JellyfinPending::Validate(after)) = self.jellyfin_pending.take() else {
                    return vec![];
                };
                match result {
                    Ok(info) => {
                        self.jellyfin_server = Some(info.clone());
                        self.jellyfin_error = None;
                        match after {
                            JellyfinAfterValidate::Password => {
                                self.jellyfin_stage = JellyfinAuthStage::Password;
                                self.jellyfin_password.clear();
                                self.focus = Target::JellyfinUsername;
                                vec![]
                            }
                            JellyfinAfterValidate::QuickConnect => {
                                if info.needs_http_consent {
                                    self.jellyfin_stage = JellyfinAuthStage::Server;
                                    self.jellyfin_consent_next =
                                        Some(JellyfinAfterValidate::QuickConnect);
                                    self.overlay = Some(Overlay::JellyfinHttpConsent);
                                    self.focus = Target::CancelDelete;
                                    self.pressed = None;
                                    self.pointer = false;
                                    self.panel_started =
                                        (!self.preferences.reduced_motion).then(Instant::now);
                                    vec![]
                                } else {
                                    self.jellyfin_start_quick_connect(false)
                                }
                            }
                        }
                    }
                    Err(error) => {
                        self.jellyfin_stage = JellyfinAuthStage::Server;
                        self.jellyfin_error =
                            Some(Self::jellyfin_error_message_key(error.kind(), false));
                        self.focus = Target::JellyfinConnect;
                        vec![]
                    }
                }
            }
            Event::QuickConnectStarted { code, .. } => {
                if self.jellyfin_pending != Some(JellyfinPending::QuickConnect) {
                    return vec![];
                }
                self.jellyfin_quick_code = code;
                self.jellyfin_error = None;
                self.jellyfin_stage = JellyfinAuthStage::QuickConnect;
                self.focus = Target::JellyfinUsePassword;
                vec![]
            }
            Event::QuickConnectExpired { .. } => {
                if self.jellyfin_pending != Some(JellyfinPending::QuickConnect) {
                    return vec![];
                }
                self.jellyfin_pending = None;
                self.jellyfin_quick_code.clear();
                self.jellyfin_error = None;
                self.jellyfin_stage = JellyfinAuthStage::QuickConnectExpired;
                self.focus = Target::JellyfinNewCode;
                vec![]
            }
            Event::QuickConnectFailed { error, .. } => {
                if self.jellyfin_pending != Some(JellyfinPending::QuickConnect) {
                    return vec![];
                }
                self.jellyfin_pending = None;
                self.jellyfin_quick_code.clear();
                self.jellyfin_error = Some(Self::jellyfin_error_message_key(error.kind(), false));
                self.jellyfin_stage = JellyfinAuthStage::QuickConnect;
                self.focus = if error.kind() == ErrorKind::QuickConnectDisabled {
                    Target::JellyfinUsePassword
                } else {
                    Target::JellyfinNewCode
                };
                vec![]
            }
            Event::PasswordFailed { error, .. } => {
                if self.jellyfin_pending != Some(JellyfinPending::Password) {
                    return vec![];
                }
                self.jellyfin_pending = None;
                self.jellyfin_password.clear();
                self.jellyfin_error = Some(Self::jellyfin_error_message_key(error.kind(), true));
                self.jellyfin_stage = JellyfinAuthStage::Password;
                self.focus = Target::JellyfinPassword;
                vec![]
            }
            Event::AuthCancelled { .. } => vec![],
            Event::Connected { session, .. } => {
                let server = self.jellyfin_server.clone();
                let server_url = server.as_ref().map_or_else(
                    || session.server_url.clone(),
                    |info| info.server_url.clone(),
                );
                let server_name = server.as_ref().map_or_else(
                    || self.preferences.jellyfin_server_name.clone(),
                    |info| info.server_name.clone(),
                );
                self.preferences.jellyfin_server_url = server_url;
                self.preferences.jellyfin_server_name = server_name;
                self.preferences.jellyfin_server_id = session.server_id.trim().to_owned();
                self.preferences.jellyfin_account_id = session.account_id;
                self.preferences.jellyfin_account_name = session.account_name;
                self.preferences.jellyfin_signed_out = false;
                self.preferences.jellyfin_session_expired = false;
                self.preferences.jellyfin_credential_delete_failed = false;
                self.preferences.jellyfin_cache_stale = false;
                self.jellyfin_session_expired = false;
                if self.jellyfin_error == Some("jellyfinErrorCache") {
                    self.jellyfin_error = None;
                }
                self.jellyfin_pending = None;
                self.jellyfin_clear_transient();
                self.jellyfin_stage = JellyfinAuthStage::Closed;
                if self.subpage == Some(Subpage::Jellyfin) {
                    self.focus = Target::JellyfinPlayback;
                }
                self.pointer = false;
                self.pressed = None;
                self.clear_content_library();
                let mut effects = vec![Effect::Save];
                effects.extend(self.content_library_refresh(true));
                effects
            }
            Event::SessionRestored { result, .. } => {
                if self.jellyfin_pending != Some(JellyfinPending::Restore) {
                    return vec![];
                }
                self.jellyfin_pending = None;
                let expired_gate =
                    self.preferences.jellyfin_session_expired || self.jellyfin_session_expired;
                match result {
                    Ok(Some(restored)) if !expired_gate => {
                        let server_id = restored.server_id.trim().to_owned();
                        let changed = self.preferences.jellyfin_server_url != restored.server_url
                            || self.preferences.jellyfin_server_id != server_id
                            || self.preferences.jellyfin_account_id != restored.account_id
                            || self.preferences.jellyfin_signed_out
                            || self.preferences.jellyfin_session_expired
                            || self.preferences.jellyfin_credential_delete_failed;
                        if self.preferences.jellyfin_account_id != restored.account_id {
                            self.preferences.jellyfin_account_name.clear();
                        }
                        self.preferences.jellyfin_server_url = restored.server_url;
                        self.preferences.jellyfin_server_id = server_id;
                        self.preferences.jellyfin_account_id = restored.account_id;
                        self.preferences.jellyfin_signed_out = false;
                        self.preferences.jellyfin_session_expired = false;
                        self.preferences.jellyfin_credential_delete_failed = false;
                        self.jellyfin_session_expired = false;
                        if self.jellyfin_error == Some("jellyfinErrorCredential") {
                            self.jellyfin_error = None;
                        }
                        self.clear_content_library();
                        let mut effects = Vec::new();
                        if changed {
                            effects.push(Effect::Save);
                        }
                        effects.extend(self.content_library_refresh(true));
                        effects
                    }
                    Ok(Some(restored)) => {
                        // A persisted expired gate must never reconnect with a
                        // rejected token left on disk after a failed delete.
                        let mut changed = false;
                        if !self.preferences.jellyfin_account_id.is_empty()
                            || !self.preferences.jellyfin_account_name.is_empty()
                            || !self.preferences.jellyfin_server_id.is_empty()
                        {
                            self.preferences.jellyfin_account_id.clear();
                            self.preferences.jellyfin_account_name.clear();
                            self.preferences.jellyfin_server_id.clear();
                            changed = true;
                        }
                        if self.preferences.jellyfin_signed_out {
                            self.preferences.jellyfin_signed_out = false;
                            changed = true;
                        }
                        if !self.preferences.jellyfin_session_expired
                            || !self.jellyfin_session_expired
                        {
                            self.preferences.jellyfin_session_expired = true;
                            self.jellyfin_session_expired = true;
                            changed = true;
                        }
                        if self.preferences.jellyfin_server_url.is_empty()
                            && !restored.server_url.is_empty()
                        {
                            self.preferences.jellyfin_server_url = restored.server_url;
                            changed = true;
                        }
                        let mut effects = Vec::new();
                        if changed {
                            effects.push(Effect::Save);
                        }
                        let prior_error = self.jellyfin_error;
                        let delete_failed = self.preferences.jellyfin_credential_delete_failed;
                        effects.extend(self.jellyfin_token_rejected());
                        self.jellyfin_error =
                            prior_error.or(delete_failed.then_some("jellyfinErrorCredential"));
                        effects
                    }
                    Ok(None) => {
                        let mut changed = false;
                        if !self.preferences.jellyfin_account_id.is_empty()
                            || !self.preferences.jellyfin_account_name.is_empty()
                            || !self.preferences.jellyfin_server_id.is_empty()
                        {
                            self.preferences.jellyfin_account_id.clear();
                            self.preferences.jellyfin_account_name.clear();
                            self.preferences.jellyfin_server_id.clear();
                            changed = true;
                        }
                        if expired_gate {
                            if !self.preferences.jellyfin_session_expired
                                || !self.jellyfin_session_expired
                            {
                                self.preferences.jellyfin_session_expired = true;
                                self.jellyfin_session_expired = true;
                                changed = true;
                            }
                            if self.preferences.jellyfin_signed_out {
                                self.preferences.jellyfin_signed_out = false;
                                changed = true;
                            }
                            if self.preferences.jellyfin_credential_delete_failed {
                                // The credentials file is absent, so deletion succeeded.
                                self.preferences.jellyfin_credential_delete_failed = false;
                                changed = true;
                                if self.jellyfin_error == Some("jellyfinErrorCredential") {
                                    self.jellyfin_error = None;
                                }
                            }
                        } else if changed && !self.preferences.jellyfin_signed_out {
                            self.preferences.jellyfin_signed_out = true;
                        }
                        if changed { vec![Effect::Save] } else { vec![] }
                    }
                    Err(error) => {
                        let mut changed = false;
                        if !self.preferences.jellyfin_account_id.is_empty()
                            || !self.preferences.jellyfin_account_name.is_empty()
                            || !self.preferences.jellyfin_server_id.is_empty()
                        {
                            self.preferences.jellyfin_account_id.clear();
                            self.preferences.jellyfin_account_name.clear();
                            self.preferences.jellyfin_server_id.clear();
                            changed = true;
                        }
                        if expired_gate {
                            if !self.preferences.jellyfin_session_expired
                                || !self.jellyfin_session_expired
                            {
                                self.preferences.jellyfin_session_expired = true;
                                self.jellyfin_session_expired = true;
                                changed = true;
                            }
                            if !self.preferences.jellyfin_credential_delete_failed {
                                self.preferences.jellyfin_credential_delete_failed = true;
                                changed = true;
                            }
                            let error_key = Self::jellyfin_error_message_key(error.kind(), false);
                            let mut effects = Vec::new();
                            if changed {
                                effects.push(Effect::Save);
                            }
                            effects.extend(self.jellyfin_token_rejected());
                            self.jellyfin_error = Some(error_key);
                            effects
                        } else {
                            if !self.preferences.jellyfin_signed_out {
                                self.preferences.jellyfin_signed_out = true;
                                changed = true;
                            }
                            self.jellyfin_error =
                                Some(Self::jellyfin_error_message_key(error.kind(), false));
                            if changed { vec![Effect::Save] } else { vec![] }
                        }
                    }
                }
            }
            Event::SignedOut { cache_stale, .. } => {
                let Some(JellyfinPending::SignOut(mode)) = self.jellyfin_pending.take() else {
                    return vec![];
                };
                self.preferences.jellyfin_signed_out = true;
                self.preferences.jellyfin_account_name.clear();
                self.preferences.jellyfin_account_id.clear();
                self.preferences.jellyfin_server_id.clear();
                self.preferences.jellyfin_session_expired = false;
                self.preferences.jellyfin_credential_delete_failed = false;
                self.preferences.jellyfin_cache_stale = cache_stale;
                self.jellyfin_session_expired = false;
                let was_content_detail = matches!(self.overlay, Some(Overlay::ContentDetails));
                self.clear_content_library();
                self.jellyfin_clear_transient();
                if cache_stale {
                    self.jellyfin_error = Some("jellyfinErrorCache");
                } else if self.jellyfin_error == Some("jellyfinErrorCache") {
                    self.jellyfin_error = None;
                }
                self.jellyfin_stage = JellyfinAuthStage::Server;
                self.jellyfin_server_input = self.preferences.jellyfin_server_url.clone();
                self.discovery.selected_item = None;
                if matches!(
                    self.overlay,
                    Some(
                        Overlay::Discover
                            | Overlay::ContentDetails
                            | Overlay::JellyfinSignOut
                            | Overlay::JellyfinChangeServer
                            | Overlay::JellyfinHttpConsent
                    )
                ) {
                    self.overlay = None;
                }
                if was_content_detail
                    || matches!(self.focus, Target::ContentApp(_) | Target::ContentClose)
                {
                    self.focus = if self.page == Page::Settings {
                        Target::ContentJellyfin
                    } else {
                        self.first_content()
                    };
                }
                self.pressed = None;
                self.panel_started = None;
                match mode {
                    JellyfinSignOutMode::ChangeServer => {
                        self.focus = Target::JellyfinServer;
                    }
                    JellyfinSignOutMode::SignOut => {
                        if self.page == Page::Settings && self.subpage == Some(Subpage::Jellyfin) {
                            self.focus = Target::JellyfinConnect;
                        } else {
                            self.jellyfin_stage = JellyfinAuthStage::Closed;
                            self.jellyfin_server_input.clear();
                        }
                    }
                    JellyfinSignOutMode::Web => {
                        let (previous, stale, dialog_open) = self
                            .jellyfin_web_restore
                            .take()
                            .unwrap_or_else(|| (self.focus.clone(), false, false));
                        self.jellyfin_stage = JellyfinAuthStage::Closed;
                        self.jellyfin_server_input.clear();
                        if self.page == Page::Settings && self.subpage == Some(Subpage::Jellyfin) {
                            self.jellyfin_stage = JellyfinAuthStage::Server;
                            self.jellyfin_server_input =
                                self.preferences.jellyfin_server_url.clone();
                            self.focus = if stale {
                                Target::JellyfinConnect
                            } else if !(dialog_open
                                || matches!(
                                    previous,
                                    Target::JellyfinPlayback
                                        | Target::JellyfinHomeRow(_)
                                        | Target::JellyfinSignOut
                                        | Target::JellyfinChangeServer
                                        | Target::ContentApp(_)
                                        | Target::ContentClose
                                ))
                            {
                                previous
                            } else {
                                Target::JellyfinConnect
                            };
                        } else if stale {
                            self.focus = if self.page == Page::Settings {
                                Target::ContentJellyfin
                            } else {
                                self.first_content()
                            };
                            self.reconcile_focus();
                        } else {
                            self.focus = previous;
                            self.reconcile_focus();
                        }
                    }
                }
                let mut effects = vec![Effect::Save];
                if cache_stale {
                    effects.push(Effect::Jellyfin(crate::jellyfin::Command::ClearCache {
                        generation,
                    }));
                }
                effects
            }
            Event::SignOutFailed { error, .. } => {
                let Some(JellyfinPending::SignOut(mode)) = self.jellyfin_pending.take() else {
                    return vec![];
                };
                self.jellyfin_error = Some(Self::jellyfin_error_message_key(error.kind(), false));
                if mode == JellyfinSignOutMode::Web {
                    self.jellyfin_web_restore = None;
                    let notice = self.preferences.language.t("jellyfinSignOutFailed");
                    self.notify(notice);
                    return vec![];
                }
                if self.subpage == Some(Subpage::Jellyfin) {
                    self.focus = Target::ConfirmDelete;
                }
                self.dirty = true;
                vec![]
            }
            Event::SessionExpired {
                credential_delete_failed,
                cache_stale,
                ..
            } => {
                self.jellyfin_session_expired = true;
                self.preferences.jellyfin_account_id.clear();
                self.preferences.jellyfin_account_name.clear();
                self.preferences.jellyfin_server_id.clear();
                if !self.preferences.jellyfin_session_expired {
                    self.preferences.jellyfin_session_expired = true;
                }
                if self.preferences.jellyfin_signed_out {
                    self.preferences.jellyfin_signed_out = false;
                }
                if self.preferences.jellyfin_credential_delete_failed != credential_delete_failed {
                    self.preferences.jellyfin_credential_delete_failed = credential_delete_failed;
                }
                if self.preferences.jellyfin_cache_stale != cache_stale {
                    self.preferences.jellyfin_cache_stale = cache_stale;
                }
                let was_content_detail = matches!(self.overlay, Some(Overlay::ContentDetails));
                self.jellyfin_pending = None;
                self.clear_content_library();
                self.jellyfin_clear_transient();
                self.jellyfin_error = if credential_delete_failed {
                    Some("jellyfinErrorCredential")
                } else if cache_stale {
                    Some("jellyfinErrorCache")
                } else {
                    None
                };
                self.jellyfin_stage = if self.subpage == Some(Subpage::Jellyfin) {
                    JellyfinAuthStage::Server
                } else {
                    JellyfinAuthStage::Closed
                };
                self.jellyfin_server_input = self.preferences.jellyfin_server_url.clone();
                self.discovery.selected_item = None;
                if matches!(
                    self.overlay,
                    Some(
                        Overlay::Discover
                            | Overlay::ContentDetails
                            | Overlay::JellyfinSignOut
                            | Overlay::JellyfinChangeServer
                            | Overlay::JellyfinHttpConsent
                    )
                ) {
                    self.overlay = None;
                }
                if was_content_detail
                    || matches!(self.focus, Target::ContentApp(_) | Target::ContentClose)
                {
                    self.focus = if self.page == Page::Settings {
                        Target::ContentJellyfin
                    } else {
                        self.first_content()
                    };
                }
                if self.page == Page::Settings && self.subpage == Some(Subpage::Jellyfin) {
                    self.focus = Target::JellyfinConnect;
                } else if matches!(self.page, Page::Home | Page::Apps) {
                    self.reconcile_focus();
                }
                self.pressed = None;
                self.panel_started = None;
                vec![Effect::Save]
            }
            Event::LibraryLoaded { rows, .. } => {
                if !self.content_library_active || !self.jellyfin_connected() {
                    return vec![];
                }
                let enabled = self.content_enabled_rows();
                for library_row in rows {
                    let index = library_row.row.index();
                    if !enabled[index] {
                        continue;
                    }
                    self.content_row_items[index] = library_row.items;
                    self.content_row_totals[index] = None;
                    self.content_row_next_offset[index] = None;
                    self.content_row_errors[index] = None;
                    self.content_row_loading[index] = false;
                    self.home_row_starts[index] = self.home_row_starts[index].min(
                        self.content_row_items[index]
                            .len()
                            .saturating_sub(crate::discovery::VISIBLE_CARDS),
                    );
                }
                self.reconcile_focus();
                vec![]
            }
            Event::RowLoaded {
                row,
                items,
                total,
                next_offset,
                append,
                ..
            } => {
                let index = row.index();
                if !self.content_library_active
                    || !self.jellyfin_connected()
                    || !self.content_enabled_rows()[index]
                {
                    return vec![];
                }
                if append {
                    for item in items {
                        if !self.content_row_items[index]
                            .iter()
                            .any(|existing| existing.id == item.id)
                        {
                            self.content_row_items[index].push(item);
                        }
                    }
                } else {
                    self.content_row_items[index] = items;
                }
                self.content_row_totals[index] = total;
                self.content_row_next_offset[index] = next_offset;
                self.content_row_errors[index] = None;
                self.content_row_loading[index] = false;
                self.home_row_starts[index] = self.home_row_starts[index].min(
                    self.content_row_items[index]
                        .len()
                        .saturating_sub(crate::discovery::VISIBLE_CARDS),
                );
                if self.focus == Target::HomeRowRetry(index)
                    && let Some(item) = self.content_row_items[index].first()
                {
                    self.focus = Target::HomeRowItem(index, item.id.clone());
                    self.pointer = false;
                }
                self.reconcile_focus();
                vec![]
            }
            Event::RowFailed {
                row,
                error: _,
                append,
                ..
            } => {
                let index = row.index();
                self.content_row_loading[index] = false;
                if !self.content_library_active
                    || !self.jellyfin_connected()
                    || !self.content_enabled_rows()[index]
                {
                    return vec![];
                }
                if !self.content_row_items[index].is_empty() {
                    if append || self.content_row_errors[index].is_some() {
                        let notice = self.preferences.language.format("contentRowError", &[]);
                        self.notify(notice);
                    }
                    self.content_row_errors[index] = None;
                } else {
                    self.content_row_errors[index] = Some("contentRowError");
                }
                self.reconcile_focus();
                vec![]
            }
            Event::ArtworkReady {
                item_id,
                kind,
                path,
                ..
            } => {
                if !self.jellyfin_connected() {
                    return vec![];
                }
                match kind {
                    crate::jellyfin::ArtworkKind::Primary => {
                        self.content_primary_art.insert(item_id.clone(), path);
                    }
                    crate::jellyfin::ArtworkKind::Backdrop => {
                        self.content_backdrop_art.insert(item_id.clone(), path);
                        self.preview_art_requested.remove(&item_id);
                        if let Some(preview) = &mut self.home_backdrop_preview
                            && preview.source_id == item_id
                        {
                            preview.state = HomeBackdropPreviewState::Ready;
                        }
                    }
                    crate::jellyfin::ArtworkKind::Thumb => {
                        self.content_thumb_art.insert(item_id.clone(), path);
                    }
                }
                self.content_art_requested
                    .remove(&artwork_request_key(&item_id, kind));
                vec![]
            }
            Event::ArtworkFailed { item_id, kind, .. } => {
                self.content_art_requested
                    .remove(&artwork_request_key(&item_id, kind));
                if matches!(kind, crate::jellyfin::ArtworkKind::Backdrop) {
                    self.preview_art_requested.remove(&item_id);
                    if let Some(preview) = &mut self.home_backdrop_preview
                        && preview.source_id == item_id
                    {
                        preview.state = HomeBackdropPreviewState::Failed;
                    }
                }
                vec![]
            }
            Event::ArtworkEvicted { paths, .. } => {
                let evicted: std::collections::BTreeSet<&str> =
                    paths.iter().map(String::as_str).collect();
                let evicted_backdrops: Vec<String> = self
                    .content_backdrop_art
                    .iter()
                    .filter(|(_, path)| evicted.contains(path.as_str()))
                    .map(|(item_id, _)| item_id.clone())
                    .collect();
                self.content_primary_art
                    .retain(|_, path| !evicted.contains(path.as_str()));
                self.content_backdrop_art
                    .retain(|_, path| !evicted.contains(path.as_str()));
                self.content_thumb_art
                    .retain(|_, path| !evicted.contains(path.as_str()));
                let layer_evicted = |layer: &HomeBackgroundLayer| match layer {
                    HomeBackgroundLayer::Backdrop(path) => evicted.contains(path.as_str()),
                    HomeBackgroundLayer::Wallpaper(_) => false,
                };
                let wallpaper = HomeBackgroundLayer::Wallpaper(self.preferences.background.clone());
                if let Some(transition) = &mut self.home_background_transition {
                    if layer_evicted(&transition.to) {
                        self.home_background_transition = None;
                        self.home_background = Some(wallpaper);
                    } else {
                        transition.base.retain(|(layer, _)| !layer_evicted(layer));
                        if !transition
                            .base
                            .first()
                            .is_some_and(|(_, alpha)| *alpha >= 1.)
                        {
                            // Never leave only translucent frozen layers over clear colour.
                            transition.base = vec![(wallpaper.clone(), 1.)];
                        }
                        transition.from = transition
                            .base
                            .first()
                            .map(|(layer, _)| layer.clone())
                            .unwrap_or_else(|| wallpaper.clone());
                        if self.home_background.as_ref().is_some_and(layer_evicted) {
                            self.home_background = Some(wallpaper.clone());
                        }
                    }
                } else if self.home_background.as_ref().is_some_and(layer_evicted) {
                    self.home_background = Some(wallpaper);
                }
                for item_id in evicted_backdrops {
                    self.preview_art_requested.remove(&item_id);
                    if let Some(preview) = &mut self.home_backdrop_preview
                        && preview.source_id == item_id
                    {
                        preview.state = HomeBackdropPreviewState::Waiting;
                        preview.since = Instant::now();
                    }
                }
                vec![]
            }
            Event::LibraryFailed { .. } => {
                self.content_art_requested.clear();
                self.preview_art_requested.clear();
                self.home_backdrop_preview = None;
                for index in 0..3 {
                    self.content_row_loading[index] = false;
                    if self.content_enabled_rows()[index]
                        && (self.content_row_items[index].is_empty()
                            || self.content_row_errors[index].is_some())
                    {
                        self.content_row_errors[index] = Some("contentRowError");
                    }
                }
                vec![]
            }
            Event::ServersDiscovered { result, .. } => {
                self.jellyfin_discovering = false;
                match result {
                    Ok(servers) => {
                        self.jellyfin_discovered = servers;
                        self.jellyfin_discovery_failed = false;
                    }
                    Err(_) => {
                        self.jellyfin_discovered.clear();
                        self.jellyfin_discovery_failed = true;
                        if matches!(self.focus, Target::JellyfinDiscovered(_)) {
                            self.focus = Target::JellyfinConnect;
                            self.pointer = false;
                            self.scroll = 0.;
                        }
                    }
                }
                if let Target::JellyfinDiscovered(index) = self.focus
                    && index >= self.jellyfin_discovered.len()
                {
                    self.focus = Target::JellyfinConnect;
                    self.pointer = false;
                    self.scroll = 0.;
                }
                vec![]
            }
            Event::CacheSaved { .. } | Event::CacheLoaded { .. } => vec![],
            Event::CacheCleared { result, .. } => {
                let mut changed = false;
                match result {
                    Ok(()) => {
                        if self.preferences.jellyfin_cache_stale {
                            self.preferences.jellyfin_cache_stale = false;
                            changed = true;
                        }
                        if self.jellyfin_error == Some("jellyfinErrorCache") {
                            self.jellyfin_error = None;
                            changed = true;
                        }
                    }
                    Err(_) => {
                        if !self.preferences.jellyfin_cache_stale {
                            self.preferences.jellyfin_cache_stale = true;
                            changed = true;
                        }
                        self.jellyfin_error = Some("jellyfinErrorCache");
                        self.dirty = true;
                    }
                }
                if changed { vec![Effect::Save] } else { vec![] }
            }
        }
    }

    /// A token rejected by the provider worker expires the session and deletes
    /// credentials/cache under a fresh generation. Phase 7 has no periodic
    /// authenticated check (e.g. `/Users/Me`); live token validation is deferred
    /// to the Phase 8 catalog integration, while this hook and startup restore
    /// gate rejected/expired sessions.
    pub fn jellyfin_token_rejected(&mut self) -> Vec<Effect> {
        let generation = self.jellyfin_next_generation();
        self.jellyfin_pending = Some(JellyfinPending::TokenRejected);
        self.jellyfin_clear_transient();
        self.jellyfin_stage = JellyfinAuthStage::Closed;
        self.dirty = true;
        let mut effects = vec![Effect::Jellyfin(crate::jellyfin::Command::TokenRejected {
            generation,
        })];
        if self.preferences.jellyfin_cache_stale {
            // Retry the stale-cache clear under the same rejected-session
            // generation so its result is not dropped as stale.
            effects.push(Effect::Jellyfin(crate::jellyfin::Command::ClearCache {
                generation,
            }));
        }
        effects
    }

    fn jellyfin_start_validate(&mut self, after: JellyfinAfterValidate) -> Vec<Effect> {
        let generation = self.jellyfin_next_generation();
        self.jellyfin_pending = Some(JellyfinPending::Validate(after));
        self.jellyfin_error = None;
        self.jellyfin_server = None;
        self.jellyfin_password.clear();
        self.jellyfin_quick_code.clear();
        self.jellyfin_stage = JellyfinAuthStage::Validating;
        self.focus = Target::JellyfinConnect;
        self.dirty = true;
        vec![Effect::Jellyfin(crate::jellyfin::Command::ValidateServer {
            generation,
            url: self.jellyfin_server_input.trim().to_owned(),
        })]
    }

    fn jellyfin_start_quick_connect(&mut self, allow_http: bool) -> Vec<Effect> {
        let Some(server) = self.jellyfin_server.clone() else {
            self.jellyfin_stage = JellyfinAuthStage::Server;
            self.jellyfin_error = Some("jellyfinErrorInvalidUrl");
            return vec![];
        };
        if server.needs_http_consent && !allow_http {
            self.jellyfin_consent_next = Some(JellyfinAfterValidate::QuickConnect);
            self.overlay = Some(Overlay::JellyfinHttpConsent);
            self.focus = Target::CancelDelete;
            self.pressed = None;
            self.pointer = false;
            self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            self.dirty = true;
            return vec![];
        }
        let generation = self.jellyfin_next_generation();
        self.jellyfin_pending = Some(JellyfinPending::QuickConnect);
        self.jellyfin_error = None;
        self.jellyfin_quick_code.clear();
        self.jellyfin_password.clear();
        self.jellyfin_stage = JellyfinAuthStage::QuickConnectStarting;
        self.focus = Target::JellyfinUsePassword;
        self.dirty = true;
        vec![Effect::Jellyfin(
            crate::jellyfin::Command::BeginQuickConnect {
                generation,
                url: server.server_url,
                allow_http,
            },
        )]
    }

    fn jellyfin_start_password_auth(&mut self, allow_http: bool) -> Vec<Effect> {
        if self.jellyfin_stage == JellyfinAuthStage::PasswordPending
            || matches!(self.jellyfin_pending, Some(JellyfinPending::Password))
        {
            return vec![];
        }
        let Some(server) = self.jellyfin_server.clone() else {
            self.jellyfin_stage = JellyfinAuthStage::Server;
            self.jellyfin_error = Some("jellyfinErrorInvalidUrl");
            return vec![];
        };
        let username = self.jellyfin_username.trim().to_owned();
        if username.is_empty() {
            self.jellyfin_stage = JellyfinAuthStage::Password;
            self.jellyfin_error = Some("jellyfinErrorUsernameRequired");
            self.focus = Target::JellyfinUsername;
            self.dirty = true;
            return vec![];
        }
        if self.jellyfin_password.is_empty() {
            self.jellyfin_stage = JellyfinAuthStage::Password;
            self.jellyfin_error = Some("jellyfinErrorPasswordRequired");
            self.focus = Target::JellyfinPassword;
            self.dirty = true;
            return vec![];
        }
        if server.needs_http_consent && !allow_http {
            self.jellyfin_consent_next = Some(JellyfinAfterValidate::Password);
            self.overlay = Some(Overlay::JellyfinHttpConsent);
            self.focus = Target::CancelDelete;
            self.pressed = None;
            self.pointer = false;
            self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            self.dirty = true;
            return vec![];
        }
        let generation = self.jellyfin_next_generation();
        let password = std::mem::take(&mut self.jellyfin_password);
        self.jellyfin_pending = Some(JellyfinPending::Password);
        self.jellyfin_error = None;
        self.jellyfin_quick_code.clear();
        self.jellyfin_stage = JellyfinAuthStage::PasswordPending;
        self.focus = Target::JellyfinSignIn;
        self.dirty = true;
        vec![Effect::Jellyfin(
            crate::jellyfin::Command::AuthenticatePassword {
                generation,
                url: server.server_url,
                allow_http,
                username,
                password,
            },
        )]
    }

    fn jellyfin_cancel_http_consent(&mut self) -> Vec<Effect> {
        let generation = self.jellyfin_next_generation();
        let next = self.jellyfin_consent_next.take();
        self.overlay = None;
        self.panel_started = None;
        self.pressed = None;
        self.pointer = false;
        self.jellyfin_pending = None;
        self.jellyfin_error = None;
        self.jellyfin_quick_code.clear();
        if next == Some(JellyfinAfterValidate::Password) {
            self.jellyfin_password.clear();
            self.jellyfin_stage = JellyfinAuthStage::Password;
            self.focus = Target::JellyfinPassword;
        } else {
            match self.jellyfin_stage {
                JellyfinAuthStage::QuickConnectExpired => {
                    self.focus = Target::JellyfinNewCode;
                }
                JellyfinAuthStage::QuickConnect | JellyfinAuthStage::QuickConnectStarting => {
                    self.jellyfin_stage = JellyfinAuthStage::Server;
                    self.focus = Target::JellyfinConnect;
                }
                _ => {
                    self.jellyfin_stage = JellyfinAuthStage::Server;
                    self.focus = Target::JellyfinConnect;
                }
            }
        }
        self.dirty = true;
        vec![Effect::Jellyfin(crate::jellyfin::Command::CancelAuth {
            generation,
        })]
    }

    fn jellyfin_connect(&mut self) -> Vec<Effect> {
        if self.jellyfin_connected() {
            return vec![];
        }
        if matches!(
            self.jellyfin_pending,
            Some(JellyfinPending::Validate(_))
                | Some(JellyfinPending::QuickConnect)
                | Some(JellyfinPending::Password)
        ) {
            return vec![];
        }
        if self.jellyfin_stage == JellyfinAuthStage::QuickConnectExpired {
            return self.jellyfin_request_new_code();
        }
        self.jellyfin_stage = JellyfinAuthStage::Server;
        self.jellyfin_start_validate(JellyfinAfterValidate::QuickConnect)
    }

    fn jellyfin_request_new_code(&mut self) -> Vec<Effect> {
        if self.jellyfin_server.is_none() {
            if let Ok(server) = crate::jellyfin::normalize_server_url(&self.jellyfin_server_input) {
                if self.jellyfin_server_input.trim().is_empty() {
                    self.jellyfin_stage = JellyfinAuthStage::Server;
                    return vec![];
                }
                self.jellyfin_server = Some(crate::jellyfin::ServerInfo {
                    server_url: server.url.clone(),
                    server_id: String::new(),
                    server_name: self.preferences.jellyfin_server_name.clone(),
                    version: String::new(),
                    product_name: "Jellyfin".into(),
                    used_http_default: server.used_http_default,
                    needs_http_consent: server.needs_http_consent,
                });
            } else {
                self.jellyfin_stage = JellyfinAuthStage::Server;
                self.jellyfin_error = Some("jellyfinErrorInvalidUrl");
                return vec![];
            }
        }
        self.jellyfin_start_quick_connect(false)
    }

    fn jellyfin_use_password(&mut self) -> Vec<Effect> {
        if self.jellyfin_stage == JellyfinAuthStage::PasswordPending
            || matches!(self.jellyfin_pending, Some(JellyfinPending::Password))
        {
            return vec![];
        }
        match self.jellyfin_stage {
            JellyfinAuthStage::Server => {
                self.jellyfin_start_validate(JellyfinAfterValidate::Password)
            }
            JellyfinAuthStage::Validating => vec![],
            _ => {
                let generation = self.jellyfin_next_generation();
                self.jellyfin_pending = None;
                self.jellyfin_quick_code.clear();
                self.jellyfin_password.clear();
                self.jellyfin_error = None;
                self.jellyfin_consent_next = None;
                if matches!(self.overlay, Some(Overlay::JellyfinHttpConsent)) {
                    self.overlay = None;
                    self.panel_started = None;
                }
                if self.jellyfin_server.is_none() {
                    self.jellyfin_stage = JellyfinAuthStage::Server;
                    self.focus = Target::JellyfinConnect;
                    return vec![Effect::Jellyfin(crate::jellyfin::Command::CancelAuth {
                        generation,
                    })];
                }
                self.jellyfin_stage = JellyfinAuthStage::Password;
                self.focus = Target::JellyfinUsername;
                self.dirty = true;
                vec![Effect::Jellyfin(crate::jellyfin::Command::CancelAuth {
                    generation,
                })]
            }
        }
    }

    fn jellyfin_back(&mut self) -> Vec<Effect> {
        if self.jellyfin_connected() || self.jellyfin_stage == JellyfinAuthStage::Closed {
            return self.close_subpage();
        }
        if self.jellyfin_stage == JellyfinAuthStage::Server
            && self.jellyfin_pending.is_none()
            && !matches!(self.overlay, Some(Overlay::JellyfinHttpConsent))
        {
            return self.close_subpage();
        }
        self.jellyfin_cancel_to_server()
    }

    pub(crate) fn jellyfin_error_key(&self) -> Option<&'static str> {
        self.jellyfin_error
    }

    pub(crate) fn jellyfin_signout_pending(&self) -> bool {
        matches!(self.jellyfin_pending, Some(JellyfinPending::SignOut(_)))
    }

    pub(crate) fn jellyfin_password_mask(&self) -> String {
        "•".repeat(self.jellyfin_password.expose().chars().count())
    }

    pub(crate) fn jellyfin_auth_server_name(&self) -> String {
        self.jellyfin_server
            .as_ref()
            .map(|server| server.server_name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| {
                if self.preferences.jellyfin_server_name.is_empty() {
                    self.preferences.language.t("jellyfin").to_owned()
                } else {
                    self.preferences.jellyfin_server_name.clone()
                }
            })
    }

    pub(crate) fn jellyfin_auth_server_url(&self) -> String {
        self.jellyfin_server
            .as_ref()
            .map(|server| server.server_url.clone())
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| {
                if !self.preferences.jellyfin_server_url.is_empty() {
                    self.preferences.jellyfin_server_url.clone()
                } else {
                    self.jellyfin_server_input.trim().to_owned()
                }
            })
    }

    pub fn jellyfin_busy(&self) -> bool {
        self.jellyfin_pending.is_some()
            || self.jellyfin_discovering
            || self.content_row_loading.iter().any(|loading| *loading)
            || !self.content_art_requested.is_empty()
    }

    pub(crate) fn jellyfin_generation(&self) -> u64 {
        self.jellyfin_generation
    }

    /// An auth/Quick Connect/password/server validation attempt is active or has drafts.
    fn jellyfin_auth_active(&self) -> bool {
        matches!(
            self.jellyfin_stage,
            JellyfinAuthStage::Validating
                | JellyfinAuthStage::QuickConnectStarting
                | JellyfinAuthStage::QuickConnect
                | JellyfinAuthStage::QuickConnectExpired
                | JellyfinAuthStage::Password
                | JellyfinAuthStage::PasswordPending
        ) || matches!(
            self.jellyfin_pending,
            Some(
                JellyfinPending::Validate(_)
                    | JellyfinPending::QuickConnect
                    | JellyfinPending::Password
            )
        ) || !self.jellyfin_quick_code.is_empty()
            || !self.jellyfin_password.is_empty()
            || matches!(self.overlay, Some(Overlay::JellyfinHttpConsent))
    }

    pub fn jellyfin_redact_text(&self, text: &str) -> String {
        if self.jellyfin_quick_code.is_empty() {
            text.to_owned()
        } else {
            text.replace(self.jellyfin_quick_code.expose(), "<redacted>")
        }
    }

    /// A playback default chosen on a paired phone or computer, with the TV's validation.
    pub fn apply_web_jellyfin_playback(&mut self, app_id: &str) -> Vec<Effect> {
        self.apply_web_jellyfin_playback_with(crate::discovery::home::mock_enabled(), app_id)
    }

    pub fn apply_web_jellyfin_playback_with(&mut self, mock: bool, app_id: &str) -> Vec<Effect> {
        if !self.jellyfin_connected_with(mock)
            || self.preferences.jellyfin_playback_app == app_id
            || !self
                .jellyfin_playback_apps_with(mock)
                .iter()
                .any(|app| app.app_id == app_id)
        {
            return Vec::new();
        }
        self.preferences.jellyfin_playback_app = app_id.to_owned();
        self.dirty = true;
        vec![Effect::Save]
    }

    /// Home row toggles from a paired phone or computer, saved and applied like the TV's.
    pub fn apply_web_jellyfin_home_rows(
        &mut self,
        rows: crate::model::JellyfinHomeRows,
    ) -> Vec<Effect> {
        self.apply_web_jellyfin_home_rows_with(crate::discovery::home::mock_enabled(), rows)
    }

    pub fn apply_web_jellyfin_home_rows_with(
        &mut self,
        mock: bool,
        rows: crate::model::JellyfinHomeRows,
    ) -> Vec<Effect> {
        if !self.jellyfin_connected_with(mock) || rows == self.preferences.jellyfin_home_rows {
            return Vec::new();
        }
        self.preferences.jellyfin_home_rows = rows;
        self.reconcile_focus();
        self.dirty = true;
        let mut effects = vec![Effect::Save];
        if self.jellyfin_generation > 0 || self.content_library_active {
            effects.extend(self.content_library_refresh(false));
        }
        effects
    }

    /// Sign-out requested on a paired phone or computer; the worker deletes
    /// credentials and clears cache under a fresh generation.
    pub fn apply_web_jellyfin_sign_out(&mut self) -> Vec<Effect> {
        self.apply_web_jellyfin_sign_out_with(crate::discovery::home::mock_enabled())
    }

    pub fn apply_web_jellyfin_sign_out_with(&mut self, mock: bool) -> Vec<Effect> {
        if matches!(self.jellyfin_pending, Some(JellyfinPending::SignOut(_))) {
            return Vec::new();
        }
        let status = self.jellyfin_status_with(mock);
        let auth_active = self.jellyfin_auth_active();
        if status == JellyfinStatus::NotConnected && !auth_active {
            return Vec::new();
        }
        let previous = self.focus.clone();
        let discover_open = matches!(self.overlay, Some(Overlay::Discover));
        let content_detail_open = matches!(self.overlay, Some(Overlay::ContentDetails));
        let dialog_open = matches!(
            self.overlay,
            Some(Overlay::JellyfinSignOut | Overlay::JellyfinChangeServer)
        ) || (status == JellyfinStatus::NotConnected && auth_active);
        let stale = discover_open
            || content_detail_open
            || matches!(
                previous,
                Target::DiscoverItem(_)
                    | Target::DiscoverApp(_)
                    | Target::DiscoverBack
                    | Target::DiscoverClose
                    | Target::DiscoverRetry
                    | Target::ContentApp(_)
                    | Target::ContentClose
            );
        self.jellyfin_web_restore = Some((previous, stale, dialog_open));
        let generation = self.jellyfin_next_generation();
        self.jellyfin_pending = Some(JellyfinPending::SignOut(JellyfinSignOutMode::Web));
        self.dirty = true;
        vec![Effect::Jellyfin(crate::jellyfin::Command::SignOut {
            generation,
        })]
    }

    pub fn home_rows(&self) -> Vec<crate::discovery::home::HomeRow> {
        self.home_rows_with(crate::discovery::home::mock_enabled())
    }

    pub fn home_rows_with(&self, mock: bool) -> Vec<crate::discovery::home::HomeRow> {
        if self.content_library_active || !mock {
            if !self.jellyfin_connected_with(false) {
                return Vec::new();
            }
            let flags = &self.preferences.jellyfin_home_rows;
            let mut rows = Vec::new();
            for kind in crate::discovery::home::JellyfinHomeRow::ALL {
                if !kind.enabled(flags) {
                    continue;
                }
                let index = kind.index();
                let items = &self.content_row_items[index];
                if items.is_empty() && self.content_row_errors[index].is_none() {
                    continue;
                }
                rows.push(crate::discovery::home::HomeRow {
                    kind,
                    items: items.clone(),
                });
            }
            return rows;
        }
        crate::discovery::home::visible_rows_with_mock(
            &self.preferences.jellyfin_home_rows,
            self.jellyfin_connected_with(mock),
            mock,
        )
    }

    pub fn home_row_layouts(&self) -> Vec<HomeRowLayout> {
        let mut cursor = self.drawer_grid_top();
        let mut layouts = Vec::new();
        for row in self.content_row_previews() {
            let geometry = row.geometry;
            let header_y = cursor;
            let cards_y = header_y + geometry.header_height;
            let empty = row.items.is_empty();
            cursor += if empty {
                geometry.header_height + HOME_FEED_ERROR_HEIGHT
            } else {
                geometry.header_height + geometry.art_height + geometry.meta_height
            } + geometry.section_gap;
            layouts.push(HomeRowLayout {
                row,
                header_y,
                cards_y,
            });
        }
        layouts
    }

    pub fn home_rows_height(&self) -> f32 {
        self.home_row_layouts().last().map_or(0., |layout| {
            let geometry = layout.row.geometry;
            let height = if layout.row.items.is_empty() {
                geometry.header_height + HOME_FEED_ERROR_HEIGHT
            } else {
                geometry.header_height + geometry.art_height + geometry.meta_height
            };
            layout.header_y - self.drawer_grid_top() + height + geometry.section_gap
        })
    }

    pub fn apps_grid_top(&self) -> f32 {
        self.drawer_grid_top() + self.home_rows_height()
    }

    /// Ordered provider-neutral content rows consumed by both the Apps drawer
    /// layout and the Home peek. Injected/test or future provider rows precede
    /// the Jellyfin rows; no renderer branches on provider.
    pub fn content_row_previews(&self) -> Vec<crate::discovery::home::ContentRowPreview> {
        let mut rows = Vec::new();
        #[cfg(test)]
        rows.extend(self.test_content_rows.iter().cloned());
        rows.extend(self.home_rows().into_iter().map(|row| {
            let error = if row.items.is_empty() {
                self.content_row_error(row.kind.index())
            } else {
                None
            };
            crate::discovery::home::ContentRowPreview::jellyfin(row.kind, row.items, error)
        }));
        rows
    }

    #[cfg(test)]
    pub fn inject_content_row_preview(&mut self, row: crate::discovery::home::ContentRowPreview) {
        self.test_content_rows.push(row);
        self.dirty = true;
    }

    /// The app-grid Home peek transition offset; settled Page::Apps uses zero.
    pub fn home_grid_peek_offset(&self) -> f32 {
        let peek_offset = if self.preferences.app_drawer_style == crate::model::AppDrawerStyle::Tvos
        {
            9.6 * (1. - self.drawer_progress())
        } else {
            0.
        };
        self.dock_y() - 164.8 + peek_offset
    }

    /// Offset from the drawer top to the first non-empty row's cards (or the
    /// first row when none has items). Leading empty/error rows are included so
    /// the Home peek and the opening Page::Apps card share the same y at progress 0.
    fn home_peek_anchor_offset(&self) -> f32 {
        let layouts = self.home_row_layouts();
        layouts
            .iter()
            .find(|layout| !layout.row.items.is_empty())
            .or_else(|| layouts.first())
            .map_or(HOME_FEED_ROW_HEADER, |layout| {
                layout.cards_y - self.drawer_grid_top()
            })
    }

    /// Drawer rows use the first non-empty peek anchor at progress 0 and settle
    /// to their descriptor geometry at progress 1.
    pub fn home_row_transition_offset(&self) -> f32 {
        self.home_grid_peek_offset()
            - self.home_peek_anchor_offset() * (1. - self.drawer_progress())
    }

    /// The first non-empty row's card art y during Home peek / drawer transition.
    pub fn home_peek_card_y(&self) -> f32 {
        self.drawer_grid_top()
            + self.home_grid_peek_offset()
            + self.home_peek_anchor_offset() * self.drawer_progress()
    }

    fn remember_home_target(&mut self, target: &Target) {
        if let Target::HomeRowItem(row, id) = target
            && let Some(slot) = self.home_row_focus.get_mut(*row)
        {
            *slot = Some(id.clone());
        }
    }

    fn content_maybe_load_more(&mut self, row_index: usize, item_id: &str) {
        if !self.content_library_active
            || !self.jellyfin_connected()
            || row_index >= self.content_row_items.len()
        {
            return;
        }
        let items = &self.content_row_items[row_index];
        let Some(column) = items.iter().position(|item| item.id == item_id) else {
            return;
        };
        let len = items.len();
        let Some(offset) = self.content_row_next_offset[row_index] else {
            return;
        };
        if column + 2 < len
            || self.content_row_loading[row_index]
            || self.content_row_errors[row_index].is_some()
        {
            return;
        }
        self.content_row_loading[row_index] = true;
        if self.jellyfin_generation == 0 {
            self.jellyfin_next_generation();
        }
        self.deferred_effects
            .push(Effect::Jellyfin(crate::jellyfin::Command::LoadRowPage {
                generation: self.jellyfin_generation,
                row: crate::discovery::home::JellyfinHomeRow::ALL[row_index],
                offset,
            }));
    }

    /// Anchor storage for any ordered row, including provider-neutral rows
    /// outside the three fixed Jellyfin slots.
    pub fn home_row_start(&self, row_index: usize) -> usize {
        self.home_row_starts
            .get(row_index)
            .copied()
            .or_else(|| self.extra_home_row_starts.get(&row_index).copied())
            .unwrap_or(0)
    }

    fn set_home_row_start(&mut self, row_index: usize, start: usize) {
        if let Some(slot) = self.home_row_starts.get_mut(row_index) {
            *slot = start;
        } else {
            self.extra_home_row_starts.insert(row_index, start);
        }
    }

    fn home_ensure_row_anchor(&mut self, row_index: usize, item_id: &str) {
        self.content_maybe_load_more(row_index, item_id);
        let Some(row) = self
            .content_row_previews()
            .into_iter()
            .find(|row| row.row_index == row_index)
        else {
            return;
        };
        let Some(column) = row.items.iter().position(|item| item.id == item_id) else {
            return;
        };
        let visible = row.geometry.visible_cards;
        let max_start = row.items.len().saturating_sub(visible);
        let mut start = self.home_row_start(row_index).min(max_start);
        if column < start {
            start = column;
        } else if column >= start + visible {
            start = (column + 1 - visible).min(max_start);
        }
        self.set_home_row_start(row_index, start);
        self.dirty = true;
    }

    fn home_row_target(
        &self,
        kind: crate::discovery::home::JellyfinHomeRow,
        column: usize,
    ) -> Option<Target> {
        let row = self.home_rows().into_iter().find(|row| row.kind == kind)?;
        if row.items.is_empty() {
            return self
                .content_row_error(kind.index())
                .map(|_| Target::HomeRowRetry(kind.index()));
        }
        let index = self
            .home_row_focus
            .get(kind.index())
            .and_then(|slot| slot.as_ref())
            .and_then(|id| row.items.iter().position(|item| &item.id == id))
            .unwrap_or_else(|| column.min(row.items.len() - 1));
        Some(Target::HomeRowItem(
            kind.index(),
            row.items[index].id.clone(),
        ))
    }

    fn home_row_target_at_visible_column(
        &self,
        kind: crate::discovery::home::JellyfinHomeRow,
        column: usize,
    ) -> Option<Target> {
        let row = self.home_rows().into_iter().find(|row| row.kind == kind)?;
        if row.items.is_empty() {
            return self
                .content_row_error(kind.index())
                .map(|_| Target::HomeRowRetry(kind.index()));
        }
        let max_start = row
            .items
            .len()
            .saturating_sub(crate::discovery::VISIBLE_CARDS);
        let start = self.home_row_start(kind.index()).min(max_start);
        let index = (start + column).min(row.items.len() - 1);
        Some(Target::HomeRowItem(
            kind.index(),
            row.items[index].id.clone(),
        ))
    }

    fn first_jellyfin_row_target(&self) -> Option<Target> {
        let row = self.home_rows().into_iter().next()?;
        if row.items.is_empty() {
            self.content_row_error(row.kind.index())
                .map(|_| Target::HomeRowRetry(row.kind.index()))
        } else {
            Some(Target::HomeRowItem(
                row.kind.index(),
                row.items[0].id.clone(),
            ))
        }
    }

    fn home_favorites_target(&self, column: usize) -> Target {
        let apps = self.dock_apps();
        apps.get(column.min(apps.len().saturating_sub(1)))
            .map(|app| Target::App(app.id.clone()))
            .unwrap_or_else(|| {
                if column < 3 {
                    self.first_input_target()
                } else {
                    Target::SettingsMenu
                }
            })
    }

    pub fn managing_apps(&self) -> bool {
        self.page == Page::Settings && self.section == APPS_SECTION && self.subpage.is_none()
    }

    pub fn can_move_app(&self) -> bool {
        self.managing_apps() || matches!(self.page, Page::Home | Page::Apps)
    }

    pub fn drawer_progress(&self) -> f32 {
        let t = self.drawer_visibility;
        t * t * (3. - 2. * t)
    }

    /// The fading grid's opacity. With smooth_drawer_fade it is opaque from 70% of the motion
    /// on: translucent cards cost the GPU their whole backdrop and shadow, so a shorter fade
    /// keeps the motion's last frames on the opaque path.
    pub fn drawer_content_alpha(&self) -> f32 {
        if self.preferences.smooth_drawer_fade {
            (self.drawer_progress() / 0.7).min(1.)
        } else {
            self.drawer_progress()
        }
    }

    pub fn dock_y(&self) -> f32 {
        let home_y = match self.preferences.app_drawer_style {
            // Leave 57.6px below the glass, with room for the 24px app-row peek.
            crate::model::AppDrawerStyle::Tvos => 844.,
            // Leave 48 logical pixels below the glass, including its 24px card padding.
            crate::model::AppDrawerStyle::Minimal => 853.6,
        };
        home_y - (home_y - 164.8) * self.drawer_progress()
    }

    pub fn apps(&self) -> Vec<&App> {
        if self.page == Page::Home {
            return self.dock_apps();
        }
        self.app_list(self.page == Page::Apps)
    }

    pub fn drawer_apps(&self) -> Vec<&App> {
        self.app_list(true)
    }

    /// Count successful app launches only, never inputs, system actions or preview cards.
    pub fn record_app_launch(&mut self, id: &str) -> Vec<Effect> {
        if !self.inventory.apps.iter().any(|app| app.id == id)
            || crate::scroll_preview::is_placeholder(id)
        {
            return vec![];
        }
        let count = self
            .preferences
            .app_launch_counts
            .entry(id.into())
            .or_default();
        *count = count.saturating_add(1);
        self.dirty = true;
        vec![Effect::Save]
    }

    fn app_list(&self, drawer: bool) -> Vec<&App> {
        let ids = self.preferences.favorites(&self.inventory.apps);
        let dock = if drawer { self.dock_apps() } else { vec![] };
        let mut apps: Vec<_> = self
            .inventory
            .apps
            .iter()
            .filter(|app| {
                (self.managing_apps() || !self.preferences.hidden.contains(&app.id))
                    && (!drawer || !dock.iter().any(|pinned| pinned.id == app.id))
            })
            .collect();
        apps.sort_by_cached_key(|app| {
            let rank = ids
                .iter()
                .position(|id| id == &app.id)
                .unwrap_or(usize::MAX);
            (rank, self.preferences.app_sort_key(app))
        });
        apps
    }

    pub fn favorite_apps(&self) -> Vec<&App> {
        self.preferences
            .favorites(&self.inventory.apps)
            .iter()
            .filter(|id| !self.preferences.hidden.contains(id))
            .filter_map(|id| self.inventory.apps.iter().find(|app| &app.id == id))
            .collect()
    }

    /// Backfill the six visible dock slots without changing saved favorites.
    pub fn dock_apps(&self) -> Vec<&App> {
        let mut apps = self.favorite_apps();
        if apps.len() < HOME_DOCK_SLOTS {
            let mut remaining: Vec<_> = self
                .inventory
                .apps
                .iter()
                .filter(|app| {
                    !self.preferences.hidden.contains(&app.id)
                        && !apps.iter().any(|pinned| pinned.id == app.id)
                })
                .collect();
            remaining.sort_by_cached_key(|app| self.preferences.app_sort_key(app));
            apps.extend(remaining.into_iter().take(HOME_DOCK_SLOTS - apps.len()));
        }
        apps
    }

    pub fn content_viewport(&self) -> Rect {
        Rect::new(64., 108.8, 1792., 1080. - 108.8)
    }

    fn scroll_bottom(&self) -> f32 {
        let viewport = self.content_viewport();
        viewport.y + viewport.h
            - if self.page == Page::Settings {
                if self.subpage == Some(Subpage::Language)
                    || ((self.section == 1 || self.section == APPS_SECTION)
                        && self.subpage.is_none())
                {
                    SETTINGS_LIST_BOTTOM_PADDING
                } else {
                    SETTINGS_BOTTOM_PADDING
                }
            } else if self.page == Page::Apps {
                // Scroll card-only hit regions far enough to reveal their names too.
                DRAWER_PADDING
                    + if self.preferences.show_drawer_app_names {
                        DRAWER_NAME_TOP + DRAWER_NAME_HEIGHT
                    } else {
                        0.
                    }
            } else {
                12.
            }
    }

    /// The favourites' glass card: their tiles scroll, draw and take pointer input only inside it.
    pub fn favorites_viewport(&self) -> Rect {
        // dock_apps backfills from all visible apps. For pointer/wheel events we
        // only need the number of occupied slots, not their sorted order.
        let slots = self
            .inventory
            .apps
            .iter()
            .filter(|app| !self.preferences.hidden.contains(&app.id))
            .take(HOME_DOCK_SLOTS)
            .count();
        self.dock_viewport_for(slots)
    }

    pub fn dock_viewport_for(&self, count: usize) -> Rect {
        let content = self.content_viewport();
        let tiles = if (1..HOME_DOCK_SLOTS).contains(&count) {
            HOME_TILE_WIDTH + (count - 1) as f32 * HOME_TILE_PITCH
        } else {
            // Retain the six-slot viewport for overflow and the loading/empty UI.
            HOME_STRIP_RIGHT - HOME_STRIP_LEFT
        };
        let width = tiles + 2. * HOME_DOCK_PADDING;
        Rect::new((1920. - width) / 2., content.y, width, content.h)
    }

    /// The pinned Favourites glass card, including its top/bottom padding.
    pub fn favorites_dock_rect(&self) -> Rect {
        let card = self.dock_viewport_for(self.dock_apps().len());
        Rect::new(
            card.x,
            self.dock_y() - HOME_DOCK_PADDING,
            card.w,
            HOME_DOCK_CARD_HEIGHT + 2. * HOME_DOCK_PADDING,
        )
    }

    pub fn apps_viewport(&self) -> Rect {
        let content = self.content_viewport();
        // Let scrolling cards continue behind the floating dock, up to its card edge.
        let top = 164.8;
        Rect::new(content.x, top, content.w, content.y + content.h - top)
    }

    pub fn drawer_grid_top(&self) -> f32 {
        // Pinned artwork height, glass inset, then the matching outer list padding.
        164.8 + HOME_TILE_HEIGHT + HOME_DOCK_PADDING + DRAWER_PADDING
    }

    pub fn app_settings_viewport(&self) -> Rect {
        Rect::new(SETTINGS_X - 20., 148.8, SETTINGS_WIDTH + 40., 1080. - 148.8)
    }

    pub fn backgrounds_viewport(&self) -> Rect {
        let content = self.content_viewport();
        Rect::new(
            SETTINGS_X - 20.,
            244.8,
            SETTINGS_WIDTH + 40.,
            content.y + content.h - 244.8,
        )
    }

    pub fn attributions_viewport(&self) -> Rect {
        Rect::settings_row(164.8, 1080. - 164.8 - SETTINGS_BOTTOM_PADDING)
    }

    fn scroll_attributions(&mut self, controls: &[Control], delta: f32) {
        let viewport = self.attributions_viewport();
        let height = controls
            .iter()
            .find(|control| control.target == Target::AttributionText)
            .map_or(viewport.h, |control| control.rect.h);
        self.scroll = (self.scroll + delta).clamp(0., (height - viewport.h).max(0.));
        self.dirty = true;
    }

    // Controls are already in screen coordinates; layout viewports are not.
    fn viewport_contains(&self, mut viewport: Rect, x: f32, y: f32) -> bool {
        if self.layout_rtl() {
            viewport.mirror();
        }
        viewport.contains(x, y)
    }

    pub fn hit_test(&self, controls: &[Control], x: f32, y: f32) -> Option<Target> {
        let over_pinned_dock = self.page == Page::Apps
            && self.overlay.is_none()
            && self.favorites_dock_rect().contains(x, y);
        controls
            .iter()
            .rev()
            .find(|control| {
                // Moving presentations are not pointer targets until they reach their layout.
                if matches!(control.target, Target::LuaItem(..) | Target::LuaHistory(..))
                    && (self.page != Page::Home
                        || self.overlay.is_some()
                        || self.drawer_visibility > 0.)
                {
                    return false;
                }
                if matches!(
                    control.target,
                    Target::App(_)
                        | Target::DockApp(_)
                        | Target::HomeRowItem(..)
                        | Target::HomeRowRetry(_)
                ) && ((self.page == Page::Apps && self.drawer_visibility < 1.)
                    || (self.page == Page::Home && self.drawer_visibility > 0.))
                {
                    return false;
                }
                // The pinned glass dock hides scrolling rows/apps beneath it; only its own
                // cards and empty-state Retry are pointer targets there.
                if over_pinned_dock && !matches!(control.target, Target::DockApp(_) | Target::Retry)
                {
                    return false;
                }
                let viewport = if control.target == Target::AttributionText {
                    self.attributions_viewport()
                } else if (self.page == Page::Home && matches!(control.target, Target::App(_)))
                    || matches!(control.target, Target::DockApp(_))
                {
                    self.favorites_viewport()
                } else if matches!(control.target, Target::Background(_)) {
                    self.backgrounds_viewport()
                } else if self.managing_apps() && matches!(control.target, Target::App(_)) {
                    self.app_settings_viewport()
                } else if self.page == Page::Apps {
                    self.apps_viewport()
                } else {
                    self.content_viewport()
                };
                control.rect.contains(x, y)
                    && (!control.scrollable || self.viewport_contains(viewport, x, y))
            })
            .map(|control| control.target.clone())
    }

    /// Returns whether wheel input moved favorites or changed pages, cancelling a card press.
    pub fn wheel_scroll(
        &mut self,
        controls: &[Control],
        position: Option<(f32, f32)>,
        x: f32,
        y: f32,
    ) -> bool {
        if self.overlay.is_some() || !x.is_finite() || !y.is_finite() || (x == 0. && y == 0.) {
            return false;
        }
        if self.page == Page::Settings
            && self.subpage == Some(Subpage::Attributions)
            && self.overlay.is_none()
        {
            if position
                .is_none_or(|(x, y)| self.viewport_contains(self.attributions_viewport(), x, y))
            {
                self.scroll_attributions(controls, -y * 90.);
                self.pointer = true;
            }
            return false;
        }
        let backgrounds =
            self.page == Page::Settings && self.section == 1 && self.subpage.is_none();
        if self.managing_apps()
            && position
                .is_some_and(|(x, y)| !self.viewport_contains(self.app_settings_viewport(), x, y))
        {
            return false;
        }
        if backgrounds
            && position
                .is_some_and(|(x, y)| !self.viewport_contains(self.backgrounds_viewport(), x, y))
        {
            return false;
        }
        let over_favorites = (self.page == Page::Home || self.page == Page::Apps)
            && position.is_some_and(|(x, y)| {
                self.favorites_viewport().contains(x, y)
                    && controls.iter().any(|control| {
                        (self.page == Page::Home && matches!(control.target, Target::App(_))
                            || matches!(control.target, Target::DockApp(_)))
                            && control.rect.contains(x, y)
                    })
            });
        let previous_scroll = self.scroll;
        let favorites = (self.page == Page::Home || self.page == Page::Apps)
            && (x != 0. || (over_favorites && self.dock_apps().len() > HOME_DOCK_SLOTS));
        if favorites {
            self.scroll_favorites((if x != 0. { x } else { -y }) * HOME_TILE_PITCH);
        } else if self.page == Page::Home {
            if y < 0.
                && position.is_none_or(|(x, y)| self.content_viewport().contains(x, y))
                && (!self.drawer_apps().is_empty() || !self.home_rows().is_empty())
            {
                self.open(1);
                self.focus = self.first_content();
                self.pointer = true;
                return true;
            }
            return false;
        } else if self.page == Page::Apps && self.scroll == 0. && y > 0. {
            self.open(0);
            self.focus = self.first_content();
            self.pointer = true;
            return true;
        } else {
            let bottom = self.scroll_bottom();
            let max = controls
                .iter()
                .filter(|c| {
                    c.scrollable && (!backgrounds || matches!(c.target, Target::Background(_)))
                })
                .map(|c| c.rect.y + c.rect.h + self.scroll - bottom)
                .fold(0., f32::max);
            self.scroll = (self.scroll - y * 90.).clamp(0., max.max(0.));
        }
        self.pointer = true;
        // Wheel scrolling moves content under a stationary pointer. Re-hit-test against
        // the scrolled layout so hover/focus and the focused-row backdrop do not stay stale.
        let scroll_delta = self.scroll - previous_scroll;
        if self.page == Page::Apps
            && scroll_delta != 0.
            && let Some((pointer_x, pointer_y)) = position
        {
            let mut shifted = Vec::with_capacity(controls.len());
            for control in controls {
                let mut adjusted = control.clone();
                if matches!(
                    adjusted.target,
                    Target::App(_) | Target::HomeRowItem(..) | Target::HomeRowRetry(_)
                ) {
                    adjusted.rect.y -= scroll_delta;
                }
                shifted.push(adjusted);
            }
            let hovered = self.hit_test(&shifted, pointer_x, pointer_y);
            if let Some(target) = hovered.clone() {
                self.pointer_focus(target);
            }
            self.hover = hovered;
        }
        self.dirty = true;
        favorites
    }

    pub fn scroll_favorites(&mut self, delta: f32) {
        let count = self.dock_apps().len();
        let content = if count == 0 {
            0.
        } else {
            (count - 1) as f32 * HOME_TILE_PITCH + HOME_TILE_WIDTH
        };
        let max = (content - (HOME_STRIP_RIGHT - HOME_STRIP_LEFT)).max(0.);
        let next = (self.home_scroll + delta).clamp(0., max);
        if next != self.home_scroll {
            self.home_scroll = next;
            self.dirty = true;
        }
    }

    fn refresh_mapper_apps(&mut self) {
        if !self.buttons.has_pickers() && !self.web_buttons.has_pickers() {
            return;
        }
        let launch = self.mapper_apps(false);
        let rules = self.mapper_apps(true);
        self.web_buttons.refresh_apps(&launch, &rules);
        let depth = self.buttons.model.as_ref().map(|m| m.panels.len());
        if self.buttons.refresh_apps(&launch, &rules) && self.editing_mapper() {
            if self.text_input_active() {
                if self.keyboard_field != TextField::MapperSearch
                    || (self.buttons.picking_app()
                        && depth == self.buttons.model.as_ref().map(|m| m.panels.len()))
                {
                    return;
                }
                // The picker owning the draft disappeared. Do not apply it to its parent.
                self.finish_text_input();
            }
            if self.buttons.picking_app() && !self.buttons.has_results() {
                self.focus = Target::MapperSearch;
            } else {
                self.button_focus();
            }
        }
    }

    /// Update installed apps without disturbing already known inputs or USB storage.
    pub fn set_apps(&mut self, apps: Vec<crate::model::App>) {
        self.inventory.apps = apps;
        self.inventory
            .apps
            .retain(|app| !app.id.starts_with(CUSTOM_TILE_PREFIX));
        self.refresh_mapper_apps();
        self.loading = false;
        self.error = None;
        self.inventory_failures = 0;
        self.dirty = true;
        self.reconcile_focus();
    }

    pub fn set_inventory(&mut self, next: Inventory, warning: Option<String>) {
        self.set_apps(next.apps);
        if let Some(warning) = warning {
            self.notify(warning);
        } else {
            self.set_inputs(next.inputs);
        }
    }

    /// Replace only input status; leave installed apps, artwork and saved preferences alone.
    pub fn set_inputs(&mut self, inputs: Vec<crate::model::Input>) {
        if self.inventory.inputs == inputs {
            return;
        }
        self.inventory.inputs = inputs;
        self.dirty = true;
        self.reconcile_focus();
        let missing = |id: &str| !self.inventory.inputs.iter().any(|input| input.id == id);
        if self.page == Page::Settings
            && (matches!(&self.subpage, Some(Subpage::Input(id) | Subpage::InputIcons(id)) if missing(id))
                || matches!(&self.focus, Target::InputMode(id) if missing(id)))
        {
            self.section = INPUTS_SECTION;
            self.stock_search = Default::default();
            self.subpage = None;
            self.scroll = 0.;
            self.focus = self
                .inventory
                .inputs
                .first()
                .map_or(Target::Sidebar(INPUTS_SECTION), |input| {
                    Target::InputMode(input.id.clone())
                });
        }
    }

    /// A failed inventory load. Right after a cold boot, or when the TV is short of memory, the
    /// Homebrew service that reads the inventory can take longer than one request allows. While
    /// no apps are shown yet, the screen keeps loading and the caller retries after the returned
    /// delay; the error and its Retry button only appear once those retries are used up.
    pub fn inventory_failed(&mut self, error: String) -> Option<Duration> {
        self.dirty = true;
        if self.inventory.apps.is_empty() && self.inventory_failures < INVENTORY_RETRIES {
            self.inventory_failures += 1;
            return Some(INVENTORY_RETRY_DELAY);
        }
        self.inventory_failures = 0;
        self.loading = false;
        self.error = Some(error);
        None
    }

    pub fn reconcile_focus(&mut self) {
        self.reconcile_lua_focus();
        if let Target::HomeShortcut(id) = &self.focus
            && !self.preferences.shortcut_visible(id)
        {
            self.focus = self.first_content();
        }
        if self.page == Page::Home {
            self.scroll_favorites(0.);
        }
        if matches!(self.page, Page::Home | Page::Apps) {
            let focus = self.focus.clone();
            let next = match focus {
                Target::HomeRowItem(row, id) => {
                    let previews = self.content_row_previews();
                    if previews.iter().any(|entry| {
                        entry.row_index == row && entry.items.iter().any(|item| item.id == id)
                    }) {
                        None
                    } else if let Some(generic) =
                        previews.iter().find(|entry| entry.row_index == row)
                    {
                        if let Some(kind) = generic.kind {
                            self.home_row_target(kind, 0)
                                .or_else(|| Some(self.first_content()))
                        } else if let Some(first) = generic.items.first() {
                            Some(Target::HomeRowItem(row, first.id.clone()))
                        } else {
                            Some(self.first_content())
                        }
                    } else {
                        Some(self.first_content())
                    }
                }
                Target::HomeRowRetry(row) => {
                    let rows = self.home_rows();
                    if let Some(entry) = rows.iter().find(|entry| entry.kind.index() == row) {
                        if let Some(first) = entry.items.first() {
                            Some(Target::HomeRowItem(row, first.id.clone()))
                        } else if self.content_row_error(row).is_none() {
                            self.home_row_target(entry.kind, 0)
                                .or_else(|| Some(self.first_content()))
                        } else {
                            None
                        }
                    } else {
                        Some(self.first_content())
                    }
                }
                _ => None,
            };
            if let Some(next) = next {
                self.focus = next;
            }
        }
        if let Target::App(id) = &self.focus
            && !self.apps().iter().any(|app| &app.id == id)
        {
            self.focus = self.first_content();
        }
        if let Target::DockApp(id) = &self.focus
            && !self.dock_apps().iter().any(|app| &app.id == id)
        {
            self.focus = self.first_content();
        }
        if let Target::Input(id) = &self.focus
            && !self
                .inventory
                .inputs
                .iter()
                .any(|input| &input.id == id && self.preferences.input_visible(input))
        {
            self.focus = self.first_input_target();
        }
        if matches!(self.overlay, Some(Overlay::Inputs))
            && self.focus == Target::InputsMenu
            && let Some(input) = self
                .inventory
                .inputs
                .iter()
                .find(|input| self.preferences.input_visible(input))
        {
            self.focus = Target::Input(input.id.clone());
        }
    }

    pub fn first_content(&self) -> Target {
        match self.page {
            Page::Home => self
                .apps()
                .get(((self.home_scroll - 0.01).max(0.) / HOME_TILE_PITCH).ceil() as usize)
                .map(|app| Target::App(app.id.clone()))
                .or_else(|| {
                    self.preferences
                        .shortcut_widgets
                        .values()
                        .find(|s| s.enabled)
                        .map(|s| Target::HomeShortcut(s.id.clone()))
                })
                .or_else(|| {
                    self.lua_cards.keys().find_map(|&widget| {
                        self.lua_selection(widget, None)
                            .map(|s| Target::LuaItem(widget, s))
                            .or_else(|| {
                                self.history_page(widget)
                                    .map(|_| Target::LuaHistory(widget, HistoryControl::Period))
                            })
                    })
                })
                .unwrap_or(if self.error.is_some() {
                    Target::Retry
                } else if self.preferences.weather_visible()
                    && self.preferences.weather_location.is_none()
                {
                    Target::WeatherConfigure
                } else {
                    Target::SettingsMenu
                }),
            Page::Apps => self
                .first_jellyfin_row_target()
                .or_else(|| self.apps().first().map(|app| Target::App(app.id.clone())))
                .or_else(|| {
                    self.dock_apps()
                        .first()
                        .map(|app| Target::DockApp(app.id.clone()))
                })
                .unwrap_or(Target::SettingsMenu),
            Page::Settings => Target::Sidebar(0),
        }
    }

    pub fn first_input_target(&self) -> Target {
        self.inventory
            .inputs
            .iter()
            .find(|input| self.preferences.input_visible(input))
            .map_or(Target::SettingsMenu, |input| {
                Target::Input(input.id.clone())
            })
    }

    pub fn focus(&mut self, target: Target, controls: &[Control]) {
        if matches!(self.subpage, Some(Subpage::WidgetPosition(_)))
            && let Target::Choice(cell) = target
        {
            self.widget_position_cell = cell;
        }
        self.pointer = false;
        let previous = self.focus.clone();
        self.remember_home_target(&previous);
        self.remember_home_target(&target);
        self.focus = target;
        self.reveal_focus(controls);
        if let Target::Sidebar(section) = self.focus {
            if self.subpage == Some(Subpage::WeatherLocation) {
                self.weather.cancel_search();
            }
            if self.subpage == Some(Subpage::Jellyfin) {
                let pending = self.jellyfin_leave();
                self.deferred_effects.extend(pending);
            }
            if section == REMOTE_SECTION {
                self.buttons.enter_remote();
            } else if self.section == REMOTE_SECTION {
                self.buttons.leave();
            }
            self.section = section;
            self.stock_search = Default::default();
            self.leave_sign_in();
            self.subpage = None;
        }
        self.dirty = true;
    }

    /// Remote focus is revealed after layout changes, including hide/reorder.
    /// Pointer paths deliberately do not call this method.
    pub fn reveal_focus(&mut self, controls: &[Control]) -> bool {
        let previous = self.scroll;
        let previous_home = self.home_scroll;
        let previous_starts = self.home_row_starts;
        let previous_extra_starts = self.extra_home_row_starts.clone();
        if self.page == Page::Apps
            && let Target::HomeRowItem(row, id) = self.focus.clone()
        {
            self.home_ensure_row_anchor(row, &id);
        }
        let anchors_changed = self.home_row_starts != previous_starts
            || self.extra_home_row_starts != previous_extra_starts;
        if let Some(control) = controls.iter().find(|c| c.target == self.focus) {
            if (self.page == Page::Home && matches!(self.focus, Target::App(_)))
                || matches!(self.focus, Target::DockApp(_))
            {
                // Scroll offsets are measured from the logical start of the strip.
                let x = if self.layout_rtl() {
                    1920. - control.rect.x - control.rect.w
                } else {
                    control.rect.x
                };
                if x < HOME_STRIP_LEFT {
                    self.home_scroll += x - HOME_STRIP_LEFT;
                } else if x + control.rect.w > HOME_STRIP_RIGHT {
                    self.home_scroll += x + control.rect.w - HOME_STRIP_RIGHT;
                }
            }
            if matches!(
                self.focus,
                Target::Nav(_)
                    | Target::InputsMenu
                    | Target::Input(_)
                    | Target::SettingsMenu
                    | Target::LumaSettings
                    | Target::Sidebar(_)
            ) {
                self.scroll = 0.;
            } else if control.scrollable
                && !matches!(self.focus, Target::DockApp(_) | Target::AttributionText)
                && self.page != Page::Home
            {
                let top = if self.managing_apps() {
                    self.app_settings_viewport().y + 16.
                } else if matches!(self.focus, Target::Background(_)) {
                    self.backgrounds_viewport().y + 8.
                } else if self.page == Page::Apps {
                    // Remote focus stays below the dock even though cards can draw behind it.
                    // Jellyfin rows include their 42px row header above the card/Retry panel.
                    self.drawer_grid_top() - 8.
                        + if matches!(
                            self.focus,
                            Target::HomeRowItem(..) | Target::HomeRowRetry(_)
                        ) {
                            HOME_FEED_ROW_HEADER
                        } else {
                            0.
                        }
                } else {
                    120.8
                };
                if control.rect.y < top {
                    self.scroll = (self.scroll + control.rect.y - top).max(0.);
                }
                let bottom = self.scroll_bottom();
                if control.rect.y + control.rect.h > bottom {
                    self.scroll += control.rect.y + control.rect.h - bottom;
                }
            }
        }
        if self.page == Page::Home || self.page == Page::Apps {
            self.scroll_favorites(0.);
        }
        let changed =
            self.scroll != previous || self.home_scroll != previous_home || anchors_changed;
        if changed {
            self.dirty = true;
        }
        changed
    }

    /// Hover and pointer-down must not move the control before pointer-up.
    pub fn pointer_focus(&mut self, target: Target) {
        if self.remote_page()
            && matches!(target, Target::Setting(REMOTE_SHORTCUT_ROW..=ADVANCED_ROW))
            && !self.remote_shortcuts_focusable()
        {
            return;
        }
        if matches!(self.subpage, Some(Subpage::WidgetPosition(_)))
            && let Target::Choice(cell) = target
        {
            self.widget_position_cell = cell;
        }
        if !self.pointer {
            self.dirty = true;
        }
        self.pointer = true;
        if self.hover != Some(target.clone()) {
            self.hover = Some(target.clone());
            self.dirty = true;
        }
        if self.focus == target {
            return;
        }
        let previous = self.focus.clone();
        self.remember_home_target(&previous);
        self.remember_home_target(&target);
        if let Target::Sidebar(section) = target {
            if self.subpage == Some(Subpage::WeatherLocation) {
                self.weather.cancel_search();
            }
            if self.subpage == Some(Subpage::Jellyfin) {
                let pending = self.jellyfin_leave();
                self.deferred_effects.extend(pending);
            }
            if self.section != section || self.subpage.is_some() {
                self.scroll = 0.;
            }
            if self.section == REMOTE_SECTION
                && (section != REMOTE_SECTION || self.buttons.nested())
            {
                self.buttons.leave();
            } else if section == REMOTE_SECTION {
                self.buttons.enter_remote();
            }
            self.section = section;
            self.stock_search = Default::default();
            self.leave_sign_in();
            self.subpage = None;
        }
        self.focus = target;
        self.dirty = true;
    }

    pub fn background_count(&self) -> usize {
        self.background_ids().count()
    }

    pub fn cycle_wallpaper(&mut self, now: u64) -> bool {
        let ids: Vec<_> = self
            .background_ids()
            .filter(|id| self.deleting_wallpaper.as_deref() != Some(*id))
            .map(str::to_owned)
            .collect();
        let next = crate::wallpaper_cycle::next(&ids, &self.preferences.background);
        self.preferences.wallpaper_changed = now;
        let Some(id) = next else {
            return false;
        };
        if self.preferences.reduced_motion {
            self.previous_background = None;
        } else {
            self.previous_background = Some((self.preferences.background.clone(), Instant::now()));
            self.background_fade = CYCLE_FADE;
        }
        self.preferences.background = id;
        self.dirty = true;
        true
    }

    pub fn background_id(&self, index: usize) -> Option<&str> {
        self.background_ids().nth(index)
    }

    fn background_ids(&self) -> impl Iterator<Item = &str> {
        BACKGROUNDS
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| {
                *id == self.preferences.background
                    || !self
                        .preferences
                        .deleted_backgrounds
                        .iter()
                        .any(|deleted| deleted == id)
            })
            .chain(self.wallpapers.iter().map(|item| item.id.as_str()))
    }

    pub fn can_delete_background(&self, id: &str) -> bool {
        id != self.preferences.background && self.background_ids().any(|known| known == id)
    }

    fn background_target(&self, id: &str) -> Target {
        Target::Background(
            self.background_ids()
                .position(|known| known == id)
                .unwrap_or(0),
        )
    }

    pub fn wallpaper_deleted(&mut self, id: String, result: Result<(), String>) {
        if self.deleting_wallpaper.as_deref() != Some(&id) {
            return;
        }
        self.deleting_wallpaper = None;
        if let Err(error) = result {
            eprintln!("Luma background deletion: {error}");
            self.notify(self.preferences.language.t("deleteBackgroundError"));
            return;
        }
        self.finish_background_delete(&id);
    }

    /// Deletes one of the owner's own photos for a paired phone or computer, like confirming
    /// Delete in the TV's background options.
    pub fn delete_web_photo(&mut self, id: &str) -> Vec<Effect> {
        if !crate::wallpapers::valid_id(id)
            || !self.can_delete_background(id)
            || self.deleting_wallpaper.is_some()
        {
            return vec![];
        }
        self.deleting_wallpaper = Some(id.to_owned());
        vec![Effect::DeleteWallpaper(id.to_owned())]
    }

    pub fn remote_page(&self) -> bool {
        self.page == Page::Settings && self.section == REMOTE_SECTION && self.subpage.is_none()
    }

    pub fn editing_mapper(&self) -> bool {
        self.remote_page() && !matches!(self.focus, Target::Sidebar(_))
    }

    pub fn web_private(&self) -> bool {
        (self.subpage == Some(Subpage::WebAccess) && !self.whole_tv_ready())
            || (self.remote_page() && (self.overlay.is_some() || self.buttons.private_editor()))
            || matches!(
                self.subpage,
                Some(Subpage::GuestWifi | Subpage::Connection(_) | Subpage::ShortcutEdit { .. })
            )
            || self.subpage == Some(Subpage::Jellyfin)
            || matches!(
                self.overlay,
                Some(
                    Overlay::WebAccessPair
                        | Overlay::GuestWifi { .. }
                        | Overlay::TileEditor
                        | Overlay::WallpaperUpload
                        | Overlay::Delete { .. }
                        | Overlay::JellyfinSignOut
                        | Overlay::JellyfinChangeServer
                        | Overlay::JellyfinHttpConsent
                )
            )
    }

    pub fn whole_tv_ready(&self) -> bool {
        self.preferences.web_access
            && self.preferences.tv_remote
            && self.tv_remote == crate::tv_remote::Status::Ready
    }

    pub fn web_key_to_tv(&self, key: &str, foreground: bool) -> bool {
        // A key sent through webOS comes back as physical input, bypassing the
        // read-only overview below. Keep navigation local, not volume or playback.
        if matches!(self.subpage, Some(Subpage::Connection(_))) {
            return false;
        }
        if !foreground || !self.remote_page() {
            return self.whole_tv_ready();
        }
        self.whole_tv_ready()
            && !self.web_private()
            && !matches!(key, "up" | "down" | "left" | "right" | "ok" | "back")
    }

    fn web_selectable(&self, target: &Target) -> bool {
        // Browser edits use the paired page's independent mapper session.
        if self.remote_page() && !matches!(target, Target::Sidebar(_)) {
            return false;
        }
        if self.whole_tv_ready()
            && matches!(
                target,
                Target::Setting(WEB_ACCESS_SETTING)
                    | Target::WebAccessToggle
                    | Target::TvRemoteToggle
                    | Target::WebAccessPair
                    | Target::WebAccessDevice(_)
                    | Target::WebAccessRevokeAll
            )
        {
            return true;
        }
        !matches!(
            target,
            Target::Setting(WEB_ACCESS_SETTING)
                | Target::Connection(_)
                | Target::GuestWifiSettings
                | Target::GuestWifiShortcut
                | Target::GuestWifiToggle
                | Target::GuestWifiSsid
                | Target::GuestWifiPassword
                | Target::GuestWifiClearPassword
                | Target::PairingShortcut
                | Target::UploadWallpaper
                | Target::TileEditor
                | Target::NewShortcut
                | Target::ShortcutCatalog
                | Target::ConfigureWidget(HomeWidget::Shortcut(_))
                | Target::WebAccessToggle
                | Target::TvRemoteToggle
                | Target::WebAccessPair
                | Target::WebAccessDevice(_)
                | Target::WebAccessRevokeAll
                | Target::Option(2)
                | Target::ConfirmDelete
                | Target::ContentJellyfin
                | Target::JellyfinPlayback
                | Target::JellyfinHomeRow(_)
                | Target::JellyfinSignOut
                | Target::JellyfinChangeServer
                | Target::JellyfinConnect
                | Target::JellyfinServer
                | Target::JellyfinUsePassword
                | Target::JellyfinUsername
                | Target::JellyfinPassword
                | Target::JellyfinSignIn
                | Target::JellyfinNewCode
                | Target::JellyfinDiscovered(_)
                | Target::JellyfinRefreshServers
        )
    }

    pub fn web_key(&mut self, key: &str, controls: &[Control]) -> Vec<Effect> {
        if self.web_private() {
            return vec![];
        }
        match key {
            "up" => self.direction(Direction::Up, controls),
            "down" => self.direction(Direction::Down, controls),
            // Enter the overview from the sidebar, but never follow a mapper chevron.
            "left" | "right" if self.editing_mapper() => {
                if (key == "right") == self.layout_rtl() {
                    self.back()
                } else {
                    vec![]
                }
            }
            "left" => self.direction(Direction::Left, controls),
            "right" => self.direction(Direction::Right, controls),
            "ok" if self.web_selectable(&self.focus) => self.activate(),
            "back" => self.back(),
            "home" => self.return_home(),
            "menu" => {
                self.options();
                vec![]
            }
            _ => vec![],
        }
    }

    pub fn web_tap(&mut self, controls: &[Control], x: f32, y: f32) -> Vec<Effect> {
        if !self.web_private()
            && let Some(target) = self.hit_test(controls, x, y)
        {
            if self.web_selectable(&target) {
                self.pointer_focus(target);
                return self.activate();
            }
            // Like the D-pad, a tap may focus a row without running its action.
            if self.remote_page() && matches!(target, Target::Choice(_) | Target::Setting(_)) {
                self.pointer_focus(target);
            }
        }
        vec![]
    }

    /// Opens an app or input chosen on a paired phone or computer.
    pub fn web_launch(&mut self, id: &str) -> Vec<Effect> {
        if self.launching || self.web_private() {
            return vec![];
        }
        if self.inventory.apps.iter().any(|app| app.id == id)
            || self.inventory.inputs.iter().any(|input| input.id == id)
        {
            return vec![Effect::Launch(id.to_owned())];
        }
        vec![]
    }

    /// A System or Remote action from a paired device, as pressing its row does.
    pub fn web_action(&mut self, action: &str) -> Vec<Effect> {
        match action {
            "refresh" => vec![Effect::Reload],
            "reset_icons" => {
                self.reset_icon_cache = true;
                vec![]
            }
            a if a.starts_with("buttons_") && self.web_buttons.command(a) => {
                self.dirty = true;
                vec![Effect::ButtonMapper(true)]
            }
            a if a.starts_with("shortcut_") && self.web_buttons.shortcut_visible() => {
                self.request_shortcut(&a["shortcut_".len()..])
            }
            a if a.starts_with("switcher_") => {
                self.request_switcher(Destination::Switcher, &a["switcher_".len()..], true)
            }
            a if a.starts_with("quick_") => {
                self.request_switcher(Destination::Quick, &a["quick_".len()..], true)
            }
            a if a.starts_with("advanced_") => {
                self.request_switcher(Destination::Advanced, &a["advanced_".len()..], true)
            }
            "tv_input" => self.toggle_tv_input(),
            // The page's System tab reads the input registration like the TV's System section.
            "tv_input_status" if self.tv_input == TvInput::Unknown => {
                self.tv_input = TvInput::Busy;
                self.dirty = true;
                vec![Effect::TvInput(None)]
            }
            "update" if !self.update_busy() => {
                if let Some(version) = self.available_update.clone() {
                    self.update = crate::update::InstallStatus::Downloading(0);
                    vec![Effect::UpdateDownload(version)]
                } else {
                    self.update = crate::update::InstallStatus::Idle;
                    self.update_status = crate::update::Status::Checking;
                    self.update_check_requested = true;
                    self.dirty = true;
                    vec![]
                }
            }
            _ => vec![],
        }
    }

    fn finish_background_delete(&mut self, id: &str) {
        let index = self
            .background_ids()
            .position(|known| known == id)
            .unwrap_or(0);
        let focused = match self.focus {
            Target::Background(index) => self.background_id(index).map(str::to_owned),
            _ => None,
        };
        self.wallpapers.retain(|item| item.id != id);
        if BACKGROUNDS.iter().any(|(known, _)| *known == id) {
            self.preferences.deleted_backgrounds.push(id.to_owned());
        }
        if matches!(&self.overlay, Some(Overlay::BackgroundOptions { id: current, .. } | Overlay::BackgroundDelete { id: current, .. }) if current == id)
        {
            self.overlay = None;
            self.panel_started = None;
            self.focus = Target::Background(index.min(self.background_count().saturating_sub(1)));
            self.pointer = false;
        } else if let Some(focused) = focused {
            self.focus = self.background_target(&focused);
        }
        self.pressed = None;
        self.notify(self.preferences.language.t("backgroundDeleted"));
    }

    pub fn set_wallpapers(&mut self, wallpapers: Vec<crate::wallpapers::Wallpaper>) {
        // A newly uploaded ID can sort before existing entries. Keep the focused
        // image, rather than moving the pointer's target to a different photograph.
        let focused_id = if let Target::Background(index) = self.focus {
            self.background_id(index).map(str::to_owned)
        } else {
            None
        };
        self.wallpapers = wallpapers;
        if let Some(
            Overlay::BackgroundOptions { id, restore } | Overlay::BackgroundDelete { id, restore },
        ) = &self.overlay
            && !self.background_ids().any(|known| known == id)
        {
            let index = if let Target::Background(index) = restore {
                *index
            } else {
                0
            };
            self.focus = Target::Background(index.min(self.background_count().saturating_sub(1)));
            self.overlay = None;
            self.panel_started = None;
            self.pressed = None;
            self.pointer = false;
        }
        if let Some(id) = focused_id {
            let index = (0..self.background_count())
                .find(|&i| self.background_id(i) == Some(id.as_str()))
                .unwrap_or(0);
            self.focus = Target::Background(index);
        }
        self.dirty = true;
    }

    pub fn widget_choices(&self, shortcuts: bool) -> Vec<Target> {
        let mut choices = Vec::new();
        let can_create = self.preferences.custom_tiles.len() < crate::model::TILE_LIMIT;
        if shortcuts && can_create {
            choices.push(Target::NewShortcut);
        }
        let mut show_shortcuts = can_create;
        for widget in self.preferences.addable_widgets() {
            let shortcut = matches!(widget, HomeWidget::Shortcut(_));
            show_shortcuts |= shortcut;
            if shortcuts == shortcut {
                choices.push(Target::AddWidget(widget));
            }
        }
        if !shortcuts && show_shortcuts {
            choices.push(Target::ShortcutCatalog);
        }
        choices
    }

    fn open_widget_catalog(&mut self, cell: usize) {
        self.overlay = Some(Overlay::WidgetCatalog {
            shortcuts: false,
            cell,
            offset: 0,
            restore: self.focus.clone(),
        });
        self.focus = self
            .widget_choices(false)
            .into_iter()
            .next()
            .unwrap_or(Target::CloseDialog);
        self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
    }

    // The shortcut rows stay visible until the mapper is ready to listen.
    // Keep focus on the mapper so it follows the captured button into its editor.
    fn remote_shortcuts_focusable(&self) -> bool {
        self.buttons.shortcut_visible() && self.buttons.model.as_ref().is_some_and(|m| !m.busy)
    }

    fn section_entry(&self) -> Target {
        match self.section {
            1 => Target::Background(
                (0..self.background_count())
                    .position(|index| {
                        self.background_id(index) == Some(self.preferences.background.as_str())
                    })
                    .unwrap_or(0),
            ),
            WIDGETS_SECTION => Target::WidgetAdd,
            INPUTS_SECTION => self
                .inventory
                .inputs
                .first()
                .map_or(Target::Setting(3), |input| {
                    Target::InputMode(input.id.clone())
                }),
            APPS_SECTION => self
                .apps()
                .first()
                .map_or(Target::Sidebar(APPS_SECTION), |app| {
                    Target::App(app.id.clone())
                }),
            SYSTEM_SECTION => self.update_target(),
            REMOTE_SECTION if self.remote_shortcuts_focusable() => {
                Target::Setting(REMOTE_SHORTCUT_ROW)
            }
            REMOTE_SECTION => Target::Choice(
                self.buttons
                    .model
                    .as_ref()
                    .map_or(1, crate::button_mapper::first_row),
            ),
            CONTROL_CENTER_SECTION => Target::Setting(WEB_ACCESS_SETTING),
            CONTENT_SECTION => Target::ContentJellyfin,
            _ => Target::Setting(1),
        }
    }

    pub fn control_center_targets(&self) -> Vec<Target> {
        let mut targets = vec![Target::TvSettings, Target::LumaSettings];
        if self.preferences.guest_wifi {
            targets.push(Target::GuestWifiShortcut);
        }
        if self.preferences.web_access {
            targets.push(Target::PairingShortcut);
        }
        targets
    }

    fn animate_panel(&mut self) {
        if !self.preferences.reduced_motion {
            self.panel_started = Some(Instant::now());
        }
    }

    /// Typed secrets never outlive the screen they were typed on.
    fn leave_sign_in(&mut self) {
        self.leave_connection();
    }

    fn close_subpage(&mut self) -> Vec<Effect> {
        self.leave_sign_in();
        self.stock_search = Default::default();
        if self.subpage == Some(Subpage::WeatherLocation) {
            self.weather.cancel_search();
        }
        self.panel_started = None;
        self.pointer = false;
        let mut effects = Vec::new();
        let next = match self.subpage.take() {
            Some(Subpage::Connection(id)) => {
                self.subpage = Some(Subpage::Lua(id));
                Target::Connection(id)
            }
            Some(Subpage::Lua(id)) => {
                Target::WidgetCell(self.preferences.widget_position(HomeWidget::Lua(id)).cell())
            }
            Some(Subpage::Market(widget) | Subpage::WidgetPosition(widget)) => {
                Target::WidgetCell(self.preferences.widget_position(widget).cell())
            }
            Some(Subpage::Greeting) => {
                Target::WidgetCell(self.preferences.greeting_position.cell())
            }
            Some(Subpage::DateFormat) => {
                self.subpage = Some(Subpage::Greeting);
                Target::DateFormat
            }
            Some(Subpage::Weather) => {
                Target::WidgetCell(self.preferences.widget_position(self.active_weather).cell())
            }
            Some(Subpage::ShortcutEdit { cell, .. }) => Target::WidgetCell(cell),
            Some(Subpage::Clock) => Target::Setting(1),
            Some(Subpage::ClockFormat) => {
                self.subpage = Some(Subpage::Clock);
                Target::ClockFormat
            }
            Some(Subpage::TimeFormat) => {
                self.subpage = Some(Subpage::Clock);
                Target::ClockTimeFormat
            }
            Some(Subpage::InputIcons(id)) => {
                self.subpage = Some(Subpage::Input(id));
                Target::InputIcon
            }
            Some(Subpage::Input(id)) => {
                self.section = INPUTS_SECTION;
                Target::InputMode(id)
            }
            Some(Subpage::WeatherLocation) => {
                self.subpage = Some(Subpage::Weather);
                Target::WeatherLocation
            }
            Some(Subpage::Temperature) => {
                self.subpage = Some(Subpage::Weather);
                Target::WeatherTemperature
            }
            Some(Subpage::WeatherStyle) => {
                self.subpage = Some(Subpage::Weather);
                Target::WeatherStyle
            }
            Some(Subpage::WeatherIcons) => {
                self.subpage = Some(if self.active_weather == HomeWidget::WeatherForecast {
                    Subpage::Weather
                } else {
                    Subpage::WeatherStyle
                });
                Target::WeatherIcons
            }
            Some(Subpage::Attributions) => Target::Attributions,
            Some(Subpage::RemoteShortcut) => Target::Setting(REMOTE_SHORTCUT_ROW),
            Some(Subpage::SwitcherShortcut) => Target::Setting(SWITCHER_ROW),
            Some(Subpage::QuickShortcut) => Target::Setting(QUICK_ROW),
            Some(Subpage::AdvancedShortcut) => Target::Setting(ADVANCED_ROW),
            Some(Subpage::Language) => Target::Setting(4),
            Some(Subpage::TextRendering) => Target::Setting(7),
            Some(Subpage::WallpaperRotation) => Target::WallpaperCycle,
            Some(Subpage::AppSorting) => {
                self.subpage = Some(Subpage::AppDrawer);
                Target::Setting(10)
            }
            Some(Subpage::AppDrawerStyle) => {
                self.subpage = Some(Subpage::AppDrawer);
                Target::Setting(15)
            }
            Some(Subpage::WebAccess) => Target::Setting(WEB_ACCESS_SETTING),
            Some(Subpage::GuestWifi) => Target::GuestWifiSettings,
            Some(Subpage::AppDrawer) => Target::Setting(13),
            Some(Subpage::AppSwitcher) => Target::Setting(APP_SWITCHER_SETTING),
            Some(Subpage::SwitcherStyle) => {
                self.subpage = Some(Subpage::AppSwitcher);
                Target::SwitcherStyle
            }
            Some(Subpage::Jellyfin) => {
                effects = self.jellyfin_leave();
                self.section = CONTENT_SECTION;
                Target::ContentJellyfin
            }
            None => Target::Sidebar(self.section),
        };
        self.focus = next;
        self.scroll = 0.;
        self.dirty = true;
        effects
    }

    pub fn button_reply(
        &mut self,
        job: crate::button_mapper::Job,
        reply: magic_mapper_runtime::editor::Reply,
    ) {
        let paired = job.paired;
        let edit = match &job.request {
            magic_mapper_runtime::editor::Request::Configure(v) => Destination::edit(v),
            _ => None,
        };
        let session = if paired {
            &mut self.web_buttons
        } else {
            &mut self.buttons
        };
        use magic_mapper_runtime::editor::Request as MapperRequest;
        let status = matches!(job.request, MapperRequest::Status);
        let mut edit_notice = None;
        for (destination, shortcut, notice) in [
            (
                Destination::Switcher,
                &mut self.switcher_shortcut,
                &mut self.switcher_notice,
            ),
            (
                Destination::Quick,
                &mut self.quick_shortcut,
                &mut self.quick_notice,
            ),
            (
                Destination::Advanced,
                &mut self.advanced_shortcut,
                &mut self.advanced_notice,
            ),
        ] {
            if let Ok(result) = &reply
                && result["status"]["config"].is_object()
            {
                *shortcut = destination.current(&result["status"]["config"]);
                if shortcut == "conflict" {
                    *notice = Some("shortcutConflict");
                } else if !status || !job.prefetch {
                    *notice = None;
                }
            }
            if edit == Some(destination) {
                *notice = match &reply {
                    Err(_) => Some("shortcutUnavailable"),
                    Ok(r) if r["switcherConflict"] == true || r["stale"] == true => {
                        Some("shortcutConflict")
                    }
                    _ => None,
                };
                edit_notice = *notice;
            }
        }
        let job_request_is_apps = matches!(job.request, MapperRequest::Apps);
        let reset = job.reset.is_some();
        let reset_applied = reset && reply.as_ref().is_ok_and(|r| r["stale"] != true);
        let lifecycle = reset_applied
            || (reply.is_ok()
                && (job.startup.is_some()
                    || matches!(
                        job.request,
                        MapperRequest::Stop | MapperRequest::Start | MapperRequest::Install
                    )));
        let refresh = lifecycle
            || reset
            || matches!(
                job.request,
                MapperRequest::Import(_) | MapperRequest::Configure(_)
            );
        let settings_change = matches!(job.request, MapperRequest::Settings(_));
        let shortcut = reply
            .as_ref()
            .ok()
            .and_then(|r| r["shortcut"].as_str())
            .filter(|&value| {
                value == "conflict"
                    || crate::web_settings::SHORTCUT_OPTIONS
                        .iter()
                        .any(|&(key, _)| key == value)
            })
            .map(str::to_owned);
        // Leaving the originating menu cannot undo a completed reset. Invalidate
        // the other editor and shortcut even if this session has since closed.
        let current = session.complete(job, reply);
        if !paired && let Some(key) = edit_notice {
            self.notify(self.preferences.language.t(key));
        }
        if !current && !reset_applied {
            return;
        }
        if !paired && let Some(destination) = edit {
            let page = match destination {
                Destination::Switcher => Subpage::SwitcherShortcut,
                Destination::Quick => Subpage::QuickShortcut,
                Destination::Advanced => Subpage::AdvancedShortcut,
            };
            self.finish_shortcut_picker(page, edit_notice.is_none());
        }
        self.dirty = true;
        if lifecycle {
            if paired {
                self.reset_tv_mapper();
            } else {
                self.web_buttons.model = None;
            }
        }
        if paired && (refresh || settings_change) {
            self.buttons.discard_prefetch();
        }
        if self.shortcut != "busy" {
            if refresh {
                self.shortcut = "unknown".into();
            } else if status && !paired && self.buttons.shortcut_visible() {
                self.shortcut = shortcut.unwrap_or_else(|| "unknown".into());
            }
        }
        if !job_request_is_apps {
            self.refresh_mapper_apps();
        }
        if !paired
            && self.remote_page()
            && self.overlay.is_none()
            && matches!(self.focus, Target::Choice(_))
        {
            if (status || lifecycle) && !self.buttons.nested() {
                self.focus = self.section_entry();
            } else {
                self.button_focus();
            }
        }
    }

    fn reset_tv_mapper(&mut self) {
        if self.text_input_active() && self.keyboard_field == TextField::MapperSearch {
            self.finish_text_input();
        }
        if matches!(self.overlay, Some(Overlay::MapperReset { .. })) {
            self.back();
        }
        self.buttons.leave();
        if matches!(
            self.subpage,
            Some(
                Subpage::RemoteShortcut
                    | Subpage::SwitcherShortcut
                    | Subpage::QuickShortcut
                    | Subpage::AdvancedShortcut
            )
        ) {
            self.close_subpage();
        }
        if self.editing_mapper() {
            self.focus = self.section_entry();
        }
    }

    fn button_focus(&mut self) {
        if let Some(m) = &self.buttons.model {
            self.focus = Target::Choice(
                m.keyboard
                    .as_ref()
                    .map_or_else(|| m.selection(), |k| k.focus),
            );
        }
    }
    fn button_input(
        &mut self,
        action: impl FnOnce(&mut magic_mapper_runtime::editor::Model),
    ) -> Vec<Effect> {
        self.dirty = true;
        let Some(m) = &mut self.buttons.model else {
            return vec![];
        };
        if m.busy {
            return vec![];
        }
        if let Target::Choice(i) = self.focus {
            if let Some(k) = &mut m.keyboard {
                k.focus = i.min(k.keys().len() - 1);
            } else if crate::button_mapper::visible_rows(m).any(|index| index == i) {
                m.select(i);
            } else {
                return vec![];
            }
        }
        action(m);
        crate::button_mapper::adapt_panel(m, &mut self.buttons.feedback, None);
        if m.exit {
            m.exit = false;
            self.focus = Target::Sidebar(REMOTE_SECTION);
            return vec![];
        }
        let pending = m.next.is_some();
        self.buttons.trim_searches();
        self.button_focus();
        if pending {
            vec![Effect::ButtonMapper(false)]
        } else {
            vec![]
        }
    }
    /// Whether the scene is mirrored (see view::Scene::mirror).
    pub fn layout_rtl(&self) -> bool {
        self.preferences.language.is_rtl()
    }

    pub fn direction(&mut self, direction: Direction, controls: &[Control]) -> Vec<Effect> {
        if self.hardware_editing() {
            use sdl2::keyboard::{Keycode, Mod};
            match direction {
                Direction::Left => {
                    self.edit_key(Keycode::Left, Mod::NOMOD);
                    return vec![];
                }
                Direction::Right => {
                    self.edit_key(Keycode::Right, Mod::NOMOD);
                    return vec![];
                }
                Direction::Up | Direction::Down => {
                    let mut pending = self.finish_text_input();
                    pending.extend(self.direction(direction, controls));
                    return pending;
                }
            }
        }
        // Navigation is defined on the left-to-right layout; a mirrored scene
        // swaps what Left and Right mean on screen. The Latin on-screen
        // keyboard keeps its left-to-right keys.
        let screen_direction = direction;
        let swap = self.layout_rtl() && !matches!(self.overlay, Some(Overlay::Keyboard));
        let direction = match direction {
            Direction::Left if swap => Direction::Right,
            Direction::Right if swap => Direction::Left,
            other => other,
        };
        self.pointer = false;
        self.dirty = true;
        if self.page == Page::Apps && self.overlay.is_none() && self.moving.is_none() {
            let current = self.focus.clone();
            self.remember_home_target(&current);
        }
        if matches!(self.overlay, Some(Overlay::LuaDetail { .. })) {
            self.navigate_lua_detail(direction);
            return vec![];
        }
        if let Some(Overlay::WhatsNew {
            page,
            confirming: false,
            ..
        }) = self.overlay
        {
            self.navigate_whats_new(page, direction);
            return vec![];
        }
        if matches!(self.overlay, Some(Overlay::ContentDetails)) {
            return self.content_direction(direction, controls);
        }
        if matches!(self.overlay, Some(Overlay::Discover)) {
            return self.discovery_direction(direction, controls);
        }
        if self.overlay.is_none()
            && matches!(self.subpage, Some(Subpage::ShortcutEdit { .. }))
            && matches!(self.focus, Target::ShortcutMethod | Target::ShortcutIcon)
            && matches!(direction, Direction::Left | Direction::Right)
        {
            self.cycle_shortcut(matches!(direction, Direction::Left));
            return vec![];
        }
        if self.overlay.is_none()
            && self.page == Page::Settings
            && self.subpage == Some(Subpage::Attributions)
            && self.focus == Target::AttributionText
        {
            match direction {
                Direction::Up => self.scroll_attributions(controls, -180.),
                Direction::Down => self.scroll_attributions(controls, 180.),
                Direction::Left => return self.close_subpage(),
                Direction::Right => {}
            }
            return vec![];
        }
        if self.overlay.is_none()
            && self.page == Page::Settings
            && self.section == WIDGETS_SECTION
            && self.subpage.is_none()
            && let Target::WidgetCell(index) = self.focus
        {
            let target = match direction {
                Direction::Left if index % HOME_GRID_COLUMNS == 0 => {
                    Target::Sidebar(WIDGETS_SECTION)
                }
                Direction::Up if index < HOME_GRID_COLUMNS => {
                    if index < HOME_GRID_COLUMNS / 2 {
                        Target::WidgetReset
                    } else {
                        Target::WidgetAdd
                    }
                }
                _ => Target::WidgetCell(direction.widget_cell(index)),
            };
            self.focus(target, controls);
            return vec![];
        }
        if self.overlay.is_none()
            && self.page == Page::Settings
            && self.section == WIDGETS_SECTION
            && self.subpage.is_none()
            && matches!(self.focus, Target::WidgetAdd | Target::WidgetReset)
        {
            let target = match direction {
                Direction::Left if self.focus == Target::WidgetAdd => Target::WidgetReset,
                Direction::Left => Target::Sidebar(WIDGETS_SECTION),
                Direction::Right => Target::WidgetAdd,
                Direction::Up => Target::SettingsMenu,
                Direction::Down => Target::WidgetCell(0),
            };
            self.focus(target, controls);
            return vec![];
        }
        if self.overlay.is_none()
            && matches!(self.subpage, Some(Subpage::WidgetPosition(_)))
            && let Target::Choice(index) = self.focus
        {
            let next = direction.widget_cell(index);
            self.focus(Target::Choice(next), controls);
            self.widget_position_cell = next;
            return vec![];
        }
        if matches!(self.overlay, Some(Overlay::Inputs | Overlay::Settings)) {
            let targets: Vec<_> = if matches!(self.overlay, Some(Overlay::Inputs)) {
                self.inventory
                    .inputs
                    .iter()
                    .filter(|input| self.preferences.input_visible(input))
                    .map(|input| Target::Input(input.id.clone()))
                    .collect()
            } else {
                self.control_center_targets()
            };
            if let Some(index) = targets.iter().position(|target| *target == self.focus) {
                let next = if matches!(self.overlay, Some(Overlay::Settings)) {
                    // Controls occupy the rightmost two columns, with partial rows aligned right.
                    let columns = CONTROL_CENTER_TILE_COLUMNS;
                    let row_start = index / columns * columns;
                    let row_items = (targets.len() - row_start).min(columns);
                    let column = columns - row_items + index % columns;
                    match direction {
                        Direction::Up if row_start >= columns => row_start - columns + column,
                        Direction::Down if row_start + columns < targets.len() => {
                            let next_start = row_start + columns;
                            let next_items = (targets.len() - next_start).min(columns);
                            next_start
                                + column
                                    .saturating_sub(columns - next_items)
                                    .min(next_items - 1)
                        }
                        Direction::Left if index > row_start => index - 1,
                        Direction::Right if index + 1 < row_start + row_items => index + 1,
                        _ => index,
                    }
                } else {
                    match direction {
                        Direction::Up => index.saturating_sub(1),
                        Direction::Down => (index + 1).min(targets.len() - 1),
                        _ => index,
                    }
                };
                self.focus = targets[next].clone();
            }
            return vec![];
        }
        if matches!(self.overlay, Some(Overlay::SystemKeyboard)) {
            // The TV keyboard owns its arrows until Done/Back dismisses it.
            return vec![];
        }
        if matches!(
            self.overlay,
            Some(
                Overlay::WallpaperUpload
                    | Overlay::TileEditor
                    | Overlay::WebAccessPair
                    | Overlay::GuestWifi { .. }
            )
        ) {
            return vec![];
        }
        if let Some(id) = self.moving.clone() {
            let mut ids = self.preferences.favorites(&self.inventory.apps);
            let slots: Vec<_> = ids
                .iter()
                .enumerate()
                .filter_map(|(index, id)| {
                    (!self.preferences.hidden.contains(id)
                        && self.inventory.apps.iter().any(|app| &app.id == id))
                    .then_some(index)
                })
                .collect();
            if let Some(index) = slots.iter().position(|slot| ids[*slot] == id) {
                let next = match direction {
                    Direction::Left => index.saturating_sub(1),
                    Direction::Right => (index + 1).min(slots.len() - 1),
                    _ => index,
                };
                if next != index {
                    ids.swap(slots[index], slots[next]);
                    self.preferences.favorites = Some(ids);
                    self.dirty = true;
                    return vec![Effect::Save];
                }
            }
            return vec![];
        }
        if self.overlay.is_none() {
            if self.page == Page::Home
                && (self.navigate_history(direction, controls)
                    || self.navigate_home_widgets(screen_direction, controls))
            {
                return vec![];
            }
            if self.page == Page::Apps
                && let Target::DockApp(id) = &self.focus
            {
                let apps = self.dock_apps();
                if let Some(index) = apps.iter().position(|app| &app.id == id) {
                    let target = match direction {
                        Direction::Up => {
                            if index < 3 {
                                self.first_input_target()
                            } else {
                                Target::SettingsMenu
                            }
                        }
                        Direction::Down => self
                            .apps()
                            .get(index.min(self.apps().len().saturating_sub(1)))
                            .map_or_else(|| self.focus.clone(), |app| Target::App(app.id.clone())),
                        Direction::Left => {
                            Target::DockApp(apps[(index + apps.len() - 1) % apps.len()].id.clone())
                        }
                        Direction::Right => {
                            Target::DockApp(apps[(index + 1) % apps.len()].id.clone())
                        }
                    };
                    if matches!(direction, Direction::Up) {
                        self.open(0);
                    }
                    self.focus(target, controls);
                    return vec![];
                }
            }
            if matches!(
                self.focus,
                Target::Input(_) | Target::InputsMenu | Target::SettingsMenu
            ) {
                let mut targets: Vec<_> = self
                    .inventory
                    .inputs
                    .iter()
                    .filter(|input| self.preferences.input_visible(input))
                    .map(|input| Target::Input(input.id.clone()))
                    .collect();
                targets.push(Target::SettingsMenu);
                let index = targets
                    .iter()
                    .position(|target| *target == self.focus)
                    .unwrap_or(0);
                match direction {
                    Direction::Left => {
                        self.focus(targets[index.saturating_sub(1)].clone(), controls)
                    }
                    Direction::Right => self.focus(
                        targets[(index + 1).min(targets.len() - 1)].clone(),
                        controls,
                    ),
                    Direction::Down if self.subpage == Some(Subpage::WebAccess) => {
                        self.focus(Target::WebAccessPair, controls)
                    }
                    Direction::Down
                        if matches!(
                            self.subpage,
                            Some(Subpage::Lua(_) | Subpage::Connection(_) | Subpage::AppSwitcher)
                        ) =>
                    {
                        if let Some(first) = controls.iter().find(|row| row.scrollable) {
                            self.focus(first.target.clone(), controls);
                        }
                    }
                    Direction::Down if self.page == Page::Home && self.dock_apps().is_empty() => {
                        self.open(1);
                        self.focus = self.first_content();
                    }
                    Direction::Down => self.focus(
                        if self.page == Page::Home
                            && self.preferences.weather_visible()
                            && self.preferences.weather_location.is_none()
                        {
                            Target::WeatherConfigure
                        } else {
                            self.first_content()
                        },
                        controls,
                    ),
                    Direction::Up => {}
                }
                return vec![];
            }
            if self.managing_apps()
                && let Target::App(id) = &self.focus
            {
                let apps = self.apps();
                if let Some(index) = apps.iter().position(|app| &app.id == id) {
                    let target = match direction {
                        Direction::Left if index % 3 == 0 => Target::Sidebar(APPS_SECTION),
                        Direction::Left => Target::App(apps[index - 1].id.clone()),
                        Direction::Up if index < 3 => Target::SettingsMenu,
                        Direction::Up => Target::App(apps[index - 3].id.clone()),
                        Direction::Down if (index / 3 + 1) * 3 < apps.len() => {
                            Target::App(apps[(index + 3).min(apps.len() - 1)].id.clone())
                        }
                        Direction::Right => {
                            Target::App(apps[(index + 1).min(apps.len() - 1)].id.clone())
                        }
                        _ => return vec![],
                    };
                    self.focus(target, controls);
                    return vec![];
                }
            }
            if self.page == Page::Home && self.focus == Target::WeatherConfigure {
                match direction {
                    Direction::Down
                        if self.focus == Target::WeatherConfigure
                            && !self.dock_apps().is_empty() =>
                    {
                        self.focus(self.first_content(), controls)
                    }
                    Direction::Down => {
                        self.open(1);
                        self.focus = self.first_content();
                    }
                    Direction::Up => self.focus(self.first_input_target(), controls),
                    _ => {}
                }
                return vec![];
            }
            if self.page == Page::Home
                && let Target::App(id) = &self.focus
            {
                let apps = self.apps();
                if let Some(index) = apps.iter().position(|app| &app.id == id) {
                    match direction {
                        Direction::Left | Direction::Right => {
                            let next = if matches!(direction, Direction::Left) {
                                (index + apps.len() - 1) % apps.len()
                            } else {
                                (index + 1) % apps.len()
                            };
                            let id = apps[next].id.clone();
                            self.focus(Target::App(id), controls);
                        }
                        Direction::Up => self.focus(
                            if index < 3 {
                                self.first_input_target()
                            } else {
                                Target::SettingsMenu
                            },
                            controls,
                        ),
                        Direction::Down
                            if self.drawer_apps().is_empty() && self.home_rows().is_empty() => {}
                        Direction::Down => {
                            self.open(1);
                            self.focus = self.first_content();
                        }
                    }
                    return vec![];
                }
            }
            if self.page == Page::Apps
                && let Target::HomeRowRetry(row) = self.focus
            {
                let rows = self.home_rows();
                if let Some(position) = rows.iter().position(|entry| entry.kind.index() == row) {
                    let target = match direction {
                        Direction::Up if position == 0 => {
                            let target = self.home_favorites_target(0);
                            self.open(0);
                            target
                        }
                        Direction::Up => rows
                            .get(position - 1)
                            .and_then(|entry| self.home_row_target_at_visible_column(entry.kind, 0))
                            .unwrap_or_else(|| self.first_content()),
                        Direction::Down => rows
                            .get(position + 1)
                            .and_then(|entry| self.home_row_target_at_visible_column(entry.kind, 0))
                            .or_else(|| self.apps().first().map(|app| Target::App(app.id.clone())))
                            .unwrap_or_else(|| self.focus.clone()),
                        Direction::Left | Direction::Right => self.focus.clone(),
                    };
                    self.focus(target, controls);
                }
                return vec![];
            }
            if self.page == Page::Apps
                && let Target::HomeRowItem(row, item) = self.focus.clone()
            {
                let rows = self.home_rows();
                if let Some((position, row_data)) = rows
                    .iter()
                    .enumerate()
                    .find(|(_, row_data)| row_data.kind.index() == row)
                    && let Some(column) = row_data
                        .items
                        .iter()
                        .position(|item_data| item_data.id == item)
                {
                    let max_start = row_data
                        .items
                        .len()
                        .saturating_sub(crate::discovery::VISIBLE_CARDS);
                    let start = self.home_row_start(row).min(max_start);
                    let visible_column = column.saturating_sub(start);
                    let target = match direction {
                        Direction::Left => row_data
                            .items
                            .get(column.saturating_sub(1))
                            .map(|item| Target::HomeRowItem(row, item.id.clone())),
                        Direction::Right => row_data
                            .items
                            .get((column + 1).min(row_data.items.len() - 1))
                            .map(|item| Target::HomeRowItem(row, item.id.clone())),
                        Direction::Up if position == 0 => {
                            let target = self.home_favorites_target(visible_column);
                            self.open(0);
                            Some(target)
                        }
                        Direction::Up => rows.get(position - 1).and_then(|entry| {
                            self.home_row_target_at_visible_column(entry.kind, visible_column)
                        }),
                        Direction::Down => rows
                            .get(position + 1)
                            .and_then(|entry| {
                                self.home_row_target_at_visible_column(entry.kind, visible_column)
                            })
                            .or_else(|| {
                                let apps = self.apps();
                                apps.get(visible_column.min(apps.len().saturating_sub(1)))
                                    .map(|app| Target::App(app.id.clone()))
                            })
                            .or(Some(self.focus.clone())),
                    };
                    if let Some(target) = target {
                        self.focus(target, controls);
                    }
                }
                return vec![];
            }
            let pairing_rows;
            let stock_rows;
            let setting_rows: Option<&[Target]> = match self.subpage {
                Some(Subpage::WebAccess | Subpage::Lua(_) | Subpage::Connection(_)) => {
                    // Follow the rendered device list, including rows scrolled above the header.
                    pairing_rows = controls
                        .iter()
                        .filter(|row| row.scrollable)
                        .map(|row| row.target.clone())
                        .collect::<Vec<_>>();
                    Some(&pairing_rows)
                }
                Some(Subpage::Market(kind)) if kind.kind() == HomeWidget::Crypto => {
                    Some(&[Target::MarketSymbol(kind), Target::MarketCurrency])
                }
                Some(Subpage::Market(kind)) => {
                    stock_rows = std::iter::once(Target::MarketSymbol(kind))
                        .chain([Target::StockSearch])
                        .chain(
                            self.stock_search
                                .results
                                .iter()
                                .map(|listing| Target::StockResult(listing.symbol.clone())),
                        )
                        .collect::<Vec<_>>();
                    Some(&stock_rows)
                }
                Some(Subpage::Greeting) => Some(&[
                    Target::DateToggle,
                    Target::DateFormat,
                    Target::GreetingName,
                    Target::GreetingNameReset,
                ]),
                Some(Subpage::Weather) if self.active_weather == HomeWidget::WeatherForecast => {
                    Some(&[
                        Target::WeatherLocation,
                        Target::WeatherTemperature,
                        Target::WeatherShowIcon,
                        Target::WeatherIcons,
                        Target::WeatherSize,
                    ])
                }
                Some(Subpage::Weather) => Some(&[
                    Target::WeatherLocation,
                    Target::WeatherTemperature,
                    Target::WeatherStyle,
                    Target::WeatherSize,
                ]),
                Some(Subpage::WeatherStyle) => Some(&[
                    Target::WeatherShowLocation,
                    Target::WeatherShowIcon,
                    Target::WeatherIcons,
                    Target::Choice(0),
                    Target::Choice(1),
                    Target::Choice(2),
                ]),
                Some(Subpage::Clock) => Some(&[Target::ClockFormat, Target::ClockTimeFormat]),
                Some(Subpage::AppSwitcher) => Some(&[Target::SwitcherStyle, Target::SwitcherClock]),
                _ => None,
            };
            if let Some(rows) = setting_rows
                && let Some(index) = rows.iter().position(|target| *target == self.focus)
            {
                match direction {
                    Direction::Left => return self.close_subpage(),
                    Direction::Up => self.focus(
                        if index == 0 {
                            Target::SettingsMenu
                        } else {
                            rows[index - 1].clone()
                        },
                        controls,
                    ),
                    Direction::Down if index + 1 < rows.len() => {
                        self.focus(rows[index + 1].clone(), controls)
                    }
                    Direction::Right
                        if matches!(
                            self.focus,
                            Target::ClockFormat
                                | Target::SwitcherStyle
                                | Target::LuaField(..)
                                | Target::ConnectionField(_)
                                | Target::LuaSize(_)
                                | Target::ClockTimeFormat
                                | Target::DateFormat
                                | Target::GreetingName
                                | Target::WeatherLocation
                                | Target::WeatherTemperature
                                | Target::WeatherStyle
                                | Target::WeatherIcons
                                | Target::MarketSymbol(_)
                                | Target::StockSearch
                                | Target::MoveWidget(_)
                        ) =>
                    {
                        return self.activate();
                    }
                    _ => {}
                }
                return vec![];
            }
            if self.editing_mapper() {
                if self.buttons.picking_app() {
                    if self.focus == Target::MapperSearch {
                        match direction {
                            Direction::Left => return self.back(),
                            Direction::Right => return self.activate(),
                            Direction::Down if self.buttons.has_results() => self.button_focus(),
                            _ => {}
                        }
                        return vec![];
                    }
                    if self.focus == Target::Choice(0) && matches!(direction, Direction::Up) {
                        self.focus = Target::MapperSearch;
                        return vec![];
                    }
                }
                if self.buttons.shortcut_visible()
                    && let Some(m) = &self.buttons.model
                {
                    let first = Target::Choice(crate::button_mapper::first_row(m));
                    if let Target::Setting(row @ REMOTE_SHORTCUT_ROW..=ADVANCED_ROW) = self.focus {
                        match direction {
                            Direction::Left => return self.back(),
                            Direction::Right => return self.activate(),
                            Direction::Up if row > REMOTE_SHORTCUT_ROW => {
                                self.focus = Target::Setting(row - 1);
                                self.dirty = true;
                            }
                            Direction::Down if row < ADVANCED_ROW => {
                                self.focus = Target::Setting(row + 1);
                                self.dirty = true;
                            }
                            Direction::Down if !m.busy => {
                                self.focus = first;
                                self.dirty = true;
                            }
                            _ => {}
                        }
                        return vec![];
                    }
                    if self.focus == first
                        && matches!(direction, Direction::Up)
                        && self.remote_shortcuts_focusable()
                    {
                        self.focus = Target::Setting(ADVANCED_ROW);
                        self.dirty = true;
                        return vec![];
                    }
                }
                if matches!(self.focus, Target::Choice(_)) {
                    return self.button_input(|m| crate::button_mapper::navigate(m, direction));
                }
            }
            if let Target::Choice(index) = self.focus {
                let count = match self.subpage {
                    Some(Subpage::WallpaperRotation) => {
                        crate::wallpaper_cycle::Interval::choices().count()
                    }
                    Some(Subpage::ClockFormat) => crate::model::CLOCK_FORMATS.len(),
                    Some(
                        Subpage::TimeFormat
                        | Subpage::Temperature
                        | Subpage::TextRendering
                        | Subpage::AppSorting
                        | Subpage::AppDrawerStyle,
                    ) => 2,
                    Some(Subpage::SwitcherStyle) => crate::model::SwitcherStyle::ALL.len(),
                    Some(Subpage::WeatherIcons) => crate::model::WeatherIconStyle::ALL.len(),
                    Some(Subpage::InputIcons(_)) => crate::model::INPUT_ICONS.len() + 1,
                    Some(Subpage::RemoteShortcut) => crate::web_settings::SHORTCUT_OPTIONS.len(),
                    Some(
                        Subpage::SwitcherShortcut
                        | Subpage::QuickShortcut
                        | Subpage::AdvancedShortcut,
                    ) => crate::web_settings::switcher_options(self.preferences.language).len(),
                    Some(Subpage::Language) => Language::ALL.len(),
                    Some(Subpage::DateFormat) => crate::model::DateFormat::ALL.len(),
                    _ => 3,
                };
                match direction {
                    Direction::Left => return self.close_subpage(),
                    Direction::Up => self.focus(
                        if index == 0 {
                            Target::SettingsMenu
                        } else {
                            Target::Choice(index - 1)
                        },
                        controls,
                    ),
                    Direction::Down
                        if index + 1 == count
                            && matches!(self.subpage, Some(Subpage::Input(_))) =>
                    {
                        self.focus(Target::InputRename, controls)
                    }
                    Direction::Down => self.focus(Target::Choice((index + 1) % count), controls),
                    Direction::Right => {}
                }
                return vec![];
            }
            if matches!(
                self.focus,
                Target::InputRename | Target::InputNameReset | Target::InputIcon
            ) {
                let mut rows = vec![Target::InputRename];
                if controls.iter().any(|c| c.target == Target::InputNameReset) {
                    rows.push(Target::InputNameReset);
                }
                rows.push(Target::InputIcon);
                let index = rows
                    .iter()
                    .position(|target| *target == self.focus)
                    .unwrap();
                match direction {
                    Direction::Left => return self.close_subpage(),
                    Direction::Up => self.focus(
                        if index == 0 {
                            Target::Choice(2)
                        } else {
                            rows[index - 1].clone()
                        },
                        controls,
                    ),
                    Direction::Down if index + 1 < rows.len() => {
                        self.focus(rows[index + 1].clone(), controls)
                    }
                    Direction::Right if self.focus == Target::InputIcon => return self.activate(),
                    _ => {}
                }
                return vec![];
            }
            if self.page == Page::Settings && self.subpage == Some(Subpage::Jellyfin) {
                if matches!(direction, Direction::Left) {
                    return self.jellyfin_back();
                }
                let targets = self.jellyfin_setting_targets();
                if let Some(index) = targets.iter().position(|target| *target == self.focus) {
                    match direction {
                        Direction::Up if index > 0 => {
                            self.focus(targets[index - 1].clone(), controls);
                        }
                        Direction::Up => self.focus(Target::SettingsMenu, controls),
                        Direction::Down if index + 1 < targets.len() => {
                            self.focus(targets[index + 1].clone(), controls);
                        }
                        Direction::Right
                            if matches!(
                                self.focus,
                                Target::JellyfinPlayback
                                    | Target::JellyfinHomeRow(_)
                                    | Target::JellyfinServer
                                    | Target::JellyfinConnect
                                    | Target::JellyfinUsePassword
                                    | Target::JellyfinUsername
                                    | Target::JellyfinPassword
                                    | Target::JellyfinSignIn
                                    | Target::JellyfinNewCode
                                    | Target::JellyfinDiscovered(_)
                                    | Target::JellyfinRefreshServers
                            ) =>
                        {
                            return self.activate();
                        }
                        _ => {}
                    }
                } else {
                    match direction {
                        Direction::Up => self.focus(Target::SettingsMenu, controls),
                        Direction::Right => return self.activate(),
                        _ => {}
                    }
                }
                return vec![];
            }
            if let Target::Sidebar(index) = self.focus {
                let position = SETTINGS_ORDER
                    .iter()
                    .position(|section| *section == index)
                    .unwrap_or(0);
                match direction {
                    Direction::Right => {
                        let entry = if self.section == 1 {
                            Target::UploadWallpaper
                        } else {
                            self.section_entry()
                        };
                        self.focus(entry, controls);
                    }
                    Direction::Up => self.focus(
                        if position == 0 {
                            Target::SettingsMenu
                        } else {
                            Target::Sidebar(SETTINGS_ORDER[position - 1])
                        },
                        controls,
                    ),
                    Direction::Down => self.focus(
                        Target::Sidebar(SETTINGS_ORDER[(position + 1) % SECTION_COUNT]),
                        controls,
                    ),
                    Direction::Left => {}
                }
                return vec![];
            }
            if (matches!(
                self.focus,
                Target::TileEditor
                    | Target::Tile(_)
                    | Target::GuestWifiSettings
                    | Target::GuestWifiToggle
                    | Target::GuestWifiSsid
                    | Target::GuestWifiPassword
                    | Target::GuestWifiClearPassword
                    | Target::InputMode(_)
                    | Target::WeatherLocation
                    | Target::WeatherTemperature
                    | Target::WeatherStyle
                    | Target::MoveWidget(_)
                    | Target::ContentJellyfin
            ) || (self.focus == Target::Setting(3)
                && self.section == INPUTS_SECTION
                && self.subpage.is_none()))
                && matches!(direction, Direction::Left)
            {
                return self.close_subpage();
            }
            if matches!(
                self.focus,
                Target::Setting(
                    0 | 1
                        | 4
                        | 7
                        | 10
                        | 13
                        | 15
                        | APP_SWITCHER_SETTING
                        | WEB_ACCESS_SETTING
                        | REMOTE_SHORTCUT_ROW
                ) | Target::ContentJellyfin
                    | Target::MoveWidget(_)
                    | Target::InputMode(_)
                    | Target::WeatherLocation
                    | Target::WeatherTemperature
                    | Target::WeatherStyle
                    | Target::Attributions
                    | Target::WhatsNew
                    | Target::GuestWifiSettings
            ) && matches!(direction, Direction::Right)
            {
                return self.activate();
            }
            if self.subpage == Some(Subpage::AppDrawer)
                && matches!(self.focus, Target::Setting(_))
                && matches!(direction, Direction::Left)
            {
                return self.close_subpage();
            }
            if matches!(self.focus, Target::Setting(_) | Target::WhatsNewAutomatic)
                && matches!(direction, Direction::Right)
            {
                return vec![];
            }
            if let Target::InputMode(id) = &self.focus
                && matches!(direction, Direction::Up)
                && self
                    .inventory
                    .inputs
                    .first()
                    .is_some_and(|input| &input.id == id)
            {
                self.focus(Target::SettingsMenu, controls);
                return vec![];
            }
            if self.focus == Target::UpdateNotifications {
                let target = match direction {
                    Direction::Left => self.update_target(),
                    Direction::Right => return vec![],
                    Direction::Up => Target::SettingsMenu,
                    Direction::Down => Target::WhatsNew,
                };
                self.focus(target, controls);
                return vec![];
            }
            if matches!(self.focus, Target::CheckUpdates | Target::InstallUpdate)
                && matches!(direction, Direction::Right)
            {
                self.focus(Target::UpdateNotifications, controls);
                return vec![];
            }
            if (matches!(
                self.focus,
                Target::Setting(1) | Target::CheckUpdates | Target::InstallUpdate
            ) || self.focus == Target::ContentJellyfin
                || (self.section == CONTROL_CENTER_SECTION
                    && self.subpage.is_none()
                    && self.focus == Target::Setting(WEB_ACCESS_SETTING))
                || self.focus == Target::GuestWifiToggle)
                && matches!(direction, Direction::Up)
            {
                self.focus(Target::SettingsMenu, controls);
                return vec![];
            }
            if matches!(
                self.focus,
                Target::WeatherQuery | Target::WeatherSearch | Target::WeatherClear
            ) {
                match direction {
                    Direction::Left => {
                        return self.close_subpage();
                    }
                    Direction::Up => {
                        self.focus(
                            if self
                                .preferences
                                .weather_settings(self.active_weather)
                                .location
                                .is_some()
                                && self.focus != Target::WeatherClear
                            {
                                Target::WeatherClear
                            } else {
                                Target::SettingsMenu
                            },
                            controls,
                        );
                        return vec![];
                    }
                    Direction::Down => {
                        let target = if self.focus == Target::WeatherClear {
                            Some(Target::WeatherQuery)
                        } else if !self.weather.results.is_empty() {
                            Some(Target::WeatherResult(0))
                        } else if self.focus == Target::WeatherQuery {
                            Some(Target::WeatherSearch)
                        } else {
                            None
                        };
                        if let Some(target) = target {
                            self.focus(target, controls);
                        }
                        return vec![];
                    }
                    _ => {}
                }
            }
            if let Target::WeatherResult(index) = self.focus {
                match direction {
                    Direction::Left => return self.close_subpage(),
                    Direction::Up => self.focus(
                        if index == 0 {
                            Target::WeatherQuery
                        } else {
                            Target::WeatherResult(index - 1)
                        },
                        controls,
                    ),
                    Direction::Down if index + 1 < self.weather.results.len() => {
                        self.focus(Target::WeatherResult(index + 1), controls)
                    }
                    _ => {}
                }
                return vec![];
            }
            if self.page == Page::Apps
                && let Target::App(id) = &self.focus
            {
                let apps = self.apps();
                if let Some(index) = apps.iter().position(|app| &app.id == id) {
                    // A preceding row may be above the visible scroll region.
                    // Its grid index still defines the route; reveal_focus then
                    // scrolls it into view, without letting the fixed nav steal Up.
                    let next = match direction {
                        Direction::Left => Some(Target::App(
                            apps[(index + apps.len() - 1) % apps.len()].id.clone(),
                        )),
                        Direction::Right => {
                            Some(Target::App(apps[(index + 1) % apps.len()].id.clone()))
                        }
                        Direction::Up if index < APPS_COLUMNS => {
                            if let Some(last) = self.home_rows().last() {
                                self.home_row_target_at_visible_column(
                                    last.kind,
                                    index % APPS_COLUMNS,
                                )
                            } else {
                                let target = self
                                    .dock_apps()
                                    .get(index.min(self.dock_apps().len().saturating_sub(1)))
                                    .map_or(
                                        if index < 3 {
                                            self.first_input_target()
                                        } else {
                                            Target::SettingsMenu
                                        },
                                        |app| Target::App(app.id.clone()),
                                    );
                                // Reaching the favorites row returns to Home immediately,
                                // preserving the selected column instead of requiring another Up.
                                self.open(0);
                                Some(target)
                            }
                        }
                        Direction::Up => Some(Target::App(apps[index - APPS_COLUMNS].id.clone())),
                        Direction::Down
                            if (index / APPS_COLUMNS + 1) * APPS_COLUMNS < apps.len() =>
                        {
                            Some(Target::App(
                                apps[(index + APPS_COLUMNS).min(apps.len() - 1)].id.clone(),
                            ))
                        }
                        _ => None,
                    };
                    if let Some(next) = next {
                        self.focus(next, controls);
                    }
                    return vec![];
                }
            }
            if let Target::Background(index) = self.focus {
                match direction {
                    Direction::Right if index + 1 < self.background_count() => {
                        self.focus(Target::Background(index + 1), controls);
                        return vec![];
                    }
                    Direction::Right => return vec![],
                    Direction::Left if index % 3 != 0 => {
                        self.focus(Target::Background(index - 1), controls);
                        return vec![];
                    }
                    Direction::Up => {
                        self.focus(
                            if index == 2 {
                                Target::WallpaperCycle
                            } else if index == 1 {
                                Target::WallpaperGradient
                            } else if index < 3 {
                                Target::UploadWallpaper
                            } else {
                                Target::Background(index - 3)
                            },
                            controls,
                        );
                        return vec![];
                    }
                    Direction::Down => {
                        if (index / 3 + 1) * 3 < self.background_count() {
                            self.focus(
                                Target::Background((index + 3).min(self.background_count() - 1)),
                                controls,
                            );
                        }
                        return vec![];
                    }
                    _ => {}
                }
            }
            if self.focus == Target::UploadWallpaper {
                match direction {
                    Direction::Down => self.focus(Target::Background(0), controls),
                    Direction::Up => self.focus(Target::SettingsMenu, controls),
                    Direction::Left => self.focus(Target::Sidebar(1), controls),
                    Direction::Right => self.focus(Target::WallpaperGradient, controls),
                }
                return vec![];
            }
            if self.focus == Target::WallpaperGradient {
                match direction {
                    Direction::Right => self.focus(Target::WallpaperCycle, controls),
                    Direction::Left => self.focus(Target::UploadWallpaper, controls),
                    Direction::Up => self.focus(Target::SettingsMenu, controls),
                    Direction::Down => self.focus(
                        Target::Background(1.min(self.background_count().saturating_sub(1))),
                        controls,
                    ),
                }
                return vec![];
            }
            if self.focus == Target::WallpaperCycle {
                match direction {
                    Direction::Right => {}
                    Direction::Left => self.focus(Target::WallpaperGradient, controls),
                    Direction::Up => self.focus(Target::SettingsMenu, controls),
                    Direction::Down => self.focus(
                        Target::Background(2.min(self.background_count().saturating_sub(1))),
                        controls,
                    ),
                }
                return vec![];
            }
            if matches!(self.focus, Target::Nav(_)) && matches!(direction, Direction::Down) {
                if self.page == Page::Settings {
                    self.stock_search = Default::default();
                    self.subpage = None;
                    self.section = 0;
                }
                self.focus(self.first_content(), controls);
                return vec![];
            }
            if self.page == Page::Settings
                && matches!(direction, Direction::Left)
                && !matches!(
                    self.focus,
                    Target::Nav(_) | Target::Sidebar(_) | Target::TvSettings
                )
            {
                if let Target::Background(index) = self.focus {
                    if index % 3 != 0 { /* left follows gallery order */
                    } else {
                        self.focus(Target::Sidebar(self.section), controls);
                        return vec![];
                    }
                } else {
                    self.focus(Target::Sidebar(self.section), controls);
                    return vec![];
                }
            }
        }
        let Some(current) = controls.iter().find(|c| c.target == self.focus) else {
            self.focus(self.first_content(), controls);
            return vec![];
        };
        let (x, y) = current.rect.center();
        let next = controls
            .iter()
            .filter(|candidate| candidate.target != self.focus)
            .filter(|candidate| {
                self.page != Page::Home
                    || !matches!(candidate.target, Target::App(_))
                    || (candidate.rect.x >= HOME_STRIP_LEFT - 0.1
                        && candidate.rect.x + candidate.rect.w <= HOME_STRIP_RIGHT + 0.1)
            })
            .filter_map(|candidate| {
                // Header controls never steal an Up route from the active tab.
                if self.overlay.is_none()
                    && matches!(direction, Direction::Up)
                    && candidate.rect.y < 150.
                    && candidate.target != Target::Nav(self.page_index())
                {
                    return None;
                }
                let (cx, cy) = candidate.rect.center();
                // The controls already have their final screen coordinates.
                let (primary, cross, overlap) = match screen_direction {
                    Direction::Up => (
                        y - cy,
                        (x - cx).abs(),
                        (current.rect.w + candidate.rect.w) / 2.,
                    ),
                    Direction::Down => (
                        cy - y,
                        (x - cx).abs(),
                        (current.rect.w + candidate.rect.w) / 2.,
                    ),
                    Direction::Left => (
                        x - cx,
                        (y - cy).abs(),
                        (current.rect.h + candidate.rect.h) / 2.,
                    ),
                    Direction::Right => (
                        cx - x,
                        (y - cy).abs(),
                        (current.rect.h + candidate.rect.h) / 2.,
                    ),
                };
                (primary > 1.).then_some((
                    candidate.target.clone(),
                    primary + cross * 2. + if cross >= overlap { 10000. } else { 0. },
                ))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(target, _)| target);
        if let Some(next) = next {
            self.focus(next, controls);
        }
        vec![]
    }

    // Route through interactive grid cells between the header and the dock.
    // Screen coordinates already reflect RTL. Preserve the default weather
    // setup route when there are neither shortcuts nor interactive lists.
    fn navigate_home_widgets(&mut self, direction: Direction, controls: &[Control]) -> bool {
        let interactive = |target: &Target| {
            matches!(
                target,
                Target::HomeShortcut(_) | Target::LuaItem(..) | Target::LuaHistory(..)
            )
        };
        let in_grid = |target: &Target| {
            interactive(target)
                || matches!(
                    target,
                    Target::WeatherConfigure | Target::ConfigureWidget(_)
                )
        };
        if !controls.iter().any(|c| interactive(&c.target)) {
            return false;
        }
        let Some(current) = controls.iter().find(|c| c.target == self.focus) else {
            return false;
        };
        let (x, y) = current.rect.center();
        let inside = in_grid(&self.focus);
        if !inside
            && !matches!(
                (&self.focus, direction),
                (Target::App(_), Direction::Up)
                    | (
                        Target::Input(_) | Target::InputsMenu | Target::SettingsMenu,
                        Direction::Down
                    )
            )
        {
            return false;
        }
        let next = controls
            .iter()
            // Enter charts through their footer, not one of up to 31 plot
            // targets. Internal chart navigation has already been handled.
            .filter(|c| in_grid(&c.target)
                && !matches!(c.target, Target::LuaHistory(_, HistoryControl::Bar(_)))
                && !matches!((&self.focus, &c.target), (Target::LuaHistory(a, _), Target::LuaHistory(b, _)) if a == b))
            .filter_map(|c| {
                let (cx, cy) = c.rect.center();
                let (along, across) = match direction {
                    Direction::Up => (y - cy, (cx - x).abs()),
                    Direction::Down => (cy - y, (cx - x).abs()),
                    Direction::Left => (x - cx, (cy - y).abs()),
                    Direction::Right => (cx - x, (cy - y).abs()),
                };
                // Up/Down must not skip a row in the same list, even if a
                // heading or image separates it from its neighbour.
                let same_list = matches!((&self.focus, &c.target), (Target::LuaItem(a, _), Target::LuaItem(b, _)) if a == b);
                (along > 1.).then_some((&c.target, !same_list, along + across * 0.4))
            })
            .min_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)));
        if let Some((target, ..)) = next {
            self.focus(target.clone(), controls);
        } else if inside {
            match direction {
                Direction::Up => self.focus(self.first_input_target(), controls),
                Direction::Down if self.dock_apps().is_empty() => {
                    self.open(1);
                    self.focus = self.first_content();
                }
                Direction::Down => self.focus(self.first_content(), controls),
                _ => {}
            }
        } else {
            return false;
        }
        true
    }

    pub fn context_click(&mut self) -> Vec<Effect> {
        if self.overlay.is_none()
            && matches!(
                self.focus,
                Target::Setting(REMOTE_SHORTCUT_ROW..=ADVANCED_ROW)
            )
        {
            return self.activate();
        }
        self.options();
        vec![]
    }

    pub fn options(&mut self) {
        if self.overlay.is_some() || self.moving.is_some() {
            return;
        }
        if let Target::Background(index) = self.focus {
            if let Some(id) = self.background_id(index).map(str::to_owned) {
                self.overlay = Some(Overlay::BackgroundOptions {
                    id,
                    restore: self.focus.clone(),
                });
                self.focus = Target::UseBackground;
                self.animate_panel();
                self.dirty = true;
            }
        } else if let Target::Tile(id) = &self.focus {
            if self.preferences.custom_tile(id).is_none() {
                return;
            }
            self.overlay = Some(Overlay::Options {
                id: id.clone(),
                restore: self.focus.clone(),
            });
            self.focus = Target::TileTest(id.clone());
            self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            self.dirty = true;
        } else if let Target::App(id) | Target::DockApp(id) = &self.focus {
            self.overlay = Some(Overlay::Options {
                id: id.clone(),
                restore: self.focus.clone(),
            });
            self.focus = Target::OpenApp;
            self.animate_panel();
            self.dirty = true;
        }
    }

    pub fn button_mapper_due(&mut self) -> Option<Effect> {
        if self.page != Page::Settings
            || self.subpage.is_some()
            || !self.buttons.prepare(self.section == REMOTE_SECTION)
        {
            return None;
        }
        self.dirty = true;
        Some(Effect::ButtonMapper(false))
    }

    pub fn mapper_apps(&self, rule: bool) -> serde_json::Value {
        let mut apps: Vec<_> = self
            .inventory
            .apps
            .iter()
            .filter(|app| {
                !self.preferences.hidden.contains(&app.id)
                    && !crate::scroll_preview::is_placeholder(&app.id)
                    && !app.id.starts_with("luma.usb.")
                    && !app.id.starts_with(crate::model::CUSTOM_TILE_PREFIX)
            })
            .map(|app| (app.id.as_str(), app.title.as_str()))
            .collect();
        if !rule {
            apps.push((crate::platform::APP_ID, "Luma"));
        }
        apps.sort_by_cached_key(|(_, name)| name.to_lowercase());
        // Search the same duplicate labels the companion displays. Keep the
        // original titles in the editor for saved launch actions.
        let mut labels = crate::button_mapper::picker_labels(&self.inventory);
        let mut duplicates = serde_json::Map::new();
        let mut rows = Vec::with_capacity(apps.len());
        for (id, title) in apps {
            if let Some(Some(label)) = labels.remove(id) {
                duplicates.insert(id.to_owned(), label.into());
            }
            rows.push(serde_json::json!({"id":id,"title":title}));
        }
        serde_json::json!({"apps":rows, "labels":duplicates})
    }

    fn open_shortcut_picker(&mut self, page: Subpage, selected: Option<usize>) {
        self.saving_shortcut = false;
        self.subpage = Some(page);
        self.focus = Target::Choice(selected.unwrap_or(0));
        self.scroll = 0.;
        self.animate_panel();
    }

    fn finish_shortcut_picker(&mut self, page: Subpage, saved: bool) {
        if self.subpage == Some(page)
            && std::mem::take(&mut self.saving_shortcut)
            && saved
            && self.overlay.is_none()
            && matches!(self.focus, Target::Choice(_))
        {
            self.close_subpage();
        }
    }

    fn request_switcher(
        &mut self,
        destination: Destination,
        value: &str,
        paired: bool,
    ) -> Vec<Effect> {
        let session = if paired {
            &mut self.web_buttons
        } else {
            &mut self.buttons
        };
        if !session.shortcut_visible() || !luma_tv_helper::shortcut_setting::switcher::valid(value)
        {
            return vec![];
        }
        let Some(model) = session.model.as_mut().filter(|m| !m.busy) else {
            return vec![];
        };
        model.busy = true;
        let (previous, notice) = match destination {
            Destination::Switcher => (&self.switcher_shortcut, &mut self.switcher_notice),
            Destination::Quick => (&self.quick_shortcut, &mut self.quick_notice),
            Destination::Advanced => (&self.advanced_shortcut, &mut self.advanced_notice),
        };
        model.next = Some(magic_mapper_runtime::editor::Request::Configure(
            serde_json::json!({(destination.field()):value,"previous":previous}),
        ));
        *notice = Some("pleaseWait");
        if !paired {
            self.saving_shortcut = true;
        }
        self.dirty = true;
        vec![Effect::ButtonMapper(paired)]
    }

    fn request_shortcut(&mut self, button: &str) -> Vec<Effect> {
        if self.shortcut == "busy"
            || (button != "status"
                && !crate::web_settings::SHORTCUT_OPTIONS
                    .iter()
                    .any(|&(key, _)| key == button))
        {
            return vec![];
        }
        self.shortcut = "busy".into();
        self.dirty = true;
        vec![Effect::Shortcut(button.to_owned())]
    }

    pub fn shortcut_response(&mut self, result: Result<String, String>) {
        self.buttons.discard_prefetch();
        self.shortcut = result.unwrap_or_else(|_| "unavailable".into());
        if matches!(self.shortcut.as_str(), "blocked" | "inactive") {
            self.reset_tv_mapper();
            self.web_buttons.model = None;
        }
        self.dirty = true;
        let notice = match self.shortcut.as_str() {
            "inactive" => Some("shortcutInactive"),
            "blocked" => Some("shortcutBlocked"),
            "conflict" => Some("shortcutConflict"),
            "unavailable" => Some("shortcutUnavailable"),
            _ => None,
        };
        if let Some(key) = notice
            && self.subpage == Some(Subpage::RemoteShortcut)
        {
            self.notify(self.preferences.language.t(key));
        }
        self.finish_shortcut_picker(Subpage::RemoteShortcut, notice.is_none());
    }

    pub fn shortcut_due(&mut self) -> Option<Effect> {
        if self.page == Page::Settings
            && self.section == REMOTE_SECTION
            && self.buttons.shortcut_visible()
            && self.shortcut == "unknown"
        {
            return self.request_shortcut("status").pop();
        }
        None
    }

    /// The first time the System section shows, read whether LG lists Luma as an input.
    pub fn tv_input_due(&mut self) -> Option<Effect> {
        if self.page != Page::Settings
            || self.section != SYSTEM_SECTION
            || self.tv_input != TvInput::Unknown
        {
            return None;
        }
        self.tv_input = TvInput::Busy;
        self.dirty = true;
        Some(Effect::TvInput(None))
    }

    /// Adds or removes Luma from LG's input list, as the System row and the web page do.
    fn toggle_tv_input(&mut self) -> Vec<Effect> {
        let enable = match self.tv_input {
            TvInput::Busy => return vec![],
            TvInput::Known(registered) => !registered,
            TvInput::Unknown | TvInput::Unavailable => true,
        };
        self.tv_input = TvInput::Busy;
        self.dirty = true;
        vec![Effect::TvInput(Some(enable))]
    }

    pub fn tv_input_response(
        &mut self,
        request: Option<bool>,
        result: Result<bool, String>,
    ) -> Vec<Effect> {
        self.dirty = true;
        match result {
            Ok(registered) => {
                self.tv_input = TvInput::Known(registered);
                vec![]
            }
            Err(error) => {
                eprintln!("Luma TV input: {error}");
                self.tv_input = TvInput::Unavailable;
                if request.is_none() {
                    return vec![];
                }
                self.notify(self.preferences.language.t("tvInputError"));
                // The helper rolls back a failed add; read what the TV actually lists now.
                self.tv_input = TvInput::Busy;
                vec![Effect::TvInput(None)]
            }
        }
    }

    pub fn uninstall_response(&mut self, id: String, result: Result<(), String>) -> Vec<Effect> {
        if self.uninstalling.as_ref() != Some(&id) {
            return vec![];
        }
        self.uninstalling = None;
        self.dirty = true;
        if let Err(error) = result {
            eprintln!("Luma uninstall: {error}");
            self.notify(self.preferences.language.t("deleteAppError"));
            if matches!(&self.overlay, Some(Overlay::Delete { id: current, .. } | Overlay::Options { id: current, .. }) if current == &id)
            {
                if let Some(Overlay::Delete { restore, .. } | Overlay::Options { restore, .. }) =
                    self.overlay.take()
                {
                    self.focus = restore;
                }
                self.panel_started = None;
                self.pressed = None;
                self.reconcile_focus();
            }
            // Even an uncertain/failed mutation may have changed TV inventory.
            // Refresh is read-only, and also clears a stale card after late removal.
            return vec![Effect::Refresh];
        }
        let old_ids: Vec<_> = self.apps().iter().map(|app| app.id.clone()).collect();
        let index = old_ids.iter().position(|item| item == &id).unwrap_or(0);
        let mut favorites = self.preferences.favorites(&self.inventory.apps);
        favorites.retain(|item| item != &id);
        self.preferences.favorites = Some(favorites);
        self.preferences.hidden.retain(|item| item != &id);
        self.inventory.apps.retain(|app| app.id != id);
        self.refresh_mapper_apps();
        if matches!(&self.overlay, Some(Overlay::Delete { id: current, .. } | Overlay::Options { id: current, .. }) if current == &id)
        {
            self.overlay = None;
            self.panel_started = None;
            self.focus = Target::App(id.clone());
        }
        if self.focus == Target::App(id) {
            self.focus = self
                .apps()
                .get(index.min(self.apps().len().saturating_sub(1)))
                .map(|app| Target::App(app.id.clone()))
                .unwrap_or_else(|| self.first_content());
        }
        self.reconcile_focus();
        self.notify(self.preferences.language.t("appDeleted"));
        vec![Effect::Save, Effect::Refresh]
    }

    pub fn hold(&mut self) {
        self.options();
    }

    pub fn text(&mut self, text: &str) {
        if !text.chars().any(|ch| !ch.is_control()) {
            return;
        }
        if self.jellyfin_stage == JellyfinAuthStage::PasswordPending
            && matches!(
                self.keyboard_field,
                TextField::JellyfinServer
                    | TextField::JellyfinUsername
                    | TextField::JellyfinPassword
            )
        {
            return;
        }
        if !self.text_input_active() {
            self.use_hardware_keyboard();
        }
        if self.hardware_editing() {
            let mut draft = self.editing_text().to_owned();
            let limit = match self.keyboard_field {
                TextField::Lua(..) | TextField::Connection(_) => 2048,
                TextField::Location => 120,
                TextField::ShortcutUrl => crate::model::TILE_URL_LIMIT,
                TextField::JellyfinServer => 2048,
                TextField::JellyfinUsername | TextField::JellyfinPassword => 128,
                _ => INPUT_NAME_LIMIT,
            };
            self.text_editor.insert(&mut draft, text, limit);
            self.set_editing_text(draft);
            return;
        }
        if self.text_input_active() {
            if matches!(
                self.keyboard_field,
                TextField::JellyfinServer
                    | TextField::JellyfinUsername
                    | TextField::JellyfinPassword
            ) {
                let limit: usize = if self.keyboard_field == TextField::JellyfinServer {
                    2048
                } else {
                    128
                };
                if self.keyboard_field == TextField::JellyfinPassword {
                    let length = self.jellyfin_password.expose().chars().count();
                    for ch in text
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(limit.saturating_sub(length))
                    {
                        let mut encoded = [0u8; 4];
                        self.jellyfin_password
                            .push_str(ch.encode_utf8(&mut encoded));
                    }
                    self.dirty = true;
                    return;
                }
                let mut value = self.editing_text().to_owned();
                let length = value.chars().count();
                value.extend(
                    text.chars()
                        .filter(|c| !c.is_control())
                        .take(limit.saturating_sub(length)),
                );
                self.set_editing_text(value);
                return;
            }
            if self.keyboard_field == TextField::Location {
                let mut query = self.weather.query.clone();
                query.extend(
                    text.chars()
                        .filter(|c| !c.is_control())
                        .take(120usize.saturating_sub(query.chars().count())),
                );
                self.weather.edit(query);
            } else {
                let length = self.input_name.chars().count();
                self.input_name.extend(
                    text.chars().filter(|c| !c.is_control()).take(
                        (match self.keyboard_field {
                            TextField::Lua(..) | TextField::Connection(_) => 2048,
                            TextField::GuestWifiPassword => 63usize,
                            TextField::ShortcutUrl => crate::model::TILE_URL_LIMIT,
                            _ => INPUT_NAME_LIMIT,
                        })
                        .saturating_sub(length),
                    ),
                );
            }
            self.dirty = true;
        }
    }

    pub fn delete(&mut self) {
        if self.jellyfin_stage == JellyfinAuthStage::PasswordPending
            && matches!(
                self.keyboard_field,
                TextField::JellyfinServer
                    | TextField::JellyfinUsername
                    | TextField::JellyfinPassword
            )
        {
            return;
        }
        if self.hardware_editing() {
            self.edit_key(
                sdl2::keyboard::Keycode::Backspace,
                sdl2::keyboard::Mod::NOMOD,
            );
            return;
        }
        if self.text_input_active() {
            if self.keyboard_field == TextField::Location {
                let mut query = self.weather.query.clone();
                query.pop();
                self.weather.edit(query);
            } else if self.keyboard_field == TextField::JellyfinPassword {
                self.jellyfin_password.pop();
            } else if matches!(
                self.keyboard_field,
                TextField::JellyfinServer | TextField::JellyfinUsername
            ) {
                let mut value = self.editing_text().to_owned();
                value.pop();
                self.set_editing_text(value);
            } else {
                self.input_name.pop();
            }
            self.dirty = true;
        }
    }

    pub fn text_input_active(&self) -> bool {
        matches!(
            self.overlay,
            Some(Overlay::Keyboard | Overlay::SystemKeyboard | Overlay::HardwareKeyboard)
        )
    }

    pub fn hardware_editing(&self) -> bool {
        matches!(self.overlay, Some(Overlay::HardwareKeyboard))
    }

    pub fn focused_text_field(&self) -> Option<TextField> {
        if self.overlay.is_some() {
            return None;
        }
        match self.focus {
            Target::LuaField(id, i)
                if self
                    .preferences
                    .lua_widgets
                    .get(&id)?
                    .manifest
                    .settings
                    .get(i)?
                    .editable() =>
            {
                Some(TextField::Lua(id, i))
            }
            Target::ConnectionField(field) if self.connection_editable() => {
                Some(TextField::Connection(field))
            }
            Target::WeatherQuery => Some(TextField::Location),
            Target::ShortcutName => Some(TextField::ShortcutName),
            Target::ShortcutUrl => Some(TextField::ShortcutUrl),
            Target::InputRename => Some(TextField::InputName),
            Target::GreetingName => Some(TextField::GreetingName),
            Target::GuestWifiSsid => Some(TextField::GuestWifiSsid),
            Target::GuestWifiPassword => Some(TextField::GuestWifiPassword),
            Target::MarketSymbol(kind) => Some(TextField::Market(kind)),
            Target::MapperSearch => Some(TextField::MapperSearch),
            Target::StockSearch => Some(TextField::StockSearch),
            Target::JellyfinServer if self.jellyfin_stage != JellyfinAuthStage::PasswordPending => {
                Some(TextField::JellyfinServer)
            }
            Target::JellyfinUsername
                if self.jellyfin_stage != JellyfinAuthStage::PasswordPending =>
            {
                Some(TextField::JellyfinUsername)
            }
            Target::JellyfinPassword
                if self.jellyfin_stage != JellyfinAuthStage::PasswordPending =>
            {
                Some(TextField::JellyfinPassword)
            }
            _ => None,
        }
    }

    pub fn use_hardware_keyboard(&mut self) -> bool {
        if self.hardware_editing() {
            return true;
        }
        if !self.text_input_active() {
            let Some(field) = self.focused_text_field() else {
                return false;
            };
            self.keyboard_field = field;
            self.input_name = match field {
                TextField::Lua(id, i) => self.preferences.lua_widgets[&id].value_text(i),
                TextField::Connection(field) => self.connections.field(field).to_owned(),
                TextField::ShortcutName | TextField::ShortcutUrl => {
                    let Some(Subpage::ShortcutEdit { draft, .. }) = &self.subpage else {
                        return false;
                    };
                    if field == TextField::ShortcutName {
                        draft.title.clone()
                    } else {
                        draft.url.clone()
                    }
                }
                TextField::GuestWifiSsid => self.preferences.guest_wifi_ssid.clone(),
                TextField::GuestWifiPassword => self.preferences.guest_wifi_password.clone(),
                TextField::GreetingName => self.preferences.greeting_name.clone(),
                TextField::InputName => {
                    if let Some(Subpage::Input(id)) = &self.subpage {
                        self.preferences
                            .input_names
                            .get(id)
                            .cloned()
                            .unwrap_or_default()
                    } else {
                        String::new()
                    }
                }
                TextField::MapperSearch => self.buttons.query().to_owned(),
                TextField::StockSearch => self.stock_search.query.clone(),
                TextField::Market(kind) => crate::markets::settings(&self.preferences, kind)
                    .symbol
                    .clone(),
                _ => String::new(),
            };
        }
        self.overlay = Some(Overlay::HardwareKeyboard);
        self.panel_started = None;
        self.pointer = false;
        self.hover = None;
        self.text_editor = crate::text_input::Editor::at_end(self.editing_text());
        self.dirty = true;
        true
    }

    fn set_editing_text(&mut self, text: String) {
        match self.keyboard_field {
            TextField::Location => self.weather.edit(text),
            TextField::JellyfinServer
            | TextField::JellyfinUsername
            | TextField::JellyfinPassword
                if self.jellyfin_stage == JellyfinAuthStage::PasswordPending =>
            {
                let mut text = text;
                crate::jellyfin::wipe_string(&mut text);
                return;
            }
            TextField::JellyfinServer => self.jellyfin_server_input = text,
            TextField::JellyfinUsername => self.jellyfin_username = text,
            TextField::JellyfinPassword => {
                self.jellyfin_password = crate::jellyfin::SecretString::new(text);
            }
            _ => self.input_name = text,
        }
        self.dirty = true;
    }

    pub fn edit_key(
        &mut self,
        key: sdl2::keyboard::Keycode,
        modifiers: sdl2::keyboard::Mod,
    ) -> bool {
        if !self.hardware_editing()
            || (self.jellyfin_stage == JellyfinAuthStage::PasswordPending
                && matches!(
                    self.keyboard_field,
                    TextField::JellyfinServer
                        | TextField::JellyfinUsername
                        | TextField::JellyfinPassword
                ))
        {
            return false;
        }
        let mut text = self.editing_text().to_owned();
        if !self.text_editor.key(&mut text, key, modifiers) {
            return false;
        }
        // Moving the caret should not restart a weather search/debounce.
        if text != self.editing_text() {
            self.set_editing_text(text);
        }
        self.dirty = true;
        true
    }

    pub fn editing_display(&self) -> String {
        if self.keyboard_field == TextField::GuestWifiPassword
            || self.keyboard_field == TextField::JellyfinPassword
            || matches!(self.keyboard_field, TextField::Connection(field) if self.connection_secret(field))
        {
            return format!("{}|", "•".repeat(self.editing_text().chars().count()));
        }
        if self.hardware_editing() {
            self.text_editor.display(self.editing_text())
        } else {
            format!("{}|", self.editing_text())
        }
    }

    pub fn submit_hardware_text(&mut self) -> Vec<Effect> {
        let location = self.hardware_editing() && self.keyboard_field == TextField::Location;
        let mut pending = self.submit_text_input();
        if location {
            pending.extend(self.activate());
        }
        pending
    }

    // Only Enter or Done authorizes sending a query to the provider.
    pub fn submit_text_input(&mut self) -> Vec<Effect> {
        if self.text_input_active() && self.keyboard_field == TextField::MapperSearch {
            self.buttons.filter_apps(self.input_name.trim());
            let effects = self.finish_text_input();
            if self.buttons.has_results() {
                self.button_focus();
            }
            return effects;
        }
        if self.text_input_active() && self.keyboard_field == TextField::StockSearch {
            self.stock_search
                .submit(std::mem::take(&mut self.input_name));
        }
        self.finish_text_input()
    }

    pub fn finish_text_input(&mut self) -> Vec<Effect> {
        if self.text_input_active() {
            self.overlay = None;
            self.panel_started = None;
            self.focus = self.keyboard_return();
            self.pointer = false;
            self.dirty = true;
            return self.commit_text_input();
        }
        vec![]
    }

    fn commit_text_input(&mut self) -> Vec<Effect> {
        if let TextField::Connection(field) = self.keyboard_field {
            let value = std::mem::take(&mut self.input_name);
            self.connections.set_field(field, &value);
            return vec![];
        }
        if let TextField::Lua(id, i) = self.keyboard_field {
            let value = std::mem::take(&mut self.input_name);
            return self.change_lua(id, Some(i), Some(&value));
        }
        if let Some(Subpage::ShortcutEdit { draft, .. }) = &mut self.subpage {
            match self.keyboard_field {
                TextField::ShortcutName => draft.title = clean_input_name(&self.input_name),
                TextField::ShortcutUrl => draft.url = self.input_name.trim().to_owned(),
                _ => {}
            }
            self.input_name.clear();
            return vec![];
        }
        if matches!(
            self.keyboard_field,
            TextField::JellyfinServer | TextField::JellyfinUsername | TextField::JellyfinPassword
        ) {
            return vec![];
        }
        if matches!(
            self.keyboard_field,
            TextField::GuestWifiSsid | TextField::GuestWifiPassword
        ) {
            let draft = std::mem::take(&mut self.input_name);
            let limit = if self.keyboard_field == TextField::GuestWifiSsid {
                32
            } else {
                63
            };
            if draft.len() > limit
                || draft.chars().any(char::is_control)
                || (self.keyboard_field == TextField::GuestWifiPassword
                    && !draft.is_empty()
                    && (draft.len() < 8 || !draft.is_ascii()))
            {
                self.notify(self.preferences.language.t("guestWifiInvalid"));
                return vec![];
            }
            if draft.is_empty() {
                return vec![];
            }
            let saved = if self.keyboard_field == TextField::GuestWifiSsid {
                &mut self.preferences.guest_wifi_ssid
            } else {
                &mut self.preferences.guest_wifi_password
            };
            if *saved != draft {
                *saved = draft;
                return vec![Effect::Save];
            }
            return vec![];
        }
        if self.keyboard_field == TextField::GreetingName {
            let name = clean_input_name(&std::mem::take(&mut self.input_name));
            if !name.is_empty() && self.preferences.greeting_name != name {
                self.preferences.greeting_name = name;
                return vec![Effect::Save];
            }
            return vec![];
        }
        if self.keyboard_field == TextField::StockSearch {
            self.input_name.clear();
            return vec![];
        }
        if let TextField::Market(kind) = self.keyboard_field {
            self.stock_search = Default::default();
            let draft = std::mem::take(&mut self.input_name);
            if draft.trim().is_empty() {
                return vec![];
            }
            if let Some(symbol) = crate::markets::normalize_symbol(kind, &draft) {
                let config = crate::markets::settings_mut(&mut self.preferences, kind);
                if config.symbol != symbol {
                    config.symbol = symbol;
                    return vec![Effect::Save];
                }
            } else {
                self.notify(self.preferences.language.t("invalidMarketSymbol"));
            }
            return vec![];
        }
        self.commit_input_name()
    }

    /// Closing the keyboard by any route keeps a typed input name. An empty
    /// field leaves the saved name unchanged; Clear name removes it explicitly.
    fn commit_input_name(&mut self) -> Vec<Effect> {
        let name = std::mem::take(&mut self.input_name);
        if self.keyboard_field != TextField::InputName || clean_input_name(&name).is_empty() {
            return vec![];
        }
        let Some(Subpage::Input(id)) = self.subpage.clone() else {
            return vec![];
        };
        if self.preferences.set_input_name(&id, &name) {
            vec![Effect::Save]
        } else {
            vec![]
        }
    }

    /// Favorites in order and hidden apps from a paired phone or computer. Ids the launcher does
    /// not know are dropped; saved entries for apps that are not installed right now are kept.
    pub fn apply_web_arrangement(
        &mut self,
        favorites: Vec<String>,
        hidden: Vec<String>,
    ) -> Vec<Effect> {
        let known = |id: &String| self.inventory.apps.iter().any(|app| &app.id == id);
        let mut next_favorites: Vec<String> = Vec::new();
        for id in favorites.into_iter().filter(known) {
            if !next_favorites.contains(&id) {
                next_favorites.push(id);
            }
        }
        let current = self.preferences.favorites(&self.inventory.apps);
        next_favorites.extend(current.iter().filter(|id| !known(id)).cloned());
        let mut next_hidden: Vec<String> = Vec::new();
        for id in hidden.into_iter().filter(known) {
            if !next_hidden.contains(&id) && !next_favorites.contains(&id) {
                next_hidden.push(id);
            }
        }
        next_hidden.extend(
            self.preferences
                .hidden
                .iter()
                .filter(|id| !known(id))
                .cloned(),
        );
        if current == next_favorites && self.preferences.hidden == next_hidden {
            return vec![];
        }
        self.preferences.favorites = Some(next_favorites);
        self.preferences.hidden = next_hidden;
        self.refresh_mapper_apps();
        self.reconcile_focus();
        self.dirty = true;
        vec![Effect::Save]
    }

    /// One input's name, visibility and icon from a paired phone or computer, saved like the same
    /// choices in Settings › Widgets › Inputs.
    pub fn apply_web_input(&mut self, change: crate::web_settings::InputChange) -> Vec<Effect> {
        if !self
            .inventory
            .inputs
            .iter()
            .any(|input| input.id == change.id)
        {
            return vec![];
        }
        let mut changed = self.preferences.set_input_name(&change.id, &change.name);
        changed |= self.preferences.set_input_icon(&change.id, &change.icon);
        if self
            .preferences
            .input_modes
            .get(&change.id)
            .copied()
            .unwrap_or_default()
            != change.mode
        {
            self.preferences.input_modes.insert(change.id, change.mode);
            changed = true;
        }
        if !changed {
            return vec![];
        }
        self.dirty = true;
        vec![Effect::Save]
    }

    /// A weather place chosen on a paired phone or computer, or `None` to remove it, with the
    /// same effects as choosing or removing it in Settings › Widgets › Weather.
    /// A place chosen on the page for any weather widget, as Settings › Weather › Location sets it.
    pub fn apply_web_weather_location(
        &mut self,
        widget: HomeWidget,
        place: Option<crate::weather::Location>,
    ) -> Vec<Effect> {
        if widget.kind() != HomeWidget::Weather
            || !self.preferences.widgets().contains(&widget)
            || self.preferences.weather_settings(widget).location == place
        {
            return vec![];
        }
        self.dirty = true;
        let cleared = place.is_none();
        self.preferences
            .edit_weather(widget, |config| config.location = place);
        if cleared {
            self.widget_weather_mut(widget).remove_location();
            return vec![
                Effect::Save,
                Effect::Weather(match widget {
                    HomeWidget::ExtraWeather(index) => weather::Command::ClearWidgetCache(index),
                    _ => weather::Command::ClearCache,
                }),
            ];
        }
        self.widget_weather_mut(widget).invalidate_forecast();
        self.weather.cancel_search();
        vec![Effect::Save]
    }

    fn widget_layout_changed(&mut self, widget: HomeWidget) {
        // Weather Forecast and installed copies can still need this location.
        // The service itself handles changes to extended-data subscriptions.
        if widget.kind() == HomeWidget::Weather
            && !crate::widgets::subscribed(&self.preferences, widget)
        {
            self.widget_weather_mut(widget).invalidate_forecast();
        }
    }

    /// A Home widget layout change from a paired phone or computer, with the TV's placement rules:
    /// nothing overlaps or leaves the 6×4 grid, and removing keeps a widget's configuration.
    pub fn apply_web_widget(&mut self, change: crate::web_settings::WidgetChange) -> Vec<Effect> {
        use crate::model::WidgetPosition;
        use crate::web_settings::WidgetChange;
        let target = match &change {
            WidgetChange::Move { widget, .. }
            | WidgetChange::Add { widget, .. }
            | WidgetChange::Remove { widget }
            | WidgetChange::Weather { widget, .. }
            | WidgetChange::Market { widget, .. } => Some(*widget),
            WidgetChange::WeatherForecast { .. } => Some(HomeWidget::WeatherForecast),
            WidgetChange::Reset => None,
        };
        let changed = match change {
            WidgetChange::Move {
                widget,
                column,
                row,
            } => {
                self.preferences.has_widget(widget)
                    && self
                        .preferences
                        .place_widget(widget, WidgetPosition { column, row })
            }
            WidgetChange::Add {
                widget,
                column,
                row,
            } => {
                let position = WidgetPosition { column, row };
                // Only an existing widget or the next extra one of its kind, as the TV offers.
                let addable = self.preferences.widgets().contains(&widget)
                    || self.preferences.available_widget(widget.kind()) == Some(widget);
                if !addable || self.preferences.has_widget(widget) {
                    false
                } else {
                    self.preferences.prepare_widget(widget);
                    if self.preferences.can_place_widget(widget, position) {
                        self.preferences.place_widget(widget, position);
                        self.preferences.set_widget_present(widget, true);
                        true
                    } else {
                        false
                    }
                }
            }
            WidgetChange::Remove { widget } => {
                let present = self.preferences.widgets().contains(&widget)
                    && self.preferences.has_widget(widget);
                if present {
                    self.preferences.set_widget_present(widget, false);
                }
                present
            }
            WidgetChange::Reset => self.preferences.reset_widgets(),
            WidgetChange::WeatherForecast { small } => {
                let before = self.preferences.weather_forecast_small;
                if small != before {
                    self.preferences
                        .toggle_weather_widget_size(HomeWidget::WeatherForecast);
                }
                self.preferences.weather_forecast_small != before
            }
            WidgetChange::Weather {
                widget,
                unit,
                style,
                small,
                show_location,
                show_icon,
                icons,
            } => {
                if widget.kind() != HomeWidget::Weather
                    || !self.preferences.widgets().contains(&widget)
                {
                    return vec![];
                }
                let before = self.preferences.weather_settings(widget);
                if style != before.style {
                    self.preferences.set_weather_widget_style(widget, style);
                }
                if small != before.small {
                    self.preferences.toggle_weather_widget_size(widget);
                }
                let icons = if crate::model::WeatherIconStyle::ALL.contains(&icons) {
                    icons
                } else {
                    before.icons
                };
                self.preferences.edit_weather(widget, |config| {
                    config.unit = unit;
                    config.show_location = show_location;
                    config.show_icon = show_icon;
                    config.icons = icons;
                });
                self.preferences.weather_settings(widget) != before
            }
            WidgetChange::Market {
                widget,
                symbol,
                currency,
            } => {
                if !matches!(widget.kind(), HomeWidget::Crypto | HomeWidget::Stocks)
                    || !self.preferences.widgets().contains(&widget)
                    || !crate::markets::CURRENCIES.contains(&currency.as_str())
                {
                    return vec![];
                }
                // The page checks it first and explains a refusal there.
                let Some(symbol) = crate::markets::normalize_symbol(widget, &symbol) else {
                    return vec![];
                };
                let config = crate::markets::settings_mut(&mut self.preferences, widget);
                let changed = config.symbol != symbol || config.currency != currency;
                config.symbol = symbol;
                config.currency = currency;
                changed
            }
        };
        if !changed {
            return vec![];
        }
        if let Some(widget) = target {
            self.widget_layout_changed(widget);
        } else {
            for widget in self.preferences.widgets() {
                self.widget_layout_changed(widget);
            }
        }
        self.reconcile_focus();
        self.dirty = true;
        vec![Effect::Save]
    }

    /// Shows `id` as the background, fading from the previous one like a choice in Settings.
    fn use_background(&mut self, id: String) {
        if !self.preferences.reduced_motion && self.preferences.background != id {
            self.previous_background = Some((self.preferences.background.clone(), Instant::now()));
            self.background_fade = BACKGROUND_FADE;
        }
        self.preferences.background = id;
        self.preferences.wallpaper_changed = unix_now();
    }

    /// A change made on a paired phone or computer, with the same side effects as on the TV.
    pub fn apply_web_settings(&mut self, settings: crate::web_settings::Settings) -> Vec<Effect> {
        if crate::web_settings::Settings::of(&self.preferences) == settings {
            return vec![];
        }
        if settings.background != self.preferences.background
            && self.deleting_wallpaper.as_deref() != Some(settings.background.as_str())
            && self
                .background_ids()
                .any(|known| known == settings.background)
        {
            self.use_background(settings.background.clone());
        }
        self.preferences.tv_remote = settings.tv_remote;
        self.preferences.web_access = settings.web_access;
        self.preferences.guest_wifi = settings.guest_wifi;
        if settings.text_rendering != self.preferences.text_rendering {
            self.preferences.text_rendering = settings.text_rendering;
            self.notify(self.preferences.language.t("textRenderingRestart"));
        }
        if self.preferences.language != settings.language {
            self.weather.cancel_search();
        }
        let interval = settings
            .wallpaper_interval_minutes
            .unwrap_or(self.preferences.wallpaper_interval_minutes);
        if self.preferences.wallpaper_cycle != settings.wallpaper_cycle
            || self.preferences.wallpaper_interval_minutes != interval
        {
            self.preferences.wallpaper_changed = unix_now();
            self.preferences.wallpaper_interval_minutes = interval;
        }
        // Like the TV's gradient row: the subtle gradient needs every upload's subtle variant.
        let subtle = settings.wallpaper_gradient
            && settings.subtle_photo_gradient
            && !(self.preferences.wallpaper_gradient && self.preferences.subtle_photo_gradient);
        // Style and size change the weather widget's footprint: the TV's own paths move it to a
        // free spot, or keep the old value when none is left.
        if settings.weather_style != self.preferences.weather_style {
            self.preferences
                .set_weather_widget_style(HomeWidget::Weather, settings.weather_style);
        }
        if settings.weather_small != self.preferences.weather_small {
            self.preferences
                .toggle_weather_widget_size(HomeWidget::Weather);
        }
        let preferences = &mut self.preferences;
        preferences.clock_hour_24 = settings.hour_24;
        preferences.show_seconds = settings.show_seconds;
        preferences.language = settings.language;
        preferences.app_sorting = settings.app_sorting;
        preferences.app_drawer_style = settings.app_drawer_style;
        preferences.show_drawer_app_names = settings.show_drawer_app_names;
        preferences.reduced_motion = settings.reduced_motion;
        if let Some(style) = settings.switcher_style {
            preferences.switcher_style = style;
        }
        if let Some(enabled) = settings.switcher_clock {
            preferences.switcher_clock = enabled;
        }
        preferences.ui_sounds = settings.ui_sounds;
        if let Some(enabled) = settings.update_notifications {
            preferences.update_notifications = enabled;
        }
        if let Some(show) = settings.show_whats_new {
            preferences.show_whats_new = show;
        }
        preferences.show_date = settings.show_date;
        preferences.date_format = settings.date_format;
        preferences.greeting_name = settings.greeting_name;
        preferences.temperature_unit = settings.temperature_unit;
        preferences.weather_show_location = settings.weather_show_location;
        preferences.weather_show_icon = settings.weather_show_icon;
        preferences.weather_icons = settings.weather_icons;
        preferences.wallpaper_cycle = settings.wallpaper_cycle;
        preferences.wallpaper_gradient = settings.wallpaper_gradient;
        preferences.subtle_photo_gradient = settings.subtle_photo_gradient;
        preferences.smooth_drawer_fade = settings.smooth_drawer_fade;
        self.dirty = true;
        if subtle {
            return vec![Effect::Save, Effect::PrepareSubtleWallpapers];
        }
        vec![Effect::Save]
    }

    fn edit_shortcut(&mut self, cell: usize, draft: CustomTile) {
        self.overlay = None;
        self.subpage = Some(Subpage::ShortcutEdit { cell, draft });
        self.focus = Target::ShortcutName;
        self.scroll = 0.;
        self.panel_started = None;
    }

    fn cycle_shortcut(&mut self, backward: bool) {
        use crate::model::{TILE_ICONS, TileMethod};
        let Some(Subpage::ShortcutEdit { draft, .. }) = &mut self.subpage else {
            return;
        };
        if self.focus == Target::ShortcutMethod {
            draft.method = match draft.method {
                TileMethod::Post => TileMethod::Get,
                TileMethod::Get => TileMethod::Post,
            };
        } else {
            let current = TILE_ICONS
                .iter()
                .position(|(id, _)| *id == draft.icon())
                .unwrap_or_default();
            let step = if backward { TILE_ICONS.len() - 1 } else { 1 };
            draft.icon = TILE_ICONS[(current + step) % TILE_ICONS.len()].0.into();
        }
    }

    fn save_shortcut(&mut self) -> Vec<Effect> {
        use crate::model::{TILE_LIMIT, new_tile_id, valid_tile_url};
        let Some(Subpage::ShortcutEdit { cell, mut draft }) = self.subpage.clone() else {
            return vec![];
        };
        let lang = self.preferences.language;
        if draft.title.is_empty() || draft.url.is_empty() {
            self.focus = if draft.title.is_empty() {
                Target::ShortcutName
            } else {
                Target::ShortcutUrl
            };
            self.notify(lang.t("tileIncomplete"));
            return vec![];
        }
        if !draft.url.contains("://") {
            draft.url = format!("http://{}", draft.url);
        }
        if !valid_tile_url(&draft.url) {
            self.focus = Target::ShortcutUrl;
            self.notify(lang.t("tileUrlInvalid"));
            return vec![];
        }
        let new = draft.id.is_empty();
        let tiles = &mut self.preferences.custom_tiles;
        if new {
            if tiles.len() >= TILE_LIMIT {
                self.notify(lang.t("tileLimit"));
                return vec![];
            }
            draft.id = new_tile_id(tiles, &draft.title);
            tiles.push(draft.clone());
        } else if let Some(tile) = tiles.iter_mut().find(|t| t.id == draft.id) {
            *tile = draft.clone();
        } else {
            return vec![];
        }
        self.preferences.sanitize();
        self.close_subpage();
        if let Some((&slot, _)) = self
            .preferences
            .shortcut_widgets
            .iter()
            .find(|(_, s)| s.id == draft.id)
        {
            let widget = HomeWidget::Shortcut(slot);
            if new && let Some(position) = WidgetPosition::from_cell(cell) {
                self.preferences.place_widget(widget, position);
            }
            if self.preferences.has_widget(widget) {
                self.focus = Target::WidgetCell(self.preferences.widget_position(widget).cell());
            }
        }
        vec![Effect::Save]
    }

    /// Keep widget placements across edits from either shortcut editor.
    pub fn replace_tiles(&mut self, tiles: Vec<CustomTile>) -> Vec<Effect> {
        if let Some(Subpage::ShortcutEdit { draft, .. }) = &self.subpage
            && !draft.id.is_empty()
            && self.preferences.custom_tile(&draft.id) != tiles.iter().find(|t| t.id == draft.id)
        {
            if matches!(self.overlay, Some(Overlay::TileEditor)) {
                self.tile_editor = None;
            }
            self.overlay = None;
            self.input_name.clear();
            self.close_subpage();
        }
        self.preferences.custom_tiles = tiles;
        self.preferences.sanitize();
        self.dirty = true;
        if matches!(
            self.subpage,
            Some(Subpage::WidgetPosition(HomeWidget::Shortcut(_)))
        ) {
            self.close_subpage();
        }
        if matches!(
            self.overlay,
            Some(Overlay::WidgetOptions { .. } | Overlay::WidgetCatalog { .. })
        ) {
            if let Some(Overlay::WidgetCatalog { shortcuts, .. }) = &mut self.overlay {
                *shortcuts = false;
            }
            self.back();
        }
        self.reconcile_focus();
        vec![Effect::Save]
    }

    fn send_tile(&mut self, tile: CustomTile) -> Vec<Effect> {
        self.notify(
            self.preferences
                .language
                .format("tileSending", &[("tile", &tile.title)]),
        );
        vec![Effect::FireWebhook(tile)]
    }

    pub fn delete_surrounding_text(&mut self, offset: i32, length: i32) {
        if !self.text_input_active()
            || length <= 0
            || (self.jellyfin_stage == JellyfinAuthStage::PasswordPending
                && matches!(
                    self.keyboard_field,
                    TextField::JellyfinServer
                        | TextField::JellyfinUsername
                        | TextField::JellyfinPassword
                ))
        {
            return;
        }
        // SDL-webOS forwards the native text model's UTF-8 byte offsets,
        // relative to the insertion cursor (at the end of our query).
        let mut query = self.editing_text().to_owned();
        let mut start =
            (query.len() as i64 + i64::from(offset)).clamp(0, query.len() as i64) as usize;
        let mut end = start.saturating_add(length as usize).min(query.len());
        while !query.is_char_boundary(start) {
            start -= 1;
        }
        while !query.is_char_boundary(end) {
            end += 1;
        }
        query.replace_range(start..end, "");
        self.set_editing_text(query);
    }

    pub fn editing_text(&self) -> &str {
        match self.keyboard_field {
            TextField::Location => &self.weather.query,
            TextField::JellyfinServer => &self.jellyfin_server_input,
            TextField::JellyfinUsername => &self.jellyfin_username,
            TextField::JellyfinPassword => self.jellyfin_password.expose(),
            _ => &self.input_name,
        }
    }
    // Numeric widget settings need a decimal point on the fallback keyboard.
    // Reuse Space so all key targets and navigation stay in place.
    pub fn keyboard_key(&self, index: usize) -> &'static str {
        if matches!(self.keyboard_field, TextField::Connection(_)) {
            return self.connections.key(index);
        }
        let key = KEYS[index];
        if key == "Space"
            && let TextField::Lua(id, i) = self.keyboard_field
            && self
                .preferences
                .lua_widgets
                .get(&id)
                .and_then(|w| w.manifest.settings.get(i))
                .is_some_and(|field| field.kind == luma_widget_runtime::Kind::Number)
        {
            "."
        } else {
            key
        }
    }

    pub fn open_keyboard(&mut self, field: TextField) {
        if self.jellyfin_stage == JellyfinAuthStage::PasswordPending
            && matches!(
                field,
                TextField::JellyfinServer
                    | TextField::JellyfinUsername
                    | TextField::JellyfinPassword
            )
        {
            return;
        }
        self.keyboard_field = field;
        // Pointer activation explicitly requests the on-screen keyboard, even
        // with a hardware keyboard connected. Keyboard navigation stays inline.
        if self.hardware_keyboard_connected && !self.pointer {
            self.focus = field.target();
            self.overlay = None;
            self.use_hardware_keyboard();
            return;
        }
        if field != TextField::Location {
            // The TV keyboard starts empty, so a new name replaces the old one.
            self.input_name.clear();
        }
        if cfg!(all(
            feature = "webos",
            target_os = "linux",
            target_arch = "arm"
        )) {
            self.overlay = Some(Overlay::SystemKeyboard);
            self.focus = field.target();
            self.panel_started = None;
            self.dirty = true;
            return;
        }
        self.overlay = Some(Overlay::Keyboard);
        self.focus = Target::Key(0);
        self.animate_panel();
        self.dirty = true;
    }
    fn open_location(&mut self) {
        self.weather.edit(String::new());
        self.subpage = Some(Subpage::WeatherLocation);
        self.focus = Target::WeatherQuery;
        self.scroll = 0.;
        self.animate_panel();
        self.dirty = true;
    }
    fn keyboard_return(&self) -> Target {
        match self.keyboard_field {
            TextField::Location => Target::WeatherSearch,
            field => field.target(),
        }
    }

    fn change_lua(&mut self, id: u32, field: Option<usize>, value: Option<&str>) -> Vec<Effect> {
        if crate::widgets::configure(&mut self.preferences, id, field, value) {
            self.lua_cards.remove(&id);
            self.dirty = true;
            vec![Effect::Save]
        } else {
            self.notify(self.preferences.language.t("luaSettingError"));
            vec![]
        }
    }

    pub fn activate(&mut self) -> Vec<Effect> {
        if let Some(Overlay::WhatsNew {
            page, confirming, ..
        }) = self.overlay
        {
            return self.activate_whats_new(page, confirming);
        }
        if matches!(self.overlay, Some(Overlay::ContentDetails)) {
            self.pointer = false;
            self.dirty = true;
            return self.content_activate();
        }
        if matches!(self.overlay, Some(Overlay::Discover)) {
            self.pointer = false;
            self.dirty = true;
            return self.discovery_activate();
        }
        if self.moving.take().is_some() {
            // Order was saved at every move. A fresh OK release finishes the
            // mode and keeps the selected favorite, rather than launching it.
            self.dirty = true;
            return vec![];
        }
        self.dirty = true;
        match self.focus.clone() {
            Target::LuaItem(..) | Target::LuaAction(..) => return self.activate_lua_item(),
            Target::LuaHistory(id, control) => self.activate_history(id, control),
            Target::LuaPrevious => self.navigate_lua_detail(Direction::Up),
            Target::LuaNext => self.navigate_lua_detail(Direction::Down),
            Target::HomeShortcut(id) => {
                if self.page == Page::Home
                    && self.overlay.is_none()
                    && self.preferences.shortcut_visible(&id)
                    && let Some(tile) = self.preferences.custom_tile(&id).cloned()
                {
                    return self.send_tile(tile);
                }
            }
            Target::Nav(index) => self.open(if index == 2 { 0 } else { index }),
            Target::DiscoverItem(_)
            | Target::DiscoverApp(_)
            | Target::DiscoverBack
            | Target::DiscoverClose
            | Target::DiscoverRetry => {}
            Target::HomeRowRetry(_) => {
                return self.content_library_refresh(false);
            }
            Target::HomeRowItem(row, id) => {
                if self.content_library_active {
                    return self.open_content_item(row, &id);
                }
                if crate::discovery::home::mock_enabled()
                    && let Some(item) = self
                        .home_rows()
                        .into_iter()
                        .find(|entry| entry.kind.index() == row)
                        .and_then(|entry| entry.items.into_iter().find(|item| item.id == id))
                {
                    let notice = self
                        .preferences
                        .language
                        .format("jellyfinMockCardNotice", &[("item", &item.title)]);
                    self.notify(notice);
                }
            }
            Target::ContentJellyfin => {
                self.subpage = Some(Subpage::Jellyfin);
                self.scroll = 0.;
                let effects = self.jellyfin_prepare_entry();
                if !self.preferences.reduced_motion {
                    self.panel_started = Some(std::time::Instant::now());
                }
                if !effects.is_empty() {
                    return effects;
                }
            }
            Target::JellyfinDiscovered(index) => {
                if let Some(info) = self.jellyfin_discovered.get(index).cloned() {
                    self.jellyfin_server_input = info.server_url.clone();
                    self.jellyfin_server = Some(info);
                    return self.jellyfin_start_quick_connect(false);
                }
            }
            Target::JellyfinRefreshServers => return self.jellyfin_start_discovery(),
            Target::JellyfinPlayback => return self.cycle_jellyfin_playback(),
            Target::JellyfinHomeRow(kind) => {
                let enabled = kind.enabled(&self.preferences.jellyfin_home_rows);
                kind.set_enabled(&mut self.preferences.jellyfin_home_rows, !enabled);
                self.dirty = true;
                let mut effects = vec![Effect::Save];
                if self.jellyfin_generation > 0 || self.content_library_active {
                    effects.extend(self.content_library_refresh(false));
                }
                return effects;
            }
            Target::JellyfinSignOut => {
                if self.jellyfin_connected() {
                    self.overlay = Some(Overlay::JellyfinSignOut);
                    self.focus = Target::CancelDelete;
                    self.pressed = None;
                    self.pointer = false;
                    self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
                }
            }
            Target::JellyfinChangeServer => {
                if self.jellyfin_connected() {
                    self.overlay = Some(Overlay::JellyfinChangeServer);
                    self.focus = Target::CancelDelete;
                    self.pressed = None;
                    self.pointer = false;
                    self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
                }
            }
            Target::JellyfinConnect => return self.jellyfin_connect(),
            Target::JellyfinServer => {
                self.open_keyboard(TextField::JellyfinServer);
            }
            Target::JellyfinUsername => {
                self.open_keyboard(TextField::JellyfinUsername);
            }
            Target::JellyfinPassword => {
                self.open_keyboard(TextField::JellyfinPassword);
            }
            Target::JellyfinUsePassword => return self.jellyfin_use_password(),
            Target::JellyfinSignIn => return self.jellyfin_start_password_auth(false),
            Target::JellyfinNewCode => return self.jellyfin_request_new_code(),
            Target::InputsMenu => {
                self.overlay = Some(Overlay::Inputs);
                self.focus = self
                    .inventory
                    .inputs
                    .iter()
                    .find(|input| self.preferences.input_visible(input))
                    .map_or(Target::InputsMenu, |input| Target::Input(input.id.clone()));
            }
            Target::SettingsMenu => {
                self.overlay = Some(Overlay::Settings);
                self.focus = Target::LumaSettings;
            }
            Target::LumaSettings => {
                self.open(2);
                self.section = 0;
                self.focus = Target::Sidebar(0);
            }
            Target::PairingShortcut => {
                self.open(2);
                self.section = CONTROL_CENTER_SECTION;
                self.subpage = Some(Subpage::WebAccess);
                self.focus = Target::WebAccessPair;
            }
            Target::GuestWifiShortcut => {
                if let Some(payload) = self.preferences.guest_wifi_payload()
                    && let Ok(session) = crate::companion::qr(payload)
                {
                    self.overlay = Some(Overlay::GuestWifi { session });
                    self.focus = Target::CloseDialog;
                    self.pressed = None;
                } else {
                    self.focus = Target::GuestWifiSettings;
                    self.activate();
                    self.notify(self.preferences.language.t("guestWifiInvalid"));
                }
            }
            Target::GuestWifiSettings => {
                self.open(2);
                self.section = CONTROL_CENTER_SECTION;
                self.subpage = Some(Subpage::GuestWifi);
                self.focus = Target::GuestWifiToggle;
            }
            Target::GuestWifiToggle => {
                self.preferences.guest_wifi = !self.preferences.guest_wifi;
                return vec![Effect::Save];
            }
            Target::GuestWifiSsid => self.open_keyboard(TextField::GuestWifiSsid),
            Target::GuestWifiPassword => self.open_keyboard(TextField::GuestWifiPassword),
            Target::GuestWifiClearPassword => {
                self.preferences.guest_wifi_password.clear();
                return vec![Effect::Save];
            }
            Target::Retry => return vec![Effect::Reload],
            Target::DismissNotice => self.notice = None,
            Target::CloseDialog => return self.back(),
            Target::UploadWallpaper => {
                self.wallpaper_upload = None;
                self.overlay = Some(Overlay::WallpaperUpload);
                self.focus = Target::CloseDialog;
                self.pressed = None;
            }
            Target::TileEditor => {
                self.tile_editor = None;
                self.overlay = Some(Overlay::TileEditor);
                self.focus = Target::CloseDialog;
                self.pressed = None;
            }
            Target::TvRemoteToggle => {
                self.preferences.tv_remote = !self.preferences.tv_remote;
                return vec![Effect::Save];
            }
            Target::WebAccessToggle => {
                self.preferences.web_access = !self.preferences.web_access;
                return vec![Effect::Save];
            }
            Target::WebAccessPair => {
                // Pairing is the way in, so asking to pair turns web access on.
                let effects = if self.preferences.web_access {
                    vec![]
                } else {
                    self.preferences.web_access = true;
                    vec![Effect::Save]
                };
                self.web_access_pairing = None;
                self.overlay = Some(Overlay::WebAccessPair);
                self.focus = Target::CloseDialog;
                self.pressed = None;
                return effects;
            }
            Target::WebAccessDevice(id) => self.forget_web_devices.push(Some(id)),
            Target::WebAccessRevokeAll => self.forget_web_devices.push(None),
            Target::TvSettings => {
                if matches!(self.overlay, Some(Overlay::Settings)) {
                    self.back();
                }
                return vec![Effect::Launch("com.palm.app.settings".into())];
            }
            Target::App(_) if self.managing_apps() && !self.launching => self.options(),
            Target::App(id) | Target::DockApp(id) | Target::Input(id) if !self.launching => {
                if matches!(self.overlay, Some(Overlay::Inputs)) {
                    self.back();
                }
                return vec![Effect::Launch(id)];
            }
            Target::OpenApp if !self.launching => {
                if let Some(Overlay::Options { id, .. }) = &self.overlay
                    && self.inventory.apps.iter().any(|app| &app.id == id)
                {
                    let id = id.clone();
                    self.back();
                    return vec![Effect::Launch(id)];
                }
            }
            Target::MarketSymbol(kind) => self.open_keyboard(TextField::Market(kind)),
            Target::MapperSearch => self.open_keyboard(TextField::MapperSearch),
            Target::StockSearch => self.open_keyboard(TextField::StockSearch),
            Target::StockResult(symbol) => {
                if let Some(Subpage::Market(kind)) = self.subpage
                    && kind.kind() == HomeWidget::Stocks
                    && self
                        .stock_search
                        .results
                        .iter()
                        .any(|listing| listing.symbol == symbol)
                {
                    self.stock_search = Default::default();
                    self.focus = Target::MarketSymbol(kind);
                    let config = crate::markets::settings_mut(&mut self.preferences, kind);
                    if config.symbol != symbol {
                        config.symbol = symbol;
                        return vec![Effect::Save];
                    }
                }
            }
            Target::MarketCurrency => {
                let kind = if let Some(Subpage::Market(kind)) = self.subpage {
                    kind
                } else {
                    HomeWidget::Crypto
                };
                let currencies = crate::markets::CURRENCIES;
                let current = currencies
                    .iter()
                    .position(|currency| {
                        *currency == crate::markets::settings(&self.preferences, kind).currency
                    })
                    .unwrap_or(0);
                crate::markets::settings_mut(&mut self.preferences, kind).currency =
                    currencies[(current + 1) % currencies.len()].into();
                return vec![Effect::Save];
            }
            Target::WeatherConfigure => {
                self.active_weather = if self.preferences.show_weather {
                    HomeWidget::Weather
                } else {
                    HomeWidget::WeatherForecast
                };
                self.open(2);
                self.section = WIDGETS_SECTION;
                self.open_location();
                self.open_keyboard(TextField::Location);
            }
            Target::WeatherLocation => self.open_location(),
            Target::WeatherTemperature => {
                self.subpage = Some(Subpage::Temperature);
                self.focus = Target::Choice(usize::from(
                    self.preferences.weather_settings(self.active_weather).unit == Unit::Fahrenheit,
                ));
                self.animate_panel();
            }
            Target::WeatherSize => {
                if let Some(Overlay::WidgetOptions { cell }) = self.overlay
                    && let Some(widget) =
                        WidgetPosition::from_cell(cell).and_then(|p| self.preferences.widget_at(p))
                {
                    self.active_weather = widget;
                }
                self.preferences
                    .toggle_weather_widget_size(self.active_weather);
                if matches!(self.overlay, Some(Overlay::WidgetOptions { .. })) {
                    // A non-anchor cell may disappear on shrink, and expanding
                    // at an edge may relocate Weather. Keep its popup attached.
                    self.overlay = Some(Overlay::WidgetOptions {
                        cell: self.preferences.widget_position(self.active_weather).cell(),
                    });
                }
                return vec![Effect::Save];
            }
            Target::WeatherStyle => {
                self.subpage = Some(Subpage::WeatherStyle);
                self.focus = Target::Choice(
                    self.preferences
                        .weather_settings(self.active_weather)
                        .style
                        .index(),
                );
                self.scroll = 0.;
                self.animate_panel();
            }
            Target::WeatherShowLocation => {
                self.preferences
                    .edit_weather(self.active_weather, |config| {
                        config.show_location = !config.show_location;
                    });
                return vec![Effect::Save];
            }
            Target::WeatherShowIcon => {
                self.preferences
                    .edit_weather(self.active_weather, |config| {
                        config.show_icon = !config.show_icon;
                    });
                return vec![Effect::Save];
            }
            Target::WeatherIcons => {
                self.subpage = Some(Subpage::WeatherIcons);
                self.focus = Target::Choice(
                    self.preferences
                        .weather_settings(self.active_weather)
                        .icons
                        .index(),
                );
                self.scroll = 0.;
                self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            }
            Target::WhatsNew => self.show_whats_new(0),
            Target::WhatsNewAutomatic => {
                self.preferences.show_whats_new = !self.preferences.show_whats_new;
                return vec![Effect::Save];
            }
            Target::Attributions => {
                self.subpage = Some(Subpage::Attributions);
                self.focus = Target::AttributionText;
                self.scroll = 0.;
                self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            }
            Target::AttributionText => {}
            Target::WeatherQuery => self.open_keyboard(TextField::Location),
            Target::DateToggle => {
                self.preferences.show_date = !self.preferences.show_date;
                return vec![Effect::Save];
            }
            Target::DateFormat => {
                self.subpage = Some(Subpage::DateFormat);
                self.focus = Target::Choice(self.preferences.date_format.index());
                self.scroll = 0.;
                self.animate_panel();
            }
            Target::ClockFormat | Target::ClockTimeFormat => {
                let format = self.focus == Target::ClockFormat;
                self.subpage = Some(if format {
                    Subpage::ClockFormat
                } else {
                    Subpage::TimeFormat
                });
                self.focus = Target::Choice(if format {
                    crate::model::CLOCK_FORMATS
                        .iter()
                        .position(|(value, _)| *value == self.preferences.clock_hour_24)
                        .unwrap_or_default()
                } else {
                    usize::from(self.preferences.show_seconds)
                });
                self.scroll = 0.;
                self.animate_panel();
            }
            Target::InputIcon => {
                if let Some(Subpage::Input(id)) = self.subpage.clone() {
                    let selected = self
                        .preferences
                        .input_icon(&id)
                        .and_then(|saved| {
                            crate::model::INPUT_ICONS
                                .iter()
                                .position(|(icon, _)| *icon == saved)
                        })
                        .map_or(0, |index| index + 1);
                    self.subpage = Some(Subpage::InputIcons(id));
                    self.focus = Target::Choice(selected);
                    self.scroll = 0.;
                    self.animate_panel();
                }
            }
            Target::InputRename => self.open_keyboard(TextField::InputName),
            Target::GreetingName => self.open_keyboard(TextField::GreetingName),
            Target::GreetingNameReset => {
                self.focus = Target::GreetingName;
                if !self.preferences.greeting_name.is_empty() {
                    self.preferences.greeting_name.clear();
                    return vec![Effect::Save];
                }
            }
            Target::WidgetCell(cell) if cell < HOME_GRID_CELLS => {
                if let Some(widget) = WidgetPosition::from_cell(cell)
                    .and_then(|position| self.preferences.widget_at(position))
                {
                    self.overlay = Some(Overlay::WidgetOptions { cell });
                    self.focus = if !crate::widgets::configurable(&self.preferences, widget) {
                        Target::MoveWidget(widget)
                    } else {
                        Target::ConfigureWidget(widget)
                    };
                } else {
                    self.open_widget_catalog(cell);
                }
                self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            }
            Target::WidgetAdd => {
                self.open_widget_catalog(0);
            }
            Target::WidgetReset => {
                if self.preferences.reset_widgets() {
                    return vec![Effect::Save];
                }
            }
            Target::ShortcutCatalog => {
                let choices = self.widget_choices(true);
                if let Some(Overlay::WidgetCatalog {
                    cell,
                    shortcuts,
                    offset,
                    ..
                }) = &mut self.overlay
                {
                    if choices == [Target::NewShortcut] {
                        let cell = *cell;
                        self.edit_shortcut(cell, CustomTile::default());
                    } else if let Some(first) = choices.into_iter().next() {
                        *shortcuts = true;
                        *offset = 0;
                        self.focus = first;
                    }
                }
            }
            Target::NewShortcut => {
                if let Some(Overlay::WidgetCatalog {
                    cell,
                    shortcuts: true,
                    ..
                }) = self.overlay
                {
                    self.edit_shortcut(cell, CustomTile::default());
                }
            }
            Target::ShortcutName => self.open_keyboard(TextField::ShortcutName),
            Target::ShortcutUrl => self.open_keyboard(TextField::ShortcutUrl),
            Target::ShortcutMethod | Target::ShortcutIcon => self.cycle_shortcut(false),
            Target::SaveShortcut => return self.save_shortcut(),
            Target::WidgetPage(next) => {
                if let Some(Overlay::WidgetCatalog { shortcuts, .. }) = self.overlay
                    && let Some(target) = self.widget_choices(shortcuts).into_iter().nth(next)
                    && let Some(Overlay::WidgetCatalog { offset, .. }) = &mut self.overlay
                {
                    *offset = next;
                    self.focus = target;
                }
            }
            Target::AddWidget(widget) => {
                if self.preferences.has_widget(widget) {
                    return vec![];
                }
                if let Some(Overlay::WidgetCatalog { cell, .. }) = self.overlay.take() {
                    self.preferences.prepare_widget(widget);
                    self.subpage = Some(Subpage::WidgetPosition(widget));
                    let cell = WidgetPosition::from_cell(cell)
                        .filter(|position| self.preferences.can_place_widget(widget, *position))
                        .or_else(|| {
                            (0..HOME_GRID_CELLS)
                                .filter_map(WidgetPosition::from_cell)
                                .find(|position| {
                                    self.preferences.can_place_widget(widget, *position)
                                })
                        })
                        .map_or(cell, WidgetPosition::cell);
                    self.focus = Target::Choice(cell);
                    self.widget_position_cell = cell;
                    self.panel_started = None;
                    self.scroll = 0.;
                }
            }
            Target::RemoveWidget(widget) => {
                if let Some(Overlay::WidgetOptions { cell }) = self.overlay.take() {
                    self.preferences.set_widget_present(widget, false);
                    self.widget_layout_changed(widget);
                    self.focus = Target::WidgetCell(cell);
                    self.panel_started = None;
                    return vec![Effect::Save];
                }
            }
            Target::Connection(id) if self.subpage == Some(Subpage::Lua(id)) => {
                self.open_connection(id);
                self.animate_panel();
            }
            Target::ConnectionField(field) if self.connection_editable() => {
                self.open_keyboard(TextField::Connection(field))
            }
            Target::ConnectionConnect
            | Target::ConnectionAccount(_)
            | Target::ConnectionAllow
            | Target::ConnectionDisconnect => self.change_connection(),
            Target::LuaSize(id) => return self.change_lua(id, None, None),
            Target::LuaField(id, i) => {
                if let Some(field) = self
                    .preferences
                    .lua_widgets
                    .get(&id)
                    .and_then(|w| w.manifest.settings.get(i))
                {
                    if field.editable() {
                        self.open_keyboard(TextField::Lua(id, i));
                    } else {
                        return self.change_lua(id, Some(i), None);
                    }
                }
            }
            Target::ConfigureWidget(widget) => {
                if let HomeWidget::Shortcut(i) = widget {
                    if let Some(tile) = self.preferences.shortcut(i).cloned() {
                        self.edit_shortcut(self.preferences.widget_position(widget).cell(), tile);
                    }
                    return vec![];
                }
                if let HomeWidget::Lua(id) = widget {
                    if !crate::widgets::configurable(&self.preferences, widget) {
                        return vec![];
                    }
                    self.overlay = None;
                    self.subpage = Some(Subpage::Lua(id));
                    self.focus = if self.preferences.lua_widgets[&id].manifest.sizes.len() > 1 {
                        Target::LuaSize(id)
                    } else if self.preferences.lua_widgets[&id]
                        .manifest
                        .settings
                        .is_empty()
                    {
                        Target::Connection(id)
                    } else {
                        Target::LuaField(id, 0)
                    };
                    self.scroll = 0.;
                    self.panel_started = None;
                    return vec![];
                }
                self.stock_search = Default::default();
                if self.page != Page::Settings {
                    self.open(2);
                }
                self.section = WIDGETS_SECTION;
                self.overlay = None;
                if widget.is_weather() {
                    self.active_weather = widget;
                }
                self.subpage = Some(match widget.kind() {
                    HomeWidget::Greeting => Subpage::Greeting,
                    HomeWidget::Weather | HomeWidget::WeatherForecast => Subpage::Weather,
                    HomeWidget::Crypto | HomeWidget::Stocks => Subpage::Market(widget),
                    _ => unreachable!(),
                });
                self.focus = match widget.kind() {
                    HomeWidget::Greeting => Target::DateToggle,
                    HomeWidget::Weather | HomeWidget::WeatherForecast => Target::WeatherLocation,
                    HomeWidget::Crypto | HomeWidget::Stocks => Target::MarketSymbol(widget),
                    _ => unreachable!(),
                };
                self.scroll = 0.;
                self.panel_started = None;
            }
            Target::MoveWidget(widget) => {
                self.overlay = None;
                let position = self.preferences.widget_position(widget);
                self.subpage = Some(Subpage::WidgetPosition(widget));
                self.focus = Target::Choice(position.cell());
                self.widget_position_cell = position.cell();
                self.scroll = 0.;
                self.panel_started = None;
            }
            Target::UpdateNotifications => {
                self.preferences.update_notifications = !self.preferences.update_notifications;
                return vec![Effect::Save];
            }
            Target::InstallUpdate => {
                if !self.update_busy()
                    && let Some(version) = &self.available_update
                {
                    let version = version.clone();
                    if crate::update::requires_home_chooser_confirmation(
                        env!("CARGO_PKG_VERSION"),
                        &version,
                    ) {
                        self.overlay = Some(Overlay::UpdateConfirmation { version });
                        self.focus = Target::CloseDialog;
                        self.pressed = None;
                        self.panel_started = None;
                        return vec![];
                    }
                    self.update = crate::update::InstallStatus::Downloading(0);
                    return vec![Effect::UpdateDownload(version)];
                }
            }
            Target::ConfirmUpdate => {
                if !self.update_busy()
                    && let Some(Overlay::UpdateConfirmation { version }) = &self.overlay
                    && self.available_update.as_ref() == Some(version)
                {
                    let version = version.clone();
                    self.overlay = None;
                    self.focus = Target::InstallUpdate;
                    self.pressed = None;
                    self.update = crate::update::InstallStatus::Downloading(0);
                    return vec![Effect::UpdateDownload(version)];
                }
            }
            Target::CheckUpdates => {
                if !self.update_busy() {
                    self.update = crate::update::InstallStatus::Idle;
                    self.update_status = crate::update::Status::Checking;
                    self.update_check_requested = true;
                    self.dirty = true;
                }
            }
            Target::Tile(_) => self.options(),
            Target::TileTest(id) => {
                if matches!(&self.overlay, Some(Overlay::Options { id: current, restore: Target::Tile(_), .. }) if current == &id)
                    && let Some(tile) = self.preferences.custom_tile(&id).cloned()
                {
                    return self.send_tile(tile);
                }
            }
            Target::TileRemove(id) => {
                if matches!(&self.overlay, Some(Overlay::Options { id: current, restore: Target::Tile(_), .. }) if current == &id)
                    && let Some(tile) = self.preferences.remove_tile(&id)
                {
                    self.overlay = None;
                    self.notify(
                        self.preferences
                            .language
                            .format("tileRemoved", &[("tile", &tile.title)]),
                    );
                    self.close_subpage();
                    return vec![Effect::Save];
                }
            }
            Target::InputNameReset => {
                if let Some(Subpage::Input(id)) = &self.subpage
                    && self.preferences.input_names.remove(id).is_some()
                {
                    self.focus = Target::InputRename;
                    return vec![Effect::Save];
                }
            }
            Target::WeatherSearch => {
                return self
                    .weather
                    .search(self.preferences.language)
                    .map(|command| vec![Effect::Weather(command)])
                    .unwrap_or_default();
            }
            Target::WeatherClear => {
                self.preferences
                    .edit_weather(self.active_weather, |config| config.location = None);
                self.widget_weather_mut(self.active_weather)
                    .remove_location();
                self.weather.cancel_search();
                self.focus = Target::WeatherSearch;
                return vec![
                    Effect::Save,
                    Effect::Weather(match self.active_weather {
                        HomeWidget::ExtraWeather(index) => {
                            weather::Command::ClearWidgetCache(index)
                        }
                        _ => weather::Command::ClearCache,
                    }),
                ];
            }
            Target::WeatherResult(index) => {
                if let Some(place) = self.weather.results.get(index).cloned() {
                    self.preferences
                        .edit_weather(self.active_weather, |config| config.location = Some(place));
                    self.widget_weather_mut(self.active_weather)
                        .invalidate_forecast();
                    self.weather.cancel_search();
                    self.focus = Target::WeatherSearch;
                    return vec![Effect::Save];
                }
            }
            Target::Sidebar(index) => {
                self.leave_sign_in();
                self.section = index;
                self.scroll = 0.;
                self.stock_search = Default::default();
                self.subpage = None;
                self.focus = self.section_entry();
            }
            Target::SwitcherStyle => {
                self.subpage = Some(Subpage::SwitcherStyle);
                self.focus = Target::Choice(
                    crate::model::SwitcherStyle::ALL
                        .iter()
                        .position(|&style| style == self.preferences.switcher_style)
                        .unwrap_or(0),
                );
                self.scroll = 0.;
                self.animate_panel();
            }
            Target::SwitcherClock => {
                self.preferences.switcher_clock = !self.preferences.switcher_clock;
                return vec![Effect::Save];
            }
            Target::Setting(index) => {
                match index {
                    APP_SWITCHER_SETTING => {
                        self.subpage = Some(Subpage::AppSwitcher);
                        self.focus = Target::SwitcherStyle;
                        self.scroll = 0.;
                        self.animate_panel();
                        return vec![];
                    }
                    WEB_ACCESS_SETTING => {
                        self.section = CONTROL_CENTER_SECTION;
                        self.subpage = Some(Subpage::WebAccess);
                        self.focus = Target::WebAccessPair;
                        self.scroll = 0.;
                        self.animate_panel();
                        return vec![];
                    }
                    14 => {
                        self.preferences.show_drawer_app_names =
                            !self.preferences.show_drawer_app_names
                    }
                    SMOOTH_DRAWER_FADE_SETTING => {
                        self.preferences.smooth_drawer_fade = !self.preferences.smooth_drawer_fade
                    }
                    13 => {
                        self.subpage = Some(Subpage::AppDrawer);
                        self.focus = Target::Setting(15);
                        self.scroll = 0.;
                        self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
                        return vec![];
                    }
                    15 => {
                        self.subpage = Some(Subpage::AppDrawerStyle);
                        self.focus = Target::Choice(usize::from(
                            self.preferences.app_drawer_style
                                == crate::model::AppDrawerStyle::Minimal,
                        ));
                        self.scroll = 0.;
                        self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
                        return vec![];
                    }
                    10 => {
                        self.subpage = Some(Subpage::AppSorting);
                        self.focus = Target::Choice(usize::from(
                            self.preferences.app_sorting == crate::model::AppSorting::Usage,
                        ));
                        self.scroll = 0.;
                        self.animate_panel();
                        return vec![];
                    }
                    1 => {
                        self.subpage = Some(Subpage::Clock);
                        self.scroll = 0.;
                        self.animate_panel();
                        self.focus = Target::ClockFormat;
                        return vec![];
                    }
                    2 => self.preferences.reduced_motion = !self.preferences.reduced_motion,
                    11 => self.preferences.ui_sounds = !self.preferences.ui_sounds,
                    4 => {
                        self.subpage = Some(Subpage::Language);
                        self.focus = Target::Choice(self.preferences.language.index());
                        self.animate_panel();
                        return vec![];
                    }
                    5 => return vec![Effect::Quit],
                    REMOTE_SHORTCUT_ROW if self.buttons.shortcut_visible() => {
                        let selected = crate::web_settings::SHORTCUT_OPTIONS
                            .iter()
                            .position(|&(key, _)| key == self.shortcut);
                        self.open_shortcut_picker(Subpage::RemoteShortcut, selected);
                        return self.request_shortcut("status");
                    }
                    REMOTE_SHORTCUT_ROW => return vec![],
                    row @ (SWITCHER_ROW | QUICK_ROW | ADVANCED_ROW)
                        if self.buttons.shortcut_visible() =>
                    {
                        let (page, current) = match row {
                            ADVANCED_ROW => (Subpage::AdvancedShortcut, &self.advanced_shortcut),
                            QUICK_ROW => (Subpage::QuickShortcut, &self.quick_shortcut),
                            _ => (Subpage::SwitcherShortcut, &self.switcher_shortcut),
                        };
                        let selected =
                            crate::web_settings::switcher_options(self.preferences.language)
                                .iter()
                                .position(|(key, _)| key == current);
                        self.open_shortcut_picker(page, selected);
                        return vec![];
                    }
                    TV_INPUT_ROW => return self.toggle_tv_input(),
                    9 => {
                        self.reset_icon_cache = true;
                        return vec![];
                    }
                    7 => {
                        self.subpage = Some(Subpage::TextRendering);
                        self.focus = Target::Choice(self.preferences.text_rendering.index());
                        self.scroll = 0.;
                        self.animate_panel();
                        return vec![];
                    }
                    _ => return vec![Effect::Reload],
                }
                return vec![Effect::Save];
            }
            Target::Background(_) => {
                self.options();
            }
            Target::WallpaperCycle => {
                self.subpage = Some(Subpage::WallpaperRotation);
                let selected = self
                    .preferences
                    .wallpaper_cycle
                    .then_some(self.preferences.wallpaper_interval_minutes);
                self.focus = Target::Choice(
                    crate::wallpaper_cycle::Interval::choices()
                        .position(|choice| choice == selected)
                        .unwrap_or(0),
                );
                self.scroll = 0.;
                self.animate_panel();
                return vec![];
            }
            Target::WallpaperGradient => {
                // On, then subtle (for uploaded photos), then off.
                let preferences = &mut self.preferences;
                match (
                    preferences.wallpaper_gradient,
                    preferences.subtle_photo_gradient,
                ) {
                    (true, false) => {
                        preferences.subtle_photo_gradient = true;
                        return vec![Effect::Save, Effect::PrepareSubtleWallpapers];
                    }
                    (true, true) => preferences.wallpaper_gradient = false,
                    (false, _) => {
                        preferences.wallpaper_gradient = true;
                        preferences.subtle_photo_gradient = false;
                    }
                }
                return vec![Effect::Save];
            }
            Target::UseBackground => {
                let Some(Overlay::BackgroundOptions { id, .. }) = self.overlay.clone() else {
                    return vec![];
                };
                if self.deleting_wallpaper.as_deref() == Some(&id) {
                    return vec![];
                }
                if !self.background_ids().any(|known| known == id) {
                    return self.back();
                }
                self.use_background(id);
                self.back();
                return vec![Effect::Save];
            }
            Target::DeleteBackground => {
                if let Some(Overlay::BackgroundOptions { id, restore }) = self.overlay.clone()
                    && self.can_delete_background(&id)
                    && self.deleting_wallpaper.is_none()
                {
                    self.overlay = Some(Overlay::BackgroundDelete { id, restore });
                    self.focus = Target::CancelDelete;
                    self.pointer = false;
                    self.pressed = None;
                    self.panel_started = None;
                }
            }
            Target::InputMode(id) => {
                let mode = self
                    .preferences
                    .input_modes
                    .get(&id)
                    .copied()
                    .unwrap_or_default();
                self.subpage = Some(Subpage::Input(id));
                self.animate_panel();
                self.focus = Target::Choice(match mode {
                    InputMode::On => 0,
                    InputMode::Off => 1,
                    InputMode::Auto => 2,
                });
            }
            Target::Choice(index) => {
                match self.subpage.clone() {
                    Some(Subpage::WidgetPosition(widget)) => {
                        let Some(position) = WidgetPosition::from_cell(index) else {
                            return vec![];
                        };
                        if !self.preferences.can_place_widget(widget, position) {
                            return vec![];
                        }
                        let added = !self.preferences.has_widget(widget);
                        let changed = self.preferences.place_widget(widget, position);
                        self.preferences.set_widget_present(widget, true);
                        if added {
                            self.widget_layout_changed(widget);
                        }
                        let mut pending = self.close_subpage();
                        if changed || added {
                            pending.push(Effect::Save);
                        }
                        return pending;
                    }
                    Some(Subpage::WeatherStyle) => {
                        self.preferences.set_weather_widget_style(
                            self.active_weather,
                            crate::model::WeatherStyle::ALL
                                [index.min(crate::model::WeatherStyle::ALL.len() - 1)],
                        );
                    }
                    Some(Subpage::WeatherIcons) => {
                        let Some(style) = crate::model::WeatherIconStyle::ALL.get(index) else {
                            return vec![];
                        };
                        self.preferences
                            .edit_weather(self.active_weather, |config| config.icons = *style);
                    }
                    Some(Subpage::AppDrawerStyle) => {
                        self.preferences.app_drawer_style =
                            crate::model::AppDrawerStyle::ALL[index.min(1)];
                    }
                    Some(Subpage::SwitcherStyle) => {
                        let Some(&style) = crate::model::SwitcherStyle::ALL.get(index) else {
                            return vec![];
                        };
                        self.preferences.switcher_style = style;
                    }
                    Some(Subpage::AppSorting) => {
                        self.preferences.app_sorting = crate::model::AppSorting::ALL[index.min(1)];
                    }
                    Some(Subpage::ClockFormat) => {
                        self.preferences.clock_hour_24 = crate::model::CLOCK_FORMATS[index].0;
                        self.tv_clock_pending = false;
                    }
                    Some(Subpage::TimeFormat) => self.preferences.show_seconds = index == 1,
                    Some(Subpage::DateFormat) => {
                        self.preferences.date_format = crate::model::DateFormat::ALL[index.min(3)];
                    }
                    Some(Subpage::InputIcons(id)) => {
                        let icon = if index == 0 {
                            ""
                        } else if let Some((icon, _)) = crate::model::INPUT_ICONS.get(index - 1) {
                            *icon
                        } else {
                            return vec![];
                        };
                        let changed = self.preferences.set_input_icon(&id, icon);
                        let mut pending = self.close_subpage();
                        if changed {
                            pending.push(Effect::Save);
                        }
                        return pending;
                    }
                    Some(Subpage::Input(id)) => {
                        self.preferences.input_modes.insert(
                            id,
                            [InputMode::On, InputMode::Off, InputMode::Auto][index.min(2)],
                        );
                    }
                    Some(Subpage::Temperature) => {
                        self.preferences
                            .edit_weather(self.active_weather, |config| {
                                config.unit = if index == 1 {
                                    Unit::Fahrenheit
                                } else {
                                    Unit::Celsius
                                }
                            });
                    }
                    Some(Subpage::Language) => {
                        self.preferences.language =
                            Language::ALL[index.min(Language::ALL.len() - 1)];
                        self.weather.cancel_search();
                    }
                    None if self.remote_page() => {
                        if self
                            .buttons
                            .model
                            .as_ref()
                            .is_some_and(|m| !m.busy && crate::button_mapper::reset_row(m, index))
                        {
                            self.overlay = Some(Overlay::MapperReset { index });
                            self.focus = Target::CancelDelete;
                            self.animate_panel();
                            return vec![];
                        }
                        return self.button_input(crate::button_mapper::activate);
                    }
                    Some(
                        Subpage::SwitcherShortcut
                        | Subpage::QuickShortcut
                        | Subpage::AdvancedShortcut,
                    ) => {
                        let choices =
                            crate::web_settings::switcher_options(self.preferences.language);
                        if let Some((key, _)) = choices.get(index) {
                            let destination = match self.subpage {
                                Some(Subpage::AdvancedShortcut) => Destination::Advanced,
                                Some(Subpage::QuickShortcut) => Destination::Quick,
                                _ => Destination::Switcher,
                            };
                            return self.request_switcher(destination, key, false);
                        }
                        return vec![];
                    }
                    Some(Subpage::RemoteShortcut) => {
                        if !self.buttons.shortcut_visible() {
                            return vec![];
                        }
                        let Some(&(key, _)) = crate::web_settings::SHORTCUT_OPTIONS.get(index)
                        else {
                            return vec![];
                        };
                        let effects = self.request_shortcut(key);
                        if !effects.is_empty() {
                            self.saving_shortcut = true;
                        }
                        return effects;
                    }
                    Some(Subpage::WallpaperRotation) => {
                        let Some(choice) = crate::wallpaper_cycle::Interval::choices().nth(index)
                        else {
                            return vec![];
                        };
                        self.preferences.wallpaper_cycle = choice.is_some();
                        if let Some(interval) = choice {
                            self.preferences.wallpaper_interval_minutes = interval;
                        }
                        self.preferences.wallpaper_changed = unix_now();
                    }
                    Some(Subpage::TextRendering) => {
                        let mode = TextRendering::ALL[index.min(TextRendering::ALL.len() - 1)];
                        if mode != self.preferences.text_rendering {
                            self.preferences.text_rendering = mode;
                            self.notify(self.preferences.language.t("textRenderingRestart"));
                        }
                    }
                    Some(
                        Subpage::WeatherLocation
                        | Subpage::Lua(_)
                        | Subpage::Connection(_)
                        | Subpage::Market(_)
                        | Subpage::Greeting
                        | Subpage::Clock
                        | Subpage::AppDrawer
                        | Subpage::AppSwitcher
                        | Subpage::Weather
                        | Subpage::ShortcutEdit { .. }
                        | Subpage::WebAccess
                        | Subpage::GuestWifi
                        | Subpage::Attributions
                        | Subpage::Jellyfin,
                    ) => {
                        return vec![];
                    }
                    None => return vec![],
                }
                let mut pending = self.close_subpage();
                pending.push(Effect::Save);
                return pending;
            }
            Target::MoveApp => {
                if let Some(Overlay::Options { id, .. }) = &self.overlay
                    && self.can_move_app()
                    && self.favorite_apps().iter().any(|app| &app.id == id)
                {
                    let id = id.clone();
                    self.open(0);
                    self.focus = Target::App(id.clone());
                    if let Some(index) = self.dock_apps().iter().position(|app| app.id == id) {
                        self.scroll_favorites(index as f32 * HOME_TILE_PITCH);
                    }
                    self.moving = Some(id);
                    self.notice = None;
                    self.pointer = false;
                    self.pressed = None;
                }
                return vec![];
            }
            Target::Option(index) => {
                if index == 2 {
                    if let Some(Overlay::Options { id, restore }) = &self.overlay
                        && crate::platform::can_uninstall(id)
                        && self.uninstalling.is_none()
                        && self.inventory.apps.iter().any(|app| &app.id == id)
                    {
                        self.overlay = Some(Overlay::Delete {
                            id: id.clone(),
                            restore: restore.clone(),
                        });
                        self.focus = Target::CancelDelete;
                        self.pointer = false;
                        self.pressed = None;
                        self.panel_started = None;
                    }
                    return vec![];
                }
                let Some(Overlay::Options { id, restore }) = self.overlay.take() else {
                    return vec![];
                };
                self.panel_started = None;
                let old_ids: Vec<_> = self.apps().iter().map(|a| a.id.clone()).collect();
                let old_index = old_ids.iter().position(|item| item == &id).unwrap_or(0);
                let mut favorites = self.preferences.favorites(&self.inventory.apps);
                let title = self
                    .inventory
                    .apps
                    .iter()
                    .find(|app| app.id == id)
                    .map_or(id.clone(), |app| app.title.clone());
                if index == 0 {
                    if favorites.contains(&id) {
                        favorites.retain(|item| item != &id);
                        self.notify(
                            self.preferences
                                .language
                                .format("favoriteRemoved", &[("app", &title)]),
                        );
                    } else {
                        favorites.push(id.clone());
                        self.notify(
                            self.preferences
                                .language
                                .format("favoriteAdded", &[("app", &title)]),
                        );
                    }
                    self.preferences.hidden.retain(|item| item != &id);
                    self.preferences.favorites = Some(favorites);
                } else if index == 1 {
                    if self.preferences.hidden.contains(&id) {
                        self.preferences.hidden.retain(|item| item != &id);
                        self.notify(
                            self.preferences
                                .language
                                .format("appRestored", &[("app", &title)]),
                        );
                    } else {
                        self.preferences.hidden.push(id.clone());
                        self.notify(
                            self.preferences
                                .language
                                .format("appHidden", &[("app", &title)]),
                        );
                    }
                }
                self.refresh_mapper_apps();
                self.focus = restore;
                self.pointer = false;
                if let Target::App(id) = &self.focus {
                    let apps = self.apps();
                    if !apps.iter().any(|app| &app.id == id) {
                        self.focus = apps
                            .get(old_index.min(apps.len().saturating_sub(1)))
                            .map(|app| Target::App(app.id.clone()))
                            .unwrap_or_else(|| self.first_content());
                    }
                }
                self.reconcile_focus();
                return if index < 2 {
                    vec![Effect::Save]
                } else {
                    vec![]
                };
            }
            Target::CancelDelete => {
                if matches!(self.overlay, Some(Overlay::JellyfinHttpConsent)) {
                    return self.jellyfin_cancel_http_consent();
                }
                return self.back();
            }
            Target::ConfirmDelete => {
                if matches!(self.overlay, Some(Overlay::JellyfinHttpConsent)) {
                    self.overlay = None;
                    self.panel_started = None;
                    self.pressed = None;
                    self.jellyfin_error = None;
                    let Some(next) = self.jellyfin_consent_next.take() else {
                        return vec![];
                    };
                    return match next {
                        JellyfinAfterValidate::QuickConnect => {
                            self.jellyfin_start_quick_connect(true)
                        }
                        JellyfinAfterValidate::Password => self.jellyfin_start_password_auth(true),
                    };
                }
                if matches!(
                    self.overlay,
                    Some(Overlay::JellyfinSignOut | Overlay::JellyfinChangeServer)
                ) {
                    if matches!(self.jellyfin_pending, Some(JellyfinPending::SignOut(_))) {
                        return vec![];
                    }
                    let mode = if matches!(self.overlay, Some(Overlay::JellyfinSignOut)) {
                        JellyfinSignOutMode::SignOut
                    } else {
                        JellyfinSignOutMode::ChangeServer
                    };
                    self.jellyfin_error = None;
                    self.dirty = true;
                    let generation = self.jellyfin_next_generation();
                    self.jellyfin_pending = Some(JellyfinPending::SignOut(mode));
                    return vec![Effect::Jellyfin(crate::jellyfin::Command::SignOut {
                        generation,
                    })];
                }
                if let Some(Overlay::MapperReset { index }) = self.overlay {
                    self.back();
                    if self.buttons.confirm_reset(index) {
                        return vec![Effect::ButtonMapper(false)];
                    }
                    return vec![];
                }
                if let Some(Overlay::BackgroundDelete { id, .. }) = self.overlay.clone() {
                    if self.can_delete_background(&id) && self.deleting_wallpaper.is_none() {
                        if crate::wallpapers::valid_id(&id) {
                            self.deleting_wallpaper = Some(id.clone());
                            self.focus = Target::CancelDelete;
                            return vec![Effect::DeleteWallpaper(id)];
                        }
                        // Packaged assets remain intact; persist removal from the gallery.
                        self.finish_background_delete(&id);
                        return vec![Effect::Save];
                    }
                    return vec![];
                }
                if let Some(Overlay::Delete { id, .. }) = &self.overlay
                    && self.uninstalling.is_none()
                    && crate::platform::can_uninstall(id)
                    && self.inventory.apps.iter().any(|app| &app.id == id)
                {
                    self.uninstalling = Some(id.clone());
                    self.focus = Target::CancelDelete;
                    return vec![Effect::Uninstall(id.clone())];
                }
            }
            Target::Key(index) => match self.keyboard_key(index) {
                "ABC" | "#+=" | "abc" => self.connections.switch_keys(),
                "Space" => self.text(" "),
                "Delete" => self.delete(),
                "Clear" => self.set_editing_text(String::new()),
                "Done" => return self.submit_text_input(),
                key => self.text(key),
            },
            _ => {}
        }
        vec![]
    }

    pub fn back(&mut self) -> Vec<Effect> {
        self.pointer = false;
        self.dirty = true;
        if self.page == Page::Home
            && self.overlay.is_none()
            && let Target::LuaHistory(id, HistoryControl::Bar(_)) = self.focus
        {
            self.focus = Target::LuaHistory(id, HistoryControl::Period);
            self.hover = None;
            self.pressed = None;
            return vec![];
        }
        if let Some(Overlay::WhatsNew {
            page, confirming, ..
        }) = self.overlay
        {
            if confirming {
                self.show_whats_new(page);
            } else {
                self.overlay = Some(Overlay::WhatsNew {
                    page,
                    indicator_from: crate::whats_new::Indicators::at(page),
                    confirming: true,
                });
                self.focus = Target::CloseDialog;
                self.hover = None;
                self.pressed = None;
                self.panel_started = None;
            }
            return vec![];
        }
        if self.moving.take().is_some() {
            return vec![];
        }
        if matches!(self.overlay, Some(Overlay::ContentDetails)) {
            self.content_back();
            return vec![];
        }
        if matches!(self.overlay, Some(Overlay::Discover)) {
            self.discovery_back();
            return vec![];
        }
        if let Some(overlay) = self.overlay.take() {
            self.panel_started = None;
            if matches!(overlay, Overlay::JellyfinHttpConsent) {
                return self.jellyfin_cancel_http_consent();
            }
            if matches!(
                overlay,
                Overlay::JellyfinSignOut | Overlay::JellyfinChangeServer
            ) {
                if matches!(self.jellyfin_pending, Some(JellyfinPending::SignOut(_))) {
                    self.overlay = Some(overlay);
                    return vec![];
                }
                self.jellyfin_error = None;
                self.focus = if matches!(overlay, Overlay::JellyfinSignOut) {
                    Target::JellyfinSignOut
                } else {
                    Target::JellyfinChangeServer
                };
                self.pressed = None;
                return vec![];
            }
            if let Overlay::LuaDetail { widget, selection } = overlay {
                self.focus = Target::LuaItem(widget, selection);
                self.hover = None;
                self.pressed = None;
                self.reconcile_lua_focus();
                return vec![];
            }
            if let Overlay::MapperReset { index } = overlay {
                self.focus = Target::Choice(index);
                self.pressed = None;
                return vec![];
            }
            if matches!(overlay, Overlay::UpdateConfirmation { .. }) {
                self.focus = Target::InstallUpdate;
                self.pressed = None;
                self.reconcile_focus();
                return vec![];
            }
            if let Overlay::WidgetCatalog {
                shortcuts: true,
                cell,
                restore,
                ..
            } = overlay
            {
                let offset =
                    self.widget_choices(false).len().saturating_sub(1) / WIDGET_PAGE * WIDGET_PAGE;
                self.overlay = Some(Overlay::WidgetCatalog {
                    shortcuts: false,
                    cell,
                    restore,
                    offset,
                });
                self.focus = Target::ShortcutCatalog;
                self.pressed = None;
                return vec![];
            }
            if let Overlay::WidgetCatalog { restore, .. } = overlay {
                self.focus = restore;
                self.pressed = None;
                return vec![];
            }
            if let Overlay::WidgetOptions { cell } = overlay {
                self.focus = Target::WidgetCell(cell);
                self.pressed = None;
                return vec![];
            }
            if matches!(overlay, Overlay::Inputs | Overlay::Settings) {
                self.focus = if matches!(overlay, Overlay::Inputs) {
                    Target::InputsMenu
                } else {
                    Target::SettingsMenu
                };
                self.pressed = None;
                return vec![];
            }
            if matches!(overlay, Overlay::GuestWifi { .. }) {
                self.overlay = Some(Overlay::Settings);
                self.focus = Target::GuestWifiShortcut;
                self.pressed = None;
                return vec![];
            }
            if let Overlay::BackgroundDelete { id, restore } = overlay {
                self.overlay = Some(Overlay::BackgroundOptions { id, restore });
                self.focus = Target::DeleteBackground;
                self.pressed = None;
                return vec![];
            }
            if let Overlay::BackgroundOptions { id, .. } = overlay {
                self.focus = self.background_target(&id);
                self.pressed = None;
                return vec![];
            }
            if matches!(overlay, Overlay::WallpaperUpload) {
                self.wallpaper_upload = None;
                self.focus = Target::UploadWallpaper;
                self.pressed = None;
                return vec![];
            }
            if matches!(overlay, Overlay::TileEditor) {
                self.tile_editor = None;
                self.focus = Target::TileEditor;
                self.pressed = None;
                return vec![];
            }
            if matches!(overlay, Overlay::WebAccessPair) {
                self.web_access_pairing = None;
                self.focus = Target::WebAccessPair;
                self.pressed = None;
                return vec![];
            }
            if let Overlay::Delete { id, restore } = overlay {
                self.overlay = Some(Overlay::Options { id, restore });
                self.focus = Target::Option(2);
                self.pressed = None;
                return vec![];
            }
            if let Overlay::Options { restore, .. } = overlay {
                self.focus = restore;
                self.reconcile_focus();
                return vec![];
            }
            self.focus = self.keyboard_return();
            return self.commit_text_input();
        }
        if self.page == Page::Settings && matches!(self.focus, Target::Sidebar(_)) {
            self.open(0);
            return vec![];
        }
        if self.page == Page::Settings && self.subpage == Some(Subpage::Jellyfin) {
            return self.jellyfin_back();
        }
        if self.editing_mapper() && self.buttons.nested() {
            if self.buttons.model.as_ref().is_some_and(|m| !m.busy) {
                return self.button_input(crate::button_mapper::back);
            }
            self.buttons.model = None;
        }
        if self.page == Page::Settings && self.subpage.is_some() {
            return self.close_subpage();
        }
        if self.page == Page::Settings && !matches!(self.focus, Target::Nav(_)) {
            self.focus = Target::Sidebar(self.section);
            self.scroll = 0.;
            return vec![];
        }
        if self.page != Page::Home {
            self.open(0);
            self.focus = self.first_content();
        }
        vec![]
    }
}
