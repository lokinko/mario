//! PostgreSQL boundary: repositories share dynamically typed rows over a dedicated client thread.
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError, RwLock, Weak};
use std::time::{Duration, Instant};
#[cfg(test)]
#[path = "storage_pool_tests.rs"]
mod pool_tests;
en! { #[derive(Debug, thiserror::Error)] pub enum Error { #[error("查询没有返回记录")] QueryReturnedNoRows, #[error("结果中没有第 {0} 列")] InvalidColumnIndex(usize), #[error("第 {index} 列无法转换：{message}")] Conversion { index: usize, message: String }, #[error("账号数据空间名称无效")] InvalidSchema, #[error("数据库连接已关闭")] Disconnected, #[error("{0}")] Postgres(#[from] postgres::Error), } }
impl Error {
    pub(crate) fn is_connection_broken(&self) -> bool {
        matches!(self, Self::Disconnected)
            || matches!(self, Self::Postgres(e) if e.is_closed() || e.code().is_some_and(|c| c.code().starts_with("08") || matches!(c.code(), "57P01" | "57P02" | "57P03")))
    }
}
pub type Result<T> = std::result::Result<T, Error>;
en! { #[derive(Debug, Clone, PartialEq)] pub enum Value { Null, Integer(i64), Real(f64), Text(String), TextArray(Vec<String>), } }
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
pub trait ToSql {
    fn to_value(&self) -> Value;
}
impl<T: ToSql + ?Sized> ToSql for &T {
    fn to_value(&self) -> Value {
        (**self).to_value()
    }
}
impl<T: ToSql> ToSql for Option<T> {
    fn to_value(&self) -> Value {
        self.as_ref().map_or(Value::Null, ToSql::to_value)
    }
}
pub trait FromSql: Sized {
    fn from_value(v: &Value) -> std::result::Result<Self, String>;
}
impl<T: FromSql> FromSql for Option<T> {
    fn from_value(v: &Value) -> std::result::Result<Self, String> {
        match v {
            Value::Null => Ok(None),
            o => T::from_value(o).map(Some),
        }
    }
}
fn mismatch(exp: &str, v: &Value) -> String {
    format!("期望 {exp}，实际为 {v:?}")
}
macro_rules! sql_types {
    (to: { $($t:ty => |$v:ident| $e:expr;)* } from: { $($ft:ty => |$fv:ident| $fe:expr;)* } ints: { $($it:ty),* }) => {
        $(impl ToSql for $t { fn to_value(&self) -> Value { let $v = self; $e } })*
        $(impl FromSql for $ft { fn from_value($fv: &Value) -> std::result::Result<Self, String> { $fe } })*
        $(
            impl ToSql for $it { fn to_value(&self) -> Value { i64::try_from(*self).map_or(Value::Real(*self as f64), Value::Integer) } }
            impl FromSql for $it {
                fn from_value(v: &Value) -> std::result::Result<Self, String> {
                    match v { Value::Integer(n) => <$it>::try_from(*n).map_err(|e| e.to_string()), o => Err(mismatch("整数", o)) }
                }
            }
        )*
    };
}
sql_types! {
    to: {
        Value => |v| v.clone();
        str => |v| Value::Text(v.to_owned());
        String => |v| Value::Text(v.clone());
        Vec<String> => |v| Value::TextArray(v.clone());
        [String] => |v| Value::TextArray(v.to_vec());
        f64 => |v| Value::Real(*v);
        bool => |v| Value::Integer((*v).into());
    }
    from: {
        Value => |v| Ok(v.clone());
        String => |v| match v { Value::Text(s) => Ok(s.clone()), o => Err(mismatch("文本", o)) };
        f64 => |v| match v { Value::Real(n) => Ok(*n), Value::Integer(n) => Ok(*n as f64), o => Err(mismatch("数值", o)) };
        bool => |v| match v { Value::Integer(n) => Ok(*n != 0), o => Err(mismatch("布尔整数", o)) };
    }
    ints: { i32, i64, u32, u64, usize }
}
pub trait FromRow: Sized {
    fn from_row(r: &Row) -> Result<Self>;
}
macro_rules! tuple_rows { ($($($i:tt : $t:ident),+;)*) => { $(impl<$($t: FromSql),+> FromRow for ($($t,)+) { fn from_row(r: &Row) -> Result<Self> { Ok(($(r.get($i)?,)+)) } })* }; }
tuple_rows! { 0: A, 1: B; 0: A, 1: B, 2: C; 0: A, 1: B, 2: C, 3: D; }
pub trait Params {
    fn values(self) -> Vec<Value>;
}
impl Params for [&dyn ToSql; 0] {
    fn values(self) -> Vec<Value> {
        vec![]
    }
}
impl Params for &[&dyn ToSql] {
    fn values(self) -> Vec<Value> {
        self.iter().map(|v| v.to_value()).collect()
    }
}
impl Params for Vec<Value> {
    fn values(self) -> Vec<Value> {
        self
    }
}
macro_rules! array_params { ($($n:expr),*) => { $(impl<T: ToSql> Params for [T; $n] { fn values(self) -> Vec<Value> { self.iter().map(ToSql::to_value).collect() } })* }; }
array_params!(1, 2, 3, 4, 5, 6, 7, 8);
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
            Ok(v) => Ok(Some(v)),
            Err(Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }
}
st! { pub struct Row { values: Vec<Value> } }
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
    let mt = tokio::runtime::Handle::try_current()
        .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
    let r = if mt {
        tokio::task::block_in_place(|| rx.recv())
    } else {
        rx.recv()
    };
    r.map_err(|_| Error::Disconnected)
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
st! {
    struct Command { kind: CommandKind, reply: Reply }
    pub struct Connection { commands: mpsc::Sender<Command>, lease: Option<Lease>, dirty: AtomicBool, in_tx: AtomicBool, broken: AtomicBool, hot_untested: AtomicBool, advisory_locks: AtomicUsize }
    struct Lease { pool: Weak<PoolInner>, schema: String }
    struct IdleConnection { commands: mpsc::Sender<Command>, schema: String, since: Instant }
    struct PoolInner { url: String, max_idle: usize, idle: Mutex<Vec<IdleConnection>>, migrated_schemas: RwLock<HashSet<String>>, probes_skipped: AtomicUsize, resets_skipped: AtomicUsize, resets_executed: AtomicUsize }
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
            probes_skipped: AtomicUsize::new(0),
            resets_skipped: AtomicUsize::new(0),
            resets_executed: AtomicUsize::new(0),
        }))
    }
    pub(crate) fn is_migrated(&self, schema: &str) -> bool {
        self.0
            .migrated_schemas
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(schema)
    }
    pub(crate) fn mark_migrated(&self, schema: &str) {
        self.0
            .migrated_schemas
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(schema.to_owned());
    }
    pub(crate) fn acquire(&self, schema: &str) -> Result<Connection> {
        let started = Instant::now();
        let idle = {
            let mut idle = lock(&self.0.idle);
            idle.retain(|e| e.since.elapsed() < Duration::from_secs(300));
            idle.iter()
                .rposition(|e| e.schema == schema)
                .map(|i| idle.swap_remove(i))
        };
        let (mut c, reused) = if let Some(entry) = idle {
            let hot = entry.since.elapsed() < HOT_CONNECTION_PROBE_SKIP;
            let conn = Connection::from_commands(entry.commands, hot);
            if hot && conn.check_local_alive().is_ok() {
                self.0.probes_skipped.fetch_add(1, Ordering::Relaxed);
                (conn, true)
            } else if !hot && conn.ping_sync().is_ok() {
                (conn, true)
            } else {
                (Connection::postgres(&self.0.url, schema)?, false)
            }
        } else {
            (Connection::postgres(&self.0.url, schema)?, false)
        };
        c.lease = Some(Lease {
            pool: Arc::downgrade(&self.0),
            schema: schema.into(),
        });
        tracing::debug!(target: "mario::timing", stage = "db_lease", elapsed_us = started.elapsed().as_micros() as u64, reused);
        Ok(c)
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        let (Some(lease), false) = (self.lease.take(), self.broken.load(Ordering::Acquire)) else {
            return;
        };
        let Some(pool) = lease.pool.upgrade() else {
            return;
        };
        let started = Instant::now();
        let full =
            self.dirty.load(Ordering::Acquire) || self.advisory_locks.load(Ordering::Acquire) > 0;
        let ok = if full {
            let reset = self.run_inner(
                &format!("ROLLBACK; DISCARD TEMP; SELECT pg_advisory_unlock_all(); RESET ALL; SET statement_timeout TO '30s'; SET search_path TO {}", lease.schema),
                vec![], true, true, false, false,
            );
            pool.resets_executed.fetch_add(1, Ordering::Relaxed);
            tracing::debug!(target: "mario::timing", stage = "db_reset", elapsed_us = started.elapsed().as_micros() as u64, dirty = true, success = reset.is_ok());
            reset.is_ok()
        } else {
            let alive = self.ping_sync().is_ok();
            if alive {
                pool.resets_skipped.fetch_add(1, Ordering::Relaxed);
            }
            tracing::debug!(target: "mario::timing", stage = "db_reset", elapsed_us = started.elapsed().as_micros() as u64, dirty = false, success = alive);
            alive
        };
        if !ok || pool.max_idle == 0 {
            return;
        }
        let mut idle = lock(&pool.idle);
        if idle.len() >= pool.max_idle {
            if let Some((i, _)) = idle.iter().enumerate().min_by_key(|(_, e)| e.since) {
                idle.swap_remove(i);
            }
        }
        idle.push(IdleConnection {
            commands: self.commands.clone(),
            schema: lease.schema,
            since: Instant::now(),
        });
    }
}
fn connect_bound(url: &str, schema: &str) -> Result<postgres::Client> {
    let s = Instant::now();
    let r = postgres::Client::connect(url, postgres::NoTls);
    tracing::debug!(target: "mario::timing", stage = "db_connect", elapsed_us = s.elapsed().as_micros() as u64, success = r.is_ok());
    let mut c = r?;
    let s = Instant::now();
    let r = c.batch_execute(&format!(
        "SET statement_timeout TO '30s'; BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('{schema}',0)); CREATE SCHEMA IF NOT EXISTS {schema}; COMMIT; SET search_path TO {schema};"
    ));
    tracing::debug!(target: "mario::timing", stage = "db_bind", elapsed_us = s.elapsed().as_micros() as u64, success = r.is_ok());
    r?;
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
        let ((tx, rx), (rtx, rrx)) = (mpsc::channel::<Command>(), mpsc::channel());
        let (url, schema, disp) = (
            url.to_owned(),
            schema.to_owned(),
            tracing::dispatcher::get_default(Clone::clone),
        );
        std::thread::spawn(move || {
            tracing::dispatcher::with_default(&disp, || {
                let mut client = match connect_bound(&url, &schema) {
                    Ok(c) => {
                        let _ = rtx.send(Ok(()));
                        c
                    }
                    Err(e) => {
                        let _ = rtx.send(Err(e));
                        return;
                    }
                };
                let mut stmts = HashMap::new();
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
                            let s = Instant::now();
                            let precheck = if verify_before_write {
                                match client.check_connection() {
                                    Ok(()) => None,
                                    Err(err) => {
                                        let mapped: Error = err.into();
                                        if mapped.is_connection_broken() {
                                            stmts.clear();
                                            match connect_bound(&url, &schema) {
                                                Ok(fresh) => {
                                                    client = fresh;
                                                    None
                                                }
                                                Err(re) => Some(re),
                                            }
                                        } else {
                                            Some(mapped)
                                        }
                                    }
                                }
                            } else {
                                None
                            };
                            let out = if let Some(err) = precheck {
                                Err(err)
                            } else {
                                match run(
                                    &mut client,
                                    &mut stmts,
                                    &sql,
                                    values.clone(),
                                    batch,
                                    preserve_statements,
                                ) {
                                    Err(err) if allow_reconnect && err.is_connection_broken() => {
                                        stmts.clear();
                                        match connect_bound(&url, &schema) {
                                            Ok(fresh) => {
                                                client = fresh;
                                                run(
                                                    &mut client,
                                                    &mut stmts,
                                                    &sql,
                                                    values,
                                                    batch,
                                                    preserve_statements,
                                                )
                                            }
                                            Err(re) => Err(re),
                                        }
                                    }
                                    other => other,
                                }
                            };
                            tracing::debug!(target: "mario::timing", stage = "sql", elapsed_us = s.elapsed().as_micros() as u64, success = out.is_ok());
                            out
                        }
                    };
                    let _ = cmd.reply.send(result);
                }
            })
        });
        receive(rrx)??;
        Ok(Self::from_commands(tx, false))
    }
    fn from_commands(commands: mpsc::Sender<Command>, hot_untested: bool) -> Self {
        Self {
            commands,
            lease: None,
            dirty: AtomicBool::new(false),
            in_tx: AtomicBool::new(false),
            broken: AtomicBool::new(false),
            hot_untested: AtomicBool::new(hot_untested),
            advisory_locks: AtomicUsize::new(0),
        }
    }
    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Acquire)
    }
    pub(crate) fn in_transaction(&self) -> bool {
        self.in_tx.load(Ordering::Acquire)
    }
    fn note_error(&self, e: &Error) {
        self.dirty.store(true, Ordering::Release);
        if e.is_connection_broken() {
            self.broken.store(true, Ordering::Release);
        }
    }
    pub(crate) fn execute_lock(&self, sql: &str, acquire: bool) -> Result<()> {
        let verify = self.hot_untested.swap(false, Ordering::AcqRel);
        self.run_inner(sql, vec![], true, true, false, verify)
            .map(|_| {
                if acquire {
                    self.advisory_locks.fetch_add(1, Ordering::AcqRel);
                } else {
                    let _ = self.advisory_locks.fetch_update(
                        Ordering::AcqRel,
                        Ordering::Acquire,
                        |d| Some(d.saturating_sub(1)),
                    );
                }
            })
            .inspect_err(|e| self.note_error(e))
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
        let was_hot = self.hot_untested.swap(false, Ordering::AcqRel);
        let can_retry = clean_read || is_begin_only(sql);
        self.run_inner(
            sql,
            values,
            batch,
            false,
            was_hot && can_retry,
            was_hot && !can_retry,
        )
        .inspect_err(|e| self.note_error(e))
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
    pub fn execute(&self, sql: &str, p: impl Params) -> Result<usize> {
        self.run(sql, p.values(), false).map(|r| r.0)
    }
    pub fn query_row<T>(
        &self,
        sql: &str,
        p: impl Params,
        f: impl FnOnce(&Row) -> Result<T>,
    ) -> Result<T> {
        f(self
            .run(sql, p.values(), false)?
            .1
            .first()
            .ok_or(Error::QueryReturnedNoRows)?)
    }
    pub fn query_opt<T>(
        &self,
        sql: &str,
        p: impl Params,
        f: impl FnOnce(&Row) -> Result<T>,
    ) -> Result<Option<T>> {
        self.query_row(sql, p, f).optional()
    }
    pub fn query_all<T>(
        &self,
        sql: &str,
        p: impl Params,
        mut f: impl FnMut(&Row) -> Result<T>,
    ) -> Result<Vec<T>> {
        self.run(sql, p.values(), false)?
            .1
            .iter()
            .map(&mut f)
            .collect()
    }
    pub fn query_rows<T: FromRow>(&self, sql: &str, p: impl Params) -> Result<Vec<T>> {
        self.query_all(sql, p, T::from_row)
    }
    pub fn query_json_opt<T: serde::de::DeserializeOwned>(
        &self,
        sql: &str,
        p: impl Params,
    ) -> crate::AppResult<Option<T>> {
        self.query_opt(sql, p, |r| r.get::<_, String>(0))?
            .map(|s| Ok(serde_json::from_str(&s)?))
            .transpose()
    }
    pub fn query_json_vec<T: serde::de::DeserializeOwned>(
        &self,
        sql: &str,
        p: impl Params,
    ) -> crate::AppResult<Vec<T>> {
        self.query_all(sql, p, |r| r.get::<_, String>(0))?
            .into_iter()
            .map(|s| Ok(serde_json::from_str(&s)?))
            .collect()
    }
    pub fn transaction(&mut self) -> Result<Transaction<'_>> {
        self.execute_batch("BEGIN")?;
        self.in_tx.store(true, Ordering::Release);
        Ok(Transaction {
            connection: self,
            committed: false,
        })
    }
}
st! { pub struct Transaction<'a> { connection: &'a Connection, committed: bool } }
impl std::ops::Deref for Transaction<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.connection
    }
}
impl Transaction<'_> {
    pub fn commit(mut self) -> Result<()> {
        let res = self.connection.execute_batch("COMMIT");
        self.connection.in_tx.store(false, Ordering::Release);
        res?;
        self.committed = true;
        Ok(())
    }
}
impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.connection.execute_batch("ROLLBACK");
            self.connection.in_tx.store(false, Ordering::Release);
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
    let u = sql.trim_start().to_ascii_uppercase();
    let starts = [
        "SELECT ", "SELECT\n", "SELECT\t", "WITH ", "WITH\n", "WITH\t",
    ]
    .iter()
    .any(|p| u.starts_with(p));
    const DISALLOWED: &[&str] = &[
        "INSERT ",
        "INSERT\n",
        "UPDATE ",
        "UPDATE\n",
        "DELETE ",
        "DELETE\n",
        "MERGE ",
        "PG_TERMINATE_BACKEND",
        "PG_CANCEL_BACKEND",
    ];
    starts && !mutates_session_state(&u) && !DISALLOWED.iter().any(|k| u.contains(k))
}
fn mutates_session_state(sql: &str) -> bool {
    let u = sql.to_ascii_uppercase();
    const STATEFUL: &[&str] = &[
        "BEGIN",
        "COMMIT",
        "ROLLBACK",
        "SAVEPOINT",
        "START TRANSACTION",
        "SET ",
        "RESET",
        "DISCARD",
        "TEMP",
        "PG_ADVISORY",
        "LOCK",
        "LISTEN",
        "PREPARE",
        "DEALLOCATE",
        "CREATE ",
        "ALTER ",
        "DROP ",
    ];
    STATEFUL.iter().any(|k| u.contains(k))
}
fn run(
    client: &mut postgres::Client,
    stmts: &mut HashMap<String, postgres::Statement>,
    sql: &str,
    values: Vec<Value>,
    batch: bool,
    preserve: bool,
) -> Result<(usize, Vec<Row>)> {
    if batch {
        let u = sql.to_ascii_uppercase();
        let clear = !preserve
            && ["DISCARD", "ALTER ", "DROP ", "CREATE ", "SET SEARCH_PATH"]
                .iter()
                .any(|k| u.contains(k));
        let res = client.batch_execute(sql);
        if clear || res.is_err() {
            stmts.clear();
        }
        return res.map(|_| (0, vec![])).map_err(Into::into);
    }
    let values: Vec<_> = values.into_iter().map(PgValue).collect();
    let params: Vec<_> = values
        .iter()
        .map(|v| v as &(dyn postgres::types::ToSql + Sync))
        .collect();
    let stmt = if let Some(s) = stmts.get(sql) {
        s.clone()
    } else {
        let s = client.prepare(sql)?;
        if stmts.len() >= MAX_PREPARED_STATEMENTS {
            stmts.clear();
        }
        stmts.insert(sql.to_owned(), s.clone());
        s
    };
    if stmt.columns().is_empty() {
        return client
            .execute(&stmt, &params)
            .map(|n| (n as usize, vec![]))
            .map_err(|e| {
                stmts.remove(sql);
                e.into()
            });
    }
    let raw = client.query(&stmt, &params).map_err(|e| {
        stmts.remove(sql);
        Error::from(e)
    })?;
    let rows = raw
        .into_iter()
        .map(|r| {
            use postgres::types::Type;
            let values = r
                .columns()
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let v = match *c.type_() {
                        Type::INT8 => r.try_get::<_, Option<i64>>(i)?.map(Value::Integer),
                        Type::INT4 => r
                            .try_get::<_, Option<i32>>(i)?
                            .map(|v| Value::Integer(v.into())),
                        Type::INT2 => r
                            .try_get::<_, Option<i16>>(i)?
                            .map(|v| Value::Integer(v.into())),
                        Type::FLOAT8 => r.try_get::<_, Option<f64>>(i)?.map(Value::Real),
                        Type::BOOL => r
                            .try_get::<_, Option<bool>>(i)?
                            .map(|v| Value::Integer(v.into())),
                        _ => r.try_get::<_, Option<String>>(i)?.map(Value::Text),
                    };
                    Ok(v.unwrap_or(Value::Null))
                })
                .collect::<Result<_>>()?;
            Ok(Row { values })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((rows.len(), rows))
}
pub(crate) struct ManagedGuard<'a>(MutexGuard<'a, (Connection, Instant)>);
impl std::ops::Deref for ManagedGuard<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.0 .0
    }
}
impl std::ops::DerefMut for ManagedGuard<'_> {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.0 .0
    }
}
st! { pub(crate) struct ManagedConn { inner: Mutex<(Connection, Instant)>, url: String, schema: String } }
impl ManagedConn {
    pub(crate) fn new(c: Connection, url: impl Into<String>, schema: impl Into<String>) -> Self {
        Self {
            inner: Mutex::new((c, Instant::now())),
            url: url.into(),
            schema: schema.into(),
        }
    }
    pub(crate) fn open(url: &str, schema: &str, init_sql: &str) -> Result<Self> {
        let mut c = Connection::postgres(url, schema)?;
        if !init_sql.is_empty() {
            let tx = c.transaction()?;
            tx.execute_batch(init_sql)?;
            tx.commit()?;
        }
        Ok(Self::new(c, url, schema))
    }
    pub(crate) fn conn(&self) -> Result<ManagedGuard<'_>> {
        let mut g = lock(&self.inner);
        if g.1.elapsed() >= Duration::from_secs(5) {
            if g.0
                .query_row("SELECT 1", [], |r| r.get::<_, i64>(0))
                .is_err()
            {
                g.0 = Connection::postgres(&self.url, &self.schema)?;
            }
            g.1 = Instant::now();
        }
        Ok(ManagedGuard(g))
    }
    pub(crate) fn read<T>(&self, mut f: impl FnMut(&Connection) -> Result<T>) -> Result<T> {
        let mut g = lock(&self.inner);
        let res = match f(&g.0) {
            Err(e) if e.is_connection_broken() => {
                g.0 = Connection::postgres(&self.url, &self.schema)?;
                f(&g.0)
            }
            o => o,
        }?;
        g.1 = Instant::now();
        Ok(res)
    }
}
#[cfg(test)]
mod read_reuse_tests {
    use super::*;
    #[test]
    fn hot_read_only_reuse_skips_probe_and_full_reset_while_dirty_connections_reset() {
        let url = std::env::var("MARIO_TEST_DATABASE_URL").unwrap();
        let schema = format!("pool_reuse_{}", uuid::Uuid::new_v4().simple());
        let pool = ConnectionPool::new(url.clone(), 2);
        let first = pool.acquire(&schema).unwrap();
        let first_pid: i64 = first
            .query_row("SELECT pg_backend_pid()", [], |r| r.get(0))
            .unwrap();
        drop(first);
        assert_eq!(
            (
                pool.0.resets_skipped.load(Ordering::Relaxed),
                pool.0.resets_executed.load(Ordering::Relaxed)
            ),
            (1, 0)
        );
        let second = pool.acquire(&schema).unwrap();
        assert_eq!(
            second
                .query_row("SELECT pg_backend_pid()", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            first_pid
        );
        assert_eq!(pool.0.probes_skipped.load(Ordering::Relaxed), 1);
        drop(second);
        assert_eq!(pool.0.resets_skipped.load(Ordering::Relaxed), 2);
        let mut dirty = pool.acquire(&schema).unwrap();
        {
            let tx = dirty.transaction().unwrap();
            tx.execute_batch(
                "CREATE TEMP TABLE temp_dirty(id INT); SET statement_timeout TO '1s';",
            )
            .unwrap();
        }
        drop(dirty);
        assert_eq!(pool.0.resets_executed.load(Ordering::Relaxed), 1);
        let after = pool.acquire(&schema).unwrap();
        assert!(after
            .query_row("SELECT to_regclass('temp_dirty')::text", [], |r| r
                .get::<_, Option<String>>(0))
            .unwrap()
            .is_none());
        assert_eq!(
            after
                .query_row("SHOW statement_timeout", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "30s"
        );
        drop(after);
        let peer = Connection::postgres(&url, &schema).unwrap();
        assert!(peer
            .query_row("SELECT pg_terminate_backend($1)", [first_pid], |r| r
                .get::<_, bool>(0))
            .unwrap());
        let mut rec = pool.acquire(&schema).unwrap();
        let tx = rec.transaction().unwrap();
        let new_pid: i64 = tx
            .query_row("SELECT pg_backend_pid()", [], |r| r.get(0))
            .unwrap();
        tx.commit().unwrap();
        assert_ne!(new_pid, first_pid);
    }
}
