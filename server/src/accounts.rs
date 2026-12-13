//! Self-hosted account/session authority with optional verified external identity.
pub(crate) mod activity;
mod openai;
use crate::storage::{params, Connection, ManagedConn, ManagedGuard};
use crate::{AppError, AppResult};
use argon2::password_hash::{rand_core::OsRng, SaltString};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
pub(crate) use openai::{OpenAiAttempt, OpenAiIdentity};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{atomic::AtomicUsize, RwLock};
use std::time::{Duration, Instant};
const AUTH_SCHEMA: &str = "mario_auth";
const DUMMY_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const SESSION_CACHE_TTL: Duration = Duration::from_secs(45);
const MAX_SESSION_CACHE_ENTRIES: usize = 512;
const AUTH_READ_POOL_IDLE: usize = 8;
st! {
    #[derive(Clone)] struct CachedSession { user_id: String, is_superuser: bool, expires_at: i64, cached_at: Instant }
    pub struct Accounts { db: ManagedConn, read_pool: crate::storage::ConnectionPool, session_cache: RwLock<HashMap<String, CachedSession>>, auth_db_queries: AtomicUsize, #[cfg(test)] pub url: String, schema: String }
}
ddto! { #[serde(rename_all = "camelCase", deny_unknown_fields)] pub struct Credentials { pub email: String, pub password: String } }
sdto! { pub struct Session { pub token: String, pub user_id: String, pub email: String, pub expires_at: i64 } }
impl Accounts {
    fn conn(&self) -> AppResult<ManagedGuard<'_>> {
        Ok(self.db.conn()?)
    }
    pub fn open(url: String) -> AppResult<Self> {
        Self::open_schema(url, AUTH_SCHEMA.into())
    }
    fn open_schema(url: String, schema: String) -> AppResult<Self> {
        let c = Connection::postgres(&url, &schema)?;
        c.execute_batch(&format!(
            "SELECT pg_advisory_lock(hashtextextended('{schema}',0)); CREATE TABLE IF NOT EXISTS users(id TEXT PRIMARY KEY,email TEXT NOT NULL UNIQUE,password_hash TEXT NOT NULL); CREATE TABLE IF NOT EXISTS sessions(token_hash TEXT PRIMARY KEY,user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,expires_at BIGINT NOT NULL); CREATE INDEX IF NOT EXISTS session_expiry ON sessions(expires_at); DO $$ BEGIN IF NOT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_schema=current_schema() AND table_name='users' AND column_name='is_superuser') THEN ALTER TABLE users ADD COLUMN is_superuser BOOLEAN NOT NULL DEFAULT FALSE; UPDATE users SET is_superuser=TRUE WHERE email='lokinko.cs@gmail.com'; END IF; END $$; ALTER TABLE users ADD COLUMN IF NOT EXISTS created_at BIGINT; ALTER TABLE users ALTER COLUMN created_at SET DEFAULT EXTRACT(EPOCH FROM NOW())::BIGINT; CREATE TABLE IF NOT EXISTS login_limits(email TEXT PRIMARY KEY, attempts INTEGER NOT NULL, reset_at BIGINT NOT NULL); CREATE TABLE IF NOT EXISTS external_identities(issuer TEXT NOT NULL,client_id TEXT NOT NULL,subject TEXT NOT NULL,user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,PRIMARY KEY(issuer,client_id,subject)); CREATE INDEX IF NOT EXISTS external_identity_user ON external_identities(user_id); CREATE TABLE IF NOT EXISTS openai_login_attempts(state_hash TEXT PRIMARY KEY,browser_hash TEXT NOT NULL,verifier TEXT NOT NULL,nonce TEXT NOT NULL,client_id TEXT NOT NULL,redirect_uri TEXT NOT NULL,link_session TEXT,expires_at BIGINT NOT NULL); CREATE INDEX IF NOT EXISTS openai_attempt_expiry ON openai_login_attempts(expires_at); CREATE TABLE IF NOT EXISTS openai_login_results(result_hash TEXT PRIMARY KEY,browser_hash TEXT NOT NULL,session_hash TEXT,expires_at BIGINT NOT NULL); CREATE INDEX IF NOT EXISTS openai_result_expiry ON openai_login_results(expires_at);"
        ))?;
        activity::initialize(&c)?;
        c.execute_batch(&format!(
            "SELECT pg_advisory_unlock(hashtextextended('{schema}',0));"
        ))?;
        let read_pool = crate::storage::ConnectionPool::new(url.clone(), AUTH_READ_POOL_IDLE);
        Ok(Self {
            db: ManagedConn::new(c, &url, &schema),
            read_pool,
            session_cache: RwLock::new(HashMap::new()),
            auth_db_queries: AtomicUsize::new(0),
            #[cfg(test)]
            url,
            schema,
        })
    }
    pub(crate) fn user_ids(&self) -> AppResult<Vec<String>> {
        Ok(self
            .conn()?
            .query_all("SELECT id FROM users ORDER BY id", [], |r| r.get(0))?)
    }
    pub fn register(&self, input: &Credentials) -> AppResult<Session> {
        let (email, hash, id) = (
            validate(input)?,
            hash_password(&input.password)?,
            uuid::Uuid::new_v4().to_string(),
        );
        let c = self.conn()?;
        reject!(c.execute("INSERT INTO users(id,email,password_hash) VALUES ($1,$2,$3) ON CONFLICT(email) DO NOTHING", params![id, email, hash])? == 0, "无法注册该账户");
        self.session(&c, &id, &email)
    }
    pub fn login(&self, input: &Credentials) -> AppResult<Session> {
        let email = validate(input)?;
        let c = self.conn()?;
        let now = chrono::Utc::now().timestamp();
        c.execute("DELETE FROM login_limits WHERE reset_at<$1", [now])?;
        let attempts = c.query_row("INSERT INTO login_limits(email,attempts,reset_at) VALUES ($1,1,$2) ON CONFLICT(email) DO UPDATE SET attempts=login_limits.attempts+1 RETURNING attempts", params![email, now + 60], |r| r.get::<_, i64>(0))?;
        reject!(attempts > 10, RateLimit, "登录尝试过多，请一分钟后重试");
        let found = c.query_row(
            "SELECT id,password_hash FROM users WHERE email=$1",
            [email.as_str()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        );
        drop(c);
        let (id, hash) = found.unwrap_or_else(|_| (String::new(), DUMMY_HASH.into()));
        let valid = PasswordHash::new(&hash).ok().is_some_and(|h| {
            Argon2::default()
                .verify_password(input.password.as_bytes(), &h)
                .is_ok()
        });
        reject!(!valid || id.is_empty(), Auth, "邮箱或密码错误");
        let mut c = self.conn()?;
        let tx = c.transaction()?;
        let current = tx.query_row(
            "SELECT password_hash FROM users WHERE id=$1 FOR UPDATE",
            [id.as_str()],
            |r| r.get::<_, String>(0),
        )?;
        reject!(current != hash, Auth, "密码已更新，请重新登录");
        let session = self.session(&tx, &id, &email)?;
        tx.commit()?;
        Ok(session)
    }
    fn session(&self, c: &Connection, id: &str, email: &str) -> AppResult<Session> {
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let now = chrono::Utc::now().timestamp();
        let expires_at = now + 7 * 24 * 3600;
        c.execute("DELETE FROM sessions WHERE expires_at<$1", [now])?;
        c.execute(
            "INSERT INTO sessions(token_hash,user_id,expires_at) VALUES ($1,$2,$3)",
            params![digest(&token), id, expires_at],
        )?;
        Ok(Session {
            token,
            user_id: id.into(),
            email: email.into(),
            expires_at,
        })
    }
    pub fn authenticate(&self, token: &str) -> AppResult<String> {
        Ok(self.authenticate_with_role(token)?.0)
    }
    pub(crate) fn authenticate_with_role(&self, token: &str) -> AppResult<(String, bool)> {
        let token_hash = digest(token);
        let now = chrono::Utc::now().timestamp();
        if let Some(cached) = self
            .session_cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&token_hash)
            .cloned()
        {
            if cached.cached_at.elapsed() < SESSION_CACHE_TTL && cached.expires_at > now {
                return Ok((cached.user_id, cached.is_superuser));
            }
        }
        self.auth_db_queries
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let query = |c: &Connection| {
            c.query_row(
                "SELECT s.user_id, u.is_superuser, s.expires_at FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash=$1 AND s.expires_at>$2",
                params![token_hash.as_str(), now],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, bool>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
        };
        let conn = self.read_pool.acquire(&self.schema)?;
        let res = match query(&conn) {
            Err(e) if e.is_connection_broken() => {
                drop(conn);
                query(&self.read_pool.acquire(&self.schema)?)
            }
            other => other,
        };
        let (user_id, is_superuser, expires_at) = res.map_err(|e| match e {
            crate::storage::Error::QueryReturnedNoRows => AppError::Auth("请重新登录".into()),
            e => e.into(),
        })?;
        let mut cache = self
            .session_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.len() >= MAX_SESSION_CACHE_ENTRIES {
            cache.retain(|_, e| e.cached_at.elapsed() < SESSION_CACHE_TTL && e.expires_at > now);
            if cache.len() >= MAX_SESSION_CACHE_ENTRIES {
                if let Some(oldest) = cache
                    .iter()
                    .min_by_key(|(_, e)| e.cached_at)
                    .map(|(k, _)| k.clone())
                {
                    cache.remove(&oldest);
                }
            }
        }
        cache.insert(
            token_hash,
            CachedSession {
                user_id: user_id.clone(),
                is_superuser,
                expires_at,
                cached_at: Instant::now(),
            },
        );
        Ok((user_id, is_superuser))
    }
    #[cfg(test)]
    pub(crate) fn is_superuser(&self, user_id: &str) -> AppResult<bool> {
        let conn = self.read_pool.acquire(&self.schema)?;
        Ok(conn.query_row(
            "SELECT is_superuser FROM users WHERE id=$1",
            [user_id],
            |r| r.get(0),
        )?)
    }
    #[cfg(test)]
    pub(crate) fn auth_db_queries(&self) -> usize {
        self.auth_db_queries
            .load(std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(test)]
    pub(crate) fn expire_session_cache_for_test(&self) {
        let expired = Instant::now() - SESSION_CACHE_TTL - Duration::from_secs(1);
        for entry in self
            .session_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values_mut()
        {
            entry.cached_at = expired;
        }
    }
    pub fn logout(&self, token: &str) -> AppResult<()> {
        let token_hash = digest(token);
        self.conn()?.execute(
            "DELETE FROM sessions WHERE token_hash=$1",
            [token_hash.as_str()],
        )?;
        self.session_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&token_hash);
        Ok(())
    }
    pub fn reset_password(&self, email: &str, password: &str) -> AppResult<()> {
        let email = validate(&Credentials {
            email: email.into(),
            password: password.into(),
        })?;
        let hash = hash_password(password)?;
        let mut c = self.conn()?;
        let tx = c.transaction()?;
        let id = tx
            .query_row("SELECT id FROM users WHERE email=$1", [email], |r| {
                r.get::<_, String>(0)
            })
            .map_err(|_| AppError::NotFound("账户不存在".into()))?;
        tx.execute(
            "UPDATE users SET password_hash=$1 WHERE id=$2",
            params![hash, id],
        )?;
        tx.execute("DELETE FROM sessions WHERE user_id=$1", [id.as_str()])?;
        tx.commit()?;
        self.session_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|_, entry| entry.user_id != id);
        Ok(())
    }
}
fn hash_password(password: &str) -> AppResult<String> {
    Argon2::default()
        .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
        .map(|h| h.to_string())
        .map_err(|_| AppError::Validation("密码处理失败".into()))
}
fn digest(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}
fn validate(input: &Credentials) -> AppResult<String> {
    let email = input.email.trim().to_lowercase();
    reject!(
        email.len() > 254
            || !email.contains('@')
            || email.chars().any(char::is_whitespace)
            || !(12..=256).contains(&input.password.len()),
        "请输入有效邮箱及 12–256 字节密码"
    );
    Ok(email)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn accounts() -> Accounts {
        let url = std::env::var("MARIO_TEST_DATABASE_URL").expect("MARIO_TEST_DATABASE_URL");
        Accounts::open_schema(url, format!("auth_{}", uuid::Uuid::new_v4().simple())).unwrap()
    }
    #[test]
    fn accounts_auth_revocation_expiry_and_superuser_migration() {
        assert!(PasswordHash::new(DUMMY_HASH).is_ok());
        let url = std::env::var("MARIO_TEST_DATABASE_URL").expect("MARIO_TEST_DATABASE_URL");
        let schema = format!("auth_{}", uuid::Uuid::new_v4().simple());
        let raw = Connection::postgres(&url, &schema).unwrap();
        raw.execute_batch("CREATE TABLE users(id TEXT PRIMARY KEY,email TEXT NOT NULL UNIQUE,password_hash TEXT NOT NULL); INSERT INTO users VALUES ('u1','lokinko.cs@gmail.com','x');").unwrap();
        drop(raw);
        let a = Accounts::open_schema(url, schema).unwrap();
        let owner = a
            .session(&a.conn().unwrap(), "u1", "lokinko.cs@gmail.com")
            .unwrap();
        let creds = |pw: &str| Credentials {
            email: "other@example.test".into(),
            password: pw.into(),
        };
        let other = a.register(&creds("long-password-1234")).unwrap();
        assert!(a.authenticate_with_role(&owner.token).unwrap().1);
        assert!(!a.authenticate_with_role(&other.token).unwrap().1);
        assert!(a.is_superuser("u1").unwrap());
        a.conn()
            .unwrap()
            .execute(
                "UPDATE sessions SET expires_at=0 WHERE token_hash=$1",
                [&digest(&other.token)],
            )
            .unwrap();
        a.expire_session_cache_for_test();
        assert!(a.authenticate(&other.token).is_err());
        let relogin = a.login(&creds("long-password-1234")).unwrap();
        assert!(a.authenticate(&relogin.token).is_ok());
        a.reset_password("other@example.test", "new-strong-password-99")
            .unwrap();
        assert!(a.authenticate(&relogin.token).is_err());
        assert!(a.login(&creds("new-strong-password-99")).is_ok());
    }
    #[test]
    fn authenticate_with_role_caches_sessions_invalidates_and_recovers() {
        let a = accounts();
        let replica = Accounts::open_schema(a.url.clone(), a.schema.clone()).unwrap();
        let c = Credentials {
            email: "auth-cache@example.test".into(),
            password: "long-password-1234".into(),
        };
        let first = a.register(&c).unwrap();
        let second = a.login(&c).unwrap();
        assert_eq!(a.auth_db_queries(), 0);
        for _ in 0..4 {
            assert_eq!(
                a.authenticate_with_role(&first.token).unwrap(),
                (first.user_id.clone(), false)
            );
        }
        assert_eq!(a.auth_db_queries(), 1);
        assert_eq!(
            a.authenticate_with_role(&second.token).unwrap(),
            (first.user_id.clone(), false)
        );
        assert_eq!(a.auth_db_queries(), 2);
        a.logout(&first.token).unwrap();
        assert!(a.authenticate_with_role(&first.token).is_err());
        assert_eq!(
            a.authenticate_with_role(&second.token).unwrap().0,
            first.user_id
        );
        assert!(!replica.authenticate_with_role(&second.token).unwrap().1);
        a.conn()
            .unwrap()
            .execute(
                "UPDATE users SET is_superuser=TRUE WHERE id=$1",
                [first.user_id.as_str()],
            )
            .unwrap();
        replica.expire_session_cache_for_test();
        assert!(replica.authenticate_with_role(&second.token).unwrap().1);
        a.reset_password("auth-cache@example.test", "new-long-password-5678")
            .unwrap();
        assert!(a.authenticate_with_role(&second.token).is_err());
        replica.expire_session_cache_for_test();
        assert!(replica.authenticate_with_role(&second.token).is_err());
    }
}
