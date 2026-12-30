use super::*;

impl State {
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

    pub(super) fn desired_home_background(&self) -> HomeBackgroundLayer {
        if let Some(path) = self.home_backdrop_path() {
            HomeBackgroundLayer::Backdrop(path.to_owned())
        } else {
            HomeBackgroundLayer::Wallpaper(self.preferences.background.clone())
        }
    }

    /// True while the highlighted card's backdrop is expected or being fetched/decoded.
    /// State keeps the committed backdrop visible during this window instead of fading to
    /// wallpaper and back. Explicit failure or absent artwork returns false so it fades out.
    pub(super) fn home_backdrop_target_pending(&self) -> bool {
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
    pub(super) fn pending_home_background_target(&self) -> HomeBackgroundLayer {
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
        if matches!(self.jellyfin_pending, Some(JellyfinPending::Restore)) {
            return Vec::new();
        }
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

    pub(super) fn open_content_item(&mut self, row: usize, id: &str) -> Vec<Effect> {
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

    pub(super) fn content_direction(
        &mut self,
        direction: Direction,
        controls: &[Control],
    ) -> Vec<Effect> {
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

    pub(super) fn content_activate(&mut self) -> Vec<Effect> {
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

    pub(super) fn content_back(&mut self) {
        let Some(detail) = self.content_detail.clone() else {
            self.overlay = None;
            return;
        };
        self.close_content_details(detail.row, &detail.item_id);
    }

    pub fn jellyfin_status(&self) -> JellyfinStatus {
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

    pub fn jellyfin_server_name(&self) -> String {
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
        self.preferences.jellyfin_server_url.trim().to_owned()
    }

    pub fn jellyfin_account_name(&self) -> String {
        if !self.jellyfin_connected() {
            return String::new();
        }
        self.preferences.jellyfin_account_name.clone()
    }

    pub fn jellyfin_playback_apps(&self) -> Vec<crate::discovery::playback::PlaybackApp> {
        if !self.jellyfin_connected() {
            return Vec::new();
        }
        let installed: Vec<String> = self
            .inventory
            .apps
            .iter()
            .map(|app| app.id.clone())
            .collect();
        let context = self.content_launch_context();
        crate::discovery::playback::compatible_jellyfin_apps_with_context(&installed, &context)
    }

    /// The saved default, or the first compatible app before one is chosen.
    pub fn jellyfin_playback_app(&self) -> Option<crate::discovery::playback::PlaybackApp> {
        let apps = self.jellyfin_playback_apps();
        if self.preferences.jellyfin_playback_app.is_empty() {
            return apps.first().copied();
        }
        apps.into_iter()
            .find(|app| app.app_id == self.preferences.jellyfin_playback_app)
    }

    pub fn jellyfin_playback_missing(&self) -> bool {
        self.jellyfin_connected()
            && !self.preferences.jellyfin_playback_app.is_empty()
            && self
                .jellyfin_playback_apps()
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

    pub(super) fn cycle_jellyfin_playback(&mut self) -> Vec<Effect> {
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

    pub(super) fn jellyfin_next_generation(&mut self) -> u64 {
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

    fn jellyfin_repair_restore_subpage(&mut self) {
        if self.subpage != Some(Subpage::Jellyfin) {
            return;
        }
        if self.jellyfin_connected() {
            self.jellyfin_stage = JellyfinAuthStage::Closed;
            self.jellyfin_clear_transient();
            self.focus = Target::JellyfinPlayback;
        } else {
            self.jellyfin_stage = JellyfinAuthStage::Server;
            self.jellyfin_server_input = self.preferences.jellyfin_server_url.clone();
            self.focus = Target::JellyfinConnect;
        }
        self.pointer = false;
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
    pub(super) fn jellyfin_leave(&mut self) -> Vec<Effect> {
        let restoring = matches!(self.jellyfin_pending, Some(JellyfinPending::Restore));
        let active = (!restoring
            && (self.jellyfin_stage != JellyfinAuthStage::Closed
                || self.jellyfin_pending.is_some()))
            || self.jellyfin_discovering
            || !self.jellyfin_quick_code.is_empty()
            || !self.jellyfin_password.is_empty()
            || matches!(self.overlay, Some(Overlay::JellyfinHttpConsent));
        let had_server = !self.jellyfin_server_input.is_empty() || self.jellyfin_server.is_some();
        if !restoring {
            self.jellyfin_pending = None;
        }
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

    pub(super) fn jellyfin_prepare_entry(&mut self) -> Vec<Effect> {
        let restoring = matches!(self.jellyfin_pending, Some(JellyfinPending::Restore));
        if self.jellyfin_connected() {
            self.jellyfin_stage = JellyfinAuthStage::Closed;
            self.jellyfin_clear_transient();
            if !restoring {
                self.jellyfin_pending = None;
            }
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
        if restoring {
            return vec![];
        }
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
        if matches!(self.jellyfin_pending, Some(JellyfinPending::Restore)) {
            self.jellyfin_pending = None;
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
                let effects = match result {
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
                };
                self.jellyfin_repair_restore_subpage();
                effects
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
                if matches!(
                    self.overlay,
                    Some(|Overlay::ContentDetails| Overlay::JellyfinSignOut
                        | Overlay::JellyfinChangeServer
                        | Overlay::JellyfinHttpConsent)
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
                if matches!(
                    self.overlay,
                    Some(|Overlay::ContentDetails| Overlay::JellyfinSignOut
                        | Overlay::JellyfinChangeServer
                        | Overlay::JellyfinHttpConsent)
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

    pub(super) fn jellyfin_start_quick_connect(&mut self, allow_http: bool) -> Vec<Effect> {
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

    pub(super) fn jellyfin_start_password_auth(&mut self, allow_http: bool) -> Vec<Effect> {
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

    pub(super) fn jellyfin_cancel_http_consent(&mut self) -> Vec<Effect> {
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

    pub(super) fn jellyfin_connect(&mut self) -> Vec<Effect> {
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

    pub(super) fn jellyfin_request_new_code(&mut self) -> Vec<Effect> {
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

    pub(super) fn jellyfin_use_password(&mut self) -> Vec<Effect> {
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

    pub(super) fn jellyfin_back(&mut self) -> Vec<Effect> {
        if self.jellyfin_connected() || self.jellyfin_stage == JellyfinAuthStage::Closed {
            return self.close_subpage();
        }
        if self.jellyfin_stage == JellyfinAuthStage::Server
            && matches!(self.jellyfin_pending, None | Some(JellyfinPending::Restore))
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
        if !self.jellyfin_connected()
            || self.preferences.jellyfin_playback_app == app_id
            || !self
                .jellyfin_playback_apps()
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
        if !self.jellyfin_connected() || rows == self.preferences.jellyfin_home_rows {
            return Vec::new();
        }
        self.preferences.jellyfin_home_rows = rows;
        self.reconcile_focus();
        self.dirty = true;
        let mut effects = vec![Effect::Save];
        if !matches!(self.jellyfin_pending, Some(JellyfinPending::Restore))
            && (self.jellyfin_generation > 0 || self.content_library_active)
        {
            effects.extend(self.content_library_refresh(false));
        }
        effects
    }

    /// Sign-out requested on a paired phone or computer; the worker deletes
    /// credentials and clears cache under a fresh generation.
    pub fn apply_web_jellyfin_sign_out(&mut self) -> Vec<Effect> {
        if matches!(self.jellyfin_pending, Some(JellyfinPending::SignOut(_))) {
            return Vec::new();
        }
        let status = self.jellyfin_status();
        let auth_active = self.jellyfin_auth_active();
        if status == JellyfinStatus::NotConnected && !auth_active {
            return Vec::new();
        }
        let previous = self.focus.clone();
        let content_detail_open = matches!(self.overlay, Some(Overlay::ContentDetails));
        let dialog_open = matches!(
            self.overlay,
            Some(Overlay::JellyfinSignOut | Overlay::JellyfinChangeServer)
        ) || (status == JellyfinStatus::NotConnected && auth_active);
        let stale =
            content_detail_open || matches!(previous, Target::ContentApp(_) | Target::ContentClose);
        self.jellyfin_web_restore = Some((previous, stale, dialog_open));
        let generation = self.jellyfin_next_generation();
        self.jellyfin_pending = Some(JellyfinPending::SignOut(JellyfinSignOutMode::Web));
        self.dirty = true;
        vec![Effect::Jellyfin(crate::jellyfin::Command::SignOut {
            generation,
        })]
    }
}
