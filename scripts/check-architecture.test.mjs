import assert from 'node:assert/strict';
import { test } from 'node:test';
import { clientViolation, serverViolation, serverFileViolation, cycles, rustDependencies, rustModules, checkArchitecture } from './check-architecture.mjs';

test('rejects reverse dependencies and cross-feature UI while allowing ports and domain data', () => {
  assert(clientViolation('features/dailyReview/DailyReviewPage.tsx', 'features/watch/BuyWatch.tsx'));
  assert(clientViolation('lib/transport.ts', 'api/dailyReview.ts'));
  assert.equal(clientViolation('features/dailyReview/DailyReviewPage.tsx', 'components/PageHeader.tsx'), undefined);
  for (const [from, to] of [['models','ai'], ['ai','db'], ['db','application'], ['db','market_data'], ['application','agent'], ['agent','db']]) assert(serverViolation(from, to));
  assert(serverViolation('application', 'ai'));
  assert.equal(serverViolation('db', 'models'), undefined);
});
test('detects a real cycle and permits shared acyclic dependencies', () => {
  assert.equal(cycles(new Map([['a', new Set(['b'])], ['b', new Set(['a'])]])).length, 1);
  assert.deepEqual(cycles(new Map([['a', new Set(['c'])], ['b', new Set(['c'])]])), []);
});
test('Rust scan handles nested imports, prompt strings, characters, comments, and test-only items', () => {
  const source = `use crate::{db::Database, models::{Holding, Snapshot}, AppResult};
    // crate::http::Handler
    const PROMPT: &str = r#"crate::agent::run { ignore }"#;
    fn brace() { let value = '{'; crate::risk::analyze(); }
    #[cfg(test)] mod tests { use crate::hosted; fn f() { let v = "}"; } }
    #[cfg(test)] fn example() { crate::storage::Connection; }
    use crate::valuation;`;
  assert.deepEqual([...rustDependencies(source)].sort(), ['AppResult', 'db', 'models', 'risk', 'valuation']);
});
test('the checked-out project respects its boundaries', () => { checkArchitecture(); });
test('production module registration excludes test-only declarations with attributes', () => {
  assert.deepEqual([...rustModules(`mod accounts;
    #[cfg(test)]
    #[path = "contract_tests.rs"]
    mod contract_tests;
    pub(crate) mod application;
    // mod ghost;
    const EXAMPLE: &str = "mod ghost;";
    #[cfg(test)] mod tests { mod nested; }
  `)], ['accounts', 'application']);
});

test('site activity cannot inspect tenant ledgers or private workflows', () => {
  for (const target of ['db', 'application', 'ai', 'http', 'market_data'])
    assert(serverFileViolation('accounts/activity.rs', target));
  for (const target of ['accounts', 'storage', 'error'])
    assert.equal(serverFileViolation('accounts/activity.rs', target), undefined);
});
test('shared public dividend data stays separate from accounts and private analysis', () => {
  for (const target of ['accounts', 'db', 'application', 'market_data'])
    for (const file of ['db/public_annuals.rs', 'db/public_dividends.rs']) assert(serverFileViolation(file, target));
  for (const target of ['accounts', 'ai', 'market_data'])
    assert(serverFileViolation('application/watch_market.rs', target));
  assert.equal(serverFileViolation('db/public_dividends.rs', 'storage'), undefined);
  assert.equal(serverFileViolation('application/watch_market.rs', 'ports'), undefined);
  for (const target of ['accounts', 'ai', 'market_data', 'http']) {
    assert(serverFileViolation('db/public_watch.rs', target));
    assert(serverFileViolation('application/watch_catalog.rs', target));
  }
  assert(serverFileViolation('db/public_watch.rs', 'db'));
  assert.equal(serverFileViolation('db/public_watch.rs', 'storage'), undefined);
  assert.equal(serverFileViolation('application/watch_catalog.rs', 'ports'), undefined);
  for (const target of ['accounts', 'ai', 'http', 'application'])
    assert(serverFileViolation('application/dividend_calendar.rs', target));
  assert(serverFileViolation('db/public_dividend_plans.rs', 'accounts'));
  assert.equal(serverFileViolation('application/dividend_calendar.rs', 'ports'), undefined);
  for (const target of ['accounts', 'db', 'storage', 'application', 'ai', 'http'])
    assert(serverFileViolation('market_data/watch_catalog.rs', target));
  assert.equal(serverFileViolation('market_data/watch_catalog.rs', 'models'), undefined);
  assert.equal(serverFileViolation('market_data/watch_catalog.rs', 'ports'), undefined);
});
test('local ChatGPT credentials cannot leak into hosted workflows or domain state', () => {
  assert.equal(serverViolation('hosted', 'openai_login'), undefined);
  for (const source of ['ai', 'agent', 'accounts', 'db', 'models']) assert(serverViolation(source, 'openai_login'));
  for (const target of ['chatgpt_auth', 'accounts', 'storage', 'ai']) assert(serverViolation('openai_login', target));
  for (const source of ['db','models','http','hosted','agent','application','ports']) assert(serverViolation(source, 'chatgpt_auth'));
  for (const target of ['db','accounts','ai','application','models']) assert(serverViolation('chatgpt_auth', target));
  assert.equal(serverViolation('runtime', 'chatgpt_auth'), undefined);
  assert.equal(serverViolation('codex_bridge_worker', 'chatgpt_auth'), undefined);
  assert.equal(serverFileViolation('ai/chatgpt.rs', 'chatgpt_auth'), undefined);
  assert(serverFileViolation('ai/daily_review.rs', 'chatgpt_auth'));
});

test('domain clients can split internally without importing another domain', () => {
  assert.equal(clientViolation('api/portfolio.ts', 'api/portfolio/financialRequest.ts'), undefined);
  assert(clientViolation('api/dailyReview.ts', 'api/portfolio/financialRequest.ts'));
  assert(clientViolation('api/portfolio/financialRequest.ts', 'api/settings.ts'));
  assert(clientViolation('features/watch/BuyWatch.tsx', 'app/navigation.ts'));
});
test('market ports and workflows cannot reach concrete providers or account-writing adapters', () => {
  for (const [source, target] of [['secrets', 'db'], ['ports', 'ai'], ['ports', 'db'], ['models', 'db'], ['models', 'application'], ['market_data', 'accounts'], ['application', 'market_data']])
    assert(serverViolation(source, target), `${source} -> ${target}`);
  assert.equal(serverViolation('application', 'ports'), undefined);
  assert.equal(serverViolation('prices', 'ports'), undefined);
  assert(serverViolation('application', 'ai'));
});
test('relative and grouped Rust paths cannot bypass dependency checks', () => {
  assert.deepEqual([...rustDependencies('use super::{db::Database, ai::Provider};', ['prices'])].sort(), ['ai', 'db']);
  assert.deepEqual([...rustDependencies('use super::super::db::Database; self::helper(); super::fx::refresh();', ['application', 'prices'])].sort(), ['application', 'db']);
  assert.deepEqual([...rustDependencies('use crate::{models::Snapshot, ports::{market::FxRateProvider}};', ['application', 'prices'])].sort(), ['models', 'ports']);
});


test('public price storage cannot import account, application or source implementations',()=>{
  for(const target of ['accounts','db','application','ports','market_data','http','ai'])
    assert.ok(serverFileViolation('db/public_prices.rs',target),target);
  for(const target of ['models','storage','error'])
    assert.equal(serverFileViolation('db/public_prices.rs',target),undefined,target);
});
test('public price orchestration only uses public repositories, contracts and ports',()=>{
  for(const target of ['accounts','http','hosted','composition','market_data','ai'])
    assert.ok(serverFileViolation('application/public_prices.rs',target),target);
  for(const target of ['models','db','ports','error'])
    assert.equal(serverFileViolation('application/public_prices.rs',target),undefined,target);
});
test('price source injection preserves existing domain and storage dependency directions',()=>{
  for(const [source,target] of [['application','market_data'],['market_data','db'],['db','application'],['models','ports'],['models','market_data']])
    assert.ok(serverViolation(source,target),source+' -> '+target);
  assert.equal(serverViolation('application','ports'),undefined);
  assert.equal(serverViolation('market_data','models'),undefined);
});
test('shared price work does not relax UI isolation or cycle detection',()=>{
  assert.ok(clientViolation('features/portfolio/MyFacts.tsx','features/watch/WatchTrends.tsx'));
  assert.ok(clientViolation('lib/service.ts','api/portfolio.ts'));
  assert.equal(cycles(new Map([['a',new Set(['b'])],['b',new Set(['a'])]])).length,1);
});

test('public collection monitoring preserves public orchestration boundaries', () => {
  for (const source of ['application/public_prices/monitor.rs', 'db/public_prices/monitor.rs'])
    for (const target of ['accounts', 'http', 'ai', 'market_data']) assert(serverFileViolation(source, target));
  assert.equal(serverFileViolation('application/public_prices/monitor.rs', 'ports'), undefined);
  assert.equal(serverFileViolation('db/public_prices/monitor.rs', 'storage'), undefined);
});

test('site model catalogs only depend on execution ports and errors', () => {
  for (const target of ['ports', 'error']) assert.equal(serverFileViolation('ai/model_catalog.rs', target), undefined);
  for (const target of ['db', 'accounts', 'application', 'http', 'ai', 'models']) assert(serverFileViolation('ai/model_catalog.rs', target));
});

test('new modules require an explicit boundary instead of silently escaping the rules', async () => {
  const { serverLayers, clientLayers, boundaryOf, clientBoundaryViolation } = await import('./architecture-boundaries.mjs');
  for (const layers of [serverLayers, clientLayers]) {
    const names = Object.values(layers).flat();
    assert.equal(new Set(names).size, names.length, 'each module has exactly one technical owner');
  }
  assert.equal(boundaryOf(serverLayers, 'new_workflow'), undefined);
  assert.equal(boundaryOf(serverLayers, 'application'), 'application');
  assert(clientBoundaryViolation('features/new-domain/Page.tsx'));
  assert(clientBoundaryViolation('api/new-domain.ts'));
  assert(clientBoundaryViolation('new-shared/file.ts'));
  assert.equal(clientBoundaryViolation('features/watch/BuyWatch.tsx'), undefined);
  assert.equal(clientBoundaryViolation('api/portfolio/financialRequest.ts'), undefined);
});

test('user features stay independent of AI while AI features may read user APIs when needed', async () => {
  const { featureModules, apiModules, clientFeatureOwners, clientApiOwners } = await import('./architecture-boundaries.mjs');
  assert.deepEqual(Object.keys(clientFeatureOwners).sort(), [...featureModules].sort());
  assert.deepEqual(Object.keys(clientApiOwners).sort(), [...apiModules].sort());
  for (const feature of ['portfolio', 'watch']) {
    for (const api of ['dailyReview', 'settings'])
      assert(clientViolation(`features/${feature}/Page.tsx`, `api/${api}.ts`));
  }
  assert.equal(clientViolation('features/portfolio/MyFacts.tsx', 'api/portfolio.ts'), undefined);
  assert.equal(clientViolation('features/watch/BuyWatch.tsx', 'api/watch.ts'), undefined);
  assert.equal(clientViolation('features/dailyReview/DailyReviewPage.tsx', 'api/watch.ts'), undefined);
});

test('user portfolio and watch routes cannot be mixed back into AI adapters', async () => {
  const { httpRouteViolation } = await import('./architecture-boundaries.mjs');
  assert(httpRouteViolation('http/daily_review.rs', 'GET /api/snapshot'));
  assert(httpRouteViolation('http/model_settings.rs', 'PUT /api/watch/rules'));
  assert(httpRouteViolation('http/watch.rs', 'GET /api/daily-review'));
  assert(httpRouteViolation('http/other.rs', 'POST /api/daily-review/run'));
  assert.equal(httpRouteViolation('http/watch.rs', 'PUT /api/watch/rules'), undefined);
  assert.equal(httpRouteViolation('http/daily_review.rs', 'POST /api/daily-review/run'), undefined);
});

test('public dividend plan capabilities exclude user catalogs and user projection cannot fetch', async () => {
  const { rustPaths, serverSymbolViolation } = await import('./check-architecture.mjs');
  const source = `use crate::{db::{PublicWatch as Store, PublicDividendPlans}, models::{watch::WatchInput, market::dividend_plans::PlanSnapshot}};
    use super::super::db as persistence;
    fn f() { crate::db::Database::test(); }
    #[cfg(test)] mod tests { use crate::accounts; }`;
  const paths = [...rustPaths(source, ['application', 'dividend_plans'])];
  for (const expected of ['db::PublicWatch', 'db::PublicDividendPlans', 'models::watch::WatchInput', 'models::market::dividend_plans::PlanSnapshot', 'db', 'db::Database::test']) assert(paths.includes(expected), expected);
  assert(!paths.includes('accounts'));
  for (const path of ['db::PublicWatch', 'db', 'models::watch::WatchInput', 'application::dividend_calendar'])
    assert(serverSymbolViolation('application/dividend_plans.rs', path));
  for (const path of ['db::PublicDividendPlans', 'models::market::dividend_plans::PlanSnapshot', 'ports::market::DividendPlanProvider'])
    assert.equal(serverSymbolViolation('application/dividend_plans.rs', path), undefined);
  for (const path of ['ports::market::DividendPlanProvider', 'application::dividend_plans::PublicDividendPlanService'])
    assert(serverSymbolViolation('application/dividend_calendar.rs', path));
  assert.equal(serverSymbolViolation('application/dividend_calendar.rs', 'ports::market::DividendPlanReader'), undefined);
});

test('AI use cases cannot regain concrete account state or widen their declared capability', async () => {
  const { serverSymbolViolation } = await import('./check-architecture.mjs');
  for (const file of ['daily_review', 'model_settings', 'codex_bridge']) {
    for (const target of ['db', 'storage', 'accounts'])
      assert(serverFileViolation(`application/${file}.rs`, target));
    assert(serverSymbolViolation(`application/${file}.rs`, 'ports::ai_account'));
  }
  assert(serverSymbolViolation('application/daily_review.rs', 'ports::ai_account::ModelSettingsStore'));
  assert(serverSymbolViolation('application/model_settings.rs', 'ports::ai_account::DailyReviewAccount'));
  assert.equal(serverSymbolViolation('application/daily_review.rs', 'ports::ai_account::DailyReviewAccount'), undefined);
  assert.equal(serverFileViolation('application/daily_review.rs', 'ports'), undefined);
  assert(serverSymbolViolation('application/model_settings.rs', 'ports::ai_account::AccountSession'));
  assert.equal(serverSymbolViolation('application/model_settings.rs', 'ports::account::AccountSession'), undefined);
});

test('user workflows retain only portfolio FX valuation or watch capabilities without AI state', async () => {
  const { serverSymbolViolation, rustPaths } = await import('./check-architecture.mjs');
  const { userAccountCapabilities } = await import('./architecture-boundaries.mjs');
  for (const [source, capabilities] of Object.entries(userAccountCapabilities)) {
    for (const target of ['db', 'storage', 'accounts']) assert(serverFileViolation(source, target));
    for (const target of ['ports::user_account', 'ports::user_account::self', 'ports::user_account::*',
      'ports::ai_account::ModelConfiguration', 'ports::model::ModelConnector',
      'application::daily_review::DailyReviewService', 'models::daily_review::DailyReviewSettings', 'models::connection::ModelConfig'])
      assert(serverSymbolViolation(source, target), `${source} -> ${target}`);
    for (const capability of capabilities)
      assert.equal(serverSymbolViolation(source, `ports::user_account::${capability}`), undefined);
  }
  assert(serverSymbolViolation('application/fx.rs', 'ports::user_account::PortfolioAccount'));
  assert(serverSymbolViolation('application/watch.rs', 'ports::user_account::ValuationAccount'));
  assert(serverSymbolViolation('application/daily_review.rs', 'ports::user_account::PortfolioAccount'));
  assert(serverSymbolViolation('db/user_access.rs', 'models::provider::ModelProviderKind'));
  assert(serverSymbolViolation('db/user_access.rs', 'ports::ai_account'));
  assert(serverSymbolViolation('ports/account.rs', 'models::portfolio::Snapshot'));
  assert(serverSymbolViolation('db/account_access.rs', 'models::connection::ModelConfig'));
  assert.equal(serverSymbolViolation('db/account_access.rs', 'db::Database'), undefined);
  const imports = rustPaths('use super::super::{db as persistence, ports::user_account as all};', ['application', 'fx']);
  assert.deepEqual([...imports].sort(), ['db', 'ports::user_account']);
  for (const target of imports)
    assert(serverFileViolation('application/fx.rs', target) || serverSymbolViolation('application/fx.rs', target));
});

test('production AI inputs cannot regain the financial snapshot or ledger records', async () => {
  const { serverSymbolViolation } = await import('./check-architecture.mjs');
  for (const source of ['application/daily_review.rs', 'ports/ai_account.rs']) {
    for (const target of ['models::portfolio::Snapshot', 'models::portfolio::Snapshot::default', 'models::portfolio::HoldingTrade', 'models::portfolio', 'models::portfolio::self', 'models::portfolio::*', 'models::*', 'models'])
      assert(serverSymbolViolation(source, target));
    assert.equal(serverSymbolViolation(source, 'models::daily_review::DailyReviewUserContext'), undefined);
  }
});

test('owned contracts preserve user to market and AI to authorized user directions', async () => {
  const { serverSymbolViolation, rustPaths } = await import('./check-architecture.mjs');
  const { clientBoundaryViolation } = await import('./architecture-boundaries.mjs');
  for (const [source, target] of [
    ['models/market/quotes.rs', 'models::portfolio::Holding'],
    ['models/market.rs', 'models::connection::ModelConfig'],
    ['models/fx.rs', 'models::daily_review::DailyReviewSettings'],
    ['models/accounting.rs', 'models::daily_review::DailyReviewSettings'],
    ['models/decimal.rs', 'models::portfolio::Holding'],
    ['application/portfolio.rs', 'models'],
    ['http/watch.rs', 'models::*'],
    ['http/watch.rs', 'models::watch::*'],
    ['http/watch.rs', 'models::self'],
  ]) assert(serverSymbolViolation(source, target), `${source} -> ${target}`);
  for (const [source, target] of [
    ['models/fx.rs', 'models::market::quotes::FxRateQuote'],
    ['models/daily_review.rs', 'models::portfolio::HoldingValuationEvidence'],
    ['models/portfolio.rs', 'models::decimal'],
    ['models/market/history.rs', 'models::market::quotes::SecurityPriceQuote'],
  ]) assert.equal(serverSymbolViolation(source, target), undefined, `${source} -> ${target}`);
  const nested = rustPaths('use super::super::daily_review::DailyReviewSettings as Settings;', ['models', 'watch', 'rules']);
  assert.deepEqual([...nested], ['models::daily_review::DailyReviewSettings']);
  for (const target of nested) assert(serverSymbolViolation('models/watch/rules.rs', target));
  for (const [source, target] of [
    ['types/user.ts', 'types/ai.ts'], ['types/market.ts', 'types/user.ts'],
    ['types/market.ts', 'types/ai.ts'], ['types/user.ts', 'api/portfolio.ts'],
    ['features/portfolio/MyFacts.tsx', 'types/ai.ts'], ['api/portfolio.ts', 'types/ai.ts'],
  ]) assert(clientViolation(source, target), `${source} -> ${target}`);
  for (const [source, target] of [['types/user.ts', 'types/market.ts'], ['types/ai.ts', 'types/user.ts']])
    assert.equal(clientViolation(source, target), undefined);
  assert(clientBoundaryViolation('types/unowned.ts'));
  assert.equal(clientBoundaryViolation('types/market.ts'), undefined);
});

test('market sources and public repositories never depend on user watch contracts or account ports', async () => {
  const { serverSymbolViolation, rustPaths } = await import('./check-architecture.mjs');
  for (const source of ['market_data/watch.rs', 'market_data/watch_catalog.rs', 'market_data/watch_archive.rs',
    'ports/market.rs', 'application/annuals.rs', 'db/public_annuals.rs', 'application/watch_market.rs', 'application/public_prices/monitor.rs', 'db/public_dividends.rs']) {
    for (const target of ['models::watch', 'models::watch::WatchInput', 'models::watch::MIN_YIELD_PCT',
      'models::portfolio::Snapshot', 'models::daily_review::DailyReviewSettings', 'ports::user_account',
      'ports::account::AccountSession', 'application::watch::refresh'])
      assert(serverSymbolViolation(source, target), `${source} -> ${target}`);
    for (const target of ['models::market::dividends::DividendHistory', 'models::market::series::SecurityMarketData',
      'models::market::securities::SecuritySources'])
      assert.equal(serverSymbolViolation(source, target), undefined, `${source} -> ${target}`);
    for (const target of ['db', 'db::Database', 'db::PublicWatch'])
      assert(serverSymbolViolation(source, target), `${source} -> ${target}`);
  }
  assert.equal(serverSymbolViolation('application/watch_export.rs', 'models::watch::MIN_YIELD_PCT'), undefined);
  assert.equal(serverSymbolViolation('application/watch_export.rs', 'models::market::dividend_archive::DividendArchive'), undefined);
  assert(serverViolation('application', 'market_data'));
  assert(serverSymbolViolation('application/daily_review.rs', 'application::watch'));
  assert(serverSymbolViolation('application/watch_catalog.rs', 'application::model_settings'));
  assert.equal(serverSymbolViolation('application/watch_catalog.rs', 'ports::market::SecuritySourceProvider'), undefined);
  const paths = rustPaths('use super::super::{models::watch as personal, ports::user_account as account};', ['application', 'watch_market']);
  assert.deepEqual([...paths].sort(), ['models::watch', 'ports::user_account']);
  for (const path of paths) assert(serverSymbolViolation('application/watch_market.rs', path));
});

test('business HTTP adapters only receive their sealed scope and owned record capabilities', async () => {
  const { serverSymbolViolation, rustPaths } = await import('./check-architecture.mjs');
  const { httpCapabilities, httpRegistryViolations, serverHttpOwners, httpOwnedRoutes } = await import('./architecture-boundaries.mjs');
  assert.deepEqual(httpRegistryViolations(serverHttpOwners, httpCapabilities, httpOwnedRoutes), []);
  assert(httpRegistryViolations({ ...serverHttpOwners, unscoped: 'user' }, httpCapabilities, httpOwnedRoutes).some(issue => issue.includes('unscoped')));
  const unregistered = { ...httpCapabilities, 'http/new.rs': { context: 'WatchContext', ports: [] } };
  assert(httpRegistryViolations(serverHttpOwners, unregistered, httpOwnedRoutes).some(issue => issue.includes('one adapter')));
  assert(httpRegistryViolations(serverHttpOwners, unregistered, httpOwnedRoutes).some(issue => issue.includes('stale')));
  for (const [source, scope] of Object.entries(httpCapabilities)) {
    assert.equal(serverSymbolViolation(source, `http::context::${scope.context}`), undefined);
    for (const target of ['http', 'http::RequestContext', 'http::RequestContextParts', 'http::context',
      'http::context::self', 'http::context::BackupContext', 'http::context::*'])
      assert(serverSymbolViolation(source, target), `${source} -> ${target}`);
    for (const other of Object.values(httpCapabilities).filter(other => other.context !== scope.context))
      assert(serverSymbolViolation(source, `http::context::${other.context}`));
    for (const target of ['db', 'storage', 'accounts']) assert(serverFileViolation(source, target));
    for (const port of scope.ports)
      assert.equal(serverSymbolViolation(source, `ports::${port}`), undefined, `${source} -> ${port}`);
    for (const target of ['ports', 'ports::user_records', 'ports::user_account', 'ports::ai_account'])
      assert(serverSymbolViolation(source, target));
  }
  const paths = rustPaths('use super::{context as all, RequestContext}; use super::context::ModelSettingsContext as Model;', ['http', 'watch']);
  assert.deepEqual([...paths].sort(), ['http::RequestContext', 'http::context', 'http::context::ModelSettingsContext']);
  for (const target of paths) assert(serverSymbolViolation('http/watch.rs', target));
  assert(serverSymbolViolation('application/fx.rs', 'ports::user_records::LedgerAccount'));
  assert(serverSymbolViolation('application/daily_review.rs', 'ports::user_records::WatchManagement'));
});

test('production storage graph follows declarations and excludes tests irrespective of filenames', async () => {
  const { mkdtempSync, mkdirSync, writeFileSync, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const { productionModules, rustSource, rustPaths } = await import('./check-architecture.mjs');
  const directory = mkdtempSync(join(tmpdir(), 'mario-module-graph-'));
  try {
    mkdirSync(join(directory, 'db'));
    writeFileSync(join(directory, 'lib.rs'), 'mod db; #[cfg(test)] #[path="fixture.rs"] mod fixture;');
    writeFileSync(join(directory, 'db.rs'), 'mod owned; #[cfg(test)] mod financial_tests;');
    writeFileSync(join(directory, 'db', 'owned.rs'), 'pub(in crate::db) struct Key;');
    writeFileSync(join(directory, 'db', 'financial_tests.rs'), 'use crate::ai;');
    assert.deepEqual([...productionModules(directory).values()].map(path => path.join('/')), ['', 'db', 'db/owned']);
    assert.deepEqual([...rustPaths('pub(in crate::db) struct Key;')], []);
    assert.deepEqual(rustSource('const SQL: &str = r#"SELECT * FROM holdings"#; // "UPDATE daily_review_runs"\n#[cfg(test)] fn fixture(){ let text="DELETE FROM daily_review_runs"; }').strings, ['SELECT * FROM holdings']);
    writeFileSync(join(directory, 'lib.rs'), '#[path="elsewhere.rs"] mod alias;');
    assert.throws(() => productionModules(directory), /extend production module resolution/);
  } finally { rmSync(directory, { recursive: true, force: true }); }
});

test('stored table and settings ownership catches direct SQL bypasses without mistaking comments or JSON for tables', async () => {
  const { sqlTableAccess, sqlStorageViolations, storageImportViolation } = await import('./storage-boundaries.mjs');
  assert.deepEqual(sqlTableAccess('Historical data from another source'), []);
  assert.deepEqual(sqlTableAccess(`SELECT 'DELETE FROM daily_review_runs -- literal' FROM holdings h
    LEFT JOIN LATERAL (SELECT payload FROM watch_observations) o ON TRUE;
    UPDATE holdings SET name=$1 WHERE id=$2; -- DROP TABLE daily_review_runs
    SELECT * FROM jsonb_array_elements($1) WHERE payload IS DISTINCT FROM old_payload;`), [
    { operation: 'FROM', table: 'holdings' }, { operation: 'FROM', table: 'watch_observations' }, { operation: 'UPDATE', table: 'holdings' },
  ]);
  for (const [source, sql] of [
    ['db/portfolio.rs', 'DELETE FROM daily_review_runs'], ['db/daily_review.rs', 'UPDATE holdings SET name=$1'],
    ['db/public_prices.rs', 'SELECT * FROM watch_catalog'], ['db/public_annuals.rs', 'SELECT * FROM watch_entries'],
    ['db/public_watch.rs', 'SELECT * FROM annual_snapshots'], ['db/settings.rs', 'INSERT INTO daily_review_runs VALUES ($1)'],
    ['db/fx.rs', "UPDATE settings SET value=$1 WHERE key='secret.model'"],
    ['db/portfolio.rs', 'SELECT value FROM settings WHERE key=$1'],
    ['db/portfolio.rs', 'DELETE FROM {table}'], ['db/daily_review.rs', 'CREATE TABLE unowned (id TEXT)'],
  ]) assert(sqlStorageViolations(source, sql).length, `${source}: ${sql}`);
  for (const [source, sql] of [['db/portfolio.rs', 'UPDATE holdings SET name=$1'], ['db/public_watch.rs', 'SELECT * FROM watch_catalog'], ['db/public_annuals.rs', 'SELECT * FROM annual_snapshots'],
    ['db/schema.rs', 'CREATE TABLE daily_review_runs (id TEXT)'], ['db/sync_store.rs', 'INSERT INTO {table} VALUES ($1)'],
    ['db/fx.rs', 'SELECT value FROM settings WHERE key=$1']]) assert.deepEqual(sqlStorageViolations(source, sql), [], `${source}: ${sql}`);
  assert(storageImportViolation('db/fx.rs', 'db::settings::ai::AiSetting'));
  assert(storageImportViolation('db/daily_review.rs', 'db::portfolio'));
  assert(storageImportViolation('db/portfolio.rs', 'db::sync_store'));
  assert.equal(storageImportViolation('db/fx.rs', 'db::settings::user::UserSetting'), undefined);
});

test('unified account methods keep domain ownership and only the authorized AI adapter reads user sources', async () => {
  const { databaseMethodNames, databaseCalls } = await import('./check-architecture.mjs');
  const { storageMethodViolation } = await import('./storage-boundaries.mjs');
  const source = `impl Database { pub fn save_profile(&self) { fn nested() {} self.ai_setting(); Database::save_daily_review_run(); }
    #[cfg(test)] pub fn fixture() { self.secret(); } } impl Other { fn not_account() {} }`;
  assert.deepEqual([...databaseMethodNames(source)], ['save_profile']);
  assert.deepEqual([...databaseCalls(source)], ['ai_setting', 'save_daily_review_run']);
  assert.deepEqual([...databaseCalls('use crate::db::Database as Store; type Raw = Store; fn f() { let write = Raw::save_daily_review_run; <Store>::save_profile; }')], ['save_daily_review_run', 'save_profile']);
  for (const source of ['db/portfolio.rs', 'db/fx.rs', 'db/user_access.rs'])
    assert(storageMethodViolation(source, 'save_daily_review_run', 'ai'));
  assert(storageMethodViolation('db/daily_review.rs', 'save_profile', 'user'));
  assert(storageMethodViolation('db/ai_access.rs', 'save_profile', 'user'));
  assert.equal(storageMethodViolation('db/ai_access.rs', 'snapshot', 'user'), undefined);
  assert.equal(storageMethodViolation('db/ai_access.rs', 'watch_board', 'user'), undefined);
  assert.equal(storageMethodViolation('db/ai_access.rs', 'daily_history', 'user'), undefined);
  assert(storageMethodViolation('db/portfolio.rs', 'import_sync_data', 'backup'));
  assert.equal(storageMethodViolation('db/sync_store.rs', 'import_sync_data', 'backup'), undefined);
});
