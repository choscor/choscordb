use choscordb_core::quick_search::{
    EditorLine, EditorScan, HistoryStep, MAX_QUICK_SEARCH_EDITOR_ROWS, QuickSearchNeedle,
    history_step,
};

fn score(query: &str, name: &str) -> Option<u32> {
    QuickSearchNeedle::new(query).score(name)
}

#[test]
fn closer_name_matches_rank_first() {
    let exact = score("sales orders", "Sales Orders").unwrap();
    let prefix = score("sales", "Sales Orders").unwrap();
    let substring = score("orders", "Sales Orders").unwrap();
    let words = score("sales ord", "Sales_Orders").unwrap();
    let subsequence = score("srdr", "Sales_Orders").unwrap();
    assert_eq!(exact, 0);
    assert!(exact < prefix && prefix < substring && substring < words);
    assert!(words < subsequence && subsequence < 100);
}

#[test]
fn later_and_longer_matches_rank_below_earlier_ones() {
    assert!(
        score("ord", "orders").unwrap() < score("ord", "orders_with_a_much_longer_name").unwrap()
    );
    assert!(score("ord", "x_orders").unwrap() < score("ord", "xxxxxxxxxxxxxxxx_orders").unwrap());
}

#[test]
fn unrelated_empty_and_unbounded_input_does_not_match() {
    assert_eq!(score("orders sales", "Sales Orders"), None);
    assert_eq!(score("sales xyz", "Sales Orders"), None);
    assert_eq!(score("", "Sales Orders"), None);
    assert_eq!(score("   ", "Sales Orders"), None);
    assert_eq!(score(&"x".repeat(129), "Sales Orders"), None);
    assert_eq!(score("sales", &"x".repeat(1025)), None);
    assert_eq!(score("sales", ""), None);
}

#[test]
fn separated_words_match_in_order_and_case_is_folded() {
    assert!(score("  sales   orders  ", "Sales.Orders").is_some());
    assert_eq!(score("ÉTÉ", "été"), Some(0));
}

mod palette {
    use choscordb_core::quick_search::{
        Destination, DestinationKind, MAX_QUICK_SEARCH_RESULTS, QuickSearchNeedle,
    };

    #[test]
    fn an_oversized_query_lists_no_destinations() {
        let rows = [
            row(DestinationKind::Object, "Object", "orders"),
            row(DestinationKind::OpenTab, "Tab", "Query 1"),
        ];
        let plan = QuickSearchNeedle::new(&"x".repeat(129)).plan(&rows, 2, 3);
        assert!(plan.destinations.is_empty());
        assert_eq!((plan.editor_rows, plan.history_rows), (2, 3));
    }

    #[test]
    fn objects_found_by_the_navigator_stay_listed_without_a_name_match() {
        let rows = [Destination {
            context: "public",
            ..row(DestinationKind::Object, "Object", "orders")
        }];
        assert_eq!(
            QuickSearchNeedle::new("zzz").plan(&rows, 0, 0).destinations,
            vec![0]
        );
    }

    fn row(
        kind: DestinationKind,
        group: &'static str,
        title: &'static str,
    ) -> Destination<'static> {
        Destination {
            kind,
            group,
            title,
            context: "",
            id: title,
        }
    }

    #[test]
    fn a_blank_query_lists_open_tabs_after_commands_and_objects_last() {
        let rows = [
            row(DestinationKind::Object, "Object", "orders"),
            row(DestinationKind::OpenTab, "Tab", "Query 1"),
            row(DestinationKind::Command, "Command", "Settings"),
        ];
        let plan = QuickSearchNeedle::new("  ").plan(&rows, 0, 0);
        assert_eq!(plan.destinations, vec![2, 1, 0]);
        assert!(!plan.more);
    }

    #[test]
    fn matches_rank_by_score_then_group_title_and_id() {
        let rows = [
            row(DestinationKind::Command, "Command", "Reorder columns"),
            row(DestinationKind::Object, "Object", "orders"),
            Destination {
                context: "orders",
                ..row(DestinationKind::Object, "Object", "line_items")
            },
            row(DestinationKind::OpenTab, "Tab", "unrelated"),
            row(DestinationKind::Command, "Command", "Order by"),
        ];
        let plan = QuickSearchNeedle::new("orders").plan(&rows, 0, 0);
        assert_eq!(plan.destinations, vec![2, 1, 0]);
    }

    #[test]
    fn the_palette_shows_a_bounded_number_of_rows_and_reports_more() {
        let rows: Vec<_> = (0..70)
            .map(|_| row(DestinationKind::Command, "Command", "Run"))
            .collect();
        let plan = QuickSearchNeedle::new("").plan(&rows, 6, 30);
        assert_eq!(plan.destinations.len(), 70);
        assert_eq!(plan.editor_rows, 6);
        assert_eq!(plan.history_rows, MAX_QUICK_SEARCH_RESULTS - 76);
        assert!(plan.more);
        let fits = QuickSearchNeedle::new("").plan(&rows[..4], 6, 30);
        assert_eq!(
            (fits.editor_rows, fits.history_rows, fits.more),
            (6, 30, false)
        );
    }
}

#[test]
fn the_status_lists_each_note_in_one_order() {
    use choscordb_core::quick_search::{QuickSearchStatus, status};
    let everything = QuickSearchStatus {
        editor_incomplete: true,
        history_incomplete: true,
        history_clearing: false,
        history_empty: true,
        no_results: false,
        filtered: true,
        recording_off: true,
        policy_error: "Policy failed.",
        object_status: "Objects are loading.",
        recent_status: "Recent items failed.",
        more: true,
    };
    assert_eq!(
        status(&everything),
        "Some SQL text was skipped. Refine the query to search again.  \
         History results are incomplete. Refine the query.  \
         No saved history matches this search.  \
         History recording is off. Saved history remains searchable.  \
         Policy failed.  Objects are loading.  Recent items failed.  \
         More results exist. Refine the query."
    );
    let clearing = QuickSearchStatus {
        history_clearing: true,
        history_empty: true,
        ..QuickSearchStatus::default()
    };
    assert_eq!(status(&clearing), "History is being cleared.");
    let unfiltered = QuickSearchStatus {
        history_empty: true,
        ..QuickSearchStatus::default()
    };
    assert_eq!(status(&unfiltered), "No saved history yet.");
    assert_eq!(status(&QuickSearchStatus::default()), "");
}

#[test]
fn an_empty_search_does_not_say_twice_that_nothing_matches() {
    use choscordb_core::quick_search::{QuickSearchStatus, status};
    let nothing = QuickSearchStatus {
        history_empty: true,
        no_results: true,
        filtered: true,
        ..QuickSearchStatus::default()
    };
    assert_eq!(status(&nothing), "");
}

#[test]
fn an_editor_scan_ends_when_a_line_is_longer_than_the_characters_that_are_left() {
    let mut scan = EditorScan::default();
    let mut lines = 0;
    while scan.can_read() {
        scan.begin_pass();
        while scan.pass_has_room() {
            lines += 1;
            if scan.offer_line(5000) == EditorLine::Stop {
                break;
            }
        }
        assert!(lines <= 300, "the scan must end");
    }
    assert_eq!(lines, 1024 * 1024 / 5000 + 1);
    assert!(scan.incomplete());
}

#[test]
fn an_editor_scan_reads_a_bounded_slice_for_each_pass() {
    let mut scan = EditorScan::default();
    for chars in [0, 10, 1000] {
        scan.begin_pass();
        let mut read = 0;
        while scan.pass_has_room() {
            assert_eq!(scan.offer_line(chars), EditorLine::Read);
            read += 1;
        }
        assert_eq!(read, if chars == 1000 { 17 } else { 80 });
    }
    assert!(!scan.incomplete());
}

#[test]
fn an_editor_scan_skips_long_lines_within_the_pass_limit() {
    let mut scan = EditorScan::default();
    let mut skipped = 0;
    scan.begin_pass();
    while scan.pass_has_room() {
        assert_eq!(scan.offer_line(8193), EditorLine::Skip);
        skipped += 1;
    }
    assert_eq!(skipped, 80);
    assert!(scan.incomplete());
}

#[test]
fn an_editor_scan_stops_at_the_row_limit_and_reports_text_that_it_did_not_read() {
    let mut scan = EditorScan::default();
    scan.keep_rows(MAX_QUICK_SEARCH_EDITOR_ROWS - 1);
    assert_eq!(scan.row_room(), 1);
    assert!(scan.can_read() && !scan.incomplete());
    scan.keep_rows(5);
    assert_eq!(scan.row_room(), 0);
    assert!(!scan.can_read() && scan.incomplete());

    let mut complete = EditorScan::default();
    complete.finish(false);
    assert!(!complete.incomplete());
    complete.finish(true);
    assert!(complete.incomplete());
}

#[test]
fn a_history_search_continues_only_when_the_cursor_moves_and_rows_are_missing() {
    assert_eq!(
        history_step(4, true, 10, 20),
        HistoryStep::Continue { rows: 26 }
    );
    assert_eq!(
        history_step(4, false, 10, 20),
        HistoryStep::Finished { incomplete: false }
    );
    assert_eq!(
        history_step(30, true, 10, 20),
        HistoryStep::Finished { incomplete: true }
    );
    for stalled in [0, 10] {
        assert_eq!(
            history_step(4, true, 10, stalled),
            HistoryStep::Stopped("History search stopped. Retry the query.".into())
        );
    }
}
