use choscordb_driver_api::object_kind_traits;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavigatorPage {
    pub offset: u64,
    pub next_offset: Option<u64>,
    pub objects: u64,
    pub loaded: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RepeatedObject<'a> {
    pub kind: &'a str,
    pub other_kind: &'a str,
    pub same_parent: bool,
    pub has_children: bool,
}

const MAX_CHILDREN: u64 = i32::MAX as u64;

pub fn navigator_page_error(page: NavigatorPage) -> Option<&'static str> {
    if page
        .next_offset
        .is_some_and(|next| next <= page.offset || page.objects == 0)
    {
        Some("Invalid metadata continuation.")
    } else if page.objects >= MAX_CHILDREN.saturating_sub(page.loaded) {
        Some("Too many metadata objects.")
    } else {
        None
    }
}

pub fn repeated_object_error(repeated: &[RepeatedObject<'_>]) -> Option<&'static str> {
    repeated
        .iter()
        .any(|object| {
            object.same_parent
                || object.has_children
                || object.kind != object.other_kind
                || !object_kind_traits(object.kind).repeats_across_parents
        })
        .then_some("Metadata object identifiers must be unique and nonempty.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_continues_after_its_offset_and_stays_in_the_row_range() {
        let page = NavigatorPage {
            offset: 100,
            next_offset: Some(200),
            objects: 100,
            loaded: 100,
        };
        assert_eq!(navigator_page_error(page), None);
        for (refused, message) in [
            (
                NavigatorPage {
                    next_offset: Some(100),
                    ..page
                },
                "continuation",
            ),
            (NavigatorPage { objects: 0, ..page }, "continuation"),
            (
                NavigatorPage {
                    loaded: MAX_CHILDREN - 100,
                    ..page
                },
                "Too many",
            ),
        ] {
            assert!(navigator_page_error(refused).unwrap().contains(message));
        }
        let last = NavigatorPage {
            next_offset: None,
            objects: 0,
            ..page
        };
        assert_eq!(navigator_page_error(last), None);
    }

    #[test]
    fn only_an_index_can_appear_below_two_parents() {
        let index = RepeatedObject {
            kind: "index",
            other_kind: "index",
            ..RepeatedObject::default()
        };
        assert_eq!(repeated_object_error(&[]), None);
        assert_eq!(repeated_object_error(&[index]), None);
        for refused in [
            RepeatedObject {
                same_parent: true,
                ..index
            },
            RepeatedObject {
                has_children: true,
                ..index
            },
            RepeatedObject {
                other_kind: "table",
                ..index
            },
            RepeatedObject {
                kind: "table",
                other_kind: "table",
                ..index
            },
        ] {
            assert!(repeated_object_error(&[index, refused]).is_some());
        }
    }
}
