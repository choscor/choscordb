use choscordb_driver_api::MAX_OBJECT_LOOKUP_REQUESTS;
use std::collections::HashSet;

pub const RELATION_SUBTYPE: &str = "Relation subtype";
pub const DEFINITION: &str = "Definition";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectIdentity {
    pub id: String,
    pub kind: String,
    pub qualified_name: String,
    pub relation_subtype: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LookupParent<'a> {
    pub id: &'a str,
    pub error: &'a str,
    pub visible: bool,
    pub not_loaded: bool,
    pub has_more: bool,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookupStep {
    Descend,
    Refresh,
    Fetch,
    NextPage,
    Wait,
    Found,
    Unavailable(&'static str),
    Retry(String),
}

#[derive(Default)]
pub struct ObjectLookup {
    route: Vec<String>,
    target: ObjectIdentity,
    refresh_last_parent: bool,
    depth: usize,
    requests: u32,
    last_parent_checked: bool,
    requested: HashSet<String>,
}

impl ObjectLookup {
    pub fn new(route: Vec<String>, target: ObjectIdentity, refresh_last_parent: bool) -> Self {
        Self {
            route,
            target,
            refresh_last_parent,
            depth: 0,
            requests: 0,
            last_parent_checked: false,
            requested: HashSet::new(),
        }
    }

    pub fn expected_id(&self) -> &str {
        self.route.get(self.depth).unwrap_or(&self.target.id)
    }

    fn request(&mut self, parent: &str, step: LookupStep) -> LookupStep {
        if self.requests >= MAX_OBJECT_LOOKUP_REQUESTS {
            return LookupStep::Retry("The metadata lookup limit was reached.".into());
        }
        self.requests += 1;
        self.requested.insert(parent.to_owned());
        step
    }

    pub fn step(
        &mut self,
        parent: &LookupParent<'_>,
        child: Option<&ObjectIdentity>,
    ) -> LookupStep {
        if !parent.visible {
            return LookupStep::Retry("The connection is no longer visible.".into());
        }
        let last = self.depth == self.route.len();
        if self.refresh_last_parent && last && !self.last_parent_checked {
            self.last_parent_checked = true;
            if !parent.not_loaded && !self.requested.contains(parent.id) {
                return self.request(parent.id, LookupStep::Refresh);
            }
        }
        if !parent.error.is_empty() {
            if self.requested.contains(parent.id) || self.requests >= MAX_OBJECT_LOOKUP_REQUESTS {
                return LookupStep::Retry(format!("Metadata could not load: {}.", parent.error));
            }
            return self.request(parent.id, LookupStep::Refresh);
        }
        match child {
            Some(_) if !last => {
                self.depth += 1;
                return LookupStep::Descend;
            }
            Some(child) if *child == self.target => return LookupStep::Found,
            Some(_) => {
                return LookupStep::Unavailable(
                    "The pinned object no longer matches its saved identity.",
                );
            }
            None => {}
        }
        if parent.complete {
            LookupStep::Unavailable("The pinned object is no longer in its saved location.")
        } else if parent.not_loaded {
            self.request(parent.id, LookupStep::Fetch)
        } else if parent.has_more {
            self.request(parent.id, LookupStep::NextPage)
        } else {
            LookupStep::Wait
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> ObjectIdentity {
        ObjectIdentity {
            id: "table".into(),
            kind: "table".into(),
            qualified_name: "main.table".into(),
            relation_subtype: String::new(),
        }
    }

    fn loaded(id: &str) -> LookupParent<'_> {
        LookupParent {
            id,
            visible: true,
            complete: true,
            ..LookupParent::default()
        }
    }

    fn lookup(refresh: bool) -> ObjectLookup {
        ObjectLookup::new(vec!["schema".into()], target(), refresh)
    }

    #[test]
    fn a_lookup_follows_the_saved_route_and_refreshes_the_last_parent_once() {
        let mut lookup = lookup(true);
        let schema = ObjectIdentity {
            id: "schema".into(),
            ..ObjectIdentity::default()
        };
        assert_eq!(lookup.expected_id(), "schema");
        assert_eq!(
            lookup.step(&loaded("root"), Some(&schema)),
            LookupStep::Descend
        );
        assert_eq!(lookup.expected_id(), "table");
        let parent = loaded("schema");
        assert_eq!(lookup.step(&parent, Some(&target())), LookupStep::Refresh);
        assert_eq!(lookup.step(&parent, Some(&target())), LookupStep::Found);
    }

    #[test]
    fn a_parent_that_is_not_loaded_is_fetched_instead_of_refreshed() {
        let mut lookup = ObjectLookup::new(Vec::new(), target(), true);
        let closed = LookupParent {
            not_loaded: true,
            complete: false,
            ..loaded("root")
        };
        assert_eq!(lookup.step(&closed, None), LookupStep::Fetch);
        let loading = LookupParent {
            complete: false,
            ..loaded("root")
        };
        assert_eq!(lookup.step(&loading, None), LookupStep::Wait);
        assert_eq!(
            lookup.step(&loaded("root"), Some(&target())),
            LookupStep::Found
        );
    }

    #[test]
    fn another_object_with_the_saved_id_is_not_the_pinned_object() {
        for other in [
            ObjectIdentity {
                kind: "view".into(),
                ..target()
            },
            ObjectIdentity {
                qualified_name: "other.table".into(),
                ..target()
            },
            ObjectIdentity {
                relation_subtype: "materialized".into(),
                ..target()
            },
        ] {
            let mut lookup = ObjectLookup::new(Vec::new(), target(), false);
            assert!(matches!(
                lookup.step(&loaded("root"), Some(&other)),
                LookupStep::Unavailable(message) if message.contains("identity")
            ));
        }
    }

    #[test]
    fn a_failed_parent_is_tried_once_more_and_then_reported() {
        let mut lookup = lookup(false);
        let failed = LookupParent {
            error: "No permission",
            ..loaded("root")
        };
        assert_eq!(lookup.step(&failed, None), LookupStep::Refresh);
        assert_eq!(
            lookup.step(&failed, None),
            LookupStep::Retry("Metadata could not load: No permission.".into())
        );
    }

    #[test]
    fn a_lookup_ends_at_the_request_limit() {
        let mut lookup = lookup(false);
        let more = LookupParent {
            has_more: true,
            complete: false,
            ..loaded("root")
        };
        for _ in 0..MAX_OBJECT_LOOKUP_REQUESTS {
            assert_eq!(lookup.step(&more, None), LookupStep::NextPage);
        }
        assert!(matches!(lookup.step(&more, None), LookupStep::Retry(_)));
        assert!(matches!(
            lookup.step(&loaded("root"), None),
            LookupStep::Unavailable(message) if message.contains("location")
        ));
    }

    #[test]
    fn a_hidden_connection_ends_the_lookup() {
        let hidden = LookupParent {
            visible: false,
            ..loaded("root")
        };
        assert!(matches!(
            lookup(false).step(&hidden, Some(&target())),
            LookupStep::Retry(message) if message.contains("no longer visible")
        ));
    }
}
