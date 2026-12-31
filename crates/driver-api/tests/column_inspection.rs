use choscordb_driver_api::{Column, MetadataAvailability, column_inspection};

#[test]
fn a_column_shows_its_type_and_says_when_nullability_is_unknown() {
    let column = |nullable| Column {
        name: "city".into(),
        database_type: "TEXT".into(),
        precision: None,
        scale: None,
        timezone: None,
        nullable,
    };
    for (nullable, value) in [(true, "Yes"), (false, "No")] {
        let properties = column_inspection(&column(Some(nullable)));
        assert_eq!(
            (properties[0].name.as_str(), properties[0].value.as_str()),
            ("Type", "TEXT")
        );
        assert_eq!(
            (properties[1].name.as_str(), properties[1].value.as_str()),
            ("Nullable", value)
        );
    }
    let unknown = column_inspection(&column(None));
    assert_eq!(unknown[1].availability, MetadataAvailability::Unavailable);
    assert!(unknown[1].value.is_empty() && !unknown[1].reason.is_empty());
}
