//! PostgreSQL boundary: repositories share dynamically typed rows over a dedicated client thread.
//! Each tenant connection pins `search_path` to one account schema.
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::{Duration, Instant};

#[cfg(test)]
#[path = "storage_pool_tests.rs"]
mod pool_tests;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("查询没有返回记录")]
    QueryReturnedNoRows,
    #[error("结果中没有第 {0} 列")]
    InvalidColumnIndex(usize),
    #[error("第 {index} 列无法转换：{message}")]
    Conversion { index: usize, message: String },
    #[error("账号数据空间名称无效")]
    InvalidSchema,
    #[error("数据库连接已关闭")]
    Disconnected,
    #[error("{0}")]
    Postgres(#[from] postgres::Error),
}
impl Error {
    pub(crate) fn is_connection_broken(&self) -> bool {
        match self {
            Self::Disconnected => true,
            Self::Postgres(error) => {
                error.is_closed()
                    || error.code().is_some_and(|code| {
                        let state = code.code();
                        state.starts_with("08") || matches!(state, "57P01" | "57P02" | "57P03")
                    })
            }
            _ => false,
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    TextArray(Vec<String>),
}

pub trait ToSql {
    fn to_value(&self) -> Value;
}
impl<T: ToSql + ?Sized> ToSql for &T {
    fn to_value(&self) -> Value {
        (**self).to_value()
    }
}
impl ToSql for Value {
    fn to_value(&self) -> Value {
        self.clone()
    }
}
impl ToSql for str {
    fn to_value(&self) -> Value {
        Value::Text(self.to_owned())
    }
}
impl ToSql for String {
    fn to_value(&self) -> Value {
        Value::Text(self.clone())
    }
}
impl ToSql for Vec<String> {
    fn to_value(&self) -> Value {
        Value::TextArray(self.clone())
    }
}
impl ToSql for [String] {
    fn to_value(&self) -> Value {
        Value::TextArray(self.to_vec())
    }
}
impl ToSql for f64 {
    fn to_value(&self) -> Value {
        Value::Real(*self)
    }
}
impl ToSql for bool {
    fn to_value(&self) -> Value {
        Value::Integer((*self).into())
    }
}
macro_rules! integer_to_sql {
    ($($t:ty),*) => { $(impl ToSql for $t {
        fn to_value(&self) -> Value {
            i64::try_from(*self).map_or(Value::Real(*self as f64), Value::Integer)
        }
    })* };
}
integer_to_sql!(i32, i64, u32, u64, usize);
impl<T: ToSql> ToSql for Option<T> {
    fn to_value(&self) -> Value {
        self.as_ref().map_or(Value::Null, ToSql::to_value)
    }
}

pub trait FromSql: Sized {
    fn from_value(value: &Value) -> std::result::Result<Self, String>;
}
fn mismatch(expected: &str, value: &Value) -> String {
    format!("期望 {expected}，实际为 {value:?}")
}
impl FromSql for Value {
    fn from_value(value: &Value) -> std::result::Result<Self, String> {
        Ok(value.clone())
    }
}
impl FromSql for String {
    fn from_value(value: &Value) -> std::result::Result<Self, String> {
        match value {
            Value::Text(text) => Ok(text.clone()),
            other => Err(mismatch("文本", other)),
        }
    }
}
impl FromSql for f64 {
    fn from_value(value: &Value) -> std::result::Result<Self, String> {
        match value {
            Value::Real(number) => Ok(*number),
            Value::Integer(number) => Ok(*number as f64),
            other => Err(mismatch("数值", other)),
        }
    }
}
impl FromSql for bool {
    fn from_value(value: &Value) -> std::result::Result<Self, String> {
        match value {
            Value::Integer(number) => Ok(*number != 0),
            other => Err(mismatch("布尔整数", other)),
        }
    }
}
macro_rules! integer_from_sql {
    ($($t:ty),*) => { $(impl FromSql for $t {
        fn from_value(value: &Value) -> std::result::Result<Self, String> {
            match value {
                Value::Integer(number) => <$t>::try_from(*number).map_err(|error| error.to_string()),
                other => Err(mismatch("整数", other)),
            }
        }
    })* };
}
integer_from_sql!(i32, i64, u32, u64, usize);
impl<T: FromSql> FromSql for Option<T> {
    fn from_value(value: &Value) -> std::result::Result<Self, String> {
        match value {
            Value::Null => Ok(None),
            other => T::from_value(other).map(Some),
        }
    }
}

pub trait Params {
    fn values(self) -> Vec<Value>;
}
impl Params for [&dyn ToSql; 0] {
    fn values(self) -> Vec<Value> {
        vec![]
    }
}
macro_rules! array_params { ($($n:expr),*) => { $(impl<T: ToSql> Params for [T; $n] { fn values(self) -> Vec<Value> { self.iter().map(ToSql::to_value).collect() } })* }; }
array_params!(1, 2, 3, 4, 5, 6, 7, 8);
impl Params for &[&dyn ToSql] {
    fn values(self) -> Vec<Value> {
        self.iter().map(|value| value.to_value()).collect()
    }
}
impl Params for Vec<Value> {
    fn values(self) -> Vec<Value> {
        self
    }
}
macro_rules! params {
    () => { &[] as &[&dyn $crate::storage::ToSql] };
    ($($value:expr),+ $(,)?) => { &[$(&$value as &dyn $crate::storage::ToSql),+] as &[&dyn $crate::storage::ToSql] };
}
pub(crate) use params;

pub trait OptionalRow<T> {
    fn optional(self) -> Result<Option<T>>;
}
impl<T> OptionalRow<T> for Result<T> {
    fn optional(self) -> Result<Option<T>> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

pub struct Row {
    values: Vec<Value>,
}
impl Row {
    pub fn get<I: TryInto<usize>, T: FromSql>(&self, index: I) -> Result<T> {
        let index = index
            .try_into()
            .map_err(|_| Error::InvalidColumnIndex(usize::MAX))?;
        T::from_value(self.value(index)?).map_err(|message| Error::Conversion { index, message })
    }
    pub fn value(&self, index: usize) -> Result<&Value> {
        self.values
            .get(index)
            .ok_or(Error::InvalidColumnIndex(index))
    }
}

fn receive<T: Send>(rx: mpsc::Receiver<T>) -> Result<T> {
    if tokio::runtime::Handle::try_current()
        .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
    {
        tokio::task::block_in_place(|| rx.recv())
    } else {
        rx.recv()
    }
    .map_err(|_| Error::Disconnected)
}

const HOT_CONNECTION_PROBE_SKIP: Duration = Duration::from_secs(10);

type Reply = mpsc::Sender<Result<(usize, Vec<Row>)>>;
enum CommandKind {
    Execute {
        sql: String,
        values: Vec<Value>,
        batch: bool,
        preserve_statements: bool,
        allow_reconnect: bool,
        verify_before_write: bool,
    },
    CheckLocalAlive,
    PingSync,
}
struct Command {
    kind: CommandKind,
    reply: Reply,
}
pub struct Connection {
    commands: mpsc::Sender<Command>,
    lease: Option<Lease>,
    dirty: AtomicBool,
    hot_untested: AtomicBool,
}

struct Lease {
    pool: Weak<PoolInner>,
    schema: String,
}
struct IdleConnection {
    commands: mpsc::Sender<Command>,
    schema: String,
    since: Instant,
}
struct PoolInner {
    url: String,
    max_idle: usize,
    idle: Mutex<Vec<IdleConnection>>,
    migrated_schemas: RwLock<HashSet<String>>,
    probes_skipped: std::sync::atomic::AtomicUsize,
    resets_skipped: std::sync::atomic::AtomicUsize,
    resets_executed: std::sync::atomic::AtomicUsize,
}

/// API-owned bounded idle connections, never shared across database URLs or tenant schemas.
#[derive(Clone)]
pub(crate) struct ConnectionPool(Arc<PoolInner>);
impl ConnectionPool {
    pub(crate) fn new(url: String, max_idle: usize) -> Self {
        Self(Arc::new(PoolInner {
            url,
            max_idle,
            idle: Mutex::new(Vec::new()),
            migrated_schemas: RwLock::new(HashSet::new()),
            probes_skipped: std::sync::atomic::AtomicUsize::new(0),
            resets_skipped: std::sync::atomic::AtomicUsize::new(0),
            resets_executed: std::sync::atomic::AtomicUsize::new(0),
        }))
    }

    pub(crate) fn is_migrated(&self, schema: &str) -> bool {
        self.0
            .migrated_schemas
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(schema)
    }

    pub(crate) fn mark_migrated(&self, schema: &str) {
        self.0
            .migrated_schemas
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(schema.to_owned());
    }

    pub(crate) fn acquire(&self, schema: &str) -> Result<Connection> {
        let started = Instant::now();
        let idle = {
            let mut idle = self
                .0
                .idle
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            idle.retain(|entry| entry.since.elapsed() < Duration::from_secs(300));
            idle.iter()
                .rposition(|entry| entry.schema == schema)
                .map(|index| idle.swap_remove(index))
        };
        let mut reused = false;
        let mut connection = if let Some(idle) = idle {
            let hot = idle.since.elapsed() < HOT_CONNECTION_PROBE_SKIP;
            let connection = Connection {
                commands: idle.commands,
                lease: None,
                dirty: AtomicBool::new(false),
                hot_untested: AtomicBool::new(hot),
            };
            if hot {
                if connection.check_local_alive().is_ok() {
                    self.0.probes_skipped.fetch_add(1, Ordering::Relaxed);
                    reused = true;
                    connection
                } else {
                    Connection::postgres(&self.0.url, schema)?
                }
            } else if connection.ping_sync().is_ok() {
                reused = true;
                connection
            } else {
                Connection::postgres(&self.0.url, schema)?
            }
        } else {
            Connection::postgres(&self.0.url, schema)?
        };
        connection.lease = Some(Lease {
            pool: Arc::downgrade(&self.0),
            schema: schema.into(),
        });
        tracing::debug!(target: "mario::timing", stage = "db_lease", elapsed_us = started.elapsed().as_micros() as u64, reused);
        Ok(connection)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let Some(lease) = self.lease.take() else {
            return;
        };
        let Some(pool) = lease.pool.upgrade() else {
            return;
        };
        let started = Instant::now();
        let dirty = self.dirty.load(Ordering::Acquire);
        let ok = if dirty {
            // Reset session state in one round trip while keeping prepared statements intact.
            // Tenant connections are never shared across schemas, so schema-bound plans remain valid.
            let reset = self.run_inner(
                &format!(
                    "ROLLBACK; DISCARD TEMP; SELECT pg_advisory_unlock_all(); RESET ALL; SET statement_timeout TO '30s'; SET search_path TO {}",
                    lease.schema
                ),
                vec![],
                true,
                true,
                false,
                false,
            );
            pool.resets_executed.fetch_add(1, Ordering::Relaxed);
            tracing::debug!(target: "mario::timing", stage = "db_reset", elapsed_us = started.elapsed().as_micros() as u64, dirty = true, success = reset.is_ok());
            reset.is_ok()
        } else {
            // Clean read-only connections never open transactions, temp objects, locks, or SET state.
            // Skip the 6-statement SQL reset batch and verify liveness with a 5-byte PG wire Sync.
            let alive = self.ping_sync().is_ok();
            if alive {
                pool.resets_skipped.fetch_add(1, Ordering::Relaxed);
            }
            tracing::debug!(target: "mario::timing", stage = "db_reset", elapsed_us = started.elapsed().as_micros() as u64, dirty = false, success = alive);
            alive
        };
        if !ok {
            return;
        }
        let mut idle = pool
            .idle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if pool.max_idle == 0 {
            return;
        }
        if idle.len() >= pool.max_idle {
            let oldest = idle
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.since)
                .map(|(index, _)| index)
                .unwrap();
            idle.swap_remove(oldest);
        }
        idle.push(IdleConnection {
            commands: self.commands.clone(),
            schema: lease.schema,
            since: Instant::now(),
        });
    }
}

fn connect_bound(url: &str, schema: &str) -> Result<postgres::Client> {
    let started = std::time::Instant::now();
    let result = postgres::Client::connect(url, postgres::NoTls);
    tracing::debug!(target: "mario::timing", stage = "db_connect", elapsed_us = started.elapsed().as_micros() as u64, success = result.is_ok());
    let mut c = result?;
    let started = std::time::Instant::now();
    let result = c.batch_execute(&format!(
        "SET statement_timeout TO '30s'; BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('{schema}',0)); CREATE SCHEMA IF NOT EXISTS {schema}; COMMIT; SET search_path TO {schema};"
    ));
    tracing::debug!(target: "mario::timing", stage = "db_bind", elapsed_us = started.elapsed().as_micros() as u64, success = result.is_ok());
    result?;
    Ok(c)
}

fn check_client_local_alive(client: &mut postgres::Client) -> Result<()> {
    use postgres::fallible_iterator::FallibleIterator;
    if client.is_closed() {
        return Err(Error::Disconnected);
    }
    let _ = client.notifications().iter().next()?;
    if client.is_closed() {
        return Err(Error::Disconnected);
    }
    Ok(())
}

impl Connection {
    pub fn postgres(url: &str, schema: &str) -> Result<Self> {
        if schema.is_empty()
            || !schema
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        {
            return Err(Error::InvalidSchema);
        }
        let (tx, rx) = mpsc::channel::<Command>();
        let (ready_tx, ready_rx) = mpsc::channel();
        let url = url.to_owned();
        let schema = schema.to_owned();
        let dispatcher = tracing::dispatcher::get_default(Clone::clone);
        std::thread::spawn(move || {
            tracing::dispatcher::with_default(&dispatcher, || {
                let mut client = match connect_bound(&url, &schema) {
                    Ok(c) => {
                        let _ = ready_tx.send(Ok(()));
                        c
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let mut statements: HashMap<String, postgres::Statement> = HashMap::new();
                for cmd in rx {
                    let result = match cmd.kind {
                        CommandKind::CheckLocalAlive => {
                            check_client_local_alive(&mut client).map(|()| (0, vec![]))
                        }
                        CommandKind::PingSync => client
                            .check_connection()
                            .map(|()| (0, vec![]))
                            .map_err(Into::into),
                        CommandKind::Execute {
                            sql,
                            values,
                            batch,
                            preserve_statements,
                            allow_reconnect,
                            verify_before_write,
                        } => {
                            let started = std::time::Instant::now();
                            let precheck_err = if verify_before_write {
                                if let Err(error) = client.check_connection() {
                                    let mapped: Error = error.into();
                                    if mapped.is_connection_broken() {
                                        statements.clear();
                                        match connect_bound(&url, &schema) {
                                            Ok(fresh) => {
                                                client = fresh;
                                                None
                                            }
                                            Err(reconnect_err) => Some(reconnect_err),
                                        }
                                    } else {
                                        Some(mapped)
                                    }
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            let final_result = if let Some(err) = precheck_err {
                                Err(err)
                            } else {
                                let first = run(
                                    &mut client,
                                    &mut statements,
                                    &sql,
                                    values.clone(),
                                    batch,
                                    preserve_statements,
                                );
                                match first {
                                    Err(error)
                                        if allow_reconnect && error.is_connection_broken() =>
                                    {
                                        statements.clear();
                                        match connect_bound(&url, &schema) {
                                            Ok(fresh) => {
                                                client = fresh;
                                                run(
                                                    &mut client,
                                                    &mut statements,
                                                    &sql,
                                                    values,
                                                    batch,
                                                    preserve_statements,
                                                )
                                            }
                                            Err(reconnect_err) => Err(reconnect_err),
                                        }
                                    }
                                    other => other,
                                }
                            };
                            tracing::debug!(target: "mario::timing", stage = "sql", elapsed_us = started.elapsed().as_micros() as u64, success = final_result.is_ok());
                            final_result
                        }
                    };
                    let _ = cmd.reply.send(result);
                }
            })
        });
        receive(ready_rx)??;
        Ok(Self {
            commands: tx,
            lease: None,
            dirty: AtomicBool::new(false),
            hot_untested: AtomicBool::new(false),
        })
    }
    fn check_local_alive(&self) -> Result<()> {
        let (reply, rx) = mpsc::channel();
        self.commands
            .send(Command {
                kind: CommandKind::CheckLocalAlive,
                reply,
            })
            .map_err(|_| Error::Disconnected)?;
        receive(rx)?.map(|_| ())
    }
    fn ping_sync(&self) -> Result<()> {
        let (reply, rx) = mpsc::channel();
        self.commands
            .send(Command {
                kind: CommandKind::PingSync,
                reply,
            })
            .map_err(|_| Error::Disconnected)?;
        receive(rx)?.map(|_| ())
    }
    fn run(&self, sql: &str, values: Vec<Value>, batch: bool) -> Result<(usize, Vec<Row>)> {
        let clean_read = !batch && is_read_only_select(sql);
        if batch || mutates_session_state(sql) {
            self.dirty.store(true, Ordering::Release);
        }
        let was_hot_untested = self.hot_untested.swap(false, Ordering::AcqRel);
        let can_retry = clean_read || is_begin_only(sql);
        let allow_reconnect = was_hot_untested && can_retry;
        let verify_before_write = was_hot_untested && !can_retry;
        let result = self.run_inner(
            sql,
            values,
            batch,
            false,
            allow_reconnect,
            verify_before_write,
        );
        if result.is_err() {
            self.dirty.store(true, Ordering::Release);
        }
        result
    }
    fn run_inner(
        &self,
        sql: &str,
        values: Vec<Value>,
        batch: bool,
        preserve_statements: bool,
        allow_reconnect: bool,
        verify_before_write: bool,
    ) -> Result<(usize, Vec<Row>)> {
        let (reply, rx) = mpsc::channel();
        self.commands
            .send(Command {
                kind: CommandKind::Execute {
                    sql: sql.into(),
                    values,
                    batch,
                    preserve_statements,
                    allow_reconnect,
                    verify_before_write,
                },
                reply,
            })
            .map_err(|_| Error::Disconnected)?;
        receive(rx)?
    }
    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        self.run(sql, vec![], true).map(|_| ())
    }
    pub fn execute(&self, sql: &str, params: impl Params) -> Result<usize> {
        self.run(sql, params.values(), false).map(|r| r.0)
    }
    pub fn query_row<T>(
        &self,
        sql: &str,
        params: impl Params,
        f: impl FnOnce(&Row) -> Result<T>,
    ) -> Result<T> {
        let (_, rows) = self.run(sql, params.values(), false)?;
        f(rows.first().ok_or(Error::QueryReturnedNoRows)?)
    }
    pub fn prepare<'a>(&'a self, sql: &str) -> Result<Statement<'a>> {
        Ok(Statement {
            connection: self,
            sql: sql.into(),
        })
    }
    pub fn transaction(&mut self) -> Result<Transaction<'_>> {
        self.execute_batch("BEGIN")?;
        Ok(Transaction {
            connection: self,
            committed: false,
        })
    }
}
pub struct Statement<'a> {
    connection: &'a Connection,
    sql: String,
}
impl Statement<'_> {
    pub fn execute(&mut self, params: impl Params) -> Result<usize> {
        self.connection.execute(&self.sql, params)
    }
    pub fn query_map<T>(
        &mut self,
        params: impl Params,
        mut f: impl FnMut(&Row) -> Result<T>,
    ) -> Result<std::vec::IntoIter<Result<T>>> {
        Ok(self
            .connection
            .run(&self.sql, params.values(), false)?
            .1
            .iter()
            .map(&mut f)
            .collect::<Vec<_>>()
            .into_iter())
    }
}
pub struct Transaction<'a> {
    connection: &'a Connection,
    committed: bool,
}
impl std::ops::Deref for Transaction<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.connection
    }
}
impl Transaction<'_> {
    pub fn commit(mut self) -> Result<()> {
        self.connection.execute_batch("COMMIT")?;
        self.committed = true;
        Ok(())
    }
}
impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.connection.execute_batch("ROLLBACK");
        }
    }
}

#[derive(Debug)]
struct PgValue(Value);
impl postgres::types::ToSql for PgValue {
    fn to_sql(
        &self,
        ty: &postgres::types::Type,
        out: &mut bytes::BytesMut,
    ) -> std::result::Result<postgres::types::IsNull, Box<dyn std::error::Error + Sync + Send>>
    {
        use postgres::types::{IsNull, Type};
        match &self.0 {
            Value::Null => Ok(IsNull::Yes),
            Value::Text(v) => v.to_sql(ty, out),
            Value::Integer(v) => match *ty {
                Type::INT4 => i32::try_from(*v)?.to_sql(ty, out),
                Type::INT2 => i16::try_from(*v)?.to_sql(ty, out),
                Type::FLOAT8 => (*v as f64).to_sql(ty, out),
                _ => v.to_sql(ty, out),
            },
            Value::Real(v) => v.to_sql(ty, out),
            Value::TextArray(v) => v.to_sql(ty, out),
        }
    }
    fn accepts(_: &postgres::types::Type) -> bool {
        true
    }
    postgres::types::to_sql_checked!();
}
const MAX_PREPARED_STATEMENTS: usize = 128;

fn is_begin_only(sql: &str) -> bool {
    sql.trim()
        .trim_end_matches(';')
        .trim()
        .eq_ignore_ascii_case("BEGIN")
}

fn is_read_only_select(sql: &str) -> bool {
    let trimmed = sql.trim_start();
    let upper = trimmed.to_ascii_uppercase();
    let starts_select = upper.starts_with("SELECT ")
        || upper.starts_with("SELECT\n")
        || upper.starts_with("SELECT\t")
        || upper.starts_with("WITH ")
        || upper.starts_with("WITH\n")
        || upper.starts_with("WITH\t");
    starts_select
        && !mutates_session_state(&upper)
        && !upper.contains("INSERT ")
        && !upper.contains("INSERT\n")
        && !upper.contains("UPDATE ")
        && !upper.contains("UPDATE\n")
        && !upper.contains("DELETE ")
        && !upper.contains("DELETE\n")
        && !upper.contains("MERGE ")
        && !upper.contains("PG_TERMINATE_BACKEND")
        && !upper.contains("PG_CANCEL_BACKEND")
}

fn mutates_session_state(sql: &str) -> bool {
    let upper = sql.to_ascii_uppercase();
    upper.contains("BEGIN")
        || upper.contains("COMMIT")
        || upper.contains("ROLLBACK")
        || upper.contains("SAVEPOINT")
        || upper.contains("START TRANSACTION")
        || upper.contains("SET ")
        || upper.contains("RESET")
        || upper.contains("DISCARD")
        || upper.contains("TEMP")
        || upper.contains("PG_ADVISORY")
        || upper.contains("LOCK")
        || upper.contains("LISTEN")
        || upper.contains("PREPARE")
        || upper.contains("DEALLOCATE")
        || upper.contains("CREATE ")
        || upper.contains("ALTER ")
        || upper.contains("DROP ")
}

fn invalidates_prepared_statements(sql: &str) -> bool {
    let upper = sql.to_ascii_uppercase();
    upper.contains("DISCARD")
        || upper.contains("ALTER ")
        || upper.contains("DROP ")
        || upper.contains("CREATE ")
        || upper.contains("SET SEARCH_PATH")
}

fn run(
    client: &mut postgres::Client,
    statements: &mut HashMap<String, postgres::Statement>,
    sql: &str,
    values: Vec<Value>,
    batch: bool,
    preserve_statements: bool,
) -> Result<(usize, Vec<Row>)> {
    if batch {
        let should_clear = !preserve_statements && invalidates_prepared_statements(sql);
        let result = client.batch_execute(sql);
        if should_clear || result.is_err() {
            statements.clear();
        }
        result?;
        return Ok((0, vec![]));
    }
    let values = values.into_iter().map(PgValue).collect::<Vec<_>>();
    let params = values
        .iter()
        .map(|v| v as &(dyn postgres::types::ToSql + Sync))
        .collect::<Vec<_>>();
    let statement = if let Some(cached) = statements.get(sql) {
        cached.clone()
    } else {
        let prepared = client.prepare(sql)?;
        if statements.len() >= MAX_PREPARED_STATEMENTS {
            statements.clear();
        }
        statements.insert(sql.to_owned(), prepared.clone());
        prepared
    };
    if statement.columns().is_empty() {
        let affected = match client.execute(&statement, &params) {
            Ok(affected) => affected as usize,
            Err(error) => {
                statements.remove(sql);
                return Err(error.into());
            }
        };
        return Ok((affected, vec![]));
    }
    let raw_rows = match client.query(&statement, &params) {
        Ok(rows) => rows,
        Err(error) => {
            statements.remove(sql);
            return Err(error.into());
        }
    };
    let rows = raw_rows
        .into_iter()
        .map(|r| {
            use postgres::types::Type;
            let values = r
                .columns()
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let v = match *c.type_() {
                        Type::INT8 => r
                            .try_get::<_, Option<i64>>(i)
                            .map(|v| v.map(Value::Integer)),
                        Type::INT4 => r
                            .try_get::<_, Option<i32>>(i)
                            .map(|v| v.map(|v| Value::Integer(v.into()))),
                        Type::INT2 => r
                            .try_get::<_, Option<i16>>(i)
                            .map(|v| v.map(|v| Value::Integer(v.into()))),
                        Type::FLOAT8 => r.try_get::<_, Option<f64>>(i).map(|v| v.map(Value::Real)),
                        Type::BOOL => r
                            .try_get::<_, Option<bool>>(i)
                            .map(|v| v.map(|v| Value::Integer(v.into()))),
                        _ => r
                            .try_get::<_, Option<String>>(i)
                            .map(|v| v.map(Value::Text)),
                    }?;
                    Ok(v.unwrap_or(Value::Null))
                })
                .collect::<Result<_>>()?;
            Ok(Row { values })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((rows.len(), rows))
}

#[cfg(test)]
mod read_reuse_tests {
    use super::*;

    #[test]
    fn hot_read_only_reuse_skips_probe_and_full_reset_while_dirty_connections_reset() {
        let url = std::env::var("MARIO_TEST_DATABASE_URL").unwrap();
        let schema = format!("pool_reuse_{}", uuid::Uuid::new_v4().simple());
        let pool = ConnectionPool::new(url.clone(), 2);

        // First lease: pure read-only query.
        let first = pool.acquire(&schema).unwrap();
        let first_pid: i64 = first
            .query_row("SELECT pg_backend_pid()", [], |r| r.get(0))
            .unwrap();
        drop(first);
        assert_eq!(pool.0.resets_skipped.load(Ordering::Relaxed), 1);
        assert_eq!(pool.0.resets_executed.load(Ordering::Relaxed), 0);

        // Hot re-acquire (<10s) skips SELECT 1 probe and reuses the same backend.
        let second = pool.acquire(&schema).unwrap();
        let second_pid: i64 = second
            .query_row("SELECT pg_backend_pid()", [], |r| r.get(0))
            .unwrap();
        assert_eq!(second_pid, first_pid);
        assert_eq!(pool.0.probes_skipped.load(Ordering::Relaxed), 1);
        drop(second);
        assert_eq!(pool.0.resets_skipped.load(Ordering::Relaxed), 2);
        assert_eq!(pool.0.resets_executed.load(Ordering::Relaxed), 0);

        // Dirty lease (transaction + session mutation) must execute full reset on drop.
        let mut dirty = pool.acquire(&schema).unwrap();
        {
            let tx = dirty.transaction().unwrap();
            tx.execute_batch(
                "CREATE TEMP TABLE temp_dirty(id INT); SET statement_timeout TO '1s';",
            )
            .unwrap();
            // Drop without commit to ensure ROLLBACK + DISCARD TEMP + RESET ALL runs.
        }
        drop(dirty);
        assert_eq!(pool.0.resets_executed.load(Ordering::Relaxed), 1);

        // Next lease sees clean session state (no temp table, restored timeout).
        let after_dirty = pool.acquire(&schema).unwrap();
        let temp_exists: Option<String> = after_dirty
            .query_row("SELECT to_regclass('temp_dirty')::text", [], |r| r.get(0))
            .unwrap();
        assert!(temp_exists.is_none());
        let timeout: String = after_dirty
            .query_row("SHOW statement_timeout", [], |r| r.get(0))
            .unwrap();
        assert_eq!(timeout, "30s");
        drop(after_dirty);

        // Terminating an idle hot connection still transparently recovers even for BEGIN.
        let peer = Connection::postgres(&url, &schema).unwrap();
        assert!(peer
            .query_row("SELECT pg_terminate_backend($1)", [first_pid], |r| r
                .get::<_, bool>(0))
            .unwrap());
        let mut recovered = pool.acquire(&schema).unwrap();
        let tx = recovered.transaction().unwrap();
        let new_pid: i64 = tx
            .query_row("SELECT pg_backend_pid()", [], |r| r.get(0))
            .unwrap();
        tx.commit().unwrap();
        assert_ne!(new_pid, first_pid);
    }
}
