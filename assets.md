# Luma assets and references

- `assets/mark.svg`, `assets/app-icon.svg`, and the Midnight SVG wallpaper:
  original Luma artwork, MIT. webOS supplies the app icon panel using `iconColor`.
- The What’s new guide uses native desktop captures in `assets/whats-new/`. `app-switcher.jpg`,
  `quick-settings.jpg` and `advanced-settings.jpg` show Luma over a supplied ARTE screenshot,
  dimmed and softened to distinguish the overlay. ARTE and the featured artwork belong to their
  respective owners. `weather-forecast.jpg` shows the compact 2×2 widget rendered with
  offline sample data from `tests/weather-timeline.mjs`.
- The App Switcher previews in `docs/` use the former
  [Dunes wallpaper](https://images.unsplash.com/photo-1509316785289-025f5b846b35)
  ([Unsplash License](https://unsplash.com/license)). The 1120×630 full views show recent apps
  with the clock (`docs/switcher-clock.jpg`) and Quick Settings with an input selected
  (`docs/switcher-inputs.jpg`). `docs/switcher-rows.jpg` shows the input list above brightness
  in detail. `docs/switcher-quick.jpg` shows brightness selected and `docs/switcher-picture.jpg`
  shows the picture mode choices. `docs/switcher-animations.jpg` compares the three app animations.
  `docs/switcher-advanced.jpg`, `docs/switcher-gaming.jpg`, `docs/switcher-sound.jpg`,
  `docs/switcher-info.jpg` and `docs/switcher-calibration.jpg` show the native advanced panel
  using desktop sample values. The panels take inspiration from
  [webOS Quick Menu](https://github.com/Luciano-Gert/webos-quick-menu).
  `chevron-down.svg`, `picture.svg`, `tone.svg`, `calibration.svg`, `frame-motion.svg`
  and `info.svg` in `assets/ui-icons/` are original Luma artwork, MIT.
  Third-party artwork and trademarks belong to their respective owners.
  `assets/ui-icons/signature.svg` is the author's original signature, shared with Pfefferbreze.
- Inter variable font 4.001 (`git-66647c0bb`): Rasmus Andersson, SIL Open Font License 1.1,
  `assets/fonts/ofl.txt`. [Google Fonts source](https://raw.githubusercontent.com/google/fonts/a85815a42757630ce188fdad368c2dfc444d4773/ofl/inter/Inter%5Bopsz,wght%5D.ttf),
  SHA-256 `29160a80ff49ddcab2c97711247e08b1fab27a484a329ce8b813d820dc559031`.
  `assets/fonts/inter-latin.woff2` retains Latin, Latin Extended-A, Vietnamese and Cyrillic
  and adds Inter’s U+0370–03FF Greek coverage. Subset with fontTools, keeping all layout
  features and name IDs, then pin `opsz` at 14 and retain `wght` 100–900.
- Noto Sans SC: copyright 2014–2021 Adobe, SIL OFL 1.1. Source/license in `assets/fonts/`;
  `tools/font-assets.mjs` pins the Google Fonts revision and checksums. Generated regular/medium
  subsets are renamed Luma CJK and retain copyright/license tables.
- Noto Sans KR: copyright 2014–2021 Adobe, SIL OFL 1.1 (same license text as Noto Sans SC,
  `assets/fonts/noto-ofl.txt`). Pinned the same way. Google Fonts ships Hangul only in this family,
  not in Noto Sans SC; generated Hangul-only regular/medium subsets are renamed Luma KR.
- Noto Sans Hebrew: copyright 2022 The Noto Project Authors, SIL OFL 1.1,
  `assets/fonts/noto-hebrew-ofl.txt`. Pinned the same way. Inter has no Hebrew; generated
  Hebrew-only regular/medium subsets (wdth pinned at 100) are renamed Luma HE.
- Lucide interface icons (including the Back symbol shared with the paired remote):
  exported standalone SVG sources in `assets/ui-icons/`, ISC license
  bundled at `assets/licenses/lucide.txt`. The Luma upload icon, `tv-input.svg`, `wifi-off.svg` and
  the small `luma-mark.svg` are original project artwork under MIT. PlayStation/Apple TV input paths were supplied by the user;
  the brand marks belong to Sony/Apple. The Shield and Xbox input icons are the NVIDIA eye and Xbox logo from Simple
  Icons (CC0); the marks belong to NVIDIA and Microsoft. The Steam input icon is from
  [Simple Icons](https://github.com/simple-icons/simple-icons/blob/develop/icons/steam.svg)
  (CC0); the mark belongs to Valve. The Switch and Switch 2 input icons are the
  Wikimedia Commons logo files `Nintendo_Switch_Logo.svg` and
  `Nintendo_Switch_2_logo_transparent_black.svg`, recoloured to `currentColor`; the marks belong to
  Nintendo. Spotify/Kodi symbol treatments use the original native
  artwork. Logos identify third-party apps; Luma is unaffiliated with their owners.
- SDL-webOS 2.30.12 (`release-2.30.12-webos.5`, standard SDL ABI), zlib license.
  `tools/webos-runtime.mjs` records archive/library SHA-256. Notice at `assets/licenses/sdl2.txt`.
- QR Code generator (`qrcodegen`): Project Nayuki, MIT; `assets/licenses/qrcodegen.txt`.
- Local interface discovery (`if-addrs`): MaidSafe.net limited and messense, MIT;
  `assets/licenses/if-addrs.txt`.
- `assets/ui-icons/upload.svg`, `assets/ui-icons/input-disk.svg` and `assets/wallpaper-upload/`: original Luma artwork/UI, MIT.
- `assets/ui-icons/bell.svg`, `assets/ui-icons/volume.svg` and the synthesized UI cues in
  `src/feedback.rs`: original Luma artwork/audio, MIT. No Apple/tvOS sound recordings are included.
- `assets/ui-icons/market-up.svg` and `market-down.svg`: original Luma direction arrows, MIT.
- `assets/ui-icons/slide-card.svg`: original Luma App Switcher animation icon, MIT.
- Weather icon choices retain separate asset licenses: Breezy Weather (LGPL-3.0-only with
  upstream additional terms), Lucide (ISC/MIT), KickstandApps WeatherIcons (SIL OFL 1.1), and
  kuankuan2007/weather-icon (MPL-2.0). See `assets/weather/README.md` for pinned sources,
  adaptations, copyright notices and the included editable source artwork. No Icons8 assets are bundled.
- `assets/attributions.txt` is the offline, read-only text shown in System → Attributions.

The bundled icon/logo SVG sources are compiled into derived `.lvec` triangles with the same
source licenses. Apple TV, Disney+, Prime Video and Das Erste retain the white display treatment.
YouTube's wordmark is white and its play mark red. Jellyfin retains its gradient and in-file
CC BY-SA attribution. Source licence notices and this document travel inside the IPK.

Generated `.build/assets/thumbnails/` are cropped/resized derivatives of the same wallpaper
sources. Original sources remain in `assets/`; no artwork service is contacted on the TV.
Generated `wallpapers/*.glass.png` files are lossless two-level filtered derivatives of
the final wallpapers, prepared offline for Liquid Glass and covered by the same licenses.

## Signal and sound marks

The `assets/ui-icons/format-*.svg` sources include upstream URLs and original SHA-256 hashes.
The switcher compiles them offline and draws the original paths with white or dark ink.

- [4K](https://github.com/phosphor-icons/core/blob/2b75f3ad12b420c9504ef05df8d2564a28f8500e/assets/regular/four-k.svg): Phosphor Icons, MIT (`assets/licenses/phosphor.txt`), viewport cropped.
- [HDR](https://github.com/tabler/tabler-icons/blob/8274fc637765c4219ff3c33bbba3a316d6fd7a3c/icons/outline/hdr.svg): Tabler Icons by Paweł Kuna, MIT (`assets/licenses/tabler.txt`), cropped viewport and 1.5 stroke.
- [HDR10](<https://commons.wikimedia.org/wiki/File:HDR_10_logo_(black).svg>) and [HDR10+](<https://commons.wikimedia.org/wiki/File:HDR_10_plus_logo_(black).svg>): SVGs by Premeditated, PD-textlogo.
- [Dolby Vision](<https://commons.wikimedia.org/wiki/File:Dolby_Vision_(logo).svg>) and [Dolby Atmos](<https://commons.wikimedia.org/wiki/File:Dolby_Atmos_(logo).svg>): Dolby Laboratories, PD-textlogo.

The marks identify formats or controls. Trademarks remain with their owners. No endorsement or certification is implied.

## Brand SVGs

| Asset             | Source                                                                                                | License / attribution                                                                  |
| ----------------- | ----------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| `apple-tv.svg`    | [Apple TV](https://commons.wikimedia.org/wiki/File:Apple_TV_logo.svg)                                 | Apple Inc.; public-domain logo artwork                                                 |
| `prime-video.svg` | [Prime Video](https://commons.wikimedia.org/wiki/File:Amazon_Prime_Video_logo.svg)                    | Amazon; public-domain logo artwork                                                     |
| `disney-plus.svg` | [Disney+](https://commons.wikimedia.org/wiki/File:Disney%2B_logo.svg)                                 | Disney Enterprises; public-domain logo artwork                                         |
| `jellyfin.svg`    | [Jellyfin branding](https://github.com/jellyfin/jellyfin-ux/blob/master/branding/SVG/banner-dark.svg) | Jellyfin contributors; [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) |
| `netflix.svg`     | [Netflix](https://commons.wikimedia.org/wiki/File:Netflix_2015_logo.svg)                              | Netflix Inc.; public-domain logo artwork                                               |
| `youtube.svg`     | [YouTube](https://commons.wikimedia.org/wiki/File:YouTube_2024.svg)                                   | Google Inc.; public-domain logo artwork                                                |
| `arte.svg`        | [ARTE](https://commons.wikimedia.org/wiki/File:Arte_Logo_2026.svg)                                    | ARTE; public-domain logo artwork                                                       |
| `zdf.svg`         | [ZDF](https://commons.wikimedia.org/wiki/File:ZDF_logo.svg)                                           | ZDF; public-domain logo artwork                                                        |
| `das-erste.svg`   | [Das Erste](https://commons.wikimedia.org/wiki/File:Das_Erste_2014.svg)                               | ARD; public-domain logo artwork                                                        |

### Expanded streaming and music artwork

`tools/brand-assets.mjs` records each upstream URL and SHA-256. The SVGs are checked in, so
ordinary builds and TV rendering remain offline. `pnpm assets:brands` is an optional source
restoration command. The mesh compiler tightly fits these logos and applies white/dark-card ink
treatments while retaining selected brand colours. Peacock and Watcha have redundant rectangular
clips removed. Coupang Play's static SVG paths are extracted from its source component.

| SVG asset            | Source / attribution                                                                                                                                                                        | Licence                                         |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| `spotify.svg`        | [Spotify](https://commons.wikimedia.org/wiki/File:Spotify_logo_with_text.svg)                                                                                                               | Public domain logo                              |
| `plex.svg`           | [Plex via Simple Icons](https://simpleicons.org/?q=plex)                                                                                                                                    | CC0 contribution                                |
| `hbo-max.svg`        | [HBO Max 2025](<https://commons.wikimedia.org/wiki/File:HBO_Max_(2025).svg>), Warner Bros. Discovery, LucasJance2006 and Lee6597                                                            | Public domain logo                              |
| `paramount-plus.svg` | [Paramount+ via Simple Icons](https://simpleicons.org/?q=paramount)                                                                                                                         | CC0 contribution                                |
| `peacock.svg`        | [Peacock 2026](<https://commons.wikimedia.org/wiki/File:NBCUniversal_Peacock_Logo_(2026).svg>), NBCUniversal                                                                                | Public domain logo                              |
| `hulu.svg`           | [Hulu](<https://commons.wikimedia.org/wiki/File:Hulu_logo_(2018).svg>)                                                                                                                      | Public domain logo                              |
| `crunchyroll.svg`    | [Crunchyroll via Simple Icons](https://simpleicons.org/?q=crunchyroll)                                                                                                                      | CC0 contribution                                |
| `twitch.svg`         | [Twitch via Simple Icons](https://simpleicons.org/?q=twitch)                                                                                                                                | CC0 contribution                                |
| `dazn.svg`           | [DAZN via Simple Icons](https://simpleicons.org/?q=dazn)                                                                                                                                    | CC0 contribution                                |
| `rakuten-tv.svg`     | [Rakuten TV](https://commons.wikimedia.org/wiki/File:Rakuten_TV_logo.svg), Kashiwa Satō                                                                                                     | Public domain logo                              |
| `apple-music.svg`    | [Apple Music 2026 wordmark](<https://commons.wikimedia.org/wiki/File:Apple_Music_Logo_(2026).svg>), Apple Inc.                                                                              | Public domain logo                              |
| `amazon-music.svg`   | [Amazon Music](https://commons.wikimedia.org/wiki/File:Amazon_Music_logo.svg), Amazon.com LLC                                                                                               | Public domain logo                              |
| `bbc-iplayer.svg`    | [BBC iPlayer](<https://commons.wikimedia.org/wiki/File:BBC_iPlayer_2021_(Alt).svg>), BBC                                                                                                    | Public domain logo                              |
| `itvx.svg`           | [ITVX via Simple Icons](https://simpleicons.org/?q=itvx)                                                                                                                                    | CC0 contribution                                |
| `channel-4.svg`      | [Channel 4 via Simple Icons](https://simpleicons.org/?q=channel4)                                                                                                                           | CC0 contribution                                |
| `now-tv.svg`         | [NOW / Now TV via Simple Icons](https://simpleicons.org/?q=now), Sky                                                                                                                        | CC0 contribution                                |
| `rtl-plus.svg`       | [RTL+](https://commons.wikimedia.org/wiki/File:RTL%2B_Logo_2021.svg), RTL Group                                                                                                             | Public domain logo                              |
| `joyn.svg`           | [Joyn](https://commons.wikimedia.org/wiki/File:Joyn_logo.svg), Joyn GmbH, vector by Daniel FR                                                                                               | Public domain logo                              |
| `waipu-tv.svg`       | [waipu.tv](https://commons.wikimedia.org/wiki/File:Waipu_TV_Logo_2016.svg), Exaring AG                                                                                                      | Public domain logo                              |
| `zattoo.svg`         | [Zattoo](https://commons.wikimedia.org/wiki/File:Logo_Zattoo.svg)                                                                                                                           | Public domain logo                              |
| `skyshowtime.svg`    | [SkyShowtime](https://commons.wikimedia.org/wiki/File:SkyShowtime_Logo.svg), Comcast / Paramount                                                                                            | Public domain logo                              |
| `coupang-play.svg`   | Coupang Play, [SVG source preserved by SinJungho](https://github.com/SinJungho/Damoa_Team-Project/blob/db1955f0f6f09d9329518120afe42af375632de0/src/svg/CoupangPlayLogo.jsx)                | Coupang brand artwork, used to identify the app |
| `tving.svg`          | [TVING](https://commons.wikimedia.org/wiki/File:TVING_logo.svg)                                                                                                                             | Public domain logo                              |
| `wavve.svg`          | [Official Wavve artwork](https://www.wavve.com/static/element-icons-tag-ic-brand-wavve-b343dcb2.svg)                                                                                        | Wavve brand artwork, used to identify the app   |
| `watcha.svg`         | [Watcha](https://commons.wikimedia.org/wiki/File:Watcha_logo.svg), xixi pictures                                                                                                            | Public domain logo                              |
| `movistar-plus.svg`  | [Movistar Plus+](https://commons.wikimedia.org/wiki/File:Movistar_Plus%2B_2022_logo.svg)                                                                                                    | Public domain logo                              |
| `filmin.svg`         | Filmin, [SVG source preserved by DCueto](https://github.com/DCueto/filmin-svelte-clone/blob/36c977e31ec76abb42473b243584acbaed23579f/src/assets/filmin_logo.svg), originally Brandlogos.net | Filmin brand artwork, used to identify the app  |
| `nrk-tv.svg`         | [Official NRK TV wordmark](https://tv.nrk.no)                                                                                                                                               | NRK brand artwork, used to identify the app     |
| `tv2-play.svg`       | [Official TV 2 Play logo](https://play.tv2.no)                                                                                                                                              | TV 2 brand artwork, used to identify the app    |

Simple Icons contributions use [CC0](https://creativecommons.org/publicdomain/zero/1.0/), with
the notice bundled in `assets/licenses/simple-icons.txt`. Trademark and other underlying brand
rights remain with the respective owners. The source artwork's attribution and terms also apply
to compiled `.lvec` derivatives.

### Live TV and browser cards

`live-tv.svg` and `browser.svg` are original Luma artwork, MIT. Both share a blue/cyan material
with a light rim and white details. Live TV uses a centered rounded display without a stand,
with a play symbol and live indicator. Browser uses a globe with a navigation pointer. The gradients and highlights are vector
geometry, with no embedded images, runtime fonts, filters or raster effects. Each utility card
uses its native app's exact ID.

On TV, installed-app PNG/JPEG/WebP artwork is read from that TV's installed applications at runtime.
Desktop previews use curated vector logos or generic/category fallbacks, with no dumped TV artwork
or collected icon maps in the repository. Names and marks remain the property of the respective
app owners. Luma's folded-light L logo is original artwork; its SVG geometry produces the
small/large webOS installation icons.

Weather data: [Open-Meteo](https://open-meteo.com/), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

The provided Apple design guidance informed focus, motion and materials. This is not an Apple
or LG product.
