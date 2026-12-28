//! The fixed set of settings a switcher page can request or modify.
use super::{Setting, json};

pub(super) type Target = (&'static str, &'static str);

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum Control {
    Brightness,
    Picture,
    Sound,
    Sleep,
    Contrast,
    BlackLevel,
    ColorDepth,
    Sharpness,
    Temperature,
    ToneMapping,
    EnergySaving,
    EyeComfort,
    Output,
    Balance,
    AutoVolume,
    Atmos,
    Earc,
    DigitalAudio,
    AvSync,
    Vrr,
    InputDelay,
    Allm,
    GameGenre,
    BlackStabilizer,
    WhiteStabilizer,
    FpsCounter,
    FreeSync,
    Qms,
    PeakBrightness,
    DynamicContrast,
    Gamma,
    Gamut,
    Tint,
    DynamicColor,
    TruMotion,
    Judder,
    Blur,
    RealCinema,
    NoiseReduction,
    Gradation,
    WhitePoint,
    RedGain,
    GreenGain,
    BlueGain,
    RedOffset,
    GreenOffset,
    BlueOffset,
    ScreenShift,
    LogoBrightness,
    QuickStart,
    StandbyLight,
    Simplink,
    AutoOff,
    WakeOnLan,
}

use Control::*;

impl Control {
    pub(super) fn setting(self) -> Target {
        match self {
            Brightness => ("picture", "backlight"),
            Picture => ("picture", "pictureMode"),
            Sound => ("sound", "soundMode"),
            Sleep => ("time", "sleepTimer"),
            Contrast => ("picture", "contrast"),
            BlackLevel => ("picture", "brightness"),
            ColorDepth => ("picture", "color"),
            Sharpness => ("picture", "sharpness"),
            Temperature => ("picture", "colorTemperature"),
            ToneMapping => ("picture", "hdrDynamicToneMapping"),
            EnergySaving => ("picture", "energySaving"),
            EyeComfort => ("picture", "eyeComfortMode"),
            Output => ("sound", "soundOutput"),
            Balance => ("sound", "audioBalance"),
            AutoVolume => ("sound", "autoVolume"),
            Atmos => ("sound", "supportATMOS"),
            Earc => ("sound", "eArcSupport"),
            DigitalAudio => ("sound", "soundOutputDigital"),
            AvSync => ("sound", "avSync"),
            Vrr => ("other", "gameOptimization"),
            InputDelay => ("other", "inputOptimization"),
            Allm => ("other", "enableALLM"),
            GameGenre => ("other", "gameGenre"),
            BlackStabilizer => ("other", "blackStabilizer"),
            WhiteStabilizer => ("other", "whiteStabilizer"),
            FpsCounter => ("other", "fpsCounter"),
            FreeSync => ("other", "freesync"),
            Qms => ("other", "qmsVrr"),
            PeakBrightness => ("picture", "peakBrightness"),
            DynamicContrast => ("picture", "dynamicContrast"),
            Gamma => ("picture", "gamma"),
            Gamut => ("picture", "colorGamut"),
            Tint => ("picture", "tint"),
            DynamicColor => ("picture", "dynamicColor"),
            TruMotion => ("picture", "truMotionMode"),
            Judder => ("picture", "truMotionJudder"),
            Blur => ("picture", "truMotionBlur"),
            RealCinema => ("picture", "realCinema"),
            NoiseReduction => ("picture", "noiseReduction"),
            Gradation => ("picture", "smoothGradation"),
            WhitePoint => ("picture", "whiteBalanceColorTemperature"),
            RedGain => ("picture", "whiteBalanceRedGain"),
            GreenGain => ("picture", "whiteBalanceGreenGain"),
            BlueGain => ("picture", "whiteBalanceBlueGain"),
            RedOffset => ("picture", "whiteBalanceRedOffset"),
            GreenOffset => ("picture", "whiteBalanceGreenOffset"),
            BlueOffset => ("picture", "whiteBalanceBlueOffset"),
            ScreenShift => ("picture", "screenShift"),
            LogoBrightness => ("picture", "logoLuminanceAdjust"),
            QuickStart => ("option", "quickStartMode"),
            StandbyLight => ("option", "standByLight"),
            Simplink => ("other", "simplinkEnable"),
            AutoOff => ("time", "autoOff15Min"),
            WakeOnLan => ("network", "wolwowlOnOff"),
        }
    }

    pub(super) fn game_setting(self) -> Option<Target> {
        Some((
            "other",
            match self {
                Contrast => "gameAdjustContrast",
                BlackLevel => "gameBlackLevel",
                ColorDepth => "gameColorDepth",
                Sharpness => "gameSharpness",
                _ => return None,
            },
        ))
    }

    pub(super) fn two_point(self) -> bool {
        matches!(
            self,
            RedGain | GreenGain | BlueGain | RedOffset | GreenOffset | BlueOffset
        )
    }

    pub fn is_slider(self) -> bool {
        self.bounds().is_some()
    }

    pub(super) fn accepts_boolean(self) -> bool {
        matches!(
            self,
            EyeComfort
                | AutoVolume
                | Atmos
                | Earc
                | AvSync
                | Vrr
                | Allm
                | FreeSync
                | Qms
                | RealCinema
                | ScreenShift
                | QuickStart
                | StandbyLight
                | Simplink
                | AutoOff
                | WakeOnLan
        )
    }

    /// Safety limits only: the actual min, max and step must come from the TV.
    pub(super) fn bounds(self) -> Option<(i64, i64)> {
        match self {
            Brightness | Contrast | BlackLevel | ColorDepth => Some((0, 100)),
            Sharpness => Some((0, 50)),
            Temperature | Tint | Balance => Some((-50, 50)),
            BlackStabilizer | WhiteStabilizer => Some((0, 20)),
            Judder | Blur => Some((0, 10)),
            _ if self.two_point() => Some((-50, 50)),
            _ => None,
        }
    }

    /// Desktop-only samples still pass the same range and choice validation.
    pub(super) fn demo(self) -> Option<Setting> {
        let (current, values) = if let Some((min, max)) = self.bounds() {
            let value = match self {
                Brightness => 80,
                Contrast => 95,
                BlackLevel => 50,
                ColorDepth => 55,
                Sharpness | BlackStabilizer | WhiteStabilizer => 10,
                _ => 0,
            };
            (json!(value), json!({"range":{"min":min,"max":max}}))
        } else {
            let (value, choices): (&str, &[&str]) = match self {
                Picture => (
                    "cinema",
                    &[
                        "vivid",
                        "normal",
                        "eco",
                        "cinema",
                        "sports",
                        "game",
                        "filmMaker",
                        "expert1",
                        "expert2",
                    ],
                ),
                Sound => (
                    "standard",
                    &[
                        "aiSoundPlus",
                        "standard",
                        "movie",
                        "news",
                        "sports",
                        "music",
                        "game",
                    ],
                ),
                Sleep => (
                    "off",
                    &["off", "10", "20", "30", "60", "90", "120", "180", "240"],
                ),
                ToneMapping => ("on", &["off", "on", "HGIG"]),
                EnergySaving => ("off", &["auto", "off", "min", "med", "max"]),
                Output => (
                    "tv_speaker",
                    &["tv_speaker", "external_arc", "external_optical"],
                ),
                DigitalAudio => ("auto", &["pcm", "auto", "passThrough"]),
                InputDelay => ("auto", &["auto", "on"]),
                GameGenre => (
                    "Standard",
                    &["Standard", "FPS", "RPG", "RTS", "Sports", "USER"],
                ),
                FpsCounter => (
                    "off",
                    &["off", "topLeft", "topRight", "bottomRight", "bottomLeft"],
                ),
                PeakBrightness => ("high", &["off", "low", "medium", "high"]),
                DynamicContrast | Gradation => ("off", &["off", "low", "medium", "high"]),
                Gamma => ("medium", &["low", "medium", "high1", "high2"]),
                Gamut => ("auto", &["auto", "native", "dynamic", "adobeRGB", "dci-p3"]),
                DynamicColor => ("off", &["off", "low", "medium", "high", "user"]),
                TruMotion => ("user", &["off", "cinemaClear", "natural", "smooth", "user"]),
                NoiseReduction => ("off", &["off", "low", "medium", "high", "auto"]),
                WhitePoint => ("warm2", &["cool", "medium", "warm1", "warm2", "warm3"]),
                LogoBrightness => ("strong", &["off", "light", "strong"]),
                WakeOnLan => ("true", &["false", "true"]),
                EyeComfort | AutoVolume | FreeSync => ("off", &["off", "on"]),
                _ => ("on", &["off", "on"]),
            };
            let values = json!({"array":choices});
            if self == Sleep {
                return Setting::sleep(0, &values);
            }
            (json!(value), values)
        };
        Setting::parse(self, self.setting(), &current, &values)
    }
}
