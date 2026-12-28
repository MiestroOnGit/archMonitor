//! What a query answers, and that a hostile one ends with an error.

use archmonitor_queries::{Answer, Cell, Database, Limits, QueryError};
use std::time::{Duration, Instant};

fn database(limits: Limits) -> Database {
    let mut database = Database::new(limits).unwrap();
    let rows = (0..2_000).map(|number| [Cell::Number(number), Cell::Text("name")]);
    database
        .add_table("item", ["number", "name"], rows)
        .unwrap();
    database
}

fn quick() -> Limits {
    Limits {
        time: Duration::from_millis(200),
        ..Limits::default()
    }
}

#[test]
fn a_script_returns_the_rows_of_its_last_query() {
    let mut database = Database::new(Limits::default()).unwrap();
    let rows = [
        [Cell::Text("a"), Cell::Flag(true), Cell::Number(3)],
        [Cell::Text("b"), Cell::Flag(false), Cell::Missing],
    ];
    database
        .add_table("item", ["name", "is_new", "size"], rows)
        .unwrap();
    let script = "CREATE TEMP TABLE picked AS SELECT name, size, is_new FROM item;
                  -- A comment between them.
                  SELECT * FROM picked ORDER BY name;";
    let expected = [
        [
            Answer::Text("a".into()),
            Answer::Number(3),
            Answer::Number(1),
        ],
        [Answer::Text("b".into()), Answer::Missing, Answer::Number(0)],
    ];
    assert_eq!(database.run(script).unwrap(), expected);
}

#[test]
fn a_query_that_does_not_end_is_stopped() {
    let endless =
        "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n";
    let product =
        "SELECT count(*) FROM item a, item b, item c, item d WHERE a.number + b.number > c.number";
    for query in [endless, product] {
        let start = Instant::now();
        let result = database(quick()).run(query);
        assert!(matches!(result, Err(QueryError::Time(_))), "{result:?}");
        assert!(start.elapsed() < Duration::from_secs(20));
    }
}

#[test]
fn the_clock_starts_again_for_each_query() {
    let mut database = database(quick());
    std::thread::sleep(Duration::from_millis(300));
    assert!(database.run("SELECT count(*) FROM item").is_ok());
}

#[test]
fn a_wrong_name_is_an_error() {
    let error = database(Limits::default())
        .run("SELECT * FROM itemz")
        .unwrap_err();
    assert_eq!(error.to_string(), "no such table: itemz");
}
