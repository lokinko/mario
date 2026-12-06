#[cfg(test)]
mod tests {
    use super::super::*;
    fn q1<T: FromSql>(c: &Connection, sql: &str) -> T {
        c.query_row(sql, [], |r| r.get(0)).unwrap()
    }
    fn fixture(max_idle: usize) -> (ConnectionPool, String, String) {
        let account = crate::db::TestAccount::new();
        let schema: String = q1(&account.connection(), "SELECT current_schema()::text");
        let url = std::env::var("MARIO_TEST_DATABASE_URL").unwrap();
        (ConnectionPool::new(url.clone(), max_idle), schema, url)
    }
    fn pid(c: &Connection) -> i32 {
        q1(c, "SELECT pg_backend_pid()")
    }
    #[test]
    fn reuse_rolls_back_and_clears_locks_temp_objects_and_session_configuration() {
        let (pool, schema, url) = fixture(2);
        let c = pool.acquire(&schema).unwrap();
        let orig = pid(&c);
        c.execute_batch("CREATE TABLE saved(value BIGINT); INSERT INTO saved VALUES(1); CREATE TEMP TABLE temporary_secret(value TEXT)").unwrap();
        c.execute_batch(&format!("SELECT pg_advisory_lock(hashtextextended('{schema}',0)); SET statement_timeout='1s'; SET search_path TO public; BEGIN; INSERT INTO {schema}.saved VALUES(2)")).unwrap();
        drop(c);
        let c = pool.acquire(&schema).unwrap();
        assert_eq!(pid(&c), orig);
        assert_eq!(q1::<String>(&c, "SELECT current_schema()::text"), schema);
        assert_eq!(q1::<String>(&c, "SHOW statement_timeout"), "30s");
        assert_eq!(q1::<i64>(&c, "SELECT count(*) FROM saved"), 1);
        assert!(
            q1::<Option<String>>(&c, "SELECT to_regclass('pg_temp.temporary_secret')::text")
                .is_none()
        );
        let peer = Connection::postgres(&url, &schema).unwrap();
        assert!(q1::<bool>(
            &peer,
            &format!("SELECT pg_try_advisory_lock(hashtextextended('{schema}',0))")
        ));
        peer.execute_batch("SELECT pg_advisory_unlock_all()")
            .unwrap();
    }
    #[test]
    fn leases_are_exclusive_tenant_bound_and_idle_capacity_is_bounded() {
        let (pool, schema, _) = fixture(1);
        let (first, second) = (
            pool.acquire(&schema).unwrap(),
            pool.acquire(&schema).unwrap(),
        );
        assert_ne!(pid(&first), pid(&second));
        first.execute_batch("CREATE TABLE private_values(value TEXT); INSERT INTO private_values VALUES('private')").unwrap();
        let other = format!("user_{}", uuid::Uuid::new_v4().simple());
        let oc = pool.acquire(&other).unwrap();
        assert_eq!(q1::<String>(&oc, "SELECT current_schema()::text"), other);
        assert!(q1::<Option<String>>(&oc, "SELECT to_regclass('private_values')::text").is_none());
        let recent = pid(&oc);
        drop((first, second, oc));
        assert_eq!(pool.0.idle.lock().unwrap().len(), 1);
        assert_eq!(pid(&pool.acquire(&other).unwrap()), recent);
        assert!(pool.acquire("invalid-schema; SELECT 1").is_err());
    }
    #[test]
    fn broken_idle_or_active_connections_are_discarded_and_replaced() {
        let (pool, schema, url) = fixture(2);
        let peer = Connection::postgres(&url, &schema).unwrap();
        let c = pool.acquire(&schema).unwrap();
        let orig = pid(&c);
        drop(c);
        assert!(peer
            .query_row("SELECT pg_terminate_backend($1)", [orig], |r| r
                .get::<_, bool>(0))
            .unwrap());
        let c = pool.acquire(&schema).unwrap();
        let rep = pid(&c);
        assert_ne!(rep, orig);
        assert!(peer
            .query_row("SELECT pg_terminate_backend($1)", [rep], |r| r
                .get::<_, bool>(0))
            .unwrap());
        drop(c);
        assert!(pool.0.idle.lock().unwrap().is_empty());
        assert_ne!(pid(&pool.acquire(&schema).unwrap()), rep);
    }
    #[test]
    fn failed_transactions_are_rolled_back_before_reuse() {
        let (pool, schema, _) = fixture(1);
        let c = pool.acquire(&schema).unwrap();
        let orig = pid(&c);
        assert!(c.execute_batch("BEGIN; SELECT 'invalid'::BIGINT").is_err());
        drop(c);
        let c = pool.acquire(&schema).unwrap();
        assert_eq!((pid(&c), q1::<i64>(&c, "SELECT 42")), (orig, 42));
    }
    #[test]
    fn prepared_statement_cache_handles_ddl_invalidation_errors_and_capacity_eviction() {
        let (pool, schema, _) = fixture(2);
        let c = pool.acquire(&schema).unwrap();
        c.execute_batch("CREATE TABLE stmt_edge(id INTEGER PRIMARY KEY, label TEXT NOT NULL)")
            .unwrap();
        c.execute(
            "INSERT INTO stmt_edge(id, label) VALUES ($1, $2)",
            params![1, "first"],
        )
        .unwrap();
        for _ in 0..3 {
            assert_eq!(
                c.query_row("SELECT label FROM stmt_edge WHERE id = $1", [1], |r| r
                    .get::<_, String>(
                    0
                ))
                .unwrap(),
                "first"
            );
        }
        c.execute_batch("ALTER TABLE stmt_edge ADD COLUMN extra TEXT NOT NULL DEFAULT 'ok'")
            .unwrap();
        let pair: (String, String) = c
            .query_row(
                "SELECT label, extra FROM stmt_edge WHERE id = $1",
                [1],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((pair.0.as_str(), pair.1.as_str()), ("first", "ok"));
        assert!(c
            .query_row(
                "SELECT label FROM stmt_edge WHERE id = $1",
                ["not-an-int"],
                |r| r.get::<_, String>(0)
            )
            .is_err());
        assert_eq!(
            c.query_row("SELECT label FROM stmt_edge WHERE id = $1", [1], |r| r
                .get::<_, String>(
                0
            ))
            .unwrap(),
            "first"
        );
        for i in 0..(MAX_PREPARED_STATEMENTS + 16) {
            assert_eq!(q1::<i64>(&c, &format!("SELECT {i}::BIGINT")), i as i64);
        }
    }
    #[test]
    fn migrated_schema_cache_is_isolated_per_connection_pool() {
        let (a, schema, url) = fixture(2);
        let b = ConnectionPool::new(url, 2);
        assert!(!a.is_migrated(&schema) && !b.is_migrated(&schema));
        a.mark_migrated(&schema);
        assert!(a.is_migrated(&schema) && !b.is_migrated(&schema));
    }
}
