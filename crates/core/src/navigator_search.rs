use crate::{quick_search::QuickSearchNeedle, text_filter::TextFilter};
use choscordb_driver_api::{
    NAVIGATOR_SEARCH_BUDGET as BUDGET, RecoveryHint, object_kind_traits, recovery_hint,
};

enum Text {
    Objects(QuickSearchNeedle),
    Filter(TextFilter),
}

impl Text {
    fn accepts(&self, node: &SearchNode<'_>) -> bool {
        match self {
            Self::Objects(needle) => {
                !object_kind_traits(node.kind).connection
                    && (needle.score(node.name).is_some()
                        || needle.score(node.qualified_name).is_some())
            }
            Self::Filter(filter) => filter.matches(node.name),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SearchNode<'a> {
    pub kind: &'a str,
    pub name: &'a str,
    pub qualified_name: &'a str,
    pub error: &'a str,
    pub loading: bool,
    pub has_more: bool,
    pub resumed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchStep {
    Skip,
    Children,
    Load,
    LimitReached,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visit {
    pub matches: bool,
    pub step: SearchStep,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchSummary {
    pub message: String,
    pub incomplete: bool,
    pub searching: bool,
}

pub struct NavigatorSearch {
    text: Text,
    visits: u32,
    requests: u32,
    results: u32,
    waiting: bool,
    loading: bool,
    limited: bool,
    node_failed: bool,
    error: String,
}

const SEARCHING_OBJECTS: &str = "Searching objects…";
pub const NO_CONNECTION_TO_SEARCH: &str = "Select an available connection to search objects.";

impl NavigatorSearch {
    fn new(text: Text) -> Self {
        Self {
            text,
            visits: 0,
            requests: 0,
            results: 0,
            waiting: true,
            loading: false,
            limited: false,
            node_failed: false,
            error: String::new(),
        }
    }

    pub fn objects(query: &str) -> Self {
        Self::new(Text::Objects(QuickSearchNeedle::new(query)))
    }

    pub fn filter(text: &str) -> Self {
        Self::new(Text::Filter(TextFilter::new(text)))
    }

    fn limits(&self) -> (u32, u32) {
        match self.text {
            Text::Objects(_) => (BUDGET.quick_visits, BUDGET.quick_requests),
            Text::Filter(_) => (BUDGET.filter_visits, BUDGET.filter_requests),
        }
    }

    pub fn walk_later(&mut self) {
        self.waiting = true;
    }

    pub fn start_walk(&mut self) {
        self.waiting = false;
        self.visits = 0;
        self.results = 0;
        self.loading = false;
        self.limited = false;
        self.node_failed = false;
        if matches!(self.text, Text::Objects(_)) {
            self.error.clear();
        }
    }

    fn limit(&mut self, matches: bool) -> Visit {
        self.limited = true;
        Visit {
            matches,
            step: SearchStep::LimitReached,
        }
    }

    pub fn visit(&mut self, node: &SearchNode<'_>) -> Visit {
        let (most_visits, most_requests) = self.limits();
        let mut matches = false;
        self.waiting = false;
        if !node.resumed {
            self.visits += 1;
            if self.visits > most_visits {
                return self.limit(false);
            }
            self.loading |= node.loading;
            if node.kind == "load_more" {
                return Visit {
                    matches,
                    step: SearchStep::Skip,
                };
            }
            matches = self.text.accepts(node);
            if let Text::Filter(_) = self.text
                && !object_kind_traits(node.kind).search_descends
            {
                return Visit {
                    matches,
                    step: SearchStep::Skip,
                };
            }
        }
        if !node.error.is_empty() {
            self.node_failed = true;
            if self.error.is_empty() && matches!(self.text, Text::Objects(_)) {
                node.error.clone_into(&mut self.error);
            }
        }
        if !node.has_more {
            return Visit {
                matches,
                step: SearchStep::Children,
            };
        }
        if self.requests >= most_requests {
            return self.limit(matches);
        }
        self.requests += 1;
        self.waiting = true;
        Visit {
            matches,
            step: SearchStep::Load,
        }
    }

    pub fn keep_result(&mut self) -> bool {
        if self.results >= BUDGET.quick_results {
            self.limited = true;
            return false;
        }
        self.results += 1;
        true
    }

    pub fn load_failed(&mut self, error: &str) {
        error.clone_into(&mut self.error);
    }

    pub fn summary(&self) -> SearchSummary {
        if self.waiting {
            return SearchSummary {
                message: SEARCHING_OBJECTS.into(),
                incomplete: true,
                searching: true,
            };
        }
        let hint = recovery_hint(RecoveryHint::RefineOrRetry);
        let failed = self.node_failed || !self.error.is_empty();
        let message = match (&self.text, self.error.as_str()) {
            (Text::Objects(_), _) if self.limited => {
                "Object search incomplete: limit reached. Refine the query.".into()
            }
            (Text::Filter(_), _) if self.limited => {
                "Search incomplete: limit reached. Refine the text.".into()
            }
            (Text::Objects(_), "") if self.loading => SEARCHING_OBJECTS.into(),
            (Text::Filter(_), "") if self.loading || self.node_failed => {
                format!("Search incomplete. {hint}")
            }
            (_, "") => String::new(),
            (Text::Objects(_), error) => format!("Object search incomplete: {error}. {hint}"),
            (Text::Filter(_), error) => format!("Search incomplete: {error}. {hint}"),
        };
        SearchSummary {
            message,
            incomplete: self.limited || self.loading || failed,
            searching: self.loading && !self.limited && !failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(name: &str) -> SearchNode<'_> {
        SearchNode {
            kind: "table",
            name,
            ..SearchNode::default()
        }
    }

    #[test]
    fn a_quick_search_matches_objects_but_not_the_connection() {
        let mut search = NavigatorSearch::objects("orders");
        assert!(search.visit(&table("orders")).matches);
        assert!(!search.visit(&table("people")).matches);
        let connection = SearchNode {
            kind: "connection",
            ..table("orders")
        };
        assert!(!search.visit(&connection).matches);
        assert_eq!(search.summary(), SearchSummary::default());
    }

    #[test]
    fn a_filter_opens_only_nodes_that_contain_objects() {
        let mut search = NavigatorSearch::filter("orders");
        let closed = SearchNode {
            has_more: true,
            kind: "function",
            ..table("orders")
        };
        assert_eq!(
            search.visit(&closed),
            Visit {
                matches: true,
                step: SearchStep::Skip
            }
        );
        let schema = SearchNode {
            kind: "schema",
            ..closed
        };
        assert_eq!(search.visit(&schema).step, SearchStep::Load);
    }

    #[test]
    fn a_search_stops_at_each_limit_and_says_so() {
        let schema = SearchNode {
            kind: "schema",
            has_more: true,
            ..SearchNode::default()
        };
        for (mut search, requests, visits) in [
            (
                NavigatorSearch::objects("x"),
                BUDGET.quick_requests,
                BUDGET.quick_visits,
            ),
            (
                NavigatorSearch::filter("x"),
                BUDGET.filter_requests,
                BUDGET.filter_visits,
            ),
        ] {
            for _ in 0..requests {
                assert_eq!(search.visit(&schema).step, SearchStep::Load);
            }
            assert_eq!(search.visit(&schema).step, SearchStep::LimitReached);
            assert!(search.summary().message.contains("limit reached"));
            search.start_walk();
            assert_eq!(search.visit(&schema).step, SearchStep::LimitReached);
            search.start_walk();
            for _ in 0..visits {
                assert_ne!(search.visit(&table("t")).step, SearchStep::LimitReached);
            }
            assert_eq!(search.visit(&table("t")).step, SearchStep::LimitReached);
            assert!(search.summary().incomplete && !search.summary().searching);
        }
    }

    #[test]
    fn a_quick_search_keeps_a_bounded_number_of_results() {
        let mut search = NavigatorSearch::objects("x");
        search.start_walk();
        for _ in 0..BUDGET.quick_results {
            assert!(search.keep_result());
        }
        assert!(!search.keep_result());
        assert!(search.summary().message.contains("limit reached"));
    }

    #[test]
    fn a_failed_node_makes_the_search_incomplete() {
        let failed = SearchNode {
            kind: "schema",
            error: "No permission",
            loading: true,
            ..SearchNode::default()
        };
        let mut objects = NavigatorSearch::objects("x");
        objects.visit(&failed);
        let summary = objects.summary();
        assert!(summary.message.contains("No permission"));
        assert!(summary.incomplete && !summary.searching);

        let mut filter = NavigatorSearch::filter("x");
        filter.visit(&failed);
        assert!(filter.summary().message.starts_with("Search incomplete. "));
        filter.load_failed("Lost");
        filter.start_walk();
        assert!(
            filter
                .summary()
                .message
                .starts_with("Search incomplete: Lost. ")
        );
    }

    #[test]
    fn a_quick_search_still_runs_while_a_node_loads() {
        let mut search = NavigatorSearch::objects("x");
        let searching = SearchSummary {
            message: SEARCHING_OBJECTS.into(),
            incomplete: true,
            searching: true,
        };
        assert_eq!(search.summary(), searching);
        search.start_walk();
        assert_eq!(search.summary(), SearchSummary::default());
        search.visit(&SearchNode {
            loading: true,
            ..table("load")
        });
        assert_eq!(search.summary(), searching);
        search.walk_later();
        assert_eq!(search.summary(), searching);
    }
}
