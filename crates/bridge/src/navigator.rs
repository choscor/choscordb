use crate::ffi;
use choscordb_core::navigator_page::{
    NavigatorPage, RepeatedObject, navigator_page_error as page_error, repeated_object_error,
};
use choscordb_core::navigator_search::{NavigatorSearch, SearchNode, SearchStep};
use choscordb_core::object_lookup::{LookupParent, LookupStep, ObjectIdentity, ObjectLookup};
use choscordb_sql_language::CompletionBudget;

pub struct RustNavigatorSearch(NavigatorSearch);

impl Default for ffi::NavigatorStepDto {
    fn default() -> Self {
        Self::LimitReached
    }
}

impl Default for ffi::ObjectLookupStepKind {
    fn default() -> Self {
        Self::Retry
    }
}

impl Default for RustNavigatorSearch {
    fn default() -> Self {
        Self(NavigatorSearch::objects(""))
    }
}

pub fn navigator_object_search(query: &str) -> Box<RustNavigatorSearch> {
    Box::new(RustNavigatorSearch(NavigatorSearch::objects(query)))
}

pub fn navigator_filter_search(text: &str) -> Box<RustNavigatorSearch> {
    Box::new(RustNavigatorSearch(NavigatorSearch::filter(text)))
}

pub fn navigator_search_start_walk(search: &mut RustNavigatorSearch) {
    search.0.start_walk();
}

pub fn navigator_search_walk_later(search: &mut RustNavigatorSearch) {
    search.0.walk_later();
}

pub fn navigator_search_visit(
    search: &mut RustNavigatorSearch,
    node: &ffi::NavigatorSearchNodeDto,
) -> ffi::NavigatorVisitDto {
    let visit = search.0.visit(&SearchNode {
        kind: &node.kind,
        name: &node.name,
        qualified_name: &node.qualified_name,
        error: &node.error,
        loading: node.loading,
        has_more: node.has_more,
        resumed: node.resumed,
    });
    ffi::NavigatorVisitDto {
        matches: visit.matches,
        step: match visit.step {
            SearchStep::Skip => ffi::NavigatorStepDto::Skip,
            SearchStep::Children => ffi::NavigatorStepDto::Children,
            SearchStep::Load => ffi::NavigatorStepDto::Load,
            SearchStep::LimitReached => ffi::NavigatorStepDto::LimitReached,
        },
    }
}

pub fn navigator_search_keep_result(search: &mut RustNavigatorSearch) -> bool {
    search.0.keep_result()
}

pub fn navigator_search_load_failed(search: &mut RustNavigatorSearch, error: &str) {
    search.0.load_failed(error);
}

pub fn navigator_search_summary(search: &RustNavigatorSearch) -> ffi::NavigatorSearchSummaryDto {
    let summary = search.0.summary();
    ffi::NavigatorSearchSummaryDto {
        message: summary.message,
        incomplete: summary.incomplete,
        searching: summary.searching,
    }
}

pub fn navigator_search_unavailable() -> String {
    choscordb_core::navigator_search::NO_CONNECTION_TO_SEARCH.into()
}

#[derive(Default)]
pub struct RustObjectLookup(ObjectLookup);

fn identity(object: ffi::ObjectIdentityDto) -> ObjectIdentity {
    ObjectIdentity {
        id: object.id,
        kind: object.kind,
        qualified_name: object.qualified_name,
        relation_subtype: object.relation_subtype,
    }
}

pub fn object_lookup(
    route: Vec<String>,
    target: ffi::ObjectIdentityDto,
    refresh_last_parent: bool,
) -> Box<RustObjectLookup> {
    Box::new(RustObjectLookup(ObjectLookup::new(
        route,
        identity(target),
        refresh_last_parent,
    )))
}

pub fn object_lookup_expected_id(lookup: &RustObjectLookup) -> String {
    lookup.0.expected_id().into()
}

pub fn object_lookup_step(
    lookup: &mut RustObjectLookup,
    parent: &ffi::ObjectLookupParentDto,
    child: Vec<ffi::ObjectIdentityDto>,
) -> ffi::ObjectLookupStepDto {
    use ffi::ObjectLookupStepKind as Kind;
    let child = child.into_iter().next().map(identity);
    let step = lookup.0.step(
        &LookupParent {
            id: &parent.id,
            error: &parent.error,
            visible: parent.visible,
            not_loaded: parent.not_loaded,
            has_more: parent.has_more,
            complete: parent.complete,
        },
        child.as_ref(),
    );
    let (kind, message) = match step {
        LookupStep::Descend => (Kind::Descend, String::new()),
        LookupStep::Refresh => (Kind::Refresh, String::new()),
        LookupStep::Fetch => (Kind::Fetch, String::new()),
        LookupStep::NextPage => (Kind::NextPage, String::new()),
        LookupStep::Wait => (Kind::Wait, String::new()),
        LookupStep::Found => (Kind::Found, String::new()),
        LookupStep::Unavailable(message) => (Kind::Unavailable, message.into()),
        LookupStep::Retry(message) => (Kind::Retry, message),
    };
    ffi::ObjectLookupStepDto { kind, message }
}

pub fn navigator_page_error(page: &ffi::NavigatorPageDto) -> String {
    page_error(NavigatorPage {
        offset: page.offset,
        next_offset: page.has_more.then_some(page.next_offset),
        objects: page.objects,
        loaded: page.loaded,
    })
    .unwrap_or_default()
    .into()
}

pub fn navigator_repeated_object_error(repeated: &[ffi::RepeatedObjectDto]) -> String {
    let repeated: Vec<_> = repeated
        .iter()
        .map(|object| RepeatedObject {
            kind: &object.kind,
            other_kind: &object.other_kind,
            same_parent: object.same_parent,
            has_children: object.has_children,
        })
        .collect();
    repeated_object_error(&repeated).unwrap_or_default().into()
}

pub fn metadata_relation_subtype_name() -> String {
    choscordb_core::object_lookup::RELATION_SUBTYPE.into()
}

pub fn metadata_definition_name() -> String {
    choscordb_core::object_lookup::DEFINITION.into()
}

#[derive(Default)]
pub struct RustCompletionBudget(CompletionBudget);

pub fn completion_budget(entries: u64, bytes: u64, visits: u64) -> Box<RustCompletionBudget> {
    Box::new(RustCompletionBudget(CompletionBudget::new(
        entries, bytes, visits,
    )))
}

pub fn completion_budget_visit(budget: &mut RustCompletionBudget) -> bool {
    budget.0.visit()
}

pub fn completion_budget_keep(budget: &mut RustCompletionBudget, bytes: u64) -> bool {
    budget.0.keep(bytes)
}
