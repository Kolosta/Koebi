//! The rows built from the document: their order, their marks, their keys.

use super::*;

#[test]
fn rows_list_collections_then_the_objects_in_none_then_the_pages() {
    let sample = sample();
    let mut rows = Rows::default();
    rows.build(&sample.document, Layout::Collections);
    assert_eq!(
        outline(&rows),
        [
            "(project)",
            "  Back",
            "    Far",
            "      Hill",
            "    Ground",
            "    Sky",
            "  Front",
            "    Sky",
            "    Tree",
            "      Leaf",
            "  Clouds",
            "    Cloud A",
            "    Cloud B",
            "  Moon",
            "  Sun",
            "  Page 1",
        ]
    );
}

#[test]
fn hidden_rows_dim_what_lies_inside_them_and_keys_stay_through_edits() {
    let mut sample = sample();
    ops::set_collection_visible(&mut sample.document, sample.back, false).unwrap();
    let mut rows = Rows::default();
    rows.build(&sample.document, Layout::Collections);
    // Sky, hidden by Back, dims in Front too: a collection hides what it holds everywhere.
    assert_eq!(
        names(&rows, |row| row.dimmed),
        ["Back", "Far", "Hill", "Ground", "Sky", "Sky", "Moon"]
    );
    assert_eq!(names(&rows, |row| row.hidden), ["Back", "Moon"]);
    // Sky's two rows have keys of their own, and every key is one row's.
    let skies: Vec<u64> = rows
        .rows()
        .iter()
        .filter(|row| row.target == Target::Object(sample.sky))
        .map(|row| row.key)
        .collect();
    assert_eq!(skies.len(), 2);
    assert_ne!(skies[0], skies[1]);
    let sorted = |rows: &Rows| {
        let mut keys: Vec<u64> = rows.rows().iter().map(|row| row.key).collect();
        keys.sort_unstable();
        keys
    };
    let before = sorted(&rows);
    let mut unique = before.clone();
    unique.dedup();
    assert_eq!(unique, before);
    // A rename moves a row, and keeps every key.
    ops::rename(&mut sample.document, sample.sun, "Aurora").unwrap();
    rows.build(&sample.document, Layout::Collections);
    assert_eq!(sorted(&rows), before);
    assert_eq!(outline(&rows)[10], "  Aurora");
}
