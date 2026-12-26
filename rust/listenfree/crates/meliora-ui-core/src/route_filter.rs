//! Original AppShell/LibraryPage route-local substring filtering. Stable IDs
//! preserve the current sort/playback snapshot; suggestions match title/name
//! only, even when songs also match artist or album.
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub struct FilterText {
    title: String,
    title_folded: String,
    other_fields: Vec<String>,
}
impl FilterText {
    pub fn new(title: String, fields: impl IntoIterator<Item = String>) -> Self {
        let title_folded = title.to_lowercase();
        Self {
            title,
            title_folded,
            other_fields: fields.into_iter().map(|x| x.to_lowercase()).collect(),
        }
    }
}
#[derive(Debug, Default)]
pub struct RouteFilterIndex {
    rows: HashMap<i64, FilterText>,
}
impl RouteFilterIndex {
    pub fn new(rows: impl IntoIterator<Item = (i64, FilterText)>) -> Self {
        Self {
            rows: rows.into_iter().collect(),
        }
    }
    /// Cache normalized metadata, then traverse the actual sorted row IDs.
    /// Work proportional to rows, never filesystem/SQL per row.
    pub fn select<T: Clone>(
        &self,
        ordered: &[T],
        id: impl Fn(&T) -> Option<i64>,
        query: &str,
    ) -> (Vec<T>, Vec<String>) {
        let term = query.trim().to_lowercase();
        if term.is_empty() {
            return (ordered.to_vec(), Vec::new());
        }
        let mut result = Vec::new();
        let mut suggestions = Vec::new();
        let mut seen = HashSet::new();
        for row in ordered {
            let Some(fields) = id(row).and_then(|key| self.rows.get(&key)) else {
                continue;
            };
            let title_match = fields.title_folded.contains(&term);
            if title_match
                || fields
                    .other_fields
                    .iter()
                    .any(|field| field.contains(&term))
            {
                result.push(row.clone());
            }
            if title_match
                && !fields.title.is_empty()
                && suggestions.len() < 8
                && seen.insert(&fields.title)
            {
                suggestions.push(fields.title.clone());
            }
        }
        (result, suggestions)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_substring_sort_identity_and_title_only_suggestions() {
        let index = RouteFilterIndex::new([
            (
                1,
                FilterText::new("Étoile".into(), ["ÉDITION".into(), "无损".into()]),
            ),
            (2, FilterText::new("Étoile".into(), ["Other".into()])),
            (
                3,
                FilterText::new("Local".into(), ["été".into(), "专辑".into()]),
            ),
            (4, FilterText::new("ÉTÉ".into(), [])),
        ]);
        let sorted = [4, 3, 2, 1];
        assert_eq!(
            index.select(&sorted, |v| Some(*v), "  ÉT  "),
            (vec![4, 3, 2, 1], vec!["ÉTÉ".into(), "Étoile".into()])
        );
        assert_eq!(
            index.select(&sorted, |v| Some(*v), "专辑"),
            (vec![3], vec![])
        );
        assert_eq!(
            index.select(&sorted, |v| Some(*v), "  "),
            (sorted.to_vec(), vec![])
        );
        assert_eq!(
            index.select(&sorted, |v| Some(*v), "no matches"),
            (vec![], vec![])
        );
    }
    #[test]
    fn max_eight_distinct_titles_no_sort_or_case_dedup_change() {
        let ordered: Vec<i64> = (0..20).rev().collect();
        let idx =
            RouteFilterIndex::new((0..20).map(|i| (i, FilterText::new(format!("Track {i}"), []))));
        let (rows, s) = idx.select(&ordered, |v| Some(*v), "track");
        assert_eq!(rows, ordered);
        assert_eq!(s.len(), 8);
        assert_eq!(s[0], "Track 19");
    }
}
