mod activity;
mod openai;
#[cfg(test)]
#[path = "hosted_quote_tests.rs"]
mod quote_tests;
use crate::accounts::{self, Accounts, Credentials};
use crate::application::portfolio::MarketServices;
use crate::composition::MarketRuntime;
use crate::db::{self, Database};
use crate::http::context::BackupContext;
use crate::http::{api_router, policy, RequestContext, RequestContextParts};
use crate::{AppError as E, AppResult as R};
use axum::extract::{DefaultBodyLimit, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};
use tower_http::{compression::CompressionLayer, cors::CorsLayer, trace::TraceLayer};
const REQUEST_SLOTS: usize = 16;
const IDLE_TENANT_CONNECTIONS: usize = 8;
const AUTH_SLOTS: usize = 2;
const READ_CACHE_TTL: Duration = Duration::from_secs(10);
sdto! { struct ServerInfo { mode: &'static str, database: &'static str, protocol: u32, codex_bridge: u32, analysis_timeout_seconds: u64, codex_max_attempts: usize, public_dividend_data: u32 } }
type ReadCacheKey = (String, String, String);
st! { struct ReadCacheEntry { revision: String, body: axum::body::Bytes, cached_at: Instant } }
fn stamp_headers(resp: &mut Response, rev: &str, etag: Option<&str>) -> R<()> {
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(tag) = etag.and_then(|t| t.parse().ok()) {
        resp.headers_mut().insert(header::ETAG, tag);
    }
    resp.headers_mut().insert(
        "x-data-revision",
        rev.parse()
            .map_err(|_| E::Validation("数据版本无效".into()))?,
    );
    Ok(())
}
st! { struct HostedState { tenant_connections: Arc<crate::storage::ConnectionPool>, model_services: Arc<crate::application::model_settings::ModelServices>, accounts: Arc<Accounts>, openai: Option<crate::openai_login::OpenAiLogin>, slots: tokio::sync::Semaphore, auth_slots: tokio::sync::Semaphore, read_cache: RwLock<HashMap<ReadCacheKey, ReadCacheEntry>>, market: Arc<MarketServices>, public_prices: Arc<crate::application::public_prices::PublicPriceService>, watch_provider: Arc<dyn crate::ports::market::SecurityMarketProvider>, watch_catalog: Arc<crate::application::watch_catalog::WatchCatalogService>, dividend_calendar: Arc<crate::application::dividend_calendar::DividendCalendarService>, dividend_plans: Arc<crate::application::dividend_plans::PublicDividendPlanService>, announcements: Arc<crate::application::announcements::PublicAnnouncementService>, analysis_executor: Arc<dyn crate::ports::analysis::AnalysisExecutor> } }
pub async fn serve<F: Future<Output = ()> + Send + 'static>(
    url: String,
    address: SocketAddr,
    web_dir: Option<PathBuf>,
    shutdown: F,
) -> R<()> {
    crate::secrets::validate_master_key()?;
    let mut mr = MarketRuntime::new(&url)?;
    let state = Arc::new(HostedState {
        tenant_connections: Arc::new(crate::storage::ConnectionPool::new(
            url.clone(),
            IDLE_TENANT_CONNECTIONS,
        )),
        model_services: crate::composition::model_services_from_env()?,
        accounts: Arc::new(Accounts::open(url)?),
        openai: crate::openai_login::OpenAiLogin::from_env()?,
        slots: tokio::sync::Semaphore::new(REQUEST_SLOTS),
        auth_slots: tokio::sync::Semaphore::new(AUTH_SLOTS),
        read_cache: RwLock::new(HashMap::new()),
        market: mr.services.clone(),
        public_prices: mr.public_prices.clone(),
        watch_provider: mr.watch_provider.clone(),
        watch_catalog: mr.watch_catalog.clone(),
        dividend_calendar: mr.dividend_calendar.clone(),
        dividend_plans: mr.dividend_plans.clone(),
        announcements: mr.announcements.clone(),
        analysis_executor: Arc::new(crate::agent::AgentExecutor),
    });
    mr.start_account_tasks(state.accounts.clone(), state.tenant_connections.clone());
    mr.start_daily_review_task(
        state.accounts.clone(),
        state.tenant_connections.clone(),
        state.model_services.clone(),
        state.analysis_executor.clone(),
    );
    let app = build_app(state, web_dir)?;
    let listener = tokio::net::TcpListener::bind(address).await?;
    tracing::info!(%address,"hosted service started");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await?;
    drop(mr);
    Ok(())
}

fn build_app(state: Arc<HostedState>, web_dir: Option<PathBuf>) -> R<Router> {
    let private = api_router()
        .route("/api/sync/version", get(version))
        .route("/api/data/export", get(export))
        .route("/api/data/import", post(import))
        .route_layer(middleware::from_fn_with_state(state.clone(), authenticate));
    let public = Router::new()
        .route("/api/auth/openai/config", get(openai::config))
        .route("/api/auth/openai/start", post(openai::start))
        .route("/api/auth/openai/callback", get(openai::callback))
        .route("/api/auth/openai/complete", post(openai::finish))
        .route("/api/auth/login", post(login))
        .route("/api/auth/register", post(register))
        .route("/api/auth/logout", post(logout))
        .route("/api/activity", post(activity::record))
        .route("/api/dashboard", get(activity::dashboard))
        .route("/api/server", get(server_info))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(state);
    let mut app = private
        .merge(public)
        .merge(crate::http::codex_bridge::worker_router())
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .layer(cors_layer()?)
        .layer(middleware::map_response(|mut r: Response| async move {
            r.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            r
        }))
        .layer(TraceLayer::new_for_http().make_span_with(
            |r: &Request| tracing::info_span!("http", method=%r.method(), path=%r.uri().path()),
        ));
    if let Some(dir) = web_dir {
        app = app.merge(web_router(&dir));
    }
    Ok(app.layer(CompressionLayer::new().gzip(true)))
}
async fn server_info() -> Json<ServerInfo> {
    Json(ServerInfo {
        mode: "hosted",
        database: "postgresql",
        protocol: 1,
        codex_bridge: 1,
        public_dividend_data: 1,
        analysis_timeout_seconds: crate::models::inference::ANALYSIS_TIMEOUT.as_secs(),
        codex_max_attempts: crate::models::inference::CODEX_MAX_ATTEMPTS,
    })
}
fn web_router(dir: &std::path::Path) -> Router {
    let index = || tower_http::services::ServeFile::new(dir.join("index.html"));
    let assets = Router::new()
        .nest_service(
            "/assets",
            tower_http::services::ServeDir::new(dir.join("assets")),
        )
        .layer(middleware::map_response(
            |mut r: axum::http::Response<_>| async move {
                let ok = r.status().is_success() || r.status() == StatusCode::NOT_MODIFIED;
                r.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(if ok {
                        "public, max-age=31536000, immutable"
                    } else {
                        "no-store"
                    }),
                );
                r
            },
        ));
    Router::new()
        .route_service("/dashboard", index())
        .route_service("/dashboard/", index())
        .fallback_service(tower_http::services::ServeDir::new(dir))
        .layer(middleware::map_response(
            |mut r: axum::http::Response<_>| async move {
                r.headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
                r
            },
        ))
        .merge(assets)
}
pub fn cors_layer() -> R<CorsLayer> {
    let mut origins = vec![
        "http://localhost:1420".into(),
        "http://127.0.0.1:1420".into(),
    ];
    if let Ok(extra) = std::env::var("MARIO_ALLOWED_ORIGINS") {
        origins.extend(
            extra
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        );
    }
    let origins = origins
        .iter()
        .map(|s| {
            s.parse()
                .map_err(|_| E::Validation("MARIO_ALLOWED_ORIGINS 无效".into()))
        })
        .collect::<R<Vec<HeaderValue>>>()?;
    Ok(CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::IF_MATCH,
            header::IF_NONE_MATCH,
        ])
        .expose_headers([
            "x-data-revision".parse::<header::HeaderName>().unwrap(),
            header::ETAG,
        ]))
}
fn bearer(headers: &HeaderMap) -> R<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|s| s.len() <= 256)
        .ok_or_else(|| E::Auth("请登录".into()))
}
fn is_cacheable_read(method: &Method, path: &str, has_query: bool) -> bool {
    *method == Method::GET
        && (matches!(path, "/api/daily-assets" | "/api/daily-review/feed")
            || (!has_query
                && matches!(
                    path,
                    "/api/snapshot"
                        | "/api/investment-methodology"
                        | "/api/fx-settings"
                        | "/api/research-evidence"
                        | "/api/watch"
                        | "/api/analyses"
                        | "/api/analysis-settings"
                        | "/api/memory"
                        | "/api/daily-review/settings"
                        | "/api/daily-review/runs"
                        | "/api/portfolio/allocation"
                )))
}
async fn authenticate(
    State(host): State<Arc<HostedState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let result = async {
        let _permit = host.slots.try_acquire().map_err(|_| E::Busy("服务繁忙，请稍后重试".into()))?;
        let (user, is_superuser) = host.accounts.authenticate_with_role(bearer(request.headers())?)?;
        let state = Arc::new(RequestContext::from(RequestContextParts {
            model_services: host.model_services.clone(), is_superuser, user_id: user.clone(),
            watch_provider: host.watch_provider.clone(), watch_catalog: host.watch_catalog.clone(),
            dividend_calendar: host.dividend_calendar.clone(), dividend_plans: host.dividend_plans.clone(),
            announcements: host.announcements.clone(), db: Database::pooled(&host.tenant_connections, &user)?,
            market: host.market.clone(), analysis_executor: host.analysis_executor.clone(),
        }));
        let (db, is_read_only, path) = (state.as_ref(), *request.method() == Method::GET, request.uri().path());
        let path_for_cache = request.uri().path_and_query().map_or(path, |pq| pq.as_str()).to_owned();
        let cacheable = is_cacheable_read(request.method(), path, request.uri().query().is_some());
        let pre_rev = is_read_only.then(|| db.revision()).transpose()?;
        if let Some(ref rev) = pre_rev.as_ref().filter(|_| cacheable) {
            let etag = format!("W/\"{rev}\"");
            if request.headers().get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(etag.as_str()) {
                let mut r = StatusCode::NOT_MODIFIED.into_response();
                stamp_headers(&mut r, rev, Some(&etag))?;
                return Ok(r);
            }
            let key = (user.clone(), path_for_cache.clone(), crate::models::market::today());
            if let Some(body) = host.read_cache.read().unwrap_or_else(PoisonError::into_inner).get(&key)
                .filter(|e| e.revision == **rev && e.cached_at.elapsed() < READ_CACHE_TTL).map(|e| e.body.clone())
            {
                let mut r = ([(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))], body).into_response();
                stamp_headers(&mut r, rev, Some(&etag))?;
                return Ok(r);
            }
        }
        let _lock = (!is_read_only).then(|| db.lock_account()).transpose()?;
        if policy::requires_revision(request.method(), path) {
            let revision = db.revision()?;
            if request.headers().get(header::IF_MATCH).and_then(|v| v.to_str().ok()) != Some(revision.as_str()) {
                let path = path.to_owned();
                let replayable = path.starts_with("/api/holding-trades") || path.starts_with("/api/corporate-actions/")
                    || (path.starts_with("/api/holdings/") && ((*request.method() == Method::DELETE && !path[14..].contains('/'))
                        || path.ends_with("/amount") || path.ends_with("/option-price") || path.ends_with("/trade-repair") || path.ends_with("/corporate-actions")));
                if replayable {
                    let method = request.method().as_str().to_owned();
                    let bytes = axum::body::to_bytes(request.into_body(), 1024 * 1024).await.map_err(|_| E::Validation("操作请求过大".into()))?;
                    if let Some(snapshot) = serde_json::from_slice(&bytes).ok().and_then(|i| db.replay_financial_request(&method, &path, &i).transpose()).transpose()? {
                        let mut r = Json(snapshot).into_response();
                        stamp_headers(&mut r, &revision, None)?;
                        return Ok(r);
                    }
                }
                return Ok::<_, E>((StatusCode::CONFLICT, Json(serde_json::json!({"error":"资料已变化，请刷新核对后再保存；当前输入不会自动提交。","revision":revision}))).into_response());
            }
        }
        request.extensions_mut().insert(state.clone());
        let mut response = next.run(request).await;
        let revision = match pre_rev { Some(rev) if !db.is_dirty() => rev, _ => db.revision()? };
        let mut etag = None;
        if cacheable && response.status() == StatusCode::OK {
            let (parts, body) = response.into_parts();
            if let Ok(bytes) = axum::body::to_bytes(body, 16 * 1024 * 1024).await {
                let mut cache = host.read_cache.write().unwrap_or_else(PoisonError::into_inner);
                if cache.len() >= 128 { cache.clear(); }
                cache.insert((user.clone(), path_for_cache, crate::models::market::today()), ReadCacheEntry { revision: revision.clone(), body: bytes.clone(), cached_at: Instant::now() });
                response = Response::from_parts(parts, axum::body::Body::from(bytes));
            } else { response = StatusCode::INTERNAL_SERVER_ERROR.into_response(); }
            etag = Some(format!("W/\"{revision}\""));
        } else if !is_read_only {
            host.read_cache.write().unwrap_or_else(PoisonError::into_inner).retain(|(uid, _, _), _| uid != &user);
        }
        stamp_headers(&mut response, &revision, etag.as_deref())?;
        Ok(response)
    }.await;
    let response = result.unwrap_or_else(IntoResponse::into_response);
    tracing::debug!(target: "mario::timing", stage = "http", elapsed_us = started.elapsed().as_micros() as u64, status = response.status().as_u16());
    response
}
dto! { #[derive(Default)] #[serde(default, deny_unknown_fields)] struct ImportOptions { replace: bool } }
handlers! {
    login(State(s): State<Arc<HostedState>>, Json(i): Json<Credentials>) -> accounts::Session => account_action(s, i, false).await?;
    register(State(s): State<Arc<HostedState>>, Json(i): Json<Credentials>) -> accounts::Session => account_action(s, i, true).await?;
    logout(State(s): State<Arc<HostedState>>, h: HeaderMap) -> serde_json::Value => { s.accounts.logout(bearer(&h)?)?; serde_json::json!({"ok":true}) };
    version(s: BackupContext) -> serde_json::Value => serde_json::json!({"revision": s.revision()?});
    export(s: BackupContext) -> db::SyncDataset => s.export()?;
    import(s: BackupContext, Query(o): Query<ImportOptions>, Json(d): Json<serde_json::Value>) -> serde_json::Value => {
        reject!(!o.replace && !s.is_empty_for_import()?, Conflict, "仅允许向空账户导入数据");
        s.import(&d)?;
        serde_json::json!({"ok":true})
    };
}
async fn account_action(
    state: Arc<HostedState>,
    input: Credentials,
    register: bool,
) -> R<accounts::Session> {
    let _permit = state
        .auth_slots
        .try_acquire()
        .map_err(|_| E::RateLimit("登录请求过多，请稍后重试".into()))?;
    let accounts = state.accounts.clone();
    let result = tokio::task::spawn_blocking(move || {
        if register {
            accounts.register(&input)
        } else {
            accounts.login(&input)
        }
    })
    .await
    .map_err(|_| E::Auth("登录服务不可用".into()))??;
    let (pool, uid) = (state.tenant_connections.clone(), result.user_id.clone());
    tokio::task::spawn_blocking(move || {
        let _ = Database::pooled(&pool, &uid);
    });
    Ok(result)
}
#[cfg(test)]
mod web_tests {
    #[tokio::test]
    async fn fingerprinted_assets_are_immutable_and_entry_pages_revalidate() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        std::fs::write(dir.path().join("index.html"), "<html></html>").unwrap();
        std::fs::write(dir.path().join("assets/index-abc.js"), "export {}").unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = super::web_router(dir.path());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let client = reqwest::Client::new();
        for (path, expected) in [
            (
                "/assets/index-abc.js",
                (200, "public, max-age=31536000, immutable"),
            ),
            ("/assets/index-old.js", (404, "no-store")),
            ("/", (200, "no-cache")),
            ("/dashboard", (200, "no-cache")),
        ] {
            let r = client.get(format!("{base}{path}")).send().await.unwrap();
            assert_eq!(
                (
                    r.status().as_u16(),
                    r.headers()["cache-control"].to_str().unwrap()
                ),
                expected
            );
        }
    }

    #[tokio::test]
    async fn compressed_json_responses_preserve_no_store_and_data_revision() {
        use super::*;
        use crate::application::portfolio::MarketServices;
        use std::sync::Arc;

        struct StubProvider;
        #[async_trait::async_trait]
        impl crate::ports::market::FxRateProvider for StubProvider {
            async fn quote(
                &self,
                _: &crate::models::market::quotes::FxRateQuery,
            ) -> R<crate::models::market::quotes::FxRateQuote> {
                Err(E::MarketData("stub".into()))
            }
        }
        #[async_trait::async_trait]
        impl crate::ports::market::SecurityPriceProvider for StubProvider {
            async fn quote(
                &self,
                _: &crate::models::market::quotes::SecurityPriceQuery,
            ) -> R<crate::models::market::quotes::SecurityPriceQuote> {
                Err(E::MarketData("stub".into()))
            }
        }
        #[async_trait::async_trait]
        impl crate::ports::market::SecurityMarketProvider for StubProvider {
            async fn dividends(
                &self,
                _: &str,
                _: chrono::NaiveDate,
            ) -> R<crate::models::market::dividends::DividendHistory> {
                Err(E::MarketData("stub".into()))
            }
        }

        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        std::fs::write(
            dir.path().join("index.html"),
            "<html><body>mario</body></html>",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("assets/index-abc.js"),
            "export const data = 'mario-bundle-payload-'.repeat(40);\n".repeat(10),
        )
        .unwrap();

        crate::secrets::use_test_master_key();
        let url = std::env::var("MARIO_TEST_DATABASE_URL").unwrap();
        let accounts = Arc::new(Accounts::open(url).unwrap());
        let session = accounts
            .register(&Credentials {
                email: format!("gzip-{}@example.test", uuid::Uuid::new_v4()),
                password: "long-password-1234".into(),
            })
            .unwrap();
        let provider = Arc::new(StubProvider);
        let (calendar, plans) = crate::application::dividend_calendar::tests::fixture_services();
        let state = Arc::new(HostedState {
            tenant_connections: Arc::new(crate::storage::ConnectionPool::new(
                accounts.url.clone(),
                4,
            )),
            model_services: crate::composition::model_services(),
            accounts,
            openai: None,
            slots: tokio::sync::Semaphore::new(REQUEST_SLOTS),
            auth_slots: tokio::sync::Semaphore::new(AUTH_SLOTS),
            read_cache: RwLock::new(HashMap::new()),
            market: Arc::new(MarketServices::new(provider.clone(), provider.clone())),
            public_prices: Arc::new(crate::application::public_prices::PublicPriceService::new(
                Arc::new(crate::db::PublicPrices::test()),
                Arc::new(crate::market_data::PublicMarketSource::new().unwrap()),
            )),
            watch_provider: provider,
            watch_catalog: crate::application::watch_catalog::tests::fixture_service(),
            dividend_calendar: calendar,
            dividend_plans: plans,
            announcements: crate::application::announcements::tests::fixture_service(),
            analysis_executor: Arc::new(crate::agent::AgentExecutor),
        });
        let app = build_app(state, Some(dir.path().to_path_buf())).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let raw_client = reqwest::Client::builder().no_gzip().build().unwrap();
        let gzip_res = raw_client
            .get(format!("{base}/api/watch/catalog"))
            .bearer_auth(&session.token)
            .header(header::ACCEPT_ENCODING, "gzip")
            .send()
            .await
            .unwrap();
        assert_eq!(gzip_res.status(), StatusCode::OK);
        assert_eq!(
            gzip_res
                .headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|v| v.to_str().ok()),
            Some("gzip")
        );
        assert_eq!(
            gzip_res
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        assert!(gzip_res.headers().get("x-data-revision").is_some());
        let compressed_bytes = gzip_res.bytes().await.unwrap();
        assert!(compressed_bytes.starts_with(&[0x1f, 0x8b]));

        // Plain request returns full uncompressed JSON; gzip shrinks the large catalog substantially.
        let plain_res = raw_client
            .get(format!("{base}/api/watch/catalog"))
            .bearer_auth(&session.token)
            .header(header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .unwrap();
        assert_eq!(plain_res.status(), StatusCode::OK);
        assert!(plain_res.headers().get(header::CONTENT_ENCODING).is_none());
        let plain_bytes = plain_res.bytes().await.unwrap();
        assert!(
            compressed_bytes.len() * 3 < plain_bytes.len(),
            "expected gzip to compress catalog by >66%: {} vs {}",
            compressed_bytes.len(),
            plain_bytes.len()
        );

        // Auto-decompressing client parses valid JSON transparently.
        let auto_client = reqwest::Client::new();
        let decoded: serde_json::Value = auto_client
            .get(format!("{base}/api/watch/catalog"))
            .bearer_auth(&session.token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(decoded["catalog"]["industries"].is_array());
        assert!(decoded["rows"].is_array());

        // Static fingerprinted assets are also gzip-compressed while keeping immutable caching.
        let asset_res = raw_client
            .get(format!("{base}/assets/index-abc.js"))
            .header(header::ACCEPT_ENCODING, "gzip")
            .send()
            .await
            .unwrap();
        assert_eq!(asset_res.status(), StatusCode::OK);
        assert_eq!(
            asset_res
                .headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|v| v.to_str().ok()),
            Some("gzip")
        );
        assert_eq!(
            asset_res
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("public, max-age=31536000, immutable")
        );

        server.abort();
    }
}
