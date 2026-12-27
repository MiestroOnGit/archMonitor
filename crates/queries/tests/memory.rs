//! In a process of its own, because SQLite counts the memory of all databases together.

use archmonitor_queries::{Database, Limits, QueryError};

#[test]
fn a_query_that_collects_too_much_is_stopped() {
    let limits = Limits {
        megabytes: 20,
        ..Limits::default()
    };
    let mut database = Database::new(limits).unwrap();
    let query = "CREATE TEMP TABLE big AS
        WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100000000)
        SELECT i, 'a text that takes some memory' || i FROM n;";
    let result = database.run(query);
    assert!(matches!(result, Err(QueryError::Memory(20))), "{result:?}");
}
