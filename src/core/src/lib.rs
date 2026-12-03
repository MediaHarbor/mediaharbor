pub mod auth;
pub mod defaults;
pub mod errors;
pub mod http_client;
pub mod ipc_contract;
pub mod logger;
pub mod orpheus;
pub mod sandbox;
pub mod settings;
pub mod streaming_server;
pub mod subprocess;
pub mod update_checker;
pub mod venv_manager;

pub mod downloads;
pub mod drm;
pub mod installers;
pub mod media;
pub mod player;
pub mod services;

pub use defaults::Settings;
pub use errors::{MhError, MhResult};
pub use logger::{LogEmitter, Logger, NoopEmitter};

use std::sync::Arc;

use crate::services::common::library::{RecommendationsPage, ServiceCapabilities};
use crate::services::common::lyrics::{embedded_lyrics, found_to_response, sidecar_lyrics};
use media::library::{
    LibraryAlbumDetail, LibraryArtistDetail, LibraryArtistDto, LibraryPlaylistDetail,
    LibraryTrackDto,
};
use services::radio::{
    import as radio_import, DirectorySource, Facet, FacetKind, RadioListDetail, RadioListRow,
    RadioStore, Station, StationQuery,
};

pub trait EventEmitter: Send + Sync {
    fn emit_log(&self, entry: &ipc_contract::BackendLogEvent);
    fn emit_download_info(&self, event: &ipc_contract::DownloadInfoEvent);
    fn emit_progress(&self, event: &ipc_contract::DownloadProgressEvent);
    fn emit_download_summary(&self, event: &ipc_contract::DownloadSummaryEvent) {
        let _ = event;
    }
    fn emit_stream_ready(&self, event: &ipc_contract::StreamReadyEvent);
    fn emit_install_progress(&self, event: &ipc_contract::InstallationProgressEvent);
    fn emit_app_error(&self, event: &ipc_contract::AppErrorEvent);
    fn emit_stdin_prompt(&self, event: &ipc_contract::ProcessStdinPromptEvent);
    fn emit_library_scan_progress(&self, event: &ipc_contract::LibraryScanProgressEvent) {
        let _ = event;
    }
    fn emit_library_changed(&self, event: &ipc_contract::LibraryChangedEvent) {
        let _ = event;
    }
    fn emit_radio_metadata(&self, event: &ipc_contract::RadioMetadataEvent) {
        let _ = event;
    }
    fn emit_saved_state_changed(&self, event: &ipc_contract::SavedStateChangedEvent) {
        let _ = event;
    }
    fn emit_service_playlist_changed(&self, event: &ipc_contract::ServicePlaylistChangedEvent) {
        let _ = event;
    }
    fn emit_credential_status_changed(&self, event: &ipc_contract::CredentialStatusChangedEvent) {
        let _ = event;
    }
    fn emit_player_position(&self, event: &ipc_contract::PlayerPositionEvent) {
        let _ = event;
    }
    fn emit_player_state(&self, event: &ipc_contract::PlayerStateEvent) {
        let _ = event;
    }
    fn emit_player_error(&self, event: &ipc_contract::PlayerErrorEvent) {
        let _ = event;
    }
    fn emit_audio_spectrum(&self, event: &ipc_contract::AudioSpectrumEvent) {
        let _ = event;
    }
    fn emit_player_track_changed(&self, event: &ipc_contract::PlayerTrackChangedEvent) {
        let _ = event;
    }
}

pub struct NoopEventEmitter;
impl EventEmitter for NoopEventEmitter {
    fn emit_log(&self, _: &ipc_contract::BackendLogEvent) {}
    fn emit_download_info(&self, _: &ipc_contract::DownloadInfoEvent) {}
    fn emit_progress(&self, _: &ipc_contract::DownloadProgressEvent) {}
    fn emit_stream_ready(&self, _: &ipc_contract::StreamReadyEvent) {}
    fn emit_install_progress(&self, _: &ipc_contract::InstallationProgressEvent) {}
    fn emit_app_error(&self, _: &ipc_contract::AppErrorEvent) {}
    fn emit_stdin_prompt(&self, _: &ipc_contract::ProcessStdinPromptEvent) {}
}

use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

use dashmap::DashMap;
use tokio::sync::RwLock;

pub struct BackendState {
    pub settings: Arc<RwLock<Settings>>,
    pub active_downloads: Arc<DashMap<u64, Arc<AtomicBool>>>,
    pub stdin_senders: Arc<DashMap<u64, tokio::sync::mpsc::Sender<String>>>,
    pub streaming_server: Option<streaming_server::StreamingServer>,
    pub librespot: Arc<RwLock<crate::services::spotify::session::LibrespotService>>,
    pub license_limiter: std::sync::Arc<crate::services::spotify::rate_limit::LicenseRateLimiter>,
    pub apple_music: Arc<RwLock<crate::services::apple_music::playback::AppleMusicService>>,
    pub credentials: auth::credentials::ApiCredentials,
    pub user_data: PathBuf,
    pub logger: Logger,
    pub emitter: Arc<dyn EventEmitter>,
    pub yt_stream_cache: Arc<crate::services::youtube::stream::YtAudioStreamCache>,
    pub qobuz_client_cache: Arc<RwLock<Option<crate::services::qobuz::client::QobuzClient>>>,
    pub library: Arc<media::library::Library>,
    pub mirror_refresh_in_flight:
        Arc<std::sync::Mutex<std::collections::HashSet<(String, String)>>>,
    pub credentials_health: Arc<auth::credential_health::CredentialsHealth>,
    pub spotify_stream_memo: Arc<crate::services::spotify::session::SpotifyStreamMemo>,
    pub player: Arc<player::NativePlayer>,
}

/// Bridges player callbacks onto the app's event emitter, keeping the player
/// itself free of any knowledge of the IPC layer.
struct PlayerEventBridge {
    emitter: Arc<dyn EventEmitter>,
    /// Playback failures have to reach the log file, not just the frontend:
    /// a Windows release build has no console (`windows_subsystem = "windows"`),
    /// so an error that only goes out over IPC leaves nothing behind to read
    /// afterwards.
    logger: Logger,
}

impl player::PlayerObserver for PlayerEventBridge {
    fn position(&self, position_secs: f64, duration_secs: Option<f64>) {
        self.emitter
            .emit_player_position(&ipc_contract::PlayerPositionEvent {
                position_secs,
                duration_secs,
            });
    }

    fn state(&self, state: player::PlayerState) {
        self.emitter
            .emit_player_state(&ipc_contract::PlayerStateEvent {
                playing: state.playing,
                ended: state.ended,
                buffering: state.buffering,
            });
    }

    fn error(&self, message: String) {
        self.logger.error("playback", &message);
        self.emitter
            .emit_player_error(&ipc_contract::PlayerErrorEvent {
                message,
                undecodable: None,
            });
    }

    fn undecodable(&self, report: ipc_contract::UndecodableStream) {
        let message = format!("Can't decode: {}", report.detail);
        let known: Vec<String> = [
            report.container.clone(),
            report.codec.clone(),
            report.sample_rate.map(|r| format!("{r} Hz")),
            report.channels.map(|c| format!("{c} ch")),
        ]
        .into_iter()
        .flatten()
        .collect();
        let context = if known.is_empty() {
            String::new()
        } else {
            format!(" [{}]", known.join(", "))
        };
        self.logger
            .error("playback", &format!("{message}{context} <{}>", report.url));
        self.emitter
            .emit_player_error(&ipc_contract::PlayerErrorEvent {
                message,
                undecodable: Some(report),
            });
    }

    fn warning(&self, message: String) {
        self.logger.warn("playback", &message);
        self.emitter.emit_log(&ipc_contract::BackendLogEvent::new(
            "warning", "playback", "Playback", message,
        ));
    }

    fn opened(&self, description: String) {
        self.logger
            .info("playback", &format!("Audio output: {description}"));
    }

    fn spectrum(&self, bars: Vec<u8>) {
        self.emitter
            .emit_audio_spectrum(&ipc_contract::AudioSpectrumEvent { bars });
    }

    fn track_changed(&self, at_secs: f64) {
        self.emitter
            .emit_player_track_changed(&ipc_contract::PlayerTrackChangedEvent { at_secs });
    }
}

impl BackendState {
    pub async fn init(
        user_data: impl Into<PathBuf>,
        emitter: Arc<dyn EventEmitter>,
    ) -> MhResult<Self> {
        let user_data = user_data.into();
        tokio::fs::create_dir_all(&user_data).await?;

        let log_emitter = Arc::new(LogEventBridge(emitter.clone()));
        let logger = Logger::new(&user_data, log_emitter);

        let library_task = {
            let user_data = user_data.clone();
            let emitter = emitter.clone();
            tokio::task::spawn_blocking(move || media::library::Library::open(&user_data, emitter))
        };
        let (loaded, streaming_server) = tokio::join!(
            settings::load_settings(&user_data),
            streaming_server::StreamingServer::start(),
        );

        logger.info("system", "Settings loaded");

        let streaming_server = streaming_server.ok();
        if let Some(ref srv) = streaming_server {
            logger.info("system", &format!("Streaming server on port {}", srv.port));
        }

        let library = library_task
            .await
            .map_err(|e| MhError::Other(format!("library init task failed: {e}")))??;
        if let Some(ref srv) = streaming_server {
            srv.set_covers_dir(library.covers_dir().to_path_buf());
            srv.set_cover_resolver(library.clone());
            srv.set_radio_emitter(emitter.clone());
        }

        let license_limiter =
            std::sync::Arc::new(crate::services::spotify::rate_limit::LicenseRateLimiter::new());
        {
            let em = emitter.clone();
            license_limiter.set_notifier(Box::new(move |ev| {
                em.emit_log(&ipc_contract::BackendLogEvent::info(
                    "spotify",
                    "Spotify",
                    format!(
                        "Pacing to avoid Spotify rate limit (~{:.0}s)",
                        ev.waiting_secs
                    ),
                ));
            }));
        }

        let mut librespot = crate::services::spotify::session::LibrespotService::new();
        librespot.set_license_limiter(license_limiter.clone());
        librespot.set_emitter(emitter.clone());
        librespot.set_key_cache_path(user_data.join("spotify_widevine_keys.json"));

        let apple_music =
            crate::services::apple_music::playback::AppleMusicService::from_settings(&loaded);

        let credentials_path = user_data.join("credentials.json");
        let credentials = match auth::credentials::bundled_with_overrides(&credentials_path) {
            Ok(c) => {
                if credentials_path.exists() {
                    logger.info("system", "API keys loaded from credentials.json");
                }
                c
            }
            Err(e) => {
                logger.warn(
                    "system",
                    &format!("credentials.json ignored, using bundled keys: {e}"),
                );
                auth::credentials::bundled()
            }
        };

        if !loaded.spotify_wvd_path.is_empty() {
            librespot.wvd_path = Some(loaded.spotify_wvd_path.clone());
        }
        let spotify_cookies_path = (!loaded.spotify_cookies_path.is_empty())
            .then(|| PathBuf::from(&loaded.spotify_cookies_path));

        let credentials_health = Arc::new(auth::credential_health::CredentialsHealth::new(
            emitter.clone(),
        ));
        let emitter_for_player = emitter.clone();
        let state = BackendState {
            settings: Arc::new(RwLock::new(loaded)),
            active_downloads: Arc::new(DashMap::new()),
            stdin_senders: Arc::new(DashMap::new()),
            streaming_server,
            librespot: Arc::new(RwLock::new(librespot)),
            license_limiter: license_limiter.clone(),
            apple_music: Arc::new(RwLock::new(apple_music)),
            credentials,
            user_data,
            logger: logger.clone(),
            emitter,
            yt_stream_cache: Arc::new(crate::services::youtube::stream::YtAudioStreamCache::new()),
            qobuz_client_cache: Arc::new(RwLock::new(None)),
            library,
            mirror_refresh_in_flight: Arc::new(std::sync::Mutex::new(
                std::collections::HashSet::new(),
            )),
            credentials_health: credentials_health.clone(),
            spotify_stream_memo: Arc::new(Default::default()),
            player: player::NativePlayer::new(
                http_client::build_audio_client()?,
                tokio::runtime::Handle::current(),
                Arc::new(PlayerEventBridge {
                    emitter: emitter_for_player,
                    logger: logger.clone(),
                }),
            ),
        };

        {
            let settings_arc = state.settings.clone();
            let health = credentials_health.clone();
            let librespot = state.librespot.clone();
            let em = state.emitter.clone();
            tokio::spawn(async move {
                if let Some(path) = spotify_cookies_path {
                    if let Err(e) = librespot.write().await.login_from_cookies(&path).await {
                        em.emit_log(&ipc_contract::BackendLogEvent::error(
                            "spotify",
                            "Spotify",
                            format!("Spotify cookie login failed: {e}"),
                        ));
                    }
                }
                health.sweep_all(&settings_arc, Some(&librespot)).await;
                let mut tick = tokio::time::interval(std::time::Duration::from_secs(15 * 60));
                tick.tick().await;
                loop {
                    tick.tick().await;
                    health.sweep_all(&settings_arc, Some(&librespot)).await;
                }
            });
        }

        {
            let em = state.emitter.clone();
            tokio::spawn(async move {
                if let Err(e) = venv_manager::ensure_venv(|_, _| {}).await {
                    em.emit_log(&ipc_contract::BackendLogEvent::error(
                        "mediaharbor",
                        "MediaHarbor",
                        format!("venv init failed: {e}"),
                    ));
                }
            });
        }

        Ok(state)
    }

    /// The local streaming server, or an error if it never came up. Every
    /// `play_media` arm needs it, so the message lives in one place.
    pub(crate) fn streaming_server(&self) -> MhResult<&streaming_server::StreamingServer> {
        self.streaming_server
            .as_ref()
            .ok_or_else(|| MhError::Other("Streaming server not running".into()))
    }

    pub async fn shutdown(&mut self) {
        if let Some(ref mut srv) = self.streaming_server {
            srv.stop();
        }
        self.logger.info("system", "Backend shutdown complete");
    }

    async fn cached_qobuz_client(
        &self,
        settings: &Settings,
    ) -> MhResult<crate::services::qobuz::client::QobuzClient> {
        {
            let lock = self.qobuz_client_cache.read().await;
            if let Some(ref c) = *lock {
                return Ok(c.clone());
            }
        }
        let (outcome, trail) =
            crate::services::qobuz::client::QobuzClient::authenticate_verbose(settings).await;
        for step in &trail {
            self.logger.info("qobuz", step);
        }
        let client = outcome?;

        let needs_persist = settings.qobuz_app_id != client.app_id
            || !settings
                .qobuz_secrets
                .split(',')
                .any(|s| s.trim() == client.secret);
        if needs_persist {
            let mut new_settings = self.settings.read().await.clone();
            new_settings.qobuz_app_id = client.app_id.clone();
            new_settings.qobuz_secrets = client.secret.clone();
            if let Err(e) = settings::save_settings(&new_settings, &self.user_data).await {
                self.logger.warn(
                    "qobuz",
                    &format!("Failed to persist discovered Qobuz credentials: {}", e),
                );
            } else {
                *self.settings.write().await = new_settings;
            }
        }

        *self.qobuz_client_cache.write().await = Some(client.clone());
        Ok(client)
    }
}

impl BackendState {
    pub async fn perform_search(
        &self,
        req: ipc_contract::PerformSearchRequest,
    ) -> MhResult<serde_json::Value> {
        let provider = crate::services::search_provider(req.platform)
            .ok_or_else(|| MhError::Unsupported("unknown search platform".into()))?;
        let ctx = crate::services::common::search::SearchContext::from_state(self);
        provider.search(&req, &ctx).await
    }

    pub async fn search_suggestions(
        &self,
        req: ipc_contract::SearchSuggestionsRequest,
    ) -> MhResult<Vec<String>> {
        let query = req.query.trim();
        if query.len() < 2 {
            return Ok(Vec::new());
        }
        let Some(provider) = crate::services::search_provider(req.platform) else {
            return Ok(Vec::new());
        };
        let ctx = crate::services::common::search::SearchContext::from_state(self);
        provider.suggestions(query, &ctx).await
    }
}

impl BackendState {
    /// Sets the player's per-track gain from what the scanner read out of the file.
    /// Off unless the user turned it on, and silently no-ops for anything that is not a
    /// scanned local file.
    async fn apply_replay_gain(&self, source_path: Option<&str>) {
        let mode = self.settings.read().await.replaygain_mode.clone();
        let track = match (mode.as_str(), source_path) {
            ("track" | "album", Some(path)) => self.library.track_gain(path).ok().flatten(),
            _ => None,
        };
        let (gain, peak) = match (mode.as_str(), track) {
            ("album", Some(t)) => (t.album_gain.or(t.track_gain), t.album_peak.or(t.track_peak)),
            ("track", Some(t)) => (t.track_gain, t.track_peak),
            _ => (None, None),
        };
        self.player.set_track_gain(gain, peak);
    }

    pub async fn library_write_tags(
        &self,
        req: ipc_contract::LibraryWriteTagsRequest,
    ) -> MhResult<()> {
        self.library.write_tags(&req).await
    }

    pub async fn library_radio(
        &self,
        req: ipc_contract::LibraryRadioRequest,
    ) -> MhResult<Vec<crate::media::library::LibraryTrackDto>> {
        self.library.radio_from(&req.path)
    }

    pub async fn library_record_play(
        &self,
        req: ipc_contract::LibraryRecordPlayRequest,
    ) -> MhResult<()> {
        self.library.record_play(&req.path)
    }

    /// The radio directories as the user currently has them configured. Cheap to
    /// build — the adapters hold a cloned handle to the shared HTTP client — and
    /// built per call so a settings change takes effect on the next request.
    async fn radio(&self) -> services::radio::Federation {
        services::radio::Federation::new(
            self.library.clone(),
            self.settings.read().await.radio_directory_sources.clone(),
        )
    }

    pub async fn radio_sources(&self) -> MhResult<Vec<DirectorySource>> {
        Ok(self.radio().await.sources())
    }

    /// Patches the one setting rather than round-tripping the whole object, so a
    /// source chip on the radio page cannot overwrite an unrelated edit made in
    /// Settings a moment earlier.
    pub async fn radio_set_sources(
        &self,
        req: ipc_contract::RadioSetSourcesRequest,
    ) -> MhResult<()> {
        {
            let mut settings = self.settings.write().await;
            settings.radio_directory_sources = req.sources;
        }
        let snapshot = self.settings.read().await.clone();
        crate::settings::save_settings(&snapshot, &self.user_data).await
    }

    pub async fn radio_search(
        &self,
        req: ipc_contract::RadioSearchRequest,
    ) -> MhResult<Vec<Station>> {
        self.radio()
            .await
            .search(&StationQuery {
                name: req.name,
                tag: req.tag,
                country_code: req.country_code,
                language: req.language,
                codec: req.codec,
                bitrate_min: req.bitrate_min,
                order: req.order,
                limit: req.limit,
                offset: req.offset,
                sources: req.sources,
            })
            .await
    }

    pub async fn radio_facets(&self, req: ipc_contract::RadioFacetRequest) -> MhResult<Vec<Facet>> {
        let kind = FacetKind::parse(&req.kind)
            .ok_or_else(|| MhError::Other(format!("unknown radio facet {}", req.kind)))?;
        self.radio()
            .await
            .facets(kind, req.source, req.limit)
            .await
    }

    pub async fn radio_suggest(
        &self,
        req: ipc_contract::RadioSuggestRequest,
    ) -> MhResult<Vec<Facet>> {
        Ok(self
            .radio()
            .await
            .suggest(&req.prefix, req.limit)
            .await)
    }

    pub async fn radio_station(
        &self,
        req: ipc_contract::RadioStationRequest,
    ) -> MhResult<Option<Station>> {
        self.radio().await.station(&req.key).await
    }

    pub async fn radio_favorites(&self) -> MhResult<Vec<Station>> {
        RadioStore::favorites(self.library.db())
    }

    pub async fn radio_recent(&self) -> MhResult<Vec<Station>> {
        RadioStore::recent(self.library.db())
    }

    /// Favouriting a station the user has only seen in a search result has to
    /// store the station itself first, or the row it flags does not exist yet.
    pub async fn radio_set_favorite(
        &self,
        req: ipc_contract::RadioFavoriteRequest,
    ) -> MhResult<()> {
        if req.favorite {
            self.radio().await.ensure_station(&req.key).await?;
        }
        RadioStore::set_favorite(self.library.db(), &req.key, req.favorite)
    }

    pub async fn radio_forget(&self, req: ipc_contract::RadioForgetRequest) -> MhResult<()> {
        RadioStore::forget(self.library.db(), &req.key)
    }

    pub async fn radio_lists(&self) -> MhResult<Vec<RadioListRow>> {
        RadioStore::lists(self.library.db())
    }

    pub async fn radio_list_create(
        &self,
        req: ipc_contract::RadioListCreateRequest,
    ) -> MhResult<ipc_contract::RadioListCreateResponse> {
        let id = RadioStore::list_create(self.library.db(), req.name.trim())?;
        Ok(ipc_contract::RadioListCreateResponse { id })
    }

    pub async fn radio_list_rename(
        &self,
        req: ipc_contract::RadioListRenameRequest,
    ) -> MhResult<()> {
        RadioStore::list_rename(self.library.db(), req.id, req.name.trim())
    }

    pub async fn radio_list_delete(&self, req: ipc_contract::RadioListIdRequest) -> MhResult<()> {
        RadioStore::list_delete(self.library.db(), req.id)
    }

    pub async fn radio_list_get(
        &self,
        req: ipc_contract::RadioListIdRequest,
    ) -> MhResult<Option<RadioListDetail>> {
        RadioStore::list_get(self.library.db(), req.id)
    }

    /// A station has to exist in the store before a list can point at it — the
    /// same pre-insert favouriting does.
    pub async fn radio_list_add(&self, req: ipc_contract::RadioListAddRequest) -> MhResult<()> {
        self.radio().await.ensure_stations(&req.keys).await?;
        RadioStore::list_add(self.library.db(), req.id, &req.keys)
    }

    pub async fn radio_list_remove(
        &self,
        req: ipc_contract::RadioListRemoveRequest,
    ) -> MhResult<()> {
        RadioStore::list_remove_at(self.library.db(), req.id, req.position)
    }

    pub async fn radio_list_reorder(
        &self,
        req: ipc_contract::RadioListReorderRequest,
    ) -> MhResult<()> {
        RadioStore::list_reorder(self.library.db(), req.id, req.from, req.to)
    }

    pub async fn radio_import_url(
        &self,
        req: ipc_contract::RadioImportUrlRequest,
    ) -> MhResult<Station> {
        radio_import::from_url(&req.url, req.name.as_deref(), &req.headers).await
    }

    pub async fn radio_import_playlist(
        &self,
        req: ipc_contract::RadioImportPlaylistRequest,
    ) -> MhResult<Station> {
        radio_import::from_playlist_file(&req.path).await
    }

    pub async fn radio_import_icecast(
        &self,
        req: ipc_contract::RadioImportIcecastRequest,
    ) -> MhResult<Vec<Station>> {
        radio_import::from_icecast(&req.host).await
    }

    pub async fn radio_save_stations(
        &self,
        req: ipc_contract::RadioSaveStationsRequest,
    ) -> MhResult<()> {
        for station in &req.stations {
            RadioStore::remember(self.library.db(), station)?;
            // Headers arrive on the station itself from the import dialog, and
            // `remember` deliberately never touches that column.
            if !station.headers.is_empty() {
                RadioStore::update(
                    self.library.db(),
                    &station.key,
                    &services::radio::StationEdit {
                        headers: Some(station.headers.clone()),
                        ..Default::default()
                    },
                )?;
            }
        }
        Ok(())
    }

    pub async fn radio_station_detail(
        &self,
        req: ipc_contract::RadioStationRequest,
    ) -> MhResult<Option<services::radio::RadioStationDetail>> {
        self.radio().await.station_detail(&req.key).await
    }

    pub async fn radio_update_station(
        &self,
        req: ipc_contract::RadioStationEditRequest,
    ) -> MhResult<()> {
        RadioStore::update(self.library.db(), &req.key, &req.edit)
    }

    pub async fn radio_reset_station(
        &self,
        req: ipc_contract::RadioStationRequest,
    ) -> MhResult<()> {
        RadioStore::reset(self.library.db(), &req.key)
    }

    /// Stores a cover the user picked in the shared cover cache and points the
    /// station at it. The same cache backs album and playlist art, so one image
    /// used twice is kept once.
    pub async fn radio_set_cover(&self, req: ipc_contract::RadioSetCoverRequest) -> MhResult<()> {
        let Some(base64_jpeg) = req.jpeg_base64.filter(|b| !b.is_empty()) else {
            return RadioStore::set_cover(self.library.db(), &req.key, None);
        };
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(base64_jpeg.as_bytes())
            .map_err(|e| MhError::Parse(format!("cover is not valid base64: {e}")))?;
        let cover_id = self.library.covers().ingest_bytes(&bytes)?;
        RadioStore::set_cover(self.library.db(), &req.key, Some(&cover_id))
    }

    pub async fn radio_test_stream(
        &self,
        req: ipc_contract::RadioTestStreamRequest,
    ) -> MhResult<radio_import::StreamProbe> {
        Ok(radio_import::probe(&req.url, &req.headers).await)
    }

    pub async fn radio_parse_curl(
        &self,
        req: ipc_contract::RadioParseCurlRequest,
    ) -> MhResult<services::radio::curl_parse::ParsedCurl> {
        services::radio::curl_parse::parse(&req.input)
    }
}

pub(crate) fn is_progressive_only_apple(e: &MhError) -> bool {
    e.to_string().contains("byterange")
}

impl BackendState {
    pub async fn play_media(
        &self,
        req: ipc_contract::PlayMediaRequest,
    ) -> MhResult<ipc_contract::PlayMediaResponse> {
        let settings = self.settings.read().await.clone();
        let platform = req.platform.as_str();

        if let Some(target) =
            crate::services::common::playback::PlaybackTarget::from_platform(platform)
        {
            return crate::services::playback_provider(target)
                .play(&req, &settings, self)
                .await;
        }

        if req.url.is_empty() || req.url == "null" {
            return Err(MhError::NotFound(format!(
                "No stream found for {}",
                platform
            )));
        }

        let path = std::path::Path::new(&req.url);
        if path.is_absolute() && path.exists() {
            let server = self.streaming_server()?;

            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            let is_video = crate::media::file_discovery::VIDEO_FORMATS.contains(&ext.as_str());
            let mime_type: &str = match ext.as_str() {
                "mp3" => "audio/mpeg",
                "flac" => "audio/flac",
                "m4a" | "aac" => "audio/mp4",
                "opus" => "audio/ogg",
                "wav" => "audio/wav",
                "ogg" => "audio/ogg",
                "mp4" | "m4v" => "video/mp4",
                "mkv" => "video/x-matroska",
                "webm" => "video/webm",
                "mov" => "video/quicktime",
                "avi" => "video/x-msvideo",
                "flv" => "video/x-flv",
                _ => {
                    if is_video {
                        "video/mp4"
                    } else {
                        "audio/mpeg"
                    }
                }
            };

            let id = uuid::Uuid::new_v4().to_string();
            let stream_url = server.register(
                &id,
                streaming_server::StreamContent::Local {
                    path: path.to_path_buf(),
                },
                mime_type,
            );
            return Ok(if is_video {
                ipc_contract::PlayMediaResponse::video_with_audio(
                    stream_url.clone(),
                    stream_url,
                    "local",
                )
            } else {
                ipc_contract::PlayMediaResponse::audio(stream_url, "local")
            });
        }

        Ok(ipc_contract::PlayMediaResponse {
            stream_url: req.url,
            platform: platform.to_string(),
            duration_sec: None,
            media_type: None,
            is_live: false,
            audio_stream_url: None,
        })
    }
}

pub(crate) fn emit_terminal(
    emitter: &Arc<dyn EventEmitter>,
    download_id: u64,
    result: &MhResult<()>,
) {
    if let Err(e) = result {
        emitter.emit_progress(&ipc_contract::DownloadProgressEvent::error(download_id, e));
    } else {
        emitter.emit_progress(&ipc_contract::DownloadProgressEvent::completed(download_id));
    }
}

/// Terminal event for a multi-track download. Always emits the per-item summary
/// first so a partial run reaches the UI as a warning rather than a clean success.
pub(crate) fn emit_batch_terminal(
    emitter: &Arc<dyn EventEmitter>,
    download_id: u64,
    service: &str,
    result: &MhResult<crate::services::common::download::BatchOutcome>,
) {
    match result {
        Ok(outcome) => {
            emitter.emit_download_summary(&outcome.to_event(download_id));
            if !outcome.failures.is_empty() {
                emitter.emit_log(&ipc_contract::BackendLogEvent::new(
                    "warning",
                    "download",
                    service,
                    outcome.failure_report(service),
                ));
            }
            emit_terminal(emitter, download_id, &Ok(()));
        }
        Err(e) => {
            emitter.emit_progress(&ipc_contract::DownloadProgressEvent::error(download_id, e))
        }
    }
}

impl BackendState {
    pub async fn start_orpheus_download(
        &self,
        req: ipc_contract::StartOrpheusDownloadRequest,
    ) -> ipc_contract::StartDownloadResponse {
        let download_id = self.next_download_id();
        let settings = self.settings.read().await.clone();
        if settings.download_location.is_empty() {
            return crate::services::common::download::DownloadContext::from_state(self)
                .emit_no_download_location(download_id);
        }
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.active_downloads
            .insert(download_id, cancel_flag.clone());

        let meta = ipc_contract::DownloadMetadata {
            title: req.title.clone(),
            artist: req.artist.clone(),
            album: req.album.clone(),
            thumbnail: req.thumbnail.clone(),
            platform: Some(req.module_id.clone()),
            quality: None,
        };
        self.emitter
            .emit_download_info(&ipc_contract::DownloadInfoEvent { download_id, meta });

        if !orpheus::is_orpheus_installed() {
            self.active_downloads.remove(&download_id);
            self.emitter
                .emit_progress(&ipc_contract::DownloadProgressEvent {
                download_id,
                percent: 0.0,
                speed: None,
                eta: None,
                status:
                    "error: OrpheusDL is not installed. Go to Updates → OrpheusDL and install it."
                        .into(),
                item_index: None,
                item_total: None,
                quality: None,
            });
            return ipc_contract::StartDownloadResponse::failed(
                download_id,
                "OrpheusDL not installed",
            );
        }

        if !orpheus::is_module_installed(&req.module_id) {
            self.active_downloads.remove(&download_id);
            self.emitter
                .emit_progress(&ipc_contract::DownloadProgressEvent {
                    download_id,
                    percent: 0.0,
                    speed: None,
                    eta: None,
                    status: format!(
                        "error: OrpheusDL module '{}' is not installed. Go to Updates → Modules.",
                        req.module_id
                    ),
                    item_index: None,
                    item_total: None,
                    quality: None,
                });
            return ipc_contract::StartDownloadResponse::failed(
                download_id,
                format!("Module {} not installed", req.module_id),
            );
        }

        let emitter = self.emitter.clone();
        let active = self.active_downloads.clone();
        let stdin_senders = self.stdin_senders.clone();
        let url = req.url.clone();
        let output_dir = req.output_dir.clone();
        let module_id = req.module_id.clone();

        let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<String>(4);
        stdin_senders.insert(download_id, stdin_tx);

        tokio::spawn(async move {
            let _ = orpheus::run_orpheus_download(
                &url,
                &output_dir,
                &module_id,
                download_id,
                &settings,
                cancel_flag,
                emitter,
                stdin_rx,
            )
            .await;
            active.remove(&download_id);
            stdin_senders.remove(&download_id);
        });

        ipc_contract::StartDownloadResponse::ok(download_id)
    }
}

impl BackendState {
    /// Probes a configured wrapper daemon, optionally signing in. Lets the settings
    /// screen validate the daemon and credentials without starting a download.
    pub async fn probe_apple_wrapper(
        &self,
        req: ipc_contract::WrapperProbeRequest,
    ) -> ipc_contract::WrapperProbeResponse {
        use crate::services::apple_music::wrapper::{LoginOutcome, WrapperClient, WrapperConfig};

        let mut out = ipc_contract::WrapperProbeResponse {
            reachable: false,
            authenticated: false,
            needs_two_factor: false,
            state: String::new(),
            playback_ready: false,
            version: String::new(),
            runtime: String::new(),
            apple_id: None,
            error: None,
        };

        let settings = self.settings.read().await.clone();
        let Some(cfg) = WrapperConfig::from_settings(&settings) else {
            out.error = Some("Turn the Wrapper section on first.".into());
            return out;
        };
        let client = match WrapperClient::new(cfg) {
            Ok(c) => c,
            Err(e) => {
                out.error = Some(e.to_string());
                return out;
            }
        };

        match client.status().await {
            Ok(status) => {
                out.reachable = true;
                out.authenticated = status.authenticated;
                out.state = status.state;
                out.playback_ready = status.playback_ready;
                out.version = status.version;
                out.runtime = status.runtime;
                out.apple_id = status.apple_id;
            }
            Err(e) => {
                out.error = Some(e.to_string());
                return out;
            }
        }

        if req.sign_out {
            match client.logout().await {
                Ok(()) => match client.status().await {
                    Ok(status) => {
                        out.authenticated = status.authenticated;
                        out.state = status.state;
                        out.playback_ready = status.playback_ready;
                        out.apple_id = status.apple_id;
                    }
                    Err(e) => out.error = Some(e.to_string()),
                },
                Err(e) => out.error = Some(e.to_string()),
            }
            return out;
        }

        if !req.sign_in || out.authenticated {
            return out;
        }

        let outcome = match req.code.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            Some(code) => client.submit_2fa(code).await,
            None => {
                if settings.apple_wrapper_email.trim().is_empty()
                    || settings.apple_wrapper_password.is_empty()
                {
                    out.error = Some("Enter an Apple ID and password first.".into());
                    return out;
                }
                client
                    .login(
                        &settings.apple_wrapper_email,
                        &settings.apple_wrapper_password,
                    )
                    .await
            }
        };

        match outcome {
            Ok(LoginOutcome::Authenticated) => out.authenticated = true,
            Ok(LoginOutcome::Needs2fa) => out.needs_two_factor = true,
            Ok(LoginOutcome::Failed(reason)) => out.error = Some(reason),
            Err(e) => out.error = Some(e.to_string()),
        }

        if let Ok(status) = client.status().await {
            out.authenticated = status.authenticated;
            out.state = status.state;
            out.playback_ready = status.playback_ready;
            out.apple_id = status.apple_id;
        }
        out
    }

    pub async fn send_process_stdin(
        &self,
        req: ipc_contract::SendProcessStdinRequest,
    ) -> ipc_contract::SendProcessStdinResponse {
        if let Some(tx) = self.stdin_senders.get(&req.download_id) {
            let success = tx.send(req.input).await.is_ok();
            ipc_contract::SendProcessStdinResponse { success }
        } else {
            ipc_contract::SendProcessStdinResponse { success: false }
        }
    }

    async fn authenticate_tidal(
        &self,
        settings: &Settings,
    ) -> MhResult<crate::services::tidal::client::TidalClient> {
        crate::services::tidal::client::TidalClient::authenticate_and_persist(
            settings,
            &self.settings,
            &self.user_data,
        )
        .await
    }

    pub async fn get_lyrics(
        &self,
        req: ipc_contract::GetLyricsRequest,
    ) -> MhResult<ipc_contract::GetLyricsResponse> {
        let settings = self.settings.read().await.clone();

        let empty = || ipc_contract::GetLyricsResponse {
            synced: None,
            plain: None,
            word_synced: None,
        };

        for source in crate::services::common::lyrics::SOURCE_ORDER {
            let found = match *source {
                "sidecar" => sidecar_lyrics(std::path::Path::new(&req.url))
                    .await
                    .map(found_to_response),
                "tags" => embedded_lyrics(std::path::Path::new(&req.url))
                    .await
                    .map(found_to_response),
                "service" => {
                    let r = self.service_lyrics(&req, &settings).await;
                    (!response_is_empty(&r)).then_some(r)
                }
                "community" => crate::services::common::lyrics::fetch_fallback_lyrics(
                    &req.title,
                    &req.artist,
                    req.duration,
                    &settings.deezer_arl,
                    crate::services::common::lyrics::FallbackSources::from_settings(&settings),
                )
                .await
                .map(found_to_response),
                _ => None,
            };
            if let Some(found) = found {
                if !response_is_empty(&found) {
                    return Ok(found);
                }
            }
        }

        Ok(empty())
    }

    /// The lyrics the service the track came from publishes for it.
    async fn service_lyrics(
        &self,
        req: &ipc_contract::GetLyricsRequest,
        settings: &defaults::Settings,
    ) -> ipc_contract::GetLyricsResponse {
        use crate::services::common::lyrics::empty_response;
        match services::common::playback::PlaybackTarget::from_platform(&req.platform)
            .and_then(services::lyrics_provider)
        {
            Some(provider) => provider.fetch(req, settings, self).await,
            None => empty_response(),
        }
    }
}

fn response_is_empty(r: &ipc_contract::GetLyricsResponse) -> bool {
    r.synced.is_none() && r.plain.is_none() && r.word_synced.is_none()
}

pub(crate) fn make_log_buffer() -> (
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    impl Fn(String) + Clone + Send + Sync + 'static,
) {
    let buf: std::sync::Arc<std::sync::Mutex<Vec<String>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let buf_c = buf.clone();
    let on_log = move |msg: String| {
        if let Ok(mut v) = buf_c.lock() {
            v.push(msg);
        }
    };
    (buf, on_log)
}

impl BackendState {
    pub async fn cancel_download(&self, download_id: u64) -> bool {
        if let Some(flag) = self.active_downloads.get(&download_id) {
            flag.store(true, Ordering::Relaxed);
            self.stdin_senders.remove(&download_id);
            true
        } else {
            false
        }
    }
}

pub const TIDAL_REDIRECT_URI: &str = "https://tidal.com/android/login/auth";

pub fn build_tidal_authorize_url() -> MhResult<(String, String)> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use sha2::{Digest, Sha256};

    let mut code_verifier_bytes = [0u8; 32];
    getrandom_bytes(&mut code_verifier_bytes)?;
    let code_verifier = URL_SAFE_NO_PAD.encode(code_verifier_bytes);

    let mut hasher = Sha256::new();
    hasher.update(code_verifier.as_bytes());
    let code_challenge = URL_SAFE_NO_PAD.encode(hasher.finalize());

    let qs = format!(
        "response_type=code&redirect_uri={}&client_id=6BDSRdpK9hqEBTgU\
         &scope=r_usr%2Bw_usr%2Bw_sub&code_challenge_method=S256\
         &code_challenge={}&appMode=android&lang=en_US",
        url_encode(TIDAL_REDIRECT_URI),
        url_encode(&code_challenge)
    );
    let auth_url = format!("https://login.tidal.com/authorize?{}", qs);
    Ok((code_verifier, auth_url))
}

pub async fn tidal_exchange_code_inner(
    code: &str,
    code_verifier: &str,
) -> MhResult<ipc_contract::TidalExchangeCodeResponse> {
    let body = format!(
        "code={}&client_id=6BDSRdpK9hqEBTgU&grant_type=authorization_code\
         &redirect_uri={}&scope=r_usr%2Bw_usr%2Bw_sub&code_verifier={}",
        url_encode(code),
        url_encode(TIDAL_REDIRECT_URI),
        url_encode(code_verifier)
    );

    let client = http_client::build_client()?;
    let resp = client
        .post("https://auth.tidal.com/v1/oauth2/token")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(MhError::Network)?;

    let status = resp.status();
    let body_text = resp.text().await.map_err(MhError::Network)?;
    if !status.is_success() {
        return Err(MhError::Auth(format!(
            "Tidal token exchange failed ({}): {}",
            status, body_text
        )));
    }
    let json: serde_json::Value = serde_json::from_str(&body_text)
        .map_err(|e| MhError::Auth(format!("Tidal response parse error: {}", e)))?;
    let access_token = json["access_token"]
        .as_str()
        .ok_or_else(|| MhError::Auth("No access_token in Tidal response".into()))?
        .to_string();
    let refresh_token = json["refresh_token"].as_str().unwrap_or("").to_string();
    let expires_in = json["expires_in"].as_u64().unwrap_or(86400);

    let (user_id, country_code) = fetch_tidal_user_profile(&client, &access_token).await;

    Ok(ipc_contract::TidalExchangeCodeResponse {
        access_token,
        refresh_token,
        expires_in,
        user_id,
        country_code,
    })
}

async fn fetch_tidal_user_profile(
    client: &reqwest::Client,
    access_token: &str,
) -> (String, String) {
    let user_resp = match client
        .get("https://openapi.tidal.com/v2/users/me")
        .bearer_auth(access_token)
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => return (String::new(), "US".to_string()),
    };
    let user_json: serde_json::Value = user_resp.json().await.unwrap_or(serde_json::json!({}));
    let user_id = user_json["data"]["id"].as_str().unwrap_or("").to_string();
    let country_code = user_json["data"]["attributes"]["country"]
        .as_str()
        .unwrap_or("US")
        .to_string();
    (user_id, country_code)
}

fn decode_jwt_payload(token: &str) -> Option<serde_json::Value> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let mid = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(mid).ok()?;
    serde_json::from_slice(&bytes).ok()
}

impl BackendState {
    pub async fn tidal_start_auth(&self) -> MhResult<ipc_contract::TidalStartAuthResponse> {
        let (code_verifier, auth_url) = build_tidal_authorize_url()?;
        Ok(ipc_contract::TidalStartAuthResponse {
            code_verifier,
            auth_url,
        })
    }

    pub async fn tidal_exchange_code(
        &self,
        req: ipc_contract::TidalExchangeCodeRequest,
    ) -> MhResult<ipc_contract::TidalExchangeCodeResponse> {
        let parsed = url::Url::parse(&req.redirect_url)?;
        let code = parsed
            .query_pairs()
            .find(|(k, _)| k == "code")
            .map(|(_, v)| v.to_string())
            .ok_or_else(|| MhError::Auth("No auth code in redirect URL".into()))?;
        tidal_exchange_code_inner(&code, &req.code_verifier).await
    }

    pub async fn tidal_import_token(
        &self,
        req: ipc_contract::TidalImportTokenRequest,
    ) -> MhResult<ipc_contract::TidalImportTokenResponse> {
        let json: serde_json::Value = serde_json::from_str(req.token_json.trim())
            .map_err(|e| MhError::Auth(format!("Token JSON parse error: {}", e)))?;
        let access_token = json["access_token"]
            .as_str()
            .ok_or_else(|| MhError::Auth("Missing access_token in token JSON".into()))?
            .to_string();
        let refresh_token = json["refresh_token"].as_str().unwrap_or("").to_string();

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);

        let expiry_time = if let Some(v) = json["expiry_time"].as_f64() {
            v
        } else if let Some(v) = json["expires_in"].as_f64() {
            now + v
        } else if let Some(claims) = decode_jwt_payload(&access_token) {
            claims["exp"].as_f64().unwrap_or(now + 86400.0)
        } else {
            now + 86400.0
        };

        let client = http_client::build_client()?;
        let (mut user_id, mut country_code) =
            fetch_tidal_user_profile(&client, &access_token).await;

        if user_id.is_empty() || country_code.is_empty() || country_code == "US" {
            if let Some(claims) = decode_jwt_payload(&access_token) {
                if user_id.is_empty() {
                    if let Some(uid) = claims["uid"].as_u64() {
                        user_id = uid.to_string();
                    } else if let Some(uid) = claims["uid"].as_str() {
                        user_id = uid.to_string();
                    }
                }
                if country_code.is_empty() {
                    if let Some(cc) = claims["cc"].as_str() {
                        country_code = cc.to_string();
                    }
                }
            }
        }
        if country_code.is_empty() {
            country_code = "US".to_string();
        }

        let mut settings = self.get_settings().await.settings;
        settings.tidal_access_token = access_token.clone();
        settings.tidal_refresh_token = refresh_token.clone();
        settings.tidal_token_expiry = (expiry_time as i64).to_string();
        settings.tidal_user_id = user_id.clone();
        settings.tidal_country_code = country_code.clone();
        let resp = self
            .set_settings(ipc_contract::SetSettingsRequest { settings })
            .await;
        if !resp.success {
            return Err(MhError::Auth(format!(
                "Failed to save Tidal token: {}",
                resp.error.unwrap_or_default()
            )));
        }

        Ok(ipc_contract::TidalImportTokenResponse {
            user_id,
            country_code,
            expiry_time,
            access_token,
            refresh_token,
        })
    }
}

use std::sync::LazyLock;

static SPOTIFY_ID_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?:spotify\.com/(?:track|episode|album|artist|playlist)/|spotify:(?:track|episode|album|artist|playlist):)([a-zA-Z0-9]+)",
    )
    .unwrap()
});
static TIDAL_TRACK_ID_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"tidal\.com/(?:browse/)?(?:track|album|video)/(\d+)").unwrap()
});
pub(crate) fn extract_spotify_id(url: &str) -> Option<String> {
    SPOTIFY_ID_RE
        .captures(url)?
        .get(1)
        .map(|m| m.as_str().to_string())
}

pub(crate) fn extract_tidal_track_id(url: &str) -> Option<String> {
    TIDAL_TRACK_ID_RE
        .captures(url)?
        .get(1)
        .map(|m| m.as_str().to_string())
}

fn getrandom_bytes(buf: &mut [u8]) -> MhResult<()> {
    getrandom::fill(buf).map_err(|e| MhError::Io(std::io::Error::other(e)))
}

fn url_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

struct LogEventBridge(Arc<dyn EventEmitter>);

impl logger::LogEmitter for LogEventBridge {
    fn emit(&self, entry: &logger::LogEntry) {
        let msg_len = entry.message.len().min(120);
        self.0.emit_log(&ipc_contract::BackendLogEvent {
            level: entry.level.clone(),
            source: entry.source.clone(),
            title: format!("[{}] {}", entry.source, &entry.message[..msg_len]),
            message: entry.message.clone(),
            timestamp: entry.timestamp.clone(),
        });
    }
}

impl BackendState {
    pub async fn get_settings(&self) -> ipc_contract::GetSettingsResponse {
        ipc_contract::GetSettingsResponse {
            settings: self.settings.read().await.clone(),
        }
    }

    pub async fn reset_settings(&self) -> MhResult<ipc_contract::GetSettingsResponse> {
        let path = settings::settings_file_path(&self.user_data);
        tokio::fs::copy(&path, path.with_extension("before-reset.json")).await?;
        let fresh = self.settings.read().await.reset_keeping_sign_ins();
        let resp = self
            .set_settings(ipc_contract::SetSettingsRequest {
                settings: fresh.clone(),
            })
            .await;
        if !resp.success {
            return Err(MhError::Other(resp.error.unwrap_or_default()));
        }
        Ok(ipc_contract::GetSettingsResponse { settings: fresh })
    }

    pub async fn set_settings(
        &self,
        req: ipc_contract::SetSettingsRequest,
    ) -> ipc_contract::SetSettingsResponse {
        if let Err(e) = settings::save_settings(&req.settings, &self.user_data).await {
            return ipc_contract::SetSettingsResponse {
                success: false,
                error: Some(e.to_string()),
            };
        }

        let (cookie_changed, spotify_cookies_changed) = {
            let old = self.settings.read().await;
            if old.qobuz_email_or_userid != req.settings.qobuz_email_or_userid
                || old.qobuz_password_or_token != req.settings.qobuz_password_or_token
            {
                *self.qobuz_client_cache.write().await = None;
            }
            (
                old.cookies != req.settings.cookies
                    || old.use_cookies != req.settings.use_cookies
                    || old.cookies_from_browser != req.settings.cookies_from_browser,
                old.spotify_cookies_path != req.settings.spotify_cookies_path,
            )
        };

        {
            let mut s = self.settings.write().await;
            *s = req.settings.clone();
        }

        {
            let mut am = self.apple_music.write().await;
            *am = crate::services::apple_music::playback::AppleMusicService::from_settings(
                &req.settings,
            );
        }

        {
            let mut svc = self.librespot.write().await;
            svc.wvd_path = if req.settings.spotify_wvd_path.is_empty() {
                None
            } else {
                Some(req.settings.spotify_wvd_path.clone())
            };
            if spotify_cookies_changed && !req.settings.spotify_cookies_path.is_empty() {
                let path = PathBuf::from(&req.settings.spotify_cookies_path);
                if let Err(e) = svc.login_from_cookies(&path).await {
                    self.emitter.emit_log(&ipc_contract::BackendLogEvent::error(
                        "spotify",
                        "Spotify",
                        format!("Spotify cookie login failed: {e}"),
                    ));
                }
            }
        }

        if spotify_cookies_changed {
            let health = self.credentials_health.clone();
            let settings_arc = self.settings.clone();
            let librespot = self.librespot.clone();
            tokio::spawn(async move {
                health
                    .recheck(
                        crate::services::common::library::ServicePlatform::Spotify,
                        &settings_arc,
                        Some(&librespot),
                    )
                    .await;
            });
        }

        if cookie_changed {
            let health = self.credentials_health.clone();
            let settings_arc = self.settings.clone();
            tokio::spawn(async move {
                use crate::services::common::library::ServicePlatform::*;
                health.recheck(YtMusic, &settings_arc, None).await;
                health.recheck(Youtube, &settings_arc, None).await;
            });
        }

        ipc_contract::SetSettingsResponse {
            success: true,
            error: None,
        }
    }
}

impl BackendState {
    pub async fn pause_media(&self) -> ipc_contract::PauseMediaResponse {
        ipc_contract::PauseMediaResponse {
            success: self.player.pause().is_ok(),
        }
    }

    pub async fn player_load(&self, req: ipc_contract::PlayerLoadRequest) -> MhResult<()> {
        self.apply_replay_gain(req.source_path.as_deref()).await;
        self.player.load(&req.url, req.mime_type.as_deref())
    }

    pub async fn player_play(&self) -> MhResult<()> {
        self.player.play()
    }

    pub async fn player_pause(&self) -> MhResult<()> {
        self.player.pause()
    }

    pub async fn player_stop(&self) -> MhResult<()> {
        self.player.stop()
    }

    pub async fn player_crossfade_to(
        &self,
        req: ipc_contract::PlayerCrossfadeRequest,
    ) -> MhResult<()> {
        self.player
            .crossfade_to(&req.url, req.mime_type.as_deref(), req.duration_secs)
    }

    pub async fn player_seek(&self, req: ipc_contract::PlayerSeekRequest) -> MhResult<()> {
        self.player.seek(req.position_secs)
    }

    pub async fn player_set_volume(&self, req: ipc_contract::PlayerVolumeRequest) -> MhResult<()> {
        self.player.set_volume(req.volume);
        Ok(())
    }

    pub async fn player_set_muted(&self, req: ipc_contract::PlayerMutedRequest) -> MhResult<()> {
        self.player.set_muted(req.muted);
        Ok(())
    }

    pub async fn player_set_spectrum_enabled(
        &self,
        req: ipc_contract::PlayerSpectrumRequest,
    ) -> MhResult<()> {
        self.player.set_spectrum_enabled(req.enabled);
        Ok(())
    }

    pub async fn player_list_devices(&self) -> MhResult<ipc_contract::PlayerDevicesResponse> {
        Ok(ipc_contract::PlayerDevicesResponse {
            devices: player::output::list_output_devices()?,
        })
    }
}

impl BackendState {
    pub async fn spotify_oauth_login(&self) -> MhResult<ipc_contract::SpotifyOAuthLoginResponse> {
        let mut svc = self.librespot.write().await;
        let cookies_path = {
            let s = self.settings.read().await;
            PathBuf::from(&s.spotify_cookies_path)
        };
        let profile = svc
            .login_from_cookies(&cookies_path)
            .await
            .inspect_err(|e| {
                self.emitter.emit_log(&ipc_contract::BackendLogEvent::error(
                    "spotify",
                    "Spotify",
                    format!("Spotify login failed: {e}"),
                ));
            })?;
        Ok(ipc_contract::SpotifyOAuthLoginResponse { profile })
    }

    pub async fn inspect_spotify_cookies(
        &self,
        req: ipc_contract::InspectSpotifyCookiesRequest,
    ) -> ipc_contract::InspectSpotifyCookiesResponse {
        use crate::auth::netscape;
        let problem = match netscape::parse_all(std::path::Path::new(req.path.trim())) {
            Err(e) => Some(e.to_string()),
            Ok(rows) => match netscape::find(&rows, "sp_dc", Some("spotify.com")) {
                None => Some(services::spotify::session::missing_sp_dc_message(&rows)),
                Some(r) if r.expires > 0 && r.expires < chrono::Utc::now().timestamp() => Some(
                    "The sp_dc cookie in this file has expired. Log in at open.spotify.com \
                     and export the cookies again."
                        .into(),
                ),
                Some(_) => None,
            },
        };
        ipc_contract::InspectSpotifyCookiesResponse { problem }
    }

    pub async fn spotify_oauth_logout(&self) -> ipc_contract::SpotifyOAuthLogoutResponse {
        let mut svc = self.librespot.write().await;
        svc.logout();
        ipc_contract::SpotifyOAuthLogoutResponse { success: true }
    }

    pub async fn spotify_oauth_status(&self) -> ipc_contract::SpotifyOAuthStatusResponse {
        let svc = self.librespot.read().await;
        let logged_in = svc.is_logged_in();
        let profile = if logged_in {
            svc.cached_profile()
        } else {
            None
        };
        ipc_contract::SpotifyOAuthStatusResponse { logged_in, profile }
    }

    pub async fn spotify_get_token(&self) -> ipc_contract::SpotifyGetTokenResponse {
        let svc = self.librespot.read().await;
        let token = svc.cached_access_token();
        ipc_contract::SpotifyGetTokenResponse { token }
    }

    pub async fn clear_spotify_credentials(&self) -> MhResult<()> {
        {
            let mut svc = self.librespot.write().await;
            svc.logout();
        }
        {
            let mut s = self.settings.write().await;
            s.spotify_cookies_path = String::new();
        }
        Ok(())
    }
}

/// `start_download` pass-throughs. The `+ quality` arm backfills `meta.quality` from the
/// request's own tier when the download dialog left it empty.
macro_rules! start_downloads {
    ($( $name:ident($req:ident) => $target:ident $(+ $quality:ident)? ; )*) => {
        impl BackendState {
            $( start_downloads!(@one $name, $req, $target $(, $quality)?); )*
        }
    };
    (@one $name:ident, $req:ident, $target:ident) => {
        pub async fn $name(
            &self,
            req: ipc_contract::$req,
        ) -> ipc_contract::StartDownloadResponse {
            self.start_download(
                crate::services::DownloadTarget::$target,
                &req,
                &req.url,
                &req.meta,
            )
            .await
        }
    };
    (@one $name:ident, $req:ident, $target:ident, $quality:ident) => {
        pub async fn $name(
            &self,
            req: ipc_contract::$req,
        ) -> ipc_contract::StartDownloadResponse {
            let mut meta = req.meta.clone();
            if meta.quality.as_deref().unwrap_or("").is_empty() {
                meta.quality = req.$quality.map(|q| q.to_string());
            }
            self.start_download(
                crate::services::DownloadTarget::$target,
                &req,
                &req.url,
                &meta,
            )
            .await
        }
    };
}

start_downloads! {
    start_yt_music_download(StartYtMusicDownloadRequest) => YtMusic;
    start_yt_video_download(StartYtVideoDownloadRequest) => YtVideo;
    start_spotify_download(StartSpotifyDownloadRequest) => Spotify;
    start_apple_download(StartAppleDownloadRequest) => AppleMusic;
    start_qobuz_download(StartQobuzDownloadRequest) => Qobuz + quality;
    start_deezer_download(StartDeezerDownloadRequest) => Deezer + quality;
    start_tidal_download(StartTidalDownloadRequest) => Tidal + quality;
}

impl BackendState {
    fn next_download_id(&self) -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        COUNTER.fetch_add(1, Ordering::Relaxed)
    }

    /// Fills the download card before authentication or the first byte. Albums,
    /// playlists and artists used to bail out here, which is why a collection link
    /// showed a bare "Downloading…" with no cover for the whole run.
    async fn try_prefetch_pipeline_meta(
        &self,
        url: &str,
        settings: &Settings,
    ) -> Option<ipc_contract::DownloadMetadata> {
        use crate::services::common::pipeline::orchestrator::Platform as SrPlatform;
        use crate::services::common::pipeline::orchestrator::{
            detect_or_resolve, extract_platform_id,
        };

        let (url, platform, content_type) = detect_or_resolve(url).await.ok()?;
        let id = extract_platform_id(&url, platform, content_type)?;

        match platform {
            SrPlatform::Deezer => self.prefetch_deezer_meta(&id, content_type).await,
            SrPlatform::Qobuz => self.prefetch_qobuz_meta(&id, content_type, settings).await,
            SrPlatform::Tidal => self.prefetch_tidal_meta(&id, content_type, settings).await,
        }
    }

    async fn prefetch_deezer_meta(
        &self,
        id: &str,
        content_type: crate::services::common::pipeline::orchestrator::ContentType,
    ) -> Option<ipc_contract::DownloadMetadata> {
        use crate::services::common::pipeline::orchestrator::ContentType;
        let client = crate::services::deezer::api::DeezerApiClient::new().ok()?;
        let cover = |v: &serde_json::Value, keys: &[&str]| -> Option<String> {
            keys.iter()
                .find_map(|k| v[*k].as_str().filter(|s| !s.is_empty()))
                .map(String::from)
        };

        let (title, artist, album, thumbnail) = match content_type {
            ContentType::Track => {
                let d = client.get_track(id).await.ok()?;
                (
                    d["title"].as_str().map(String::from),
                    d["artist"]["name"].as_str().map(String::from),
                    d["album"]["title"].as_str().map(String::from),
                    cover(&d["album"], &["cover_xl", "cover_big", "cover_medium"]),
                )
            }
            ContentType::Album => {
                let d = client.get_album(id).await.ok()?;
                (
                    d["title"].as_str().map(String::from),
                    d["artist"]["name"].as_str().map(String::from),
                    d["title"].as_str().map(String::from),
                    cover(&d, &["cover_xl", "cover_big", "cover_medium"]),
                )
            }
            ContentType::Playlist => {
                let d = client.get_playlist(id).await.ok()?;
                (
                    d["title"].as_str().map(String::from),
                    d["creator"]["name"].as_str().map(String::from),
                    None,
                    cover(&d, &["picture_xl", "picture_big", "picture_medium"]),
                )
            }
            _ => return None,
        };

        Some(ipc_contract::DownloadMetadata {
            title,
            artist,
            album,
            thumbnail,
            platform: Some("deezer".into()),
            quality: None,
        })
    }

    async fn prefetch_qobuz_meta(
        &self,
        id: &str,
        content_type: crate::services::common::pipeline::orchestrator::ContentType,
        settings: &Settings,
    ) -> Option<ipc_contract::DownloadMetadata> {
        use crate::services::common::pipeline::orchestrator::ContentType;
        let client = match crate::services::qobuz::app_credentials::configured_pair(settings) {
            Some(pair) => crate::services::qobuz::api::QobuzApiClient::new(
                pair.app_id,
                settings.qobuz_password_or_token.clone(),
                pair.secret,
            )
            .ok()?,
            None => crate::services::qobuz::api::QobuzApiClient::with_bundled_credentials().ok()?,
        };

        let (title, artist, album, thumbnail) = match content_type {
            ContentType::Track => {
                let d = client.get_track(id).await.ok()?;
                (
                    d["title"].as_str().map(String::from),
                    d["performer"]["name"]
                        .as_str()
                        .or_else(|| d["album"]["artist"]["name"].as_str())
                        .map(String::from),
                    d["album"]["title"].as_str().map(String::from),
                    d["album"]["image"]["large"].as_str().map(String::from),
                )
            }
            ContentType::Album => {
                let d = client.get_album(id).await.ok()?;
                (
                    d["title"].as_str().map(String::from),
                    d["artist"]["name"].as_str().map(String::from),
                    d["title"].as_str().map(String::from),
                    d["image"]["large"].as_str().map(String::from),
                )
            }
            ContentType::Playlist => {
                let d = client.get_playlist(id).await.ok()?;
                (
                    d["name"].as_str().map(String::from),
                    d["owner"]["name"].as_str().map(String::from),
                    None,
                    d["images300"][0]
                        .as_str()
                        .or_else(|| d["image_rectangle"][0].as_str())
                        .map(String::from),
                )
            }
            _ => return None,
        };

        Some(ipc_contract::DownloadMetadata {
            title,
            artist,
            album,
            thumbnail,
            platform: Some("qobuz".into()),
            quality: None,
        })
    }

    async fn prefetch_tidal_meta(
        &self,
        id: &str,
        content_type: crate::services::common::pipeline::orchestrator::ContentType,
        settings: &Settings,
    ) -> Option<ipc_contract::DownloadMetadata> {
        use crate::services::common::pipeline::orchestrator::ContentType;
        if settings.tidal_access_token.is_empty() {
            return None;
        }
        let country = if settings.tidal_country_code.is_empty() {
            "US"
        } else {
            &settings.tidal_country_code
        };
        let http = http_client::build_client().ok()?;
        let path = match content_type {
            ContentType::Track => format!("tracks/{}", id),
            ContentType::Album => format!("albums/{}", id),
            ContentType::Playlist => format!("playlists/{}", id),
            _ => return None,
        };
        let fetch = |token: String| {
            let http = http.clone();
            let path = path.clone();
            let country = country.to_string();
            async move {
                http.get(format!("https://api.tidal.com/v1/{}", path))
                    .header("Authorization", format!("Bearer {}", token))
                    .query(&[("countryCode", country.as_str())])
                    .send()
                    .await
                    .ok()
            }
        };

        let mut resp = fetch(settings.tidal_access_token.clone()).await?;
        if resp.status() == 401 {
            let client = crate::services::tidal::client::TidalClient::authenticate_and_persist(
                settings,
                &self.settings,
                &self.user_data,
            )
            .await
            .ok()?;
            resp = fetch(client.access_token.clone()).await?;
        }
        if !resp.status().is_success() {
            return None;
        }
        let d: serde_json::Value = resp.json().await.ok()?;

        let art = |uuid: Option<&str>, size: &str| -> Option<String> {
            let uuid = uuid.filter(|s| !s.is_empty())?;
            Some(format!(
                "https://resources.tidal.com/images/{}/{}.jpg",
                uuid.replace('-', "/"),
                size
            ))
        };

        let (title, artist, album, thumbnail) = match content_type {
            ContentType::Track => (
                d["title"].as_str().map(String::from),
                d["artist"]["name"].as_str().map(String::from),
                d["album"]["title"].as_str().map(String::from),
                art(d["album"]["cover"].as_str(), "640x640"),
            ),
            ContentType::Album => (
                d["title"].as_str().map(String::from),
                d["artist"]["name"].as_str().map(String::from),
                d["title"].as_str().map(String::from),
                art(d["cover"].as_str(), "640x640"),
            ),
            ContentType::Playlist => (
                d["title"].as_str().map(String::from),
                d["creator"]["name"].as_str().map(String::from),
                None,
                art(d["squareImage"].as_str(), "640x640")
                    .or_else(|| art(d["image"].as_str(), "640x428")),
            ),
            _ => return None,
        };

        Some(ipc_contract::DownloadMetadata {
            title,
            artist,
            album,
            thumbnail,
            platform: Some("tidal".into()),
            quality: None,
        })
    }

    async fn try_prefetch_spotify_meta(
        &self,
        url: &str,
        settings: &Settings,
    ) -> Option<ipc_contract::DownloadMetadata> {
        if !url.contains("/track/") && !url.starts_with("spotify:track:") {
            return None;
        }
        let track_id = if let Some(rest) = url.strip_prefix("spotify:track:") {
            rest.to_string()
        } else {
            url.trim_end_matches('/')
                .rsplit('/')
                .next()?
                .split('?')
                .next()?
                .to_string()
        };
        let client_id = crate::auth::credentials::preferred(
            &settings.spotify_client_id,
            &self.credentials.spotify_client_id,
        );
        let client_secret = crate::auth::credentials::preferred(
            &settings.spotify_client_secret,
            &self.credentials.spotify_client_secret,
        );
        let client =
            crate::services::spotify::api::SpotifyApiClient::new(client_id, client_secret).ok()?;
        let data = client.get_track(&track_id).await.ok()?;
        Some(ipc_contract::DownloadMetadata {
            title: data["name"].as_str().map(String::from),
            artist: data["artists"][0]["name"].as_str().map(String::from),
            album: data["album"]["name"].as_str().map(String::from),
            thumbnail: data["album"]["images"][0]["url"].as_str().map(String::from),
            platform: Some("spotify".into()),
            quality: None,
        })
    }

    async fn try_prefetch_apple_meta(&self, url: &str) -> Option<ipc_contract::DownloadMetadata> {
        let lookup_id = if let Some(pos) = url.find("?i=") {
            url[pos + 3..].split('&').next()?.to_string()
        } else if url.contains("/album/") {
            url.trim_end_matches('/')
                .rsplit('/')
                .next()?
                .split('?')
                .next()?
                .to_string()
        } else {
            return None;
        };
        let client =
            crate::services::apple_music::api::AppleMusicApiClient::unauthenticated().ok()?;
        let data = client.lookup_by_id(&lookup_id).await.ok()?;
        if data.is_null() {
            return None;
        }
        let thumbnail = data["artworkUrl100"]
            .as_str()
            .map(|s| s.replace("100x100", "640x640"));
        Some(ipc_contract::DownloadMetadata {
            title: data["trackName"]
                .as_str()
                .or_else(|| data["collectionName"].as_str())
                .map(String::from),
            artist: data["artistName"].as_str().map(String::from),
            album: data["collectionName"].as_str().map(String::from),
            thumbnail,
            platform: Some("applemusic".into()),
            quality: None,
        })
    }

    async fn try_prefetch_ytdlp_meta(
        &self,
        url: &str,
        fallback: &ipc_contract::DownloadMetadata,
    ) -> Option<ipc_contract::DownloadMetadata> {
        let yt_dlp_cmd = downloads::yt_dlp::find_yt_dlp_command();
        let fetched = downloads::yt_dlp::prefetch_metadata(url, &yt_dlp_cmd)
            .await
            .ok()?;
        Some(ipc_contract::DownloadMetadata {
            title: if fetched.title.is_empty() {
                fallback.title.clone()
            } else {
                Some(fetched.title)
            },
            artist: if fetched.uploader.is_empty() {
                fallback.artist.clone()
            } else {
                Some(fetched.uploader)
            },
            album: fallback.album.clone(),
            thumbnail: if fetched.thumbnail.is_empty() {
                fallback.thumbnail.clone()
            } else {
                Some(fetched.thumbnail)
            },
            platform: fallback.platform.clone(),
            quality: fallback.quality.clone(),
        })
    }

    async fn resolve_download_meta(
        &self,
        target: crate::services::DownloadTarget,
        url: &str,
        settings: &Settings,
        fallback: &ipc_contract::DownloadMetadata,
    ) -> ipc_contract::DownloadMetadata {
        use crate::services::DownloadTarget as T;
        let platform_label = match target {
            T::YtMusic => "youtubemusic",
            T::YtVideo => "youtube",
            T::Spotify => "spotify",
            T::AppleMusic => "applemusic",
            T::Qobuz => "qobuz",
            T::Deezer => "deezer",
            T::Tidal => "tidal",
        };
        let backfill = |mut m: ipc_contract::DownloadMetadata| {
            if m.platform.as_deref().unwrap_or("").is_empty() {
                m.platform = fallback
                    .platform
                    .clone()
                    .filter(|p| !p.is_empty())
                    .or_else(|| Some(platform_label.to_string()));
            }
            if m.quality.as_deref().unwrap_or("").is_empty() {
                m.quality = fallback.quality.clone().filter(|q| !q.is_empty());
            }
            m
        };

        if !matches!(fallback.title.as_deref(), None | Some("")) {
            return backfill(fallback.clone());
        }
        let fetched = match target {
            T::YtMusic | T::YtVideo => self.try_prefetch_ytdlp_meta(url, fallback).await,
            T::Spotify => self.try_prefetch_spotify_meta(url, settings).await,
            T::AppleMusic => self.try_prefetch_apple_meta(url).await,
            T::Qobuz | T::Deezer | T::Tidal => self.try_prefetch_pipeline_meta(url, settings).await,
        };
        backfill(fetched.unwrap_or_else(|| fallback.clone()))
    }

    async fn start_download<R: serde::Serialize>(
        &self,
        target: crate::services::DownloadTarget,
        req: &R,
        url: &str,
        meta: &ipc_contract::DownloadMetadata,
    ) -> ipc_contract::StartDownloadResponse {
        let download_id = self.next_download_id();
        let settings = self.settings.read().await.clone();
        let ctx = crate::services::common::download::DownloadContext::from_state(self);
        if settings.download_location.is_empty() {
            return ctx.emit_no_download_location(download_id);
        }

        let meta = self
            .resolve_download_meta(target, url, &settings, meta)
            .await;
        self.emitter
            .emit_download_info(&ipc_contract::DownloadInfoEvent { download_id, meta });

        let req_value = match serde_json::to_value(req) {
            Ok(v) => v,
            Err(e) => {
                return ipc_contract::StartDownloadResponse::failed(
                    download_id,
                    format!("serialize request failed: {e}"),
                );
            }
        };
        crate::services::download_provider(target, self)
            .start(req_value, &ctx, download_id)
            .await
    }
}

/// Thin `ServiceLibrary` pass-throughs: resolve the platform, run one method, return.
macro_rules! service_calls {
    ($( $name:ident($req:ident) -> $ret:ty = |$svc:ident, $r:ident| $body:expr; )*) => {
        impl BackendState {
            $(
                pub async fn $name(&self, $r: ipc_contract::$req) -> MhResult<$ret> {
                    self.with_service(&$r.platform, |$svc| async move { $body }).await
                }
            )*
        }
    };
}

service_calls! {
    service_library_capabilities(ServicePlatformRequest) -> ServiceCapabilities
        = |svc, req| Ok(svc.capabilities());
    service_library_recommendations(ServicePlatformRequest) -> RecommendationsPage
        = |svc, req| svc.recommendations().await;
    service_library_explore(ServicePlatformRequest) -> RecommendationsPage
        = |svc, req| svc.explore().await;
    service_library_activity_feed(ServicePlatformRequest) -> serde_json::Value
        = |svc, req| svc.activity_feed(20).await;
    service_library_album_page(ServiceLibraryIdRequest) -> serde_json::Value
        = |svc, req| svc.album_page(&req.id).await;
    service_library_artist_page(ServiceLibraryIdRequest) -> serde_json::Value
        = |svc, req| svc.artist_page(&req.id).await;
    service_library_explore_page(ServiceLibraryIdRequest) -> RecommendationsPage
        = |svc, req| svc.explore_page(&req.id).await;
    service_library_episode_bookmarks(ServicePlatformRequest) -> Vec<LibraryTrackDto>
        = |svc, req| svc.episode_bookmarks().await;
    service_library_followers(ServicePlatformRequest) -> Vec<LibraryArtistDto>
        = |svc, req| svc.followers().await;
    service_library_following(ServicePlatformRequest) -> Vec<LibraryArtistDto>
        = |svc, req| svc.following().await;
    service_library_report_playback(ServiceLibraryPlaybackRequest) -> ()
        = |svc, req| svc.report_playback(
            &req.id, req.duration_secs, req.context_uri.as_deref(), req.track_index).await;
    service_library_set_cover(ServiceLibraryCoverRequest) -> ()
        = |svc, req| svc.set_playlist_cover(&req.id, &req.jpeg_base64).await;
    service_library_transcript(ServiceLibraryIdRequest) -> serde_json::Value
        = |svc, req| svc.podcast_transcript(&req.id).await;
    service_library_album(ServiceLibraryIdRequest) -> LibraryAlbumDetail
        = |svc, req| svc.album_detail(&req.id).await;
    service_library_artist(ServiceLibraryIdRequest) -> LibraryArtistDetail
        = |svc, req| svc.artist_detail(&req.id).await;
    service_library_playlist(ServiceLibraryIdRequest) -> LibraryPlaylistDetail
        = |svc, req| svc.playlist_detail(&req.id).await;
}

impl BackendState {
    pub async fn library_query(
        &self,
        req: ipc_contract::LibraryQueryRequest,
    ) -> MhResult<media::library::LibraryQueryResult> {
        self.library.query(&req)
    }

    pub async fn library_album(
        &self,
        req: ipc_contract::LibraryAlbumRequest,
    ) -> MhResult<Option<media::library::LibraryAlbumDetail>> {
        self.library.album_detail(&req.album_key)
    }

    pub async fn library_scan(&self, req: ipc_contract::ScanDirectoryRequest) -> MhResult<()> {
        let dir = PathBuf::from(&req.directory);
        let force = req.force.unwrap_or(false);
        self.library.scan(&dir, force).await?;
        Ok(())
    }

    pub async fn library_set_watch(&self, req: ipc_contract::LibraryWatchRequest) -> MhResult<()> {
        let roots: Vec<PathBuf> = req.roots.into_iter().map(PathBuf::from).collect();
        self.library.set_watch_roots(roots).await
    }

    pub async fn library_cover_url(
        &self,
        req: ipc_contract::LibraryCoverUrlRequest,
    ) -> Option<String> {
        let server = self.streaming_server.as_ref()?;
        if req.cover_id.contains(':') {
            return server.service_cover_url(&req.cover_id);
        }
        Some(server.cover_url(&req.cover_id))
    }

    pub async fn library_artist(
        &self,
        req: ipc_contract::LibraryArtistRequest,
    ) -> MhResult<Option<media::library::LibraryArtistDetail>> {
        self.library.artist_detail(&req.key)
    }

    pub async fn library_playlist_create(
        &self,
        req: ipc_contract::LibraryPlaylistCreateRequest,
    ) -> MhResult<ipc_contract::LibraryPlaylistCreateResponse> {
        let id = self.library.playlist_create(&req.name)?;
        self.emit_library_playlist_changed();
        Ok(ipc_contract::LibraryPlaylistCreateResponse { id })
    }

    pub async fn library_playlist_rename(
        &self,
        req: ipc_contract::LibraryPlaylistRenameRequest,
    ) -> MhResult<()> {
        self.library.playlist_rename(req.id, &req.name)?;
        self.emit_library_playlist_changed();
        Ok(())
    }

    pub async fn library_playlist_delete(
        &self,
        req: ipc_contract::LibraryPlaylistIdRequest,
    ) -> MhResult<()> {
        self.library.playlist_delete(req.id)?;
        self.emit_library_playlist_changed();
        Ok(())
    }

    pub async fn library_playlist_get(
        &self,
        req: ipc_contract::LibraryPlaylistIdRequest,
    ) -> MhResult<Option<media::library::LibraryPlaylistDetail>> {
        self.library.playlist_get(req.id)
    }

    pub async fn library_playlist_add_tracks(
        &self,
        req: ipc_contract::LibraryPlaylistAddTracksRequest,
    ) -> MhResult<()> {
        self.library.playlist_add_tracks(req.id, &req.paths)?;
        self.emit_library_playlist_changed();
        Ok(())
    }

    pub async fn library_playlist_remove_track(
        &self,
        req: ipc_contract::LibraryPlaylistRemoveTrackRequest,
    ) -> MhResult<()> {
        self.library.playlist_remove_at(req.id, req.position)?;
        self.emit_library_playlist_changed();
        Ok(())
    }

    pub async fn library_playlist_reorder(
        &self,
        req: ipc_contract::LibraryPlaylistReorderRequest,
    ) -> MhResult<()> {
        self.library.playlist_reorder(req.id, req.from, req.to)?;
        self.emit_library_playlist_changed();
        Ok(())
    }

    pub async fn library_playlist_import_m3u(
        &self,
        req: ipc_contract::LibraryPlaylistImportRequest,
    ) -> MhResult<ipc_contract::LibraryPlaylistCreateResponse> {
        let id = self
            .library
            .playlist_import_m3u(std::path::Path::new(&req.source))?;
        self.emit_library_playlist_changed();
        Ok(ipc_contract::LibraryPlaylistCreateResponse { id })
    }

    pub async fn library_playlist_export_m3u(
        &self,
        req: ipc_contract::LibraryPlaylistExportRequest,
    ) -> MhResult<()> {
        self.library
            .playlist_export_m3u(req.id, std::path::Path::new(&req.dest))
    }

    fn emit_library_playlist_changed(&self) {
        self.emitter
            .emit_library_changed(&ipc_contract::LibraryChangedEvent {
                directory: "playlists".to_string(),
                added: 0,
                updated: 0,
                removed: 0,
            });
    }

    pub fn clear_database(
        &self,
        _failed: bool,
        _downloads: bool,
    ) -> ipc_contract::ClearDatabaseResponse {
        self.active_downloads.clear();
        ipc_contract::ClearDatabaseResponse { success: true }
    }

    /// Resolves `platform`, builds its `ServiceLibrary`, runs `f` against it, and
    /// reports both the build and the call to `note_service_result` so an auth
    /// failure anywhere on the path can trigger a credential re-check.
    async fn with_service<T, F, Fut>(&self, platform: &str, f: F) -> MhResult<T>
    where
        F: FnOnce(std::sync::Arc<dyn crate::services::common::library::ServiceLibrary>) -> Fut,
        Fut: std::future::Future<Output = MhResult<T>>,
    {
        use std::str::FromStr;
        let plat = crate::services::common::library::ServicePlatform::from_str(platform)?;
        let built = crate::services::common::library::build(plat, self).await;
        let svc = self.note_service_result(plat, built).await?;
        let res = f(svc).await;
        self.note_service_result(plat, res).await
    }

    async fn note_service_result<T>(
        &self,
        plat: crate::services::common::library::ServicePlatform,
        res: MhResult<T>,
    ) -> MhResult<T> {
        if let Err(MhError::Auth(_)) = res {
            use crate::services::common::library::ServicePlatform::*;
            if matches!(plat, Youtube | YtMusic | AppleMusic) {
                let health = self.credentials_health.clone();
                let settings = self.settings.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                    health.recheck(plat, &settings, None).await;
                });
            }
        }
        res
    }

    pub async fn service_library_query(
        &self,
        req: ipc_contract::ServiceLibraryQueryRequest,
    ) -> MhResult<serde_json::Value> {
        use std::str::FromStr;
        let kind = crate::services::common::library::ServiceKind::from_str(&req.kind)?;
        let page = crate::services::common::library::Page {
            offset: req.offset,
            limit: req.limit.unwrap_or(25),
        };
        fn to_val<T: serde::Serialize>(r: MhResult<T>) -> MhResult<serde_json::Value> {
            Ok(serde_json::to_value(r?)?)
        }
        self.with_service(&req.platform, |svc| async move {
            use crate::services::common::library::ServiceKind::*;
            match kind {
                Albums => to_val(svc.albums(page).await),
                Tracks => to_val(svc.tracks(page).await),
                Artists => to_val(svc.artists(page).await),
                Playlists => to_val(svc.playlists(page).await),
                Videos => to_val(svc.videos(page).await),
            }
        })
        .await
    }

    pub async fn service_library_canvas(
        &self,
        req: ipc_contract::ServiceLibraryIdRequest,
    ) -> MhResult<Option<String>> {
        let content_id = req.id.clone();
        let cdn_url = self
            .with_service(&req.platform, move |svc| async move {
                svc.canvas_url(&content_id).await
            })
            .await?;
        let (Some(cdn_url), Some(srv)) = (cdn_url, self.streaming_server.as_ref()) else {
            return Ok(None);
        };
        let id = format!("canvas-{}-{}", req.platform, req.id);
        Ok(Some(srv.register(
            &id,
            streaming_server::StreamContent::Proxied {
                url: cdn_url,
                auth_headers: reqwest::header::HeaderMap::new(),
            },
            "video/mp4",
        )))
    }
}

impl BackendState {
    pub fn show_item_in_folder(
        &self,
        req: ipc_contract::ShowItemInFolderRequest,
    ) -> ipc_contract::ShowItemInFolderResponse {
        let path = std::path::Path::new(&req.path);
        let success = if path.exists() {
            if path.is_dir() {
                opener::open(path).is_ok()
            } else {
                opener::open(path.parent().unwrap_or(path)).is_ok()
            }
        } else {
            false
        };
        ipc_contract::ShowItemInFolderResponse { success }
    }
}

impl BackendState {
    pub fn get_version(&self) -> ipc_contract::GetVersionResponse {
        ipc_contract::GetVersionResponse {
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    pub async fn check_updates(&self) -> MhResult<ipc_contract::CheckUpdatesResponse> {
        let checker = update_checker::UpdateChecker::new(
            "MediaHarbor",
            "mediaharbor",
            env!("CARGO_PKG_VERSION"),
        );
        match checker.check_for_updates().await? {
            Some(release) => Ok(ipc_contract::CheckUpdatesResponse {
                update_available: true,
                latest_version: Some(release.tag_name),
                release_url: Some(release.html_url),
                release_notes: Some(release.body.unwrap_or_default()),
            }),
            None => Ok(ipc_contract::CheckUpdatesResponse {
                update_available: false,
                latest_version: None,
                release_url: None,
                release_notes: None,
            }),
        }
    }

    pub async fn check_deps(&self) -> std::collections::HashMap<String, bool> {
        let python_ok = venv_manager::is_venv_ready();
        let venv_pkgs = venv_pip_list().await;

        let mut deps = std::collections::HashMap::new();
        deps.insert("python".to_string(), python_ok);
        for dep in PIP_DEPS {
            deps.insert(dep.status_key.to_string(), pip_dep_present(dep, &venv_pkgs));
        }
        for spec in installers::MANAGED_BINARIES {
            deps.insert(spec.id.to_string(), (spec.detect)().is_some());
            deps.insert(format!("{}_has_build", spec.id), spec.has_build());
        }
        deps.insert("is_sandboxed".to_string(), crate::sandbox::is_sandboxed());
        deps
    }

    pub async fn install_dep(
        &self,
        req: ipc_contract::InstallDepRequest,
    ) -> ipc_contract::InstallDepResponse {
        async fn run_pip(mut c: tokio::process::Command) -> MhResult<()> {
            let output = c
                .output()
                .await
                .map_err(|e| MhError::Subprocess(e.to_string()))?;
            if output.status.success() {
                return Ok(());
            }
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let detail = if !stderr.trim().is_empty() {
                stderr.trim().to_string()
            } else {
                stdout.trim().to_string()
            };
            Err(MhError::Subprocess(format!(
                "pip install failed (exit {}): {}",
                output.status.code().unwrap_or(-1),
                detail
            )))
        }

        let emitter = self.emitter.clone();
        let dep = req.dependency.clone();
        let force = req.force;

        let make_progress = install_progress_emitter(emitter, dep);

        let skip_if_system = |bin: &str| -> Option<ipc_contract::InstallDepResponse> {
            if force {
                return None;
            }
            which_binary(bin).then(|| {
                make_progress(100, &format!("System {bin} found — skipping pip install."));
                ipc_contract::InstallDepResponse {
                    success: true,
                    error: None,
                }
            })
        };

        let result: MhResult<()> = match req.dependency.as_str() {
            "python" => match venv_manager::ensure_venv(|pct, msg| make_progress(pct, msg)).await {
                Ok(()) => Ok(()),
                Err(e)
                    if cfg!(not(any(target_os = "windows", target_os = "macos")))
                        || crate::sandbox::is_sandboxed() =>
                {
                    Err(e)
                }
                Err(_) => {
                    make_progress(1, "Fetching available Python versions…");
                    match installers::python::fetch_python_versions().await {
                        Err(e) => Err(e),
                        Ok(versions) => {
                            match versions
                                .into_iter()
                                .max_by_key(|(k, _)| {
                                    k.split('.')
                                        .nth(1)
                                        .and_then(|m| m.parse::<u32>().ok())
                                        .unwrap_or(0)
                                })
                                .map(|(_, full)| full)
                            {
                                None => Err(MhError::Other(
                                    "No Python versions available on python.org".to_string(),
                                )),
                                Some(best_version) => {
                                    make_progress(3, "Downloading Python…");
                                    match installers::python::download_and_install_python(
                                        &best_version,
                                        |pct, msg| {
                                            make_progress(3 + (pct as u16 * 85 / 100) as u8, msg)
                                        },
                                    )
                                    .await
                                    {
                                        Err(e) => Err(e),
                                        Ok(()) => {
                                            make_progress(88, "Setting up Python environment…");
                                            venv_manager::ensure_venv(|pct, msg| {
                                                make_progress(
                                                    88u8.saturating_add(
                                                        (pct as u16 * 12 / 15) as u8,
                                                    ),
                                                    msg,
                                                )
                                            })
                                            .await
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            },
            "ffmpeg" => {
                installers::ffmpeg::download_and_install_ffmpeg(
                    |pct, msg| make_progress(pct, msg),
                    force,
                )
                .await
            }
            id if PIP_DEPS.iter().any(|d| d.aliases.contains(&id)) => {
                let dep = PIP_DEPS
                    .iter()
                    .find(|d| d.aliases.contains(&id))
                    .expect("guard matched");
                if dep.skip_install_if_on_path {
                    if let Some(r) = skip_if_system(dep.path_binary) {
                        return r;
                    }
                }
                // Only the venv half of the presence test, never `which_binary`:
                // deps with `skip_install_if_on_path: false` want their own copy
                // in the venv even when a foreign one sits on `$PATH`. Asked
                // before `ensure_venv` so the already-installed case does no work.
                if !force && venv_has_pip_dep(dep).await {
                    make_progress(
                        100,
                        &format!("{} is already installed — no download needed.", dep.label),
                    );
                    return ipc_contract::InstallDepResponse {
                        success: true,
                        error: None,
                    };
                }
                match venv_manager::ensure_venv(|pct, msg| make_progress(pct, msg)).await {
                    Err(e) => Err(e),
                    Ok(()) => {
                        make_progress(50, &format!("Installing {}...", dep.label));
                        let mut c = tokio::process::Command::new(venv_manager::get_venv_python());
                        c.args(["-m", "pip", "install", "--upgrade"]);
                        if dep.status_key == "ytdlp" {
                            if self.settings.read().await.ytdlp_channel == "nightly" {
                                c.arg("--pre");
                            } else if force {
                                c.arg("--force-reinstall");
                            }
                        }
                        c.args(dep.packages);
                        c.envs(venv_manager::python_env());
                        subprocess::apply_no_window(&mut c);
                        let result = run_pip(c).await;
                        // A console script may have just landed in the venv's bin
                        // dir — the highest-priority search dir — and certifi with
                        // it. Re-probe both on the next spawn. Unconditional: a
                        // failed pip run can still have moved files.
                        venv_manager::invalidate_binary_cache();
                        venv_manager::invalidate_ca_bundle_cache();
                        result
                    }
                }
            }
            "qobuz" | "deezer" | "tidal" | "ytmusic" | "googleapi" | "pyapplemusicapi" => {
                make_progress(100, "built-in (native Rust)");
                Ok(())
            }
            "orpheus" => orpheus::install_orpheus(|pct, msg| make_progress(pct, msg)).await,
            other => {
                match installers::install_managed(other, &|pct, msg| make_progress(pct, msg), force)
                    .await
                {
                    Some(r) => r,
                    None => Err(MhError::Other(format!("Unknown dependency: {}", other))),
                }
            }
        };

        match result {
            Ok(_) => {
                make_progress(100, "done");
                ipc_contract::InstallDepResponse {
                    success: true,
                    error: None,
                }
            }
            Err(e) => ipc_contract::InstallDepResponse {
                success: false,
                error: Some(e.to_string()),
            },
        }
    }

    pub async fn check_orpheus_deps(&self) -> ipc_contract::CheckOrpheusDepsResponse {
        let settings = self.settings.read().await;
        let mut modules: Vec<ipc_contract::OrpheusModuleStatus> = orpheus::KNOWN_MODULES
            .iter()
            .map(|(id, label, _)| ipc_contract::OrpheusModuleStatus {
                id: id.to_string(),
                label: label.to_string(),
                installed: orpheus::is_module_installed(id),
            })
            .collect();

        let custom: Vec<serde_json::Value> =
            serde_json::from_str(&settings.orpheus_custom_modules).unwrap_or_default();
        for item in custom {
            let id = match item["id"].as_str() {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => continue,
            };
            if modules.iter().any(|m| m.id == id) {
                continue;
            }
            let label = item["label"].as_str().unwrap_or(&id).to_string();
            modules.push(ipc_contract::OrpheusModuleStatus {
                installed: orpheus::is_module_installed(&id),
                id,
                label,
            });
        }

        ipc_contract::CheckOrpheusDepsResponse {
            orpheus_installed: orpheus::is_orpheus_installed(),
            modules,
        }
    }

    pub async fn install_orpheus_module(
        &self,
        req: ipc_contract::InstallOrpheusModuleRequest,
    ) -> ipc_contract::InstallOrpheusModuleResponse {
        let emitter = self.emitter.clone();
        let dep = format!("orpheus_module_{}", req.module_id);

        let make_progress = install_progress_emitter(emitter, dep);

        let git_url = if let Some(url) = req.custom_url.as_deref() {
            url.to_string()
        } else {
            match orpheus::KNOWN_MODULES
                .iter()
                .find(|(id, _, _)| *id == req.module_id)
            {
                Some((_, _, url)) => url.to_string(),
                None => {
                    return ipc_contract::InstallOrpheusModuleResponse {
                        success: false,
                        error: Some(format!("Unknown module: {}", req.module_id)),
                    };
                }
            }
        };

        let result = orpheus::install_module(&req.module_id, &git_url, make_progress).await;
        match result {
            Ok(_) => {
                if req.custom_url.is_some() {
                    if let Some(label) = req.label.filter(|l| !l.is_empty()) {
                        let mut settings = self.settings.write().await;
                        let mut custom: Vec<serde_json::Value> =
                            serde_json::from_str(&settings.orpheus_custom_modules)
                                .unwrap_or_default();
                        if !custom
                            .iter()
                            .any(|m| m["id"].as_str() == Some(&req.module_id))
                        {
                            custom.push(serde_json::json!({ "id": req.module_id, "label": label }));
                            settings.orpheus_custom_modules =
                                serde_json::to_string(&custom).unwrap_or_else(|_| "[]".into());
                            settings::save_settings(&settings, &self.user_data)
                                .await
                                .ok();
                        }
                    }
                }
                ipc_contract::InstallOrpheusModuleResponse {
                    success: true,
                    error: None,
                }
            }
            Err(e) => ipc_contract::InstallOrpheusModuleResponse {
                success: false,
                error: Some(e.to_string()),
            },
        }
    }

    pub async fn get_dependency_versions(&self) -> ipc_contract::GetDependencyVersionsResponse {
        let mut versions = std::collections::HashMap::new();

        if let Some(path) = venv_manager::find_ffmpeg() {
            if let Some(v) = binary_version_at(&path) {
                versions.insert("ffmpeg".to_string(), v);
            }
        }

        if let Ok(v) = venv_manager::find_system_python().await {
            versions.insert("python".to_string(), v);
        }

        let pip_deps = [("ytdlp", "yt-dlp"), ("apple", "gamdl")];
        let mut venv_versions: std::collections::HashMap<&str, String> =
            std::collections::HashMap::new();
        if venv_manager::is_venv_ready() {
            let py = venv_manager::get_venv_python();
            let version_re = regex::Regex::new(r"(?m)^Version:\s+(.+)$").ok();
            for (_, pkg) in pip_deps {
                let mut c = tokio::process::Command::new(&py);
                c.args(["-m", "pip", "show", pkg]);
                c.envs(venv_manager::python_env());
                subprocess::apply_no_window(&mut c);
                if let Ok(output) = c.output().await {
                    let text = String::from_utf8_lossy(&output.stdout);
                    if let Some(m) = version_re
                        .as_ref()
                        .and_then(|re| re.captures(&text))
                        .and_then(|c| c.get(1))
                    {
                        venv_versions.insert(pkg, m.as_str().trim().to_string());
                    }
                }
            }
        }
        for (dep_id, pkg) in pip_deps {
            let found = venv_versions
                .get(pkg)
                .cloned()
                .or_else(|| system_binary_version(pkg));
            if let Some(v) = found {
                versions.insert(pkg.to_string(), v.clone());
                versions.insert(dep_id.to_string(), v);
            }
        }

        for (dep_id, binary) in [
            ("aria2c", "aria2c"),
            ("nm3u8dlre", "N_m3u8DL-RE"),
            ("deno", "deno"),
        ] {
            let candidates: &[&str] = if dep_id == "deno" {
                &["deno", "bun", "node"]
            } else {
                &[binary]
            };
            for name in candidates {
                let Some(path) = venv_manager::find_managed_or_path(name) else {
                    continue;
                };
                if let Some(v) = binary_version_at(&path) {
                    versions.insert(dep_id.to_string(), v);
                    break;
                }
            }
        }

        ipc_contract::GetDependencyVersionsResponse { versions }
    }
}

/// Wraps install-progress emission so repeated `(percent, message)` pairs are dropped.
///
/// `download_to_file` invokes its progress callback once per streamed chunk, which is
/// thousands of times for a single installer download, and each call becomes an IPC event
/// and a re-render of the dependency row. Every installer derives its message from the
/// percent, so dropping repeats collapses that to roughly one event per percent without
/// losing any step the user can actually see.
fn install_progress_emitter(
    emitter: Arc<dyn EventEmitter>,
    dependency: String,
) -> impl Fn(u8, &str) + Send {
    let last_sent: std::sync::Mutex<Option<(u8, String)>> = std::sync::Mutex::new(None);

    move |pct: u8, msg: &str| {
        {
            let mut last = last_sent.lock().unwrap_or_else(|e| e.into_inner());
            // The terminal event always goes out; a stalled percent must not swallow it.
            if pct < 100 && last.as_ref().is_some_and(|(p, m)| *p == pct && m == msg) {
                return;
            }
            *last = Some((pct, msg.to_string()));
        }
        emitter.emit_install_progress(&ipc_contract::InstallationProgressEvent {
            dependency: dependency.clone(),
            percent: pct,
            status: msg.to_string(),
        });
    }
}

fn extract_version_token(text: &str) -> Option<String> {
    static RE: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
    let re = RE
        .get_or_init(|| regex::Regex::new(r"\d+(?:\.\d+)+(?:-[0-9A-Za-z.]{1,12})?").ok())
        .as_ref()?;
    let line = text.lines().find(|l| !l.trim().is_empty())?;
    re.find(line).map(|m| m.as_str().to_string())
}

fn system_binary_version(name: &str) -> Option<String> {
    binary_version_at(std::path::Path::new(name))
}

/// A Python dependency installed into the managed venv with pip. One row drives
/// both `install_dep` (which packages, which label) and `check_deps` (which
/// status key, how presence is detected).
struct PipDep {
    /// Dependency ids `install_dep` accepts for this row.
    aliases: &'static [&'static str],
    /// Key `check_deps` reports this dependency under.
    status_key: &'static str,
    label: &'static str,
    packages: &'static [&'static str],
    /// Every one of these must appear in `pip list` to count as installed.
    installed_when: &'static [&'static str],
    /// A binary of this name on PATH also satisfies the dependency.
    path_binary: &'static str,
    /// Whether `install_dep` short-circuits when `path_binary` is already on PATH.
    skip_install_if_on_path: bool,
}

const PIP_DEPS: &[PipDep] = &[
    PipDep {
        aliases: &["yt_dlp", "ytdlp"],
        status_key: "ytdlp",
        label: "yt-dlp",
        packages: &["yt-dlp", "isodate", "certifi"],
        installed_when: &["yt-dlp"],
        path_binary: "yt-dlp",
        skip_install_if_on_path: true,
    },
    PipDep {
        aliases: &["apple", "gamdl"],
        status_key: "apple",
        label: "gamdl",
        packages: &["gamdl", "certifi"],
        installed_when: &["gamdl"],
        path_binary: "gamdl",
        skip_install_if_on_path: false,
    },
];

/// `pip list` for the managed venv, or an empty string when there is no venv or
/// pip fails. Shared by `check_deps` and `install_dep` so "is it in the venv?" is
/// asked exactly one way.
async fn venv_pip_list() -> String {
    if !venv_manager::is_venv_ready() {
        return String::new();
    }
    let mut cmd = tokio::process::Command::new(venv_manager::get_venv_python());
    cmd.args(["-m", "pip", "list"]);
    cmd.envs(venv_manager::python_env());
    subprocess::apply_no_window(&mut cmd);
    cmd.output()
        .await
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default()
}

/// PEP 503 name normalisation, so `yt_dlp`, `YT-DLP` and `yt-dlp` compare equal —
/// a distribution's metadata and pip's own output do not agree on the separator.
fn normalize_pkg(name: &str) -> String {
    name.trim()
        .chars()
        .map(|c| match c {
            '_' | '.' => '-',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

/// Whether `pip list` — a two-column table, package then version — lists `pkg`.
///
/// Matching the first column exactly rather than searching the blob: `yt-dlp` is a
/// substring of the entirely real `yt-dlp-get-pot`, so a machine with only the
/// plugin installed reported yt-dlp itself as present. (`pip list` also prints a
/// `Package`/`------` header; no distribution is named either, so it costs nothing
/// to leave in.)
fn pip_list_has(pip_list: &str, pkg: &str) -> bool {
    let want = normalize_pkg(pkg);
    pip_list
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .any(|name| normalize_pkg(name) == want)
}

/// Whether every distribution `dep` needs is in the managed venv. The pure half of
/// the presence test — unit-testable without a venv, and the only half the
/// installer may use.
fn pip_list_satisfies(dep: &PipDep, pip_list: &str) -> bool {
    dep.installed_when.iter().all(|p| pip_list_has(pip_list, p))
}

/// What `check_deps` reports: in the venv, or a working copy on `$PATH`.
fn pip_dep_present(dep: &PipDep, pip_list: &str) -> bool {
    pip_list_satisfies(dep, pip_list) || which_binary(dep.path_binary)
}

/// The venv half of the presence test, for callers with no `pip list` in hand.
async fn venv_has_pip_dep(dep: &PipDep) -> bool {
    pip_list_satisfies(dep, &venv_pip_list().await)
}

/// Whether a *working* `name` is on `$PATH`. The exit status matters: `status()`
/// alone only proves the file spawned, so a broken install that cannot answer
/// `--version` counted as present and suppressed the install that would fix it.
fn which_binary(name: &str) -> bool {
    let mut cmd = std::process::Command::new(name);
    cmd.arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    subprocess::apply_no_window_std(&mut cmd);
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

fn binary_version_at(path: &std::path::Path) -> Option<String> {
    for flag in ["--version", "-version"] {
        let mut cmd = std::process::Command::new(path);
        cmd.arg(flag);
        subprocess::apply_no_window_std(&mut cmd);
        let Ok(output) = cmd.output() else {
            return None;
        };
        if !output.status.success() {
            continue;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        for text in [stdout.as_ref(), stderr.as_ref()] {
            if let Some(v) = extract_version_token(text) {
                return Some(v);
            }
        }
        if let Some(line) = stdout.lines().find(|l| !l.trim().is_empty()) {
            return Some(line.trim().to_string());
        }
    }
    None
}

#[cfg(test)]
mod version_probe_tests {
    use super::extract_version_token;

    #[test]
    fn extracts_the_version_from_real_banners() {
        let cases = [
            (
                "deno 2.9.5 (stable, release, x86_64-unknown-linux-gnu)",
                "2.9.5",
            ),
            (
                "aria2 version 1.37.0\nCopyright (C) 2006 Tatsuhiro Tsujikawa",
                "1.37.0",
            ),
            (
                "ffmpeg version n9.0 Copyright (c) 2000-2026 the FFmpeg developers",
                "9.0",
            ),
            ("gamdl, version 2.5.1", "2.5.1"),
            ("2026.07.04", "2026.07.04"),
            ("N_m3u8DL-RE 0.6.0-beta", "0.6.0-beta"),
        ];
        for (banner, want) in cases {
            assert_eq!(
                extract_version_token(banner).as_deref(),
                Some(want),
                "banner: {banner}"
            );
        }
    }

    #[test]
    fn drops_the_build_hash_so_the_ui_chip_stays_short() {
        assert_eq!(
            extract_version_token("0.2.1+e9b6c9f3c31d648cb259c700e5c519102a5bb9cc").as_deref(),
            Some("0.2.1"),
        );
    }

    #[test]
    fn no_version_like_token_yields_none() {
        assert_eq!(extract_version_token("command not found"), None);
        assert_eq!(extract_version_token(""), None);
    }
}

#[cfg(test)]
mod dep_probe_tests {
    use super::{pip_list_has, pip_list_satisfies, PIP_DEPS};

    const PIP_LIST: &str = "\
Package            Version
------------------ -----------
certifi            2026.7.22
gamdl              2.5.1
yt-dlp             2026.8.19
";

    #[test]
    fn matches_a_package_by_exact_name() {
        assert!(pip_list_has(PIP_LIST, "yt-dlp"));
        assert!(pip_list_has(PIP_LIST, "gamdl"));
        assert!(!pip_list_has(PIP_LIST, "streamrip"));
    }

    /// The loose `contains` this replaced reported yt-dlp as installed here.
    #[test]
    fn a_plugin_does_not_pass_for_the_package_it_extends() {
        let list = "Package        Version\n-------------- -------\nyt-dlp-get-pot 0.3.0\n";
        assert!(!pip_list_has(list, "yt-dlp"));
    }

    #[test]
    fn names_compare_pep503_normalised() {
        let list = "Package Version\n------- -------\nyt_dlp  2026.8.19\n";
        assert!(pip_list_has(list, "yt-dlp"));
    }

    /// Drift guard between `installed_when` and the matcher: every row must be
    /// satisfied by exactly its own names, and by nothing less.
    #[test]
    fn every_pip_dep_needs_all_of_its_names_and_no_more() {
        for dep in PIP_DEPS {
            let full: String = dep
                .installed_when
                .iter()
                .map(|n| format!("{n} 1.0.0\n"))
                .collect();
            assert!(pip_list_satisfies(dep, &full), "{}", dep.status_key);

            for missing in dep.installed_when {
                let partial: String = dep
                    .installed_when
                    .iter()
                    .filter(|n| n != &missing)
                    .map(|n| format!("{n} 1.0.0\n"))
                    .collect();
                assert!(
                    !pip_list_satisfies(dep, &partial),
                    "{} passed without {}",
                    dep.status_key,
                    missing
                );
            }
        }
    }
}
