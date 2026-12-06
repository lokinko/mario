mod activity;
mod openai;
#[cfg(test)]
#[path = "hosted_quote_tests.rs"]
mod quote_tests;
use crate::{
    accounts,
    application::portfolio::MarketServices,
    composition::MarketRuntime,
    db::{self, Database},
    http::{api_router, context::BackupContext, policy, RequestContext, RequestContextParts},
    AppError, AppResult,
};
use accounts::{Accounts, Credentials};
use axum::http::StatusCode;
use axum::{
    extract::{Query, Request, State},
    http::{header, HeaderValue, Method},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use std::{future::Future, net::SocketAddr, path::PathBuf, sync::Arc};
use tower_http::{compression::CompressionLayer, cors::CorsLayer, trace::TraceLayer};

/// Concurrent authenticated requests; each holds one PostgreSQL connection (tuned for 2c4g hosts).
const REQUEST_SLOTS: usize = 16;
const IDLE_TENANT_CONNECTIONS: usize = 8;
/// Concurrent password hashing for login and registration.
const AUTH_SLOTS: usize = 2;

/// Public capabilities used by deployment checks to confirm the running build.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerInfo {
    mode: &'static str,
    database: &'static str,
    protocol: u32,
    codex_bridge: u32,
    analysis_timeout_seconds: u64,
    codex_max_attempts: usize,
    public_dividend_data: u32,
}

struct HostedState {
    tenant_connections: Arc<crate::storage::ConnectionPool>,
    model_services: Arc<crate::application::model_settings::ModelServices>,
    accounts: Arc<Accounts>,
    openai: Option<crate::openai_login::OpenAiLogin>,
    slots: tokio::sync::Semaphore,
    auth_slots: tokio::sync::Semaphore,
    market: Arc<MarketServices>,
    public_prices: Arc<crate::application::public_prices::PublicPriceService>,
    watch_provider: Arc<dyn crate::ports::market::SecurityMarketProvider>,
    watch_catalog: Arc<crate::application::watch_catalog::WatchCatalogService>,
    dividend_calendar: Arc<crate::application::dividend_calendar::DividendCalendarService>,
    dividend_plans: Arc<crate::application::dividend_plans::PublicDividendPlanService>,
    announcements: Arc<crate::application::announcements::PublicAnnouncementService>,
    analysis_executor: Arc<dyn crate::ports::analysis::AnalysisExecutor>,
}

pub async fn serve<F>(
    url: String,
    address: SocketAddr,
    web_dir: Option<PathBuf>,
    shutdown: F,
) -> AppResult<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    crate::secrets::validate_master_key()?;
    let mut market_runtime = MarketRuntime::new(&url)?;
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
        market: market_runtime.services.clone(),
        public_prices: market_runtime.public_prices.clone(),
        watch_provider: market_runtime.watch_provider.clone(),
        watch_catalog: market_runtime.watch_catalog.clone(),
        dividend_calendar: market_runtime.dividend_calendar.clone(),
        dividend_plans: market_runtime.dividend_plans.clone(),
        announcements: market_runtime.announcements.clone(),
        analysis_executor: Arc::new(crate::agent::AgentExecutor),
    });
    market_runtime.start_account_tasks(state.accounts.clone(), state.tenant_connections.clone());
    market_runtime.start_daily_review_task(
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
    Ok(())
}

fn build_app(state: Arc<HostedState>, web_dir: Option<std::path::PathBuf>) -> AppResult<Router> {
    let private = api_router()
        .route("/api/sync/version", get(version))
        .route("/api/data/export", get(export))
        .route("/api/data/import", post(import))
        .route_layer(middleware::from_fn_with_state(state.clone(), authenticate));
    let cors = cors_layer()?;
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
        .layer(axum::extract::DefaultBodyLimit::max(16 * 1024))
        .with_state(state);
    let app = private
        .merge(public)
        .merge(crate::http::codex_bridge::worker_router())
        .layer(axum::extract::DefaultBodyLimit::max(64 * 1024 * 1024))
        .layer(cors)
        .layer(middleware::map_response(no_store))
        .layer(
            TraceLayer::new_for_http().make_span_with(|request: &Request| {
                // OAuth callback queries contain one-use authorization codes.
                tracing::info_span!("http", method=%request.method(), path=%request.uri().path())
            }),
        );
    let app = if let Some(dir) = web_dir {
        app.merge(web_router(&dir))
    } else {
        app
    }
    .layer(CompressionLayer::new());
    Ok(app)
}
async fn server_info() -> Json<ServerInfo> {
    Json(ServerInfo {
        mode: "hosted",
        database: "postgresql",
        protocol: 1,
        codex_bridge: 1,
        analysis_timeout_seconds: crate::models::inference::ANALYSIS_TIMEOUT.as_secs(),
        codex_max_attempts: crate::models::inference::CODEX_MAX_ATTEMPTS,
        public_dividend_data: 1,
    })
}
/// Vite fingerprints everything under `assets/`; entry pages must revalidate so a
/// release is picked up immediately.
fn web_router(dir: &std::path::Path) -> Router {
    let index = || tower_http::services::ServeFile::new(dir.join("index.html"));
    let assets = Router::new()
        .nest_service(
            "/assets",
            tower_http::services::ServeDir::new(dir.join("assets")),
        )
        .layer(middleware::map_response(immutable_asset));
    Router::new()
        .route_service("/dashboard", index())
        .route_service("/dashboard/", index())
        .fallback_service(tower_http::services::ServeDir::new(dir))
        .layer(middleware::map_response(revalidate))
        .merge(assets)
}
async fn immutable_asset<B>(mut response: axum::http::Response<B>) -> axum::http::Response<B> {
    let found = response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if found {
            "public, max-age=31536000, immutable"
        } else {
            "no-store"
        }),
    );
    response
}
async fn revalidate<B>(mut response: axum::http::Response<B>) -> axum::http::Response<B> {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}
async fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
pub fn cors_layer() -> AppResult<CorsLayer> {
    let mut origins = vec!["http://localhost:1420", "http://127.0.0.1:1420"]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if let Ok(extra) = std::env::var("MARIO_ALLOWED_ORIGINS") {
        origins.extend(
            extra
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
        );
    }
    let origins = origins
        .iter()
        .map(|s| {
            s.parse::<HeaderValue>()
                .map_err(|_| AppError::Validation("MARIO_ALLOWED_ORIGINS 无效".into()))
        })
        .collect::<AppResult<Vec<_>>>()?;
    Ok(CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::IF_MATCH,
        ])
        .expose_headers(["x-data-revision".parse::<header::HeaderName>().unwrap()]))
}
fn bearer(headers: &axum::http::HeaderMap) -> AppResult<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|s| s.len() <= 256)
        .ok_or_else(|| AppError::Auth("请登录".into()))
}
async fn authenticate(
    State(host): State<Arc<HostedState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let started = std::time::Instant::now();
    let result = async {
        let _permit = host
            .slots
            .try_acquire()
            .map_err(|_| AppError::Busy("服务繁忙，请稍后重试".into()))?;
        let (user, is_superuser) = host
            .accounts
            .authenticate_with_role(bearer(request.headers())?)?;
        let state = Arc::new(RequestContext::from(RequestContextParts {
            model_services: host.model_services.clone(),
            is_superuser,
            user_id: user.clone(),
            watch_provider: host.watch_provider.clone(),
            watch_catalog: host.watch_catalog.clone(),
            dividend_calendar: host.dividend_calendar.clone(),
            dividend_plans: host.dividend_plans.clone(),
            announcements: host.announcements.clone(),
            db: Database::pooled(&host.tenant_connections, &user)?,
            market: host.market.clone(),
            analysis_executor: host.analysis_executor.clone(),
        }));
        let db = state.as_ref();
        let is_read_only = *request.method() == Method::GET;
        let _lock = if is_read_only {
            None
        } else {
            Some(db.lock_account()?)
        };
        let is_write = policy::requires_revision(request.method(), request.uri().path());
        if is_write {
            let revision = db.revision()?;
            let expected = request
                .headers()
                .get(header::IF_MATCH)
                .and_then(|v| v.to_str().ok());
            if expected != Some(revision.as_str()) {
                // Financial writes carry durable, transactionally committed receipts. A lost
                // response must remain recoverable even after the global version advanced.
                let path = request.uri().path().to_owned();
                if path.starts_with("/api/holding-trades")
                    || path.starts_with("/api/corporate-actions/")
                    || (path.starts_with("/api/holdings/")
                        && ((request.method() == axum::http::Method::DELETE
                            && !path[14..].contains('/'))
                            || path.ends_with("/amount")
                            || path.ends_with("/option-price")
                            || path.ends_with("/trade-repair")
                            || path.ends_with("/corporate-actions")))
                {
                    let method = request.method().as_str().to_owned();
                    let bytes = axum::body::to_bytes(request.into_body(), 1024 * 1024)
                        .await
                        .map_err(|_| AppError::Validation("操作请求过大".into()))?;
                    if let Ok(input) = serde_json::from_slice(&bytes) {
                        if let Some(snapshot) =
                            db.replay_financial_request(&method, &path, &input)?
                        {
                            let mut response = Json(snapshot).into_response();
                            response.headers_mut().insert(
                                "x-data-revision",
                                revision
                                    .parse()
                                    .map_err(|_| AppError::Validation("数据版本无效".into()))?,
                            );
                            return Ok(response);
                        }
                    }
                }
                return Ok::<_, AppError>(
                    (
                        StatusCode::CONFLICT,
                        Json(serde_json::json!({
                            "error":"资料已变化，请刷新核对后再保存；当前输入不会自动提交。",
                            "revision":revision
                        })),
                    )
                        .into_response(),
                );
            }
        }
        request.extensions_mut().insert(state.clone());
        let mut response = next.run(request).await;
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        let revision_header = db
            .revision()?
            .parse()
            .map_err(|_| AppError::Validation("数据版本无效".into()))?;
        response
            .headers_mut()
            .insert("x-data-revision", revision_header);
        Ok(response)
    }
    .await;
    let response = result.unwrap_or_else(IntoResponse::into_response);
    tracing::debug!(target: "mario::timing", stage = "http", elapsed_us = started.elapsed().as_micros() as u64, status = response.status().as_u16());
    response
}
async fn login(
    State(state): State<Arc<HostedState>>,
    Json(input): Json<Credentials>,
) -> AppResult<Json<accounts::Session>> {
    account_action(state, input, false).await
}
async fn register(
    State(state): State<Arc<HostedState>>,
    Json(input): Json<Credentials>,
) -> AppResult<Json<accounts::Session>> {
    account_action(state, input, true).await
}
async fn account_action(
    state: Arc<HostedState>,
    input: Credentials,
    register: bool,
) -> AppResult<Json<accounts::Session>> {
    let _permit = state
        .auth_slots
        .try_acquire()
        .map_err(|_| AppError::RateLimit("登录请求过多，请稍后重试".into()))?;
    let accounts = state.accounts.clone();
    let result = tokio::task::spawn_blocking(move || {
        if register {
            accounts.register(&input)
        } else {
            accounts.login(&input)
        }
    })
    .await
    .map_err(|_| AppError::Auth("登录服务不可用".into()))??;
    // Warm one tenant connection (and schema migration marker) in the background so
    // the immediate post-login bootstrap requests reuse a ready pooled connection.
    let pool = state.tenant_connections.clone();
    let user_id = result.user_id.clone();
    tokio::task::spawn_blocking(move || {
        let _ = Database::pooled(&pool, &user_id);
    });
    Ok(Json(result))
}
async fn logout(
    State(state): State<Arc<HostedState>>,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    state.accounts.logout(bearer(&headers)?)?;
    Ok(Json(serde_json::json!({"ok":true})))
}
async fn version(state: BackupContext) -> AppResult<Json<serde_json::Value>> {
    Ok(Json(serde_json::json!({"revision":state.revision()?})))
}
async fn export(state: BackupContext) -> AppResult<Json<db::SyncDataset>> {
    Ok(Json(state.export()?))
}
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ImportOptions {
    replace: bool,
}
async fn import(
    state: BackupContext,
    Query(options): Query<ImportOptions>,
    Json(data): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    if !options.replace && !state.is_empty_for_import()? {
        return Err(AppError::Conflict("仅允许向空账户导入数据".into()));
    }
    state.import(&data)?;
    Ok(Json(serde_json::json!({"ok":true})))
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
        let cache = |path: &'static str| {
            let request = client.get(format!("{base}{path}"));
            async move {
                let response = request.send().await.unwrap();
                let header = response.headers()["cache-control"]
                    .to_str()
                    .unwrap()
                    .to_owned();
                (response.status().as_u16(), header)
            }
        };
        assert_eq!(
            cache("/assets/index-abc.js").await,
            (200, "public, max-age=31536000, immutable".into())
        );
        assert_eq!(
            cache("/assets/index-old.js").await,
            (404, "no-store".into())
        );
        assert_eq!(cache("/").await, (200, "no-cache".into()));
        assert_eq!(cache("/dashboard").await, (200, "no-cache".into()));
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
            ) -> AppResult<crate::models::market::quotes::FxRateQuote> {
                Err(AppError::MarketData("stub".into()))
            }
        }
        #[async_trait::async_trait]
        impl crate::ports::market::SecurityPriceProvider for StubProvider {
            async fn quote(
                &self,
                _: &crate::models::market::quotes::SecurityPriceQuery,
            ) -> AppResult<crate::models::market::quotes::SecurityPriceQuote> {
                Err(AppError::MarketData("stub".into()))
            }
        }
        #[async_trait::async_trait]
        impl crate::ports::market::SecurityMarketProvider for StubProvider {
            async fn dividends(
                &self,
                _: &str,
                _: chrono::NaiveDate,
            ) -> AppResult<crate::models::market::dividends::DividendHistory> {
                Err(AppError::MarketData("stub".into()))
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
