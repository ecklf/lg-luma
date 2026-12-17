//! Curated artwork is an exact application-ID allowlist. Inventory titles and
//! partial ID matches must never replace another application's installed icon.
#[derive(Debug)]
pub struct Brand {
    pub key: &'static str,
    pub title: &'static str,
    pub ids: &'static [&'static str],
}

impl Brand {
    /// Optical bounds, rather than a shared bounding box: heavy wordmarks need
    /// more breathing room than wide, fine-lettered logos such as YouTube.
    pub fn artwork_size(&self) -> (f32, f32) {
        match self.key {
            "netflix" => (0.76, 88.),
            "youtube" => (0.74, 88.),
            "apple-tv" => (0.43, 88.),
            "disney-plus" => (0.72, 105.6),
            "prime-video" => (0.72, 88.),
            "jellyfin" => (0.83, 88.),
            "arte" => (0.58, 88.),
            "zdf" => (0.50, 88.),
            "das-erste" => (0.70, 88.),
            "hulu" | "joyn" | "itvx" => (0.62, 48.),
            "nrk-tv" => (0.62, 56.),
            "tv2-play" => (0.56, 80.),
            "plex" => (0.62, 52.),
            "filmin" => (0.62, 46.),
            "hbo-max" | "bbc-iplayer" | "crunchyroll" | "twitch" | "dazn" | "paramount-plus"
            | "channel-4" | "wavve" => (0.70, 64.),
            "now-tv" => (0.70, 52.),
            "live-tv" | "browser" => (0.62, 68.),
            _ => (0.70, 56.),
        }
    }
}

const fn brand(key: &'static str, title: &'static str, ids: &'static [&'static str]) -> Brand {
    Brand { key, title, ids }
}

pub const BRANDS: &[Brand] = &[
    brand("live-tv", "Live TV", &["com.webos.app.livetv"]),
    brand("browser", "Web Browser", &["com.webos.app.browser"]),
    brand("netflix", "Netflix", &["netflix"]),
    brand("youtube", "YouTube", &["youtube.leanback.v4"]),
    brand(
        "apple-tv",
        "Apple TV",
        &["com.apple.appletv", "com.apple.appletv.web"],
    ),
    brand("disney-plus", "Disney+", &["com.disney.disneyplus-prod"]),
    brand("prime-video", "Prime Video", &["amazon"]),
    brand("jellyfin", "Jellyfin", &["org.jellyfin.webos"]),
    brand("arte", "ARTE", &["com.arte.tv", "com.3827031.168353"]),
    brand("zdf", "ZDF", &["de.zdf.app.zdfm3"]),
    brand("das-erste", "ARD Mediathek", &["ard.mediathek"]),
    brand(
        "spotify",
        "Spotify",
        &["spotify-beehive", "com.spotify.tv.webos"],
    ),
    brand("plex", "Plex", &["cdp-30", "plex"]),
    brand(
        "hbo-max",
        "HBO Max",
        &["com.wbd.stream", "com.hbo.hbomax", "hbo-go-2"],
    ),
    brand(
        "paramount-plus",
        "Paramount+",
        &["com.pplus.webapp.prod-intl", "cbs"],
    ),
    brand("peacock", "Peacock", &["com.peacocktv.peacock"]),
    brand("hulu", "Hulu", &["hulu"]),
    brand(
        "crunchyroll",
        "Crunchyroll",
        &["crunchyroll", "com.crunchyroll.webos"],
    ),
    brand("twitch", "Twitch", &["tv.twitch.tv.starshot.lg", "twitch"]),
    brand("dazn", "DAZN", &["dazn"]),
    brand("rakuten-tv", "Rakuten TV", &["ui30"]),
    brand(
        "apple-music",
        "Apple Music",
        &["com.apple.applemusic", "com.apple.music", "com.apple.ampl"],
    ),
    brand(
        "amazon-music",
        "Amazon Music",
        &["com.theadelab.amclient-lg"],
    ),
    brand(
        "bbc-iplayer",
        "BBC iPlayer",
        &["bbc.iplayer.3.0", "bbc.iplayer"],
    ),
    brand("itvx", "ITVX", &["com.fvp.itv", "itvx"]),
    brand(
        "channel-4",
        "Channel 4",
        &["com.fvp.ch4", "channel4", "all4.app"],
    ),
    brand("now-tv", "NOW / Now TV", &["now.tv", "nowtv"]),
    brand("rtl-plus", "RTL+", &["tvnow", "com.tvnow.webos"]),
    brand("joyn", "Joyn", &["joyn"]),
    brand("waipu-tv", "waipu.tv", &["tv.waipu.app.waipu-lg"]),
    brand("zattoo", "Zattoo", &["zattoo", "com.zattoo.webapp"]),
    brand(
        "skyshowtime",
        "SkyShowtime",
        &["com.skyshowtime.tv", "com.skyshowtime.skyshowtime"],
    ),
    brand("coupang-play", "Coupang Play", &["coupangplay"]),
    brand("tving", "TVING", &["cj.eandm"]),
    brand("wavve", "Wavve", &["pooq"]),
    brand("watcha", "Watcha Play", &["com.frograms.watchaplay.webos"]),
    brand("movistar-plus", "Movistar+", &["telefonica"]),
    brand("filmin", "Filmin", &["filmin"]),
    brand("nrk-tv", "NRK TV", &["no.nrk.webos.smarttv"]),
    brand("tv2-play", "TV 2 Play", &["tv2sumo"]),
];

pub fn for_app(id: &str) -> Option<&'static Brand> {
    BRANDS.iter().find(|brand| brand.ids.contains(&id))
}

pub fn for_key(key: &str) -> Option<&'static Brand> {
    BRANDS.iter().find(|brand| brand.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_curated_id_is_unique_and_selects_its_brand_without_title_matching() {
        let mut ids = HashSet::new();
        for brand in BRANDS {
            assert!(!brand.ids.is_empty());
            assert!(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("assets/logos/{}.svg", brand.key))
                    .is_file(),
                "{} has no vector source",
                brand.key
            );
            for id in brand.ids {
                assert!(ids.insert(id), "Duplicate curated app ID: {id}");
                let app = crate::model::App::new(id, "A localized application title");
                assert_eq!(app.brand, brand.key);
                assert!(for_app(&format!("{id}.unrelated")).is_none());
            }
        }
    }

    #[test]
    fn now_tv_aliases_select_now_without_rebranding_other_sky_or_now_apps() {
        for id in ["now.tv", "nowtv"] {
            assert_eq!(for_app(id).unwrap().key, "now-tv");
        }
        for id in [
            "de.sky.skyonline",
            "com.skygo.app.de.q",
            "now.tv.news",
            "com.nowtv.hk",
        ] {
            assert!(for_app(id).is_none());
        }
    }

    #[test]
    fn desktop_demo_contains_every_bundled_logo_and_no_duplicate_apps() {
        let inventory = crate::model::demo_inventory();
        let ids: HashSet<_> = inventory.apps.iter().map(|app| &app.id).collect();
        assert_eq!(ids.len(), inventory.apps.len());
        for brand in BRANDS {
            assert!(
                inventory.apps.iter().any(|app| app.brand == brand.key),
                "The desktop demo is missing {}",
                brand.title
            );
        }
        for entry in
            std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/logos"))
                .unwrap()
        {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "svg") {
                assert!(
                    for_key(path.file_stem().unwrap().to_str().unwrap()).is_some(),
                    "Bundled logo has no demo card: {}",
                    path.display()
                );
            }
        }
    }
}
