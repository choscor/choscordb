use choscordb_sql_language::{
    FormatOptions, FormatStyle, Safety, SqlDialect, apply_row_limit, classify, format_sql,
    parse_elastic, reads_only, statement_ranges,
};

const CONSOLE: SqlDialect = SqlDialect::ElasticConsole;
const SCRIPT: &str = "# all orders\nGET /orders/_search\n{\n  \"size\": 5000,\n  \"note\": \"GET /x\"\n}\n\nget _cat/indices?v\nPOST /orders/_bulk\n{\"index\":{}}\n{\"a\":1}\n";

#[test]
fn each_request_is_one_statement_with_its_body() {
    let found: Vec<_> = statement_ranges(SCRIPT, CONSOLE)
        .into_iter()
        .map(|range| parse_elastic(&SCRIPT[range]).unwrap())
        .collect();
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].path, "/orders/_search");
    assert!(found[0].body.contains("GET /x"));
    assert_eq!(
        (found[1].method, found[1].path.as_str()),
        ("GET", "/_cat/indices?v")
    );
    assert_eq!(found[2].body, "{\"index\":{}}\n{\"a\":1}");
    assert!(parse_elastic("{\"query\": {}}").is_err());
}

#[test]
fn only_a_larger_size_is_lowered() {
    let search =
        |size: &str| format!("GET /orders/_search\n{{{size}\"query\":{{\"match_all\":{{}}}}}}");
    let limited = apply_row_limit(&search("\"size\":5000,"), 100, CONSOLE);
    assert_eq!(limited.sql, search("\"size\":100,"));
    assert_eq!(limited.applied, Some(100));
    assert_eq!(apply_row_limit(&search(""), 100, CONSOLE).applied, None);
    let scroll = "GET /orders/_search?scroll=5m\n{\"size\":1000}";
    assert_eq!(apply_row_limit(scroll, 100, CONSOLE).applied, None);
}

#[test]
fn text_that_the_driver_refuses_to_send_does_not_ask_first() {
    for text in ["SELECT * FROM orders", "not a request"] {
        assert!(parse_elastic(text).is_err(), "{text}");
        assert_eq!(classify(text, CONSOLE), Safety::Ordinary, "{text}");
        assert!(!reads_only(text, CONSOLE), "{text}");
    }
}

#[test]
fn requests_that_change_many_documents_ask_first() {
    for text in [
        "DELETE /orders",
        "POST /orders/_delete_by_query\n{}",
        "POST /_reindex\n{}",
        "PUT /_cluster/settings\n{}",
    ] {
        assert_eq!(
            classify(text, CONSOLE),
            Safety::ConfirmationRequired,
            "{text}"
        );
        assert!(!reads_only(text, CONSOLE), "{text}");
    }
    for text in [
        "GET /orders/_count",
        "POST /orders/_search\n{}",
        "POST /_sql\n{}",
    ] {
        assert_eq!(classify(text, CONSOLE), Safety::Ordinary, "{text}");
        assert!(reads_only(text, CONSOLE), "{text}");
    }
    assert_eq!(classify("DELETE /orders/_doc/1", CONSOLE), Safety::Ordinary);
    assert!(!reads_only("DELETE /orders/_doc/1", CONSOLE));
}

#[test]
fn a_format_keeps_the_order_of_the_fields_and_the_lines_of_a_bulk_request() {
    let options = FormatOptions {
        indent: 2,
        uppercase_keywords: true,
    };
    let pretty = format_sql(SCRIPT, CONSOLE, options, FormatStyle::Pretty).unwrap();
    assert_eq!(
        pretty,
        "# all orders\n\nGET /orders/_search\n{\n  \"size\": 5000,\n  \"note\": \"GET /x\"\n}\n\nGET _cat/indices?v\n\nPOST /orders/_bulk\n{\"index\":{}}\n{\"a\":1}"
    );
    assert_eq!(
        format_sql(&pretty, CONSOLE, options, FormatStyle::Pretty).unwrap(),
        pretty
    );
}
