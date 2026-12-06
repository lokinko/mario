use super::{authenticate, HostedState, AUTH_SLOTS, REQUEST_SLOTS};
use crate::{accounts, application, http::api_router, models::market as mm, ports::market as mp};
use crate::{AppError, AppResult};
use axum::{http::StatusCode, middleware};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::{oneshot, Notify};
st! { struct Prices { entered: Notify, gate: tokio::sync::Mutex<Option<oneshot::Receiver<()>>>, calls: AtomicUsize } }
#[async_trait::async_trait]
impl mp::SecurityPriceProvider for Prices {
    async fn quote(
        &self,
        q: &mm::quotes::SecurityPriceQuery,
    ) -> AppResult<mm::quotes::SecurityPriceQuote> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(gate) = self.gate.lock().await.take() {
            self.entered.notify_one();
            let _ = gate.await;
        }
        Ok(serde_json::from_value(serde_json::json!({
            "symbol": q.symbol, "currency": "USD", "close": 123.45, "requestedOn": q.on_date, "observedOn": q.on_date, "stalenessDays": 0,
            "providerCode": "http-fixture", "providerName": "Synthetic quote", "exchange": "TEST", "micCode": "XNAS", "instrumentType": "stock",
            "priceBasis": "split_adjusted_close", "sourceUrl": "https://example.test/quote", "methodologyUrl": "", "disclaimer": "Synthetic data"
        })).unwrap())
    }
}
#[async_trait::async_trait]
impl mp::FxRateProvider for Prices {
    async fn quote(&self, _: &mm::quotes::FxRateQuery) -> AppResult<mm::quotes::FxRateQuote> {
        Err(AppError::MarketData("unused".into()))
    }
}
#[async_trait::async_trait]
impl mp::SecurityMarketProvider for Prices {
    async fn dividends(
        &self,
        _: &str,
        _: chrono::NaiveDate,
    ) -> AppResult<mm::dividends::DividendHistory> {
        Err(AppError::MarketData("unused".into()))
    }
    async fn observation(
        &self,
        _: &str,
        _: chrono::NaiveDate,
    ) -> AppResult<mm::series::SecurityMarketData> {
        Err(AppError::MarketData("unused".into()))
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn authenticated_security_preview_does_not_block_reads_or_writes() {
    crate::secrets::use_test_master_key();
    let acc = Arc::new(
        accounts::Accounts::open(std::env::var("MARIO_TEST_DATABASE_URL").unwrap()).unwrap(),
    );
    let user = acc
        .register(&accounts::Credentials {
            email: format!("{}@example.test", uuid::Uuid::new_v4()),
            password: "synthetic-quote-password-123".into(),
        })
        .unwrap();
    let (release, gate) = oneshot::channel();
    let prov = Arc::new(Prices {
        entered: Notify::new(),
        gate: tokio::sync::Mutex::new(Some(gate)),
        calls: AtomicUsize::new(0),
    });
    let (dividend_calendar, dividend_plans) =
        application::dividend_calendar::tests::fixture_services();
    let host = Arc::new(HostedState {
        tenant_connections: Arc::new(crate::storage::ConnectionPool::new(acc.url.clone(), 8)),
        model_services: crate::composition::model_services(),
        accounts: acc,
        openai: None,
        slots: tokio::sync::Semaphore::new(REQUEST_SLOTS),
        auth_slots: tokio::sync::Semaphore::new(AUTH_SLOTS),
        read_cache: Default::default(),
        market: Arc::new(application::portfolio::MarketServices::new(
            prov.clone(),
            prov.clone(),
        )),
        public_prices: Arc::new(application::public_prices::PublicPriceService::new(
            Arc::new(crate::db::PublicPrices::test()),
            Arc::new(crate::market_data::PublicMarketSource::new().unwrap()),
        )),
        watch_provider: prov.clone(),
        watch_catalog: application::watch_catalog::tests::fixture_service(),
        dividend_calendar,
        dividend_plans,
        announcements: application::announcements::tests::fixture_service(),
        analysis_executor: Arc::new(crate::agent::AgentExecutor),
    });
    let app = api_router().route_layer(middleware::from_fn_with_state(host, authenticate));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let bearer = format!("Bearer {}", user.token);
    let mut preview = Box::pin(
        client
            .get(format!(
                "{base}/market-data/security-price?symbol=AAPL&onDate=2026-01-02"
            ))
            .header("Authorization", &bearer)
            .send(),
    );
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::select! { _ = prov.entered.notified() => {}, res = &mut preview => panic!("preview returned before release: {res:?}") }
    }).await.unwrap();
    let snap = client
        .get(format!("{base}/snapshot"))
        .header("Authorization", &bearer)
        .send()
        .await
        .unwrap();
    assert_eq!(snap.status(), StatusCode::OK);
    let etag = snap.headers()["etag"].to_str().unwrap().to_owned();
    let cached = client
        .get(format!("{base}/snapshot"))
        .header("Authorization", &bearer)
        .header("If-None-Match", &etag)
        .send()
        .await
        .unwrap();
    assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);
    let _ = release.send(());
    assert_eq!(preview.await.unwrap().status(), StatusCode::OK);
    assert_eq!(prov.calls.load(Ordering::SeqCst), 1);
    server.abort();
}
